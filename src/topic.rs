//! Words of a trade: Unreal Engine and the game Deadlock. They are looked up only while the talk really is about one of them,
//! and even then only as "if it is said in this sense": in a talk about the news a level stays a level and seven stays seven.
use crate::util::*;
use std::{collections::{HashMap, HashSet, VecDeque}, sync::{LazyLock, Mutex}};

struct Term { subject: usize, /** 2: tells the topic alone, 1: with another one, 0: an ordinary word */ weight: u8, /** a name: never "my" or "a" */ name: bool, en: String, ru: String, note: String }
/// One way to say a term. `heard`: how the recogniser writes it down by mistake.
struct Form { words: Vec<String>, term: usize, heard: Heard, /** what was really said; empty: the term itself */ really: String }
#[derive(Clone, Copy, PartialEq, PartialOrd)] enum Heard { /** another real word, it may have been meant */ Maybe, /** nobody says so: it is this term */ Wrong, Right }
struct Found { term: usize, really: &'static str, from: usize, to: usize, heard: Heard, /** the word before it */ before: Option<(usize, usize)> }
struct Subject { name: &'static str, /** its program */ program: &'static [&'static str] }
const SUBJECTS: [Subject; 2] = [Subject { name: "Unreal Engine", program: &["UnrealEditor", "UE4Editor"] }, Subject { name: "игры Deadlock", program: &["deadlock", "project8"] }];
/// Looks like a term but never is one.
const NOT: u8 = 9; const NEAR: f64 = 180.0; const STAYS: f64 = 120.0; const MOST: usize = 8;

struct Book { terms: Vec<Term>, en: HashMap<String, Vec<Form>>, ru: HashMap<String, Vec<Form>>, /** beginnings of the Russian words: they do exist */ stems: HashSet<String> }
#[derive(Default)] struct State { seen: [VecDeque<(usize, f64)>; 2], until: [f64; 2], runs: [bool; 2], looked: f64 }
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
/// For tests: "on" - always about everything, "off" - never.
static FORCE: LazyLock<String> = LazyLock::new(|| var("LT_TERMS").unwrap_or_default());

fn words(s: &str) -> Vec<(String, usize, usize)> {
    let (mut r, mut from) = (vec![], None);
    for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
        if c.is_alphanumeric() || matches!(c, '\'' | '’') && from.is_some() { from.get_or_insert(i); }
        else if let Some(a) = from.take() { let w = s[a..i].trim_end_matches(['\'', '’']); r.push((w.to_lowercase().replace('’', "'").trim_end_matches("'s").replace('ё', "е"), a, a + w.len())) }
    } r
}
fn single(w: &str) -> &str { if w.len() > 3 && !w.ends_with("ss") { w.strip_suffix('s').unwrap_or(w) } else { w } }
pub const ENDS: &[&str] = &["", "а", "у", "е", "ы", "и", "о", "ю", "я", "ь", "й", "ом", "ой", "ов", "ам", "ах", "ем", "ей", "ев", "ям", "ях", "ами", "ями", "ою", "ею", "ая", "ую", "ые", "ый", "ых", "ым", "ого", "ому", "ыми", "яя", "юю", "ие", "ий", "их", "им", "его", "ему", "ими"];
/// A Russian word without its ending.
fn stem(w: &str) -> &str { if chars(w) < 4 { return w } ["ая", "яя", "ый", "ые", "ое"].iter().find_map(|e| w.strip_suffix(e)).or_else(|| w.strip_suffix(['а', 'я', 'о', 'е', 'ы', 'и', 'у', 'ю', 'ь', 'й'])).unwrap_or(w) }
fn is_form(w: &str, stem: &str) -> bool { w.strip_prefix(stem).is_some_and(|e| ENDS.contains(&e)) }

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut b = Book { terms: vec![], en: HashMap::new(), ru: HashMap::new(), stems: HashSet::new() };
    for (subject, text) in [include_str!("terms/unreal.txt"), include_str!("terms/deadlock.txt")].into_iter().enumerate() {
        for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let name = l.starts_with('?'); let (weight, l) = match l.as_bytes()[0] { b'?' => (0, &l[1..]), b'-' => (NOT, &l[1..]), b'!' => (2, &l[1..]), b'+' => (1, &l[1..]), _ => (0, l) };
            let (l, also) = l.split_once(" < ").unwrap_or((l, "")); let (l, ru) = l.split_once(" = ").unwrap_or((l, "")); let (en, heard) = l.split_once(" ~ ").unwrap_or((l, ""));
            let (ru, note) = ru.split_once(" (").map_or((ru, ""), |(a, n)| (a, n.trim_end().trim_end_matches(')'))); let n = b.terms.len(); let list = |s: &str| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect::<Vec<_>>();
            for (f, heard) in list(en).into_iter().map(|f| (f, Heard::Right)).chain(list(heard).into_iter().map(|f| if f.ends_with('?') { (f, Heard::Maybe) } else { (f, Heard::Wrong) })) {
                let (f, really) = f.split_once('>').unwrap_or((&f, "")); let w: Vec<String> = words(f).into_iter().map(|w| single(&w.0).to_string()).collect(); if let Some(k) = w.first() { b.en.entry(k.clone()).or_default().push(Form { words: w, term: n, heard, really: really.into() }) }
            }
            for f in list(also).into_iter().chain((!ru.contains(',')).then(|| ru.to_string())) {
                let w: Vec<String> = words(&f).into_iter().map(|w| stem(&w.0).to_string()).collect(); if !f.chars().any(|c| matches!(c, 'а'..='я' | 'А'..='Я')) { continue }
                b.stems.extend(w.iter().filter(|w| chars(w) > 3).cloned()); if let Some(k) = w.first() { b.ru.entry(k.clone()).or_default().push(Form { words: w, term: n, heard: Heard::Right, really: String::new() }) }
            }
            b.terms.push(Term { subject, weight, name, en: list(en).swap_remove(0), ru: ru.trim().into(), note: note.into() });
        }
    }
    for m in [&mut b.en, &mut b.ru] { for f in m.values_mut() { f.sort_by_key(|f| std::cmp::Reverse(f.words.len())) } } b
});

/// A Russian word that is a term or its form: not a mistake of the model.
pub fn is_term(w: &str) -> bool { let w = w.to_lowercase().replace('ё', "е"); ENDS.iter().any(|e| w.strip_suffix(e).is_some_and(|s| BOOK.stems.contains(s))) }

/// Not a name of the game: "my walker", "a mirage", "the haze", "a guardian of".
fn plain(x: &Term, before: &str, after: &str) -> bool { x.name && (after == "of" || matches!(before, "a" | "an" | "my" | "his" | "her" | "your" | "this" | "some" | "every" | "old" | "new") || x.note.starts_with("геро") && matches!(before, "the" | "that")) }

fn find(s: &str, russian: bool) -> Vec<Found> {
    let w = words(s); let (mut r, mut i): (Vec<Found>, usize) = (vec![], 0); let same = |a: &str, b: &str| if russian { is_form(a, b) } else { single(a) == b };
    while i < w.len() {
        let near: Vec<&'static Form> = if russian { let n = &w[i].0; n.char_indices().map(|(k, _)| k).skip(1).chain([n.len()]).filter_map(|k| BOOK.ru.get(&n[..k])).flatten().collect() } else { BOOK.en.get(single(&w[i].0)).into_iter().flatten().collect() };
        let best = near.into_iter().filter(|f| i + f.words.len() <= w.len() && f.words.iter().zip(&w[i..]).all(|(b, a)| same(&a.0, b))).max_by(|a, b| (a.words.len(), a.heard, a.words[0].len()).partial_cmp(&(b.words.len(), b.heard, b.words[0].len())).unwrap());
        let Some(f) = best else { i += 1; continue }; let n = f.words.len(); let x = &BOOK.terms[f.term]; let word = |k: usize| w.get(k).map_or("", |w| w.0.as_str());
        if x.weight != NOT && !plain(x, if i > 0 { word(i - 1) } else { "" }, word(i + n)) { r.push(Found { term: f.term, really: &f.really, from: w[i].1, to: w[i + n - 1].2, heard: f.heard, before: (i > 0).then(|| (w[i - 1].1, w[i - 1].2)) }) }
        i += n;
    } r
}

/// The phrase for the translator, with misheard terms put right, and what it should know about its words (nothing, when the talk is about something else).
pub fn look(src: &str, mine: bool) -> (String, String) {
    let mut text = src.to_string(); if *FORCE == "off" { return (text, String::new()) }
    let found = find(src, mine); let t = now(); let mut g = lock(&STATE);
    if t - g.looked > 15.0 || g.looked == 0.0 { g.looked = t; std::thread::spawn(|| { let r = crate::audio::running(); let on = SUBJECTS.each_ref().map(|s| s.program.iter().any(|p| r.contains(&p.to_lowercase()))); lock(&STATE).runs = on; }); }
    let tells = |f: &&Found| BOOK.terms[f.term].weight > 0 && f.heard != Heard::Maybe;
    for f in found.iter().filter(tells) { let q = &mut g.seen[BOOK.terms[f.term].subject]; q.retain(|s| s.0 != f.term); q.push_back((f.term, t)) }
    let mut on = [false; 2];
    for (k, s) in SUBJECTS.iter().enumerate() {
        let g = &mut *g; g.seen[k].retain(|x| t - x.1 < NEAR); let mut here = found.iter().filter(|f| BOOK.terms[f.term].subject == k); let sum: u8 = g.seen[k].iter().map(|x| BOOK.terms[x.0].weight).fold(g.runs[k] as u8, u8::saturating_add);
        let was = t < g.until[k]; if here.clone().any(|f| tells(&f)) && (was || sum >= 2) || was && g.runs[k] && here.any(|f| BOOK.terms[f.term].name && f.heard == Heard::Right) { if !was { trace(|| format!("the talk is about {}", s.name)) } g.until[k] = t + STAYS }
        on[k] = t < g.until[k] || *FORCE == "on";
    }
    drop(g); let mut out = String::new();
    for (k, s) in SUBJECTS.iter().enumerate().filter(|x| on[x.0]) {
        let mut l: Vec<String> = vec![];
        for f in found.iter().filter(|f| BOOK.terms[f.term].subject == k && !BOOK.terms[f.term].ru.is_empty()) {
            let x = &BOOK.terms[f.term]; let how = &src[f.from..f.to]; let note = if x.note.is_empty() { String::new() } else { format!(" ({})", x.note) };
            let line = if mine { format!("{how} - {}", x.en) } else { match f.heard { Heard::Maybe => format!("{how} (возможно, это {}) - {}{note}", x.en, x.ru), Heard::Wrong => format!("{} - {}{note}", x.en, x.ru), Heard::Right => format!("{how} - {}{note}", x.ru) } };
            if !l.contains(&line) && l.len() < MOST { l.push(line) }
        }
        if !l.is_empty() { out += &format!("Слова, которые могут быть терминами {}. Если они сказаны в этом смысле, {}. Если нет, переводи как обычно: {}.\n\n", s.name, if mine { "пиши так" } else { "переводи так, в нужном падеже, без пояснений в скобках" }, l.join("; ")) }
    }
    if !mine { for f in found.iter().rev() { // from the end, so that the places stay right
        let x = &BOOK.terms[f.term]; if !on[x.subject] { continue } if f.heard == Heard::Wrong { text.replace_range(f.from..f.to, if f.really.is_empty() { &x.en } else { f.really }) }
        if x.note == "предмет" && let Some((a, b)) = f.before && matches!(text[a..b].to_lowercase().as_str(), "by" | "bye") { let s = if text[a..].starts_with('B') { "Buy" } else { "buy" }; text.replace_range(a..b, s) }
    } } (text, out)
}
