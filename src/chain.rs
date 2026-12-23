//! Simultaneous translation: the person is still talking, and the translation is already being said, a couple of words at a time.
//! What has been said cannot be taken back, so the model goes on from it and says only the words it is sure of;
//! the longer it has been silent, the bolder it gets.
use crate::{llm::*, util::*, words::*};
use regex::Regex;
use std::{collections::{HashSet, VecDeque}, sync::{Arc, LazyLock}};

pub const HEAR: &str = include_str!("rules_hear.txt");
pub const SPEAK: &str = include_str!("rules_speak.txt");

struct Past { id: i64, who: String, src: String, said: String, at: f64 }

/// A word of the translation that has not been said yet.
#[derive(Clone)]
pub struct Word { pub text: String, pub p: f32, /** The previous look had the same word here. */ pub agreed: bool }

/// The phrase that is being translated now.
#[derive(Default)]
struct Open { id: i64, said: String, begun: bool, next: Vec<Word>, src: String, who: String, heard: usize, spoken_for: usize, done: bool, whole: bool, /** The words so far are a finished sentence and it has got quiet. */ closed: bool, /** The beginning of the sentence, if it was counted as another phrase: its words and what was said. */ pre: Option<(String, String)> }

pub struct Chain { llm: Arc<Llm>, mine: bool, pub topic: String, past: VecDeque<Past>, open: Open, carry: Option<(String, String, f64)> }

fn count(s: &str) -> usize { s.split_whitespace().count() }
const HOLD: &[char] = &['.', '!', '?', '…', ',', ';', ':', '—', '-', ' '];
/// A piece must not end with one of these: they belong to the next word.
static LEAN: LazyLock<HashSet<&str>> = LazyLock::new(|| "и,а,но,или,что,чтобы,если,когда,где,в,во,на,с,со,к,ко,у,о,об,из,от,до,для,по,за,под,над,при,без,через,не,ни,как,то,же,бы,это,этот,эта,эти,этого,этой,мой,моя,твой,наш,ваш,его,её,их,там,так,уже,очень,просто,the,a,an,to,of,for,with,from,in,on,at,by,into,and,but,or,so,that,which,who,if,when,is,are,was,were,be,will,would,can,could,should,my,your,our,their,his,her,this,these,i,we,they,he,she,it,you,not,just,because,i'm,it's,we're,they're,he's,she's,don't,really,very,have,has".split(',').collect());
static LATIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[a-z]{2,}\b").unwrap());

impl Chain {
    pub fn new(llm: Arc<Llm>, mine: bool) -> Self { Chain { llm, mine, topic: String::new(), past: VecDeque::new(), open: Open::default(), carry: None } }
    pub fn plan(&self) -> String { format!("{} /{}", self.open.said, self.open.next.iter().map(|w| format!("{}[{:.0}{}]", w.text, w.p * 100.0, if w.agreed { "+" } else { "" })).collect::<String>()) }
    pub fn mine(&self) -> bool { self.mine }
    /// Nothing of this phrase has been said yet.
    pub fn is_new(&self, id: i64) -> bool { if self.open.id == id { self.open.said.is_empty() && self.open.pre.is_none() } else { self.carry.as_ref().is_none_or(|c| now() - c.2 > 4.0) } }
    /// The phrase turned out to end earlier than it seemed, and what has been said is already about the words after its end:
    /// then this translation is not finished here, the next phrase goes on with it.
    pub fn passes_on(&mut self, id: i64, src: &str) -> bool {
        let o = &self.open; if o.id != id || o.said.is_empty() || o.pre.as_ref().is_some_and(|p| count(&p.0) > 40) { return false }
        let (was, is): (Vec<String>, Vec<String>) = (o.src.split_whitespace().map(key).collect(), src.split_whitespace().map(key).collect()); let n = is.len();
        if n < 2 || was.len() < n + 2 || o.spoken_for <= n || !(n - 1..=n + 1).any(|k| was.get(k - 1) == is.last()) { return false }
        let (a, b) = o.pre.clone().unwrap_or_default(); self.carry = Some((format!("{a} {}", src.trim()).trim().into(), b + &o.said, now())); self.open.src = src.trim().into(); self.keep(); true
    }
    /// Nobody has heard the beginning, it was only on the screen: the whole phrase can be translated anew.
    pub fn again(&mut self, id: i64) { if self.open.id == id { self.open = Open { id, ..Default::default() } } }
    pub fn text_of(&self, id: i64) -> bool { self.open.id == id }
    pub fn drop_open(&mut self) { self.open = Open::default() }
    /// The whole translation of the phrase that has just been finished.
    pub fn last_said(&self) -> String { self.past.back().map(|p| p.said.clone()).unwrap_or_default() }
    pub fn clear(&mut self) { self.past.clear(); self.open = Open::default(); self.carry = None; }

    fn rules(&self) -> String {
        let mut r = if self.mine { SPEAK } else { HEAR }.trim_end().to_string();
        if !self.topic.trim().is_empty() { r += &format!("\n\nПодсказка от пользователя: имена, термины и темы, которые могут встретиться. Используй её, только когда речь действительно об этом:\n{}", self.topic.trim()); }
        r
    }

    fn ask(&self, who: &str, src: &str, done: bool, note: &str) -> String {
        let mut u = String::new();
        let past = self.past.len() - (self.open.pre.is_some() && !self.past.is_empty()) as usize; // its beginning is said again below
        if past > 0 {
            u += "Что уже сказано и переведено:\n";
            for p in self.past.iter().take(past) { if self.mine { u += &format!("{}\n→ {}\n", p.src, p.said) } else { u += &format!("{}: {}\n→ {}\n", p.who, p.src, p.said) } }
            u += "\n";
        }
        let (src, words) = crate::topic::look(src, self.mine); u += &words;
        u += if done { "Он говорит (фраза закончена):\n" } else { "Он говорит (ещё не договорил):\n" };
        if !self.mine { u += who; u += ": " }
        u += src.trim(); if !done { u += " …" }
        u + note
    }

    /// The person has said this much of the phrase. Thinks how to go on with the translation; nothing is decided yet.
    pub fn look(&mut self, id: i64, who: &str, src: &str, done: bool) -> Res<()> { self.look_at(id, who, src, done, false) }
    pub fn look_at(&mut self, id: i64, who: &str, src: &str, done: bool, closed: bool) -> Res<()> {
        if self.open.id != id { let pre = self.carry.take().filter(|c| now() - c.2 < 4.0).map(|c| (c.0, c.1)); self.open = Open { id, begun: pre.is_some(), pre, ..Default::default() }; }
        let o = &mut self.open; o.src = src.trim().into(); o.who = who.into(); o.heard = count(src); o.done = done; o.closed = closed; let end = done || closed;
        if !done && o.heard < 2 { return Ok(()); }
        let heat = heat(src); let mut note = if heat == Heat::Rude { "\n\n(В речи есть мат. Передай его той же силы, без звёздочек, но и не добавляй лишнего.)" } else { "" };
        let slot = if self.mine { Slot::Speak } else { Slot::Hear }; let rules = self.rules();
        for turn in 0..2 {
            let (ask, said) = match &self.open.pre { Some((a, b)) => (self.ask(who, &format!("{a} {src}"), end, note), format!("{b}{}", self.open.said)), None => (self.ask(who, src, end, note), self.open.said.clone()) };
            let a = self.llm.go_on(slot, &rules, &ask, &said, if end { 200 } else { 24 }, true)?;
            let mut w = split(&a);
            if !self.open.begun && let Some(f) = w.first_mut() { f.text = f.text.trim_start_matches(['→', ' ', '«', '"']).to_string(); }
            if !self.mine {
                // Swearing that nobody said, or a word that does not exist, or one that was left untranslated.
                let bad = w.iter().position(|x| heat == Heat::Clean && RU_SWEAR.is_match(&x.text) || !strange(&x.text).is_empty() || LATIN.find(&x.text).is_some_and(|m| src.contains(m.as_str())));
                if let Some(i) = bad {
                    if !done { w.truncate(i) } // more words will make it clearer
                    else if turn == 0 { note = "\n\n(Скажи это обычным спокойным языком, без грубых слов, только существующими русскими словами.)"; continue; }
                }
            }
            let old = std::mem::take(&mut self.open.next);
            for (i, x) in w.iter_mut().enumerate() { x.agreed = old.get(i).is_some_and(|y| key(&y.text) == key(&x.text)) && (i == 0 || old[..i].iter().all(|y| !y.text.is_empty())); }
            if let Some(i) = w.iter().position(|x| !x.agreed) { for x in &mut w[i..] { x.agreed = false } }
            self.open.next = w; self.open.whole = a.ended; break;
        }
        Ok(())
    }

    /// Words to say now. `hungry`: seconds the listener has been without a voice (below zero: there is still something to listen to).
    /// The longer the silence, the less sure a word may be; what is not taken can still change.
    pub fn take(&mut self, hungry: f64) -> String {
        let o = &mut self.open;
        if o.next.is_empty() { if o.done { self.keep(); } return String::new(); }
        let mut n = o.next.len(); let behind = o.heard.saturating_sub(o.spoken_for);
        if !o.done {
            if hungry < -0.9 { return String::new(); }
            let (alone, twice) = if hungry < 0.0 { (0.93, 0.7) } else if hungry < 0.4 { (0.9, 0.5) } else if hungry < 1.0 { (0.8, 0.35) } else if hungry < 1.8 { (0.6, 0.2) } else if hungry < 2.5 { (0.4, 0.1) } else { (0.2, 0.05) }; let (alone, twice) = if o.closed && hungry > -0.5 { (0.0, 0.0) } else { (alone, twice) };
            let (alone, twice) = if behind >= 9 { (if hungry < 0.4 { alone } else { 0.6f32.min(alone) }, 0.2f32.min(twice)) } else { (alone, twice) };
            // one doubtful word may open the way, the words after it have to be sure again
            let mut doubt = 0; n = 0;
            for w in &o.next {
                if w.p < 0.85 { doubt += 1; if doubt > 1 && !w.agreed && hungry < 2.5 && !o.closed { break } }
                if !(w.p >= alone || w.agreed && w.p >= twice) { break }
                n += 1;
            }
            if !o.whole || n < o.next.len() { while n > 0 && LEAN.contains(o.next[n - 1].text.trim_matches(HOLD).to_lowercase().as_str()) { n -= 1 } }
            let piece: String = o.next[..n].iter().map(|w| w.text.as_str()).collect();
            if n == 0 || count(&piece) < 2 && chars(piece.trim()) < 9 && hungry < 0.7 { return String::new(); }
        }
        let mut new: String = o.next.drain(..n).map(|w| w.text).collect(); new = new.replace("**", "");
        if !o.done { // the punctuation after the last word waits: the person may go on
            let k = new.trim_end_matches(HOLD).len(); let tail = new.split_off(k);
            if !tail.trim().is_empty() && let Some(f) = o.next.first_mut() { f.text = tail + &f.text } }
        if new.chars().any(char::is_alphanumeric) { o.begun = true; o.spoken_for = o.heard; }
        o.said += &new;
        if o.done { new = new.trim_end().into(); self.keep(); }
        new
    }

    /// For the screen: what has been said and how it is going to go on.
    pub fn text(&self) -> (String, String) { (self.open.said.clone(), self.open.next.iter().map(|w| w.text.as_str()).collect()) }

    /// Remember what was said, for the meaning of the following phrases.
    fn keep(&mut self) {
        let t = now(); let o = std::mem::take(&mut self.open);
        if self.past.back().is_some_and(|p| t - p.at > 120.0) { self.past.clear() } // long silence: probably another topic
        self.past.push_back(Past { id: o.id, who: o.who, src: o.src, said: o.said.trim().into(), at: t });
        // Cut rarely and by many lines: while the beginning stays the same, the model does not read it again.
        let size = |p: &VecDeque<Past>| p.iter().map(|x| chars(&x.src) + chars(&x.said)).sum::<usize>();
        if self.past.len() > 16 || size(&self.past) > 3600 { while self.past.len() > 7 || size(&self.past) > 1800 && self.past.len() > 2 { self.past.pop_front(); } }
    }
    /// A better translation came for a remembered phrase: go on from the right meaning.
    pub fn fix(&mut self, id: i64, better: &str) { if let Some(p) = self.past.iter_mut().rev().find(|p| p.id == id) { p.said = better.into() } }

    /// The whole phrase at once, for comparing.
    pub fn whole(&self, who: &str, src: &str) -> Res<String> { Ok(self.llm.go_on(Slot::Check, &self.rules(), &self.ask(who, src, true, ""), "", 200, true)?.text.trim().into()) }
    /// Take this as the translation of the phrase.
    pub fn suppose(&mut self, id: i64, who: &str, src: &str, said: &str) { self.open = Open { id, said: said.into(), who: who.into(), src: src.into(), ..Default::default() }; self.keep() }
}

/// Did the listener understand it right? If not: a few words about how it really is.
pub fn check(llm: &Llm, src: &str, said: &str) -> Option<String> {
    let a = llm.go_on(Slot::Check, include_str!("rules_check.txt").trim_end(), &format!("Сказано: {src}\nУслышали: {said}\nОтвет:"), "", 24, true).ok()?; let t = a.text.trim().trim_matches(['«', '»', '"', '.', '(', ')']).to_string();
    let sure = a.toks.first().map_or(0.0, |t| t.p); trace(|| format!("check {sure:.2} {t}"));
    (!t.starts_with('=') && a.ended && sure > 0.8 && language(&t) == "RU" && (4..=60).contains(&chars(&t)) && t.split(' ').count() <= 8).then_some(t)
}

/// The answer as whole words, each with the punctuation before it and the doubt of its weakest part.
fn split(a: &Answer) -> Vec<Word> {
    let mut r: Vec<Word> = vec![]; let mut solid = false; // the last word has letters already
    for t in &a.toks {
        let lead = t.text.starts_with(' '); let mark = t.text.starts_with(|c: char| ",.!?;:…—".contains(c));
        if r.is_empty() || lead && solid || mark && solid { r.push(Word { text: String::new(), p: 1.0, agreed: false }); solid = false; }
        let w = r.last_mut().unwrap(); w.text += &t.text; w.p = w.p.min(t.p);
        if t.text.chars().any(char::is_alphanumeric) { solid = true }
    }
    if !a.ended && r.len() > 1 { r.pop(); } // it may be cut in the middle
    r
}

/// How alike two translations are, 0..100 (chrF).
pub fn alike(a: &str, b: &str) -> f64 {
    use std::collections::HashMap;
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect()); let (mut p, mut r) = (0.0, 0.0);
    for n in 1..=6 {
        let grams = |s: &[char]| { let mut m: HashMap<Vec<char>, i32> = HashMap::new(); for w in s.windows(n) { *m.entry(w.to_vec()).or_default() += 1 } m };
        let (x, y) = (grams(&a), grams(&b)); let both: i32 = x.iter().map(|(k, v)| (*v).min(*y.get(k).unwrap_or(&0))).sum();
        p += both as f64 / x.values().sum::<i32>().max(1) as f64; r += both as f64 / y.values().sum::<i32>().max(1) as f64;
    }
    p /= 6.0; r /= 6.0; if p + r == 0.0 { 0.0 } else { 500.0 * p * r / (4.0 * p + r) }
}
