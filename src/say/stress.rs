//! Puts "+" before the stressed vowel and restores "ё". Words that are written the same and spoken differently (замОк, зАмок) are told apart by a list of phrases and a small net.
use super::data::{List, Map};
use crate::{ort::*, util::*};
use fancy_regex::Regex;
use std::sync::LazyLock;

const VOWELS: &str = "аоуыэиеяёю";
fn vowel(c: char) -> bool { VOWELS.contains(c) }
fn ru(c: char) -> bool { matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё') }
fn small(c: char) -> char { c.to_lowercase().next().unwrap_or(c) }

pub struct Stress { homographs: List, phrases: List, exceptions: List, pieces: List, bits: Map, layers: Vec<f32>, vocab: List, letters: Map, net: Net }

/// Words that the lists get wrong.
static FIX: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| [(r"\bп\+исать\b", "пис+ать"), (r"\bн\+ахуй\b", "нах+уй"), (r"\bващ\+е\b", "в+аще"), (r"\bфр\+онтенд", "фронт+енд"), (r"\bв\+идюх", "вид+юх"), (r"\bкатк\+(у|а|е|и)\b", "к+атк$1"), (r"\bвосемьдес\+ят\b", "в+осемьдесят")].map(|(a, b)| (Regex::new(&format!("(?i){a}")).unwrap(), b)).into());
static WITH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)[а-яё-]*\+[а-яё-]*").unwrap());

/// Terms that no list knows: (as written, as said).
static TERMS: LazyLock<Vec<(String, String)>> = LazyLock::new(|| include_str!("../terms/stress.txt").lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.split_once('=').map_or_else(|| (l.replace('+', ""), l.to_string()), |(a, b)| (a.into(), b.into()))).collect());
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[А-Яа-яЁё+]{3,}").unwrap());
fn terms(t: &str) -> String {
    WORD.replace_all(t, |m: &fancy_regex::Captures| { let w = m[0].replace('+', "").to_lowercase(); TERMS.iter().filter(|x| w.strip_prefix(x.0.as_str()).is_some_and(|e| crate::topic::ENDS.contains(&e))).max_by_key(|x| x.0.len()).map_or_else(|| m[0].to_string(), |x| x.1.clone() + &w[x.0.len()..]) }).into_owned()
}

impl Stress {
    pub fn new() -> Res<Stress> {
        let d = ROOT.join("models/voice"); let l = |n: &str| List::open(&d.join(n));
        Ok(Stress { homographs: l("homographs.txt")?, phrases: l("phrases.txt")?, exceptions: l("exceptions.txt")?, pieces: l("pieces.txt")?, bits: Map::open(&d.join("pieces.bin"))?, layers: std::fs::read(d.join("layers.bin"))?.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect(), vocab: l("vocab.txt")?, letters: Map::open(&d.join("letters.bin"))?, net: Net::new(&d.join("homo.onnx"), "e i m", "y", On::Processor(2), &[])? })
    }
    /// A line ready for the voice; words that have "+" already stay as they are.
    pub fn mark(&self, t: &str) -> String {
        let keep = WITH.find_iter(t).flatten().count(); let words: Vec<&str> = t.split(' ').collect();
        let mut r = if keep == 0 { self.put(t) } else if keep == t.split_whitespace().count() { words.iter().map(|w| if w.contains('+') || w.chars().filter(|&c| ru(c)).count() < 2 { w.to_string() } else { self.put(w) }).collect::<Vec<_>>().join(" ") } else {
            let p = self.put(&t.replace('+', "")); let p: Vec<&str> = p.split(' ').collect(); if p.len() == words.len() { words.iter().zip(p).map(|(a, b)| if a.contains('+') { *a } else { b }).collect::<Vec<_>>().join(" ") } else { t.into() }
        };
        for (a, b) in FIX.iter() { r = a.replace_all(&r, *b).into_owned() } r
    }
    pub fn put(&self, t: &str) -> String { let t = self.meaning(t).unwrap_or_else(|e| { log(format!("stress: {e}")); t.into() }); terms(&self.each(&t)) }

    // ---- words with two readings ----

    fn meaning(&self, t: &str) -> Res<String> {
        let c: Vec<char> = t.chars().collect(); let mut o = String::with_capacity(t.len() + 32); let mut i = 0;
        while i < c.len() {
            if !ru(c[i]) && c[i] != '+' { o.push(c[i]); i += 1; continue }
            let a = i; while i < c.len() && (ru(c[i]) || c[i] == '+') { i += 1 } let word: String = c[a..i].iter().collect(); let w = word.to_lowercase();
            let pick = if self.homographs.has(&w) || self.phrases.has(&w) { self.pick(&w, &c[..a], &c[i..])? } else { None };
            match pick { None => o.push_str(&word), Some(p) => { let mut k = 0; for x in p.chars() { if x == '+' { o.push('+') } else { o.push(if c.get(a + k).is_some_and(|c| c.is_lowercase()) { x } else { x.to_uppercase().next().unwrap() }); k += 1 } } } }
        } Ok(o)
    }
    fn pick(&self, w: &str, before: &[char], after: &[char]) -> Res<Option<String>> {
        let (b, a) = (clean(before, true), clean(after, false)); let b: String = { let n = chars(&b); b.chars().skip(n.saturating_sub(150)).collect() }; let a: String = a.chars().take(150).collect();
        let line = format!("{b} [HOMO] {w} [/HOMO] {a}").trim().to_string(); let s = line.to_lowercase(); let near = |c: Option<char>| c.is_some_and(|c| ru(c) || c == '-');
        let mut best: Option<(usize, String)> = None; // the phrase that begins earliest; of the equal ones the first in the list
        for p in self.phrases.all(w) { let [v, p] = p[..] else { continue }; for (at, m) in s.match_indices(p) { if best.as_ref().is_some_and(|b| b.0 <= at) { break } if !near(s[..at].chars().last()) && !near(s[at + m.len()..].chars().next()) { best = Some((at, v.into())); break } } }
        if let Some((_, v)) = best { return Ok(Some(v)) }
        let Some(v) = self.homographs.get(w) else { return Ok(None) };
        let ids = self.ids(&line); let (Some(x), Some(y)) = (ids.iter().position(|&i| i == 83828), ids.iter().position(|&i| i == 83829)) else { return Ok(None) };
        let n = ids.len().min(512); if y >= n { return Ok(None) } let e: Vec<f32> = ids[..n].iter().flat_map(|&i| self.letters[i * 312..(i + 1) * 312].iter().map(|&b| 0.019080061465501785 * (b as f32 - 128.0 + 9.677879333496094))).collect();
        let m: Vec<f32> = (0..n).map(|i| (i > x && i < y) as u8 as f32).collect(); let n = n as i64;
        let y = self.net.run(&[In::F(&e, &[1, n, 312]), In::I(&[x as i64], &[1]), In::F(&m, &[1, n])])?; Ok(v.get((y[0][0] > 0.0) as usize).map(|s| s.to_string()))
    }
    fn ids(&self, t: &str) -> Vec<usize> {
        let id = |w: &str| self.vocab.get(w).and_then(|v| v.first()?.parse::<usize>().ok()); let mut o = vec![2];
        for w in t.split_whitespace() {
            if w == "[HOMO]" || w == "[/HOMO]" { o.push(id(w).unwrap_or(1)); continue }
            let mut parts: Vec<String> = vec![String::new()]; for c in w.chars() { if c.is_ascii_punctuation() { parts.push(c.into()); parts.push(String::new()) } else { parts.last_mut().unwrap().push(c) } }
            for p in parts.into_iter().filter(|p| !p.is_empty()) {
                let c: Vec<char> = p.chars().collect(); let (mut a, mut got) = (0, vec![]); if c.len() > 100 { o.push(1); continue }
                while a < c.len() { let Some((n, i)) = (a + 1..=c.len()).rev().find_map(|n| id(&format!("{}{}", if a > 0 { "##" } else { "" }, c[a..n].iter().collect::<String>())).map(|i| (n, i))) else { got = vec![1]; break }; got.push(i); a = n; } o.extend(got);
            }
        } o.push(3); o
    }

    // ---- all other words ----

    fn each(&self, t: &str) -> String {
        let mut o = String::with_capacity(t.len() + 32); let gap = |c: char| c.is_whitespace() || ".,!?;:<>=()/\\".contains(c); let mut rest = t;
        while let Some(f) = rest.chars().next() {
            let (a, b) = rest.split_at(rest.find(|c| gap(c) != gap(f)).unwrap_or(rest.len())); rest = b; if gap(f) { o.push_str(a); continue }
            let n = a.matches('-').count(); for (i, p) in a.split('-').enumerate() { let last = i == n; if last && n > 0 && p == "то" { o.push_str(p) } else { o.push_str(&self.word(p)) } if !last { o.push('-') } }
        } o
    }
    fn word(&self, raw: &str) -> String {
        let mut r: Vec<char> = raw.chars().collect(); let l: Vec<char> = r.iter().map(|&c| small(c)).collect(); let clean: String = l.iter().filter(|&&c| ru(c)).collect(); if clean.is_empty() { return raw.into() }
        let (stressed, yo) = (l.contains(&'+'), l.contains(&'ё')); let up = |c: char| if c.is_lowercase() { 'ё' } else { 'Ё' };
        if yo { return if stressed { raw.into() } else { r.iter().flat_map(|&c| if small(c) == 'ё' { vec!['+', c] } else { vec![c] }).collect() } }
        if let Some(e) = self.exceptions.get(&clean) {
            let (s, y): (usize, i64) = (e[0].parse().unwrap_or(0), e[1].parse().unwrap_or(-1));
            if stressed {
                let at: Vec<usize> = (0..r.len()).filter(|&i| r[i] == '+').collect(); r.retain(|&c| c != '+'); if y >= 0 && at.contains(&(y as usize + 1)) && let Some(c) = r.get_mut(y as usize) { *c = up(*c) }
                for a in at { r.insert(a.min(r.len()), '+') }
            } else { if y >= 0 && let Some(c) = r.get_mut(y as usize) { *c = up(*c) } r.insert(s.min(r.len()), '+') }
            return r.into_iter().collect();
        }
        let v: Vec<usize> = (0..l.len()).filter(|&i| vowel(l[i])).collect(); if v.is_empty() { return raw.into() }
        let ((s, sure), (y, yo_sure)) = self.guess(&clean); let ye: Vec<usize> = (0..l.len()).filter(|&i| l[i] == 'е').collect();
        let at: Vec<usize> = if stressed { l.split(|&c| c == '+').map(|p| p.iter().filter(|&&c| vowel(c)).count()).collect() } else { vec![s] }.into_iter().filter_map(|i| v.get(i).copied()).collect();
        if yo_sure && y > 0 && let Some(&p) = ye.get(y - 1) && at.contains(&p) { r[p] = up(r[p]) }
        if !stressed { if v.len() == 1 { r.insert(v[0], '+') } else if sure { for (i, p) in at.iter().enumerate() { r.insert(p + i, '+') } } }
        r.into_iter().collect()
    }
    /// Which vowel is stressed and which "е" is "ё" (0: none), each with "is it sure".
    fn guess(&self, w: &str) -> ((usize, bool), (usize, bool)) {
        let c: Vec<char> = format!("<{w}>").chars().collect(); let mut e = [0f32; 16]; let mut n = 0;
        for k in 1..=c.len() { for g in c.windows(k) { if let Some(i) = self.pieces.get(&g.iter().collect::<String>()).and_then(|v| v.first()?.parse::<usize>().ok()) { for j in 0..16 { e[j] += self.bits[i * 16 + j] as f32 } n += 1 } } }
        if n == 0 { return ((0, false), (0, false)) } for x in &mut e { *x = 0.6355987191200256 * (*x / n as f32 - 128.0 + 11.361251831054688) }
        let mut at = 0; let mut head = |last: usize| {
            let mut x = e.to_vec(); for (i, &o) in [64, 128, 64, last].iter().enumerate() { let (w, b) = self.layers[at..].split_at(o * x.len()); let y: Vec<f32> = w.chunks_exact(x.len()).zip(b).map(|(w, b)| { let s = w.iter().zip(&x).map(|(a, b)| a * b).sum::<f32>() + b; if i < 3 { s.max(0.0) } else { s } }).collect(); at += o * x.len() + o; x = y; }
            let m = (0..x.len()).max_by(|&a, &b| x[a].total_cmp(&x[b]).then(b.cmp(&a))).unwrap(); (m, 1.0 / x.iter().map(|v| (v - x[m]).exp()).sum::<f32>() > 0.5)
        }; let s = head(10); (s, head(7))
    }
}

/// The words around, the way the net was taught to see them.
fn clean(t: &[char], start: bool) -> String {
    if t.is_empty() { return String::new() }
    let join = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let edge = |s: &str| (s.starts_with(char::is_whitespace), s.ends_with(char::is_whitespace));
    let squeeze = |s: &str| -> String { let e = edge(s); format!("{}{}{}", if e.0 { " " } else { "" }, join(s), if e.1 && !s.trim().is_empty() { " " } else { "" }) };
    let s: String = t.iter().filter(|&&c| c.is_ascii_alphanumeric() || ru(c) || c.is_whitespace() || ".!?,-".contains(c)).collect(); let mut o: Vec<char> = vec![];
    let s: Vec<char> = squeeze(&s).chars().collect(); let mut i = 0; while i < s.len() { if s[i] == '-' && s.get(i + 1) == Some(&'-') { while s.get(i) == Some(&'-') { i += 1 } o.extend([' ', '-', ' ']) } else { o.push(s[i]); i += 1 } }
    let one = |o: &[char]| -> Vec<char> { let mut r: Vec<char> = vec![]; for &c in o { if ".!?,".contains(c) && r.last() == Some(&c) { continue } r.push(c) } r };
    let mut p = one(&o); let mut q: Vec<char> = vec![]; for c in p.drain(..) { if ".,!?".contains(c) { while q.last().is_some_and(|x| x.is_whitespace()) { q.pop(); } } q.push(c) } let q = one(&q);
    let mut s = String::new(); for (i, &c) in q.iter().enumerate() { s.push(c); if ".,!?".contains(c) && q.get(i + 1).is_some_and(|n| !n.is_whitespace()) { s.push(' ') } } let mut s = join(&s);
    if start { s = s.trim_start_matches([' ', '.', ',', '!', '?', '-']).into() }
    let mut c = s.chars(); let mut r = match c.next() { Some(f) => (if start { f.to_uppercase().collect::<String>() } else { f.to_string() }) + &c.as_str().to_lowercase(), None => return String::new() };
    if !start && !r.ends_with(['.', '!', '?']) { r.push('.') } r
}
