//! Sound in -> words out while the person is still talking, and finished sentences with a speaker number. One own thread, processor only.
use crate::{sherpa::*, speaker::Speakers, util::*};
use crossbeam_channel::{Receiver, Sender, unbounded};
use regex::Regex;
use std::{collections::{HashSet, VecDeque}, sync::{Arc, LazyLock, atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::*}}};

/// What the listener found out. `heard` is the moment when the last of the words was said (`util::now`).
pub enum News {
    /// Being said right now, may still change.
    Live(String),
    /// The beginning of a phrase; the rest is coming.
    Grow { id: i64, speaker: i32, text: String, heard: f64 },
    /// The whole phrase.
    Done { id: i64, speaker: i32, text: String, heard: f64, audio: Arc<Vec<f32>> },
    /// The phrase that was begun is in Russian after all: nothing of it is needed.
    Gone(i64),
    /// Two speaker numbers turned out to be one person.
    Same { from: i32, into: i32 },
}

const WIN: usize = 512; const HOLD: f64 = 1.0; const MOST: f64 = 14.0; // seconds
fn sec(n: usize) -> f64 { n as f64 / RATE as f64 }

pub struct Shared { queued: AtomicI64, reset: AtomicBool, every: AtomicU32, pub speakers: Option<Speakers>, pub ear: Arc<Ear>, short: AtomicBool, gone: AtomicBool }
pub struct Speech { tx: Sender<Vec<f32>>, pub s: Arc<Shared> }

impl Speech {
    pub fn new(mine: bool, news: Sender<News>) -> Res<Speech> {
        let ear = Ear::new(if mine { Kind::Mine } else { Kind::World })?; let vad = Pauses::new(if mine { 0.4 } else { 0.35 })?;
        let s = Arc::new(Shared { queued: AtomicI64::new(0), reset: AtomicBool::new(false), every: AtomicU32::new(300), speakers: if mine { None } else { Some(Speakers::new()?) }, ear: Arc::new(ear), short: AtomicBool::new(false), gone: AtomicBool::new(false) });
        let (tx, rx) = unbounded(); let me = s.clone();
        std::thread::Builder::new().name("speech".into()).spawn(move || Line::new(mine, me, vad, news).run(rx))?;
        Ok(Speech { tx, s })
    }
    pub fn feed(&self, a: Vec<f32>) { self.s.queued.fetch_add(a.len() as i64, SeqCst); let _ = self.tx.send(a); }
    pub fn reset(&self) { self.s.reset.store(true, SeqCst) }
    /// Milliseconds between looks at an unfinished phrase. Each look costs processor time.
    pub fn every(&self, ms: u32) { self.s.every.store(ms, SeqCst) }
    /// Cut long sentences sooner: somebody who translates only finished phrases is waiting.
    pub fn short(&self, on: bool) { self.s.short.store(on, SeqCst) }
    pub fn queued(&self) -> f64 { sec(self.s.queued.load(SeqCst).max(0) as usize) }
}
impl Drop for Speech { fn drop(&mut self) { self.s.gone.store(true, SeqCst) } }

// ---- words and sentences ----

#[derive(Clone)] struct Word { text: String, t: f64, end: f64 }
#[derive(Clone)] struct Sent { w: Vec<Word>, cut: f64 }
impl Sent {
    fn text(&self) -> String { join(&self.w) }
    fn start(&self) -> f64 { self.w[0].t }
    fn end(&self) -> f64 { self.w[self.w.len() - 1].end }
    fn last(&self) -> &str { &self.w[self.w.len() - 1].text }
    /// Written mostly in Russian letters.
    fn russian(&self) -> bool { let (ru, all) = self.w.iter().filter_map(|w| cyrillic(&w.text)).fold((0, 0), |(r, n), x| (r + x as usize, n + 1)); ru * 2 >= all && ru > 0 }
    /// Two or three words may be a Russian's slang ("Unreal Engine", "oh my God"): the voice decides.
    fn few(&self) -> bool { self.w.iter().filter(|w| cyrillic(&w.text).is_some()).count() <= 3 }
    /// So short or so common everywhere that the letters do not tell the language: "Okay.", "No.", "350".
    fn vague(&self) -> bool { let l = self.w.iter().filter(|w| cyrillic(&w.text).is_some()).count(); l == 0 || l <= 2 && self.end() - self.start() < 0.9 || l <= 4 && self.w.iter().all(|w| cyrillic(&w.text).is_none() || EVERYWHERE.contains(bare(&w.text).as_str())) }
}
/// Russian letters? None: no letters at all.
fn cyrillic(w: &str) -> Option<bool> { if w.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c)) { Some(true) } else if w.chars().any(char::is_alphabetic) { Some(false) } else { None } }
fn join(w: &[Word]) -> String { w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") }
fn bare(w: &str) -> String { w.chars().filter(|c| c.is_alphanumeric() || *c == '\'').flat_map(|c| c.to_lowercase()).collect() }

fn words(t: &[Tok]) -> Vec<Word> {
    let mut r: Vec<Word> = vec![];
    for k in t {
        if r.is_empty() || k.s.starts_with(' ') { r.push(Word { text: k.s.trim().into(), t: k.t, end: k.end }) } else { let w = r.last_mut().unwrap(); w.text += k.s.trim_end(); if k.s.chars().any(char::is_alphanumeric) { w.end = k.end } }
    }
    r.retain(|w| !w.text.is_empty());
    // a mark that came as a word of its own belongs to the word before it
    let mut i = 1; while i < r.len() { if !r[i].text.chars().any(char::is_alphanumeric) { let m = r.remove(i); r[i - 1].text += &m.text } else { i += 1 } }
    // "um", "uh": nobody needs them in a translation
    let mut i = 0; while i < r.len() {
        if !["um", "uh", "uhm", "umm", "uhh", "erm", "euh", "ээ", "эээ", "эм", "эмм"].contains(&bare(&r[i].text).as_str()) { i += 1; continue }
        let m = r.remove(i); let stop = m.text.chars().last().filter(|c| ".?!…".contains(*c));
        if i > 0 && let Some(c) = stop && !r[i - 1].text.ends_with(['.', '?', '!', '…']) { let t = r[i - 1].text.trim_end_matches(',').to_string(); r[i - 1].text = format!("{t}{c}") }
        if stop.is_none() && m.text.starts_with(char::is_uppercase) && let Some(n) = r.get_mut(i) { let mut c = n.text.chars(); if let Some(f) = c.next() { n.text = f.to_uppercase().chain(c).collect() } }
    }
    r
}

fn set(s: &'static str) -> HashSet<&'static str> { s.split(',').collect() }
macro_rules! sets { ($($n:ident = $s:expr;)*) => { $(static $n: LazyLock<HashSet<&str>> = LazyLock::new(|| set($s));)* } }
sets! {
    EVERYWHERE = "okay,ok,yeah,yep,yes,no,nah,oh,ah,uh,mm-hmm,mmhmm,mhm,uh-huh,uhhuh,hmm,wow,hey,hi,hello,bye,cool,nice,sorry,thanks,well,right,so,and,you,the,a,i,go,stop,please,man,bro,shit,fuck,what,yo,non,oui,bon,salut,merci,da";
    ABBR = "mr.,mrs.,ms.,dr.,vs.,etc.,e.g.,i.e.,no.,st.";
    ALONE = "okay,ok,yeah,yes,no,right,thanks,sure,sorry,please,bye,hello,hi,hey,what,why,how,really,exactly,oui,non,merci,d'accord,voilà,salut,quoi,pourquoi,pardon,bref,да,нет,ладно,окей,хорошо,спасибо,привет,пока,что,почему,как,точно,давай,понял,конечно,извини,ага";
    FRESH = "and,but,so,because,then,although,though,however,anyway,which,while,unless,otherwise,et,mais,donc,parce,puis,alors,sauf,sinon,car,après,enfin,и,а,но,потому,поэтому,чтобы,хотя,если,когда,который,которая,которое,которые,потом,тогда,зато,иначе,также,либо";
    SUBJECT = "i,you,he,she,it,we,they,then,there,this,that,my,your,our,his,her,their,the,i'm,it's,he's,she's,we're,they're,you're,that's,there's,i've,we've,if,when,what,now,so,je,tu,il,elle,on,nous,vous,ils,elles,ça,c'est,puis,après,là,j'ai,mon,ma,le,la,les,si,quand,я,ты,он,она,мы,вы,они,это,там,тут,потом,мне,тебе,у,если,когда,мой,моя";
    DANGLING = "and,but,or,so,because,that,which,who,if,when,while,to,of,for,with,from,in,on,at,by,into,about,et,mais,ou,donc,car,parce,que,qui,quand,si,de,du,des,le,les,un,une,à,dans,pour,avec,sans,je,tu,il,elle,nous,vous,ils,elles,c'est,est,sont,j'ai,ce,cette,très,euh,ben,и,а,но,или,что,чтобы,потому,поэтому,если,когда,где,в,во,на,с,со,к,ко,у,о,об,из,от,до,для,по,за,под,над,при,без,через,не,ни,я,ты,он,она,мы,вы,они,это,этот,эта,эти,мой,моя,твой,как,то,бы,же,очень,просто,ну,типа,вот,который,которая,которые,чем,хочу,надо,нужно,могу,буду,the,a,an,is,are,was,were,be,will,would,can,could,should,my,your,our,their,his,this,these,like,um,uh,we,i,they,you,it's,i'm,we're,then,as,than,not,just,have,has";
    MAY_END = "надо,нужно,могу,хочу,буду,это,то,я,ты,он,она,мы,вы,они,как,вот,очень,просто,же,бы,где,когда,моя,мой,твой,чем,нет,что";
}
static LEAD_IN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(^|[\s,.])(long story short|the thing is|the point is|by the way|for example|for instance|in other words|on the other hand|the problem is|par exemple|par contre|en gros|le truc c'est|au fait|bref|короче|короче говоря|в общем|дело в том|проблема в том|смысл в том|кстати|например|честно говоря|слушай|смотри|подожди)[.,]?$").unwrap());
static FILLER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\W*((u+[hm]+|h?m+|e+h+|a+h+|euh+|hum+|э+м*|м+|а+|хм+|кхм+|ну)\W*)+$").unwrap());
fn lead_in(t: &str) -> bool { LEAD_IN.is_match(t) }

fn split(w: Vec<Word>) -> Vec<Sent> {
    let mut r: Vec<Sent> = vec![]; let mut cur = Sent { w: vec![], cut: 0.0 };
    for i in 0..w.len() {
        cur.w.push(w[i].clone());
        if w[i].text.ends_with(['.', '?', '!']) && i + 1 < w.len() && !ABBR.contains(w[i].text.to_lowercase().as_str()) {
            let (a, b) = (w[i].end, w[i + 1].t); r.push(std::mem::replace(&mut cur, Sent { w: vec![], cut: ((a + b) / 2.0).max(b - 0.15) }));
        }
    }
    if cur.w.iter().any(|w| w.text.chars().any(char::is_alphanumeric)) { r.push(cur) }
    // "Yeah." "Okay." glued to the following sentence reads better than three separate lines.
    let mut i = 0; while i + 1 < r.len() {
        let gap = r[i + 1].start() - r[i].end();
        if r[i].w.len() <= 2 && gap < 0.35 || lead_in(&r[i].text()) && gap < 1.2 { let n = r.remove(i + 1); r[i].w.extend(n.w); } else { i += 1 }
    }
    // A lone last word right after a "full stop" belongs to the phrase before it ("...lose the last. Snapshot").
    if let [.., a, b] = &mut r[..] && b.w.len() <= 1 && b.start() - a.end() < 0.45 && a.last().ends_with('.') && a.w.len() >= 4 && !ALONE.contains(bare(b.last()).as_str()) {
        let l = a.w.last_mut().unwrap(); l.text.pop(); let w = std::mem::take(&mut b.w); a.w.extend(w); r.pop();
    }
    r
}

/// People take turns without a pause: a Russian and a foreign part of one "sentence" are different sentences. A word or two of the other language inside one is just a borrowed word.
fn by_language(all: Vec<Sent>) -> Vec<Sent> {
    let mut r = vec![];
    for s in all {
        let mut runs: Vec<(bool, usize, usize)> = vec![]; // Russian?, first word, number of words with letters
        for (i, w) in s.w.iter().enumerate() { let Some(ru) = cyrillic(&w.text) else { continue }; match runs.last_mut() { Some(l) if l.0 == ru => l.2 += 1, _ => runs.push((ru, i, 1)) } }
        let gap = |i: usize| if i == 0 { 0.0 } else { s.w[i].t - s.w[i - 1].end };
        while runs.len() > 1 {
            let n = runs.len(); let small = |k: usize| { let (ru, i, c) = runs[k]; let apart = gap(i) > 0.3 && k > 0 || runs.get(k + 1).is_some_and(|x| gap(x.1) > 0.3); let inside = k > 0 && k + 1 < n; c <= if ru { 1 } else if inside { 3 } else { 2 } && !apart };
            let Some(k) = (0..n).filter(|&k| small(k)).min_by_key(|&k| runs[k].2) else { break };
            runs[k].0 = !runs[k].0; let mut m: Vec<(bool, usize, usize)> = vec![]; for x in &runs { match m.last_mut() { Some(l) if l.0 == x.0 => l.2 += x.2, _ => m.push(*x) } } runs = m;
        }
        let mut s = s; for x in runs.iter().skip(1).rev().collect::<Vec<_>>().into_iter() { let (a, b) = cut_at(&s, x.1); s = a; r.push(b) } r.push(s); let k = runs.len().max(1); let n = r.len(); r[n - k..].reverse();
    }
    r
}

/// Rarely the recogniser skips a few words that it heard a moment ago. Put them back from the previous look.
fn mend(now: Vec<Word>, was: &[Word]) -> Vec<Word> {
    if was.is_empty() || now.is_empty() { return now; }
    let mut r: Vec<Word> = vec![];
    for i in 0..=now.len() {
        let a = if i == 0 { 0.0 } else { now[i - 1].end }; let b = now.get(i).map_or(f64::MAX, |w| w.t);
        if b - a > 0.8 {
            let lost: Vec<Word> = was.iter().filter(|x| x.t > a + if i > 0 { 0.03 } else { -0.01 } && x.t < b - 0.08).cloned().collect();
            // at the very beginning: when the next person speaks another language, the recogniser forgets what was said before; the same happens in a noisy place
            let other = |w: &[Word]| Sent { w: w.to_vec(), cut: 0.0 }.russian(); if (i > 0 || !lost.is_empty() && !now.is_empty() && (other(&lost) != other(&now[..now.len().min(4)]) || lost.len() >= 4 && lost[lost.len() - 1].end - lost[0].t > 1.0)) && lost.len() >= if i > 0 { 3 } else { 2 } && lost[lost.len() - 1].end - lost[0].t > 0.5 {
                if lost[0].text.starts_with(char::is_lowercase) && let Some(l) = r.last_mut() { l.text = l.text.trim_end_matches(['.', ',']).into() }
                r.extend(lost);
            }
        }
        if let Some(w) = now.get(i) {
            let mut w = w.clone(); // half of a word that was heard whole before ("Green" of "Greenland")
            if now.get(i + 1).is_none_or(|n| n.t - w.end > 0.3) { let b = bare(&w.text); if b.chars().count() > 3 && let Some(o) = was.iter().find(|o| (o.t - w.t).abs() < 0.2 && { let c = bare(&o.text); c.starts_with(&b) && c.chars().count() > b.chars().count() + 2 }) { w.text = o.text.clone(); w.end = w.end.max(o.end) } }
            r.push(w)
        }
    }
    r
}

/// Where in a long sentence a new thought clearly begins: the part before it can be a phrase of its own.
fn turn(s: &Sent, least: usize) -> usize {
    let mut best = 0;
    for i in least..s.w.len().saturating_sub(1) {
        let (w, p) = (bare(&s.w[i].text), bare(&s.w[i - 1].text));
        if !FRESH.contains(w.as_str()) || FRESH.contains(p.as_str()) || DANGLING.contains(p.as_str()) { continue }
        if !(s.w[i - 1].text.ends_with(',') || s.w[i].t - s.w[i - 1].end > 0.25) { continue }
        if matches!(w.as_str(), "and" | "et" | "which" | "и" | "а") && !SUBJECT.contains(bare(&s.w[i + 1].text).as_str()) { continue }
        best = i; break;
    }
    best
}
/// Where a long sentence without clear borders can be cut with the least harm.
fn seam(s: &Sent) -> usize {
    const BEFORE: [&str; 30] = ["in", "on", "at", "from", "to", "with", "for", "into", "about", "around", "after", "before", "over", "under", "by", "through", "without", "during", "of", "dans", "sur", "avec", "pour", "depuis", "в", "на", "из", "для", "с", "по"];
    let mut best = (0.17, 0); for i in 6..s.w.len().saturating_sub(2) {
        let (w, p) = (bare(&s.w[i].text), bare(&s.w[i - 1].text)); if DANGLING.contains(p.as_str()) || BEFORE.contains(&p.as_str()) || SUBJECT.contains(p.as_str()) { continue }
        let v = (s.w[i].t - s.w[i - 1].end).clamp(0.0, 0.5) + if s.w[i - 1].text.ends_with(',') { 0.35 } else { 0.0 } + if FRESH.contains(w.as_str()) { 0.25 } else if BEFORE.contains(&w.as_str()) && w != "of" { 0.18 } else { 0.0 }; if v > best.0 { best = (v, i) }
    }
    best.1
}
fn cut_at(s: &Sent, i: usize) -> (Sent, Sent) {
    let (a, b) = (s.w[i - 1].t, s.w[i].t);
    (Sent { w: s.w[..i].to_vec(), cut: s.cut }, Sent { w: s.w[i..].to_vec(), cut: ((a + b) / 2.0).max(b - 0.15) })
}

// ---- the line of listening ----

#[derive(PartialEq)] enum St { Idle, Speaking, Holding }
struct Line {
    mine: bool, s: Arc<Shared>, vad: Pauses, news: Sender<News>, st: St, /** Samples since the voice stopped. */ quiet: usize, tail: Vec<f32>, pre: VecDeque<f32>, buf: Vec<f32>, peak: f32,
    looked: usize, held: usize, next: i64, seen: Vec<Word>, fade: Option<Vec<Word>>, done_before: String, cut_word: String, left_before: String,
    /// Words that are certain for long: the sound before `from` is not listened to again.
    solid: Vec<Word>, from: f64, cost: f64, /** Looks in a row that heard nothing. */ deaf: u32, /** The last two seconds before the buffer, when the talk went on without a pause. */ past: Vec<f32>, fronts: u32, /** The latest phrases: when, in Russian? */ latest: VecDeque<(f64, bool)>,
    // the phrase that is being handed on
    id: i64, given: usize, /** the words handed on last */ handed: Vec<String>, who: i32, who_at: f64, live: String,
}

impl Line {
    fn new(mine: bool, s: Arc<Shared>, vad: Pauses, news: Sender<News>) -> Self {
        Line { mine, s, vad, news, st: St::Idle, quiet: 0, tail: vec![], pre: VecDeque::new(), buf: vec![], peak: 0.05, looked: 0, held: 0, next: 1, seen: vec![], fade: None, done_before: String::new(), cut_word: String::new(), left_before: String::new(), solid: vec![], from: 0.0, cost: 0.1, deaf: 0, past: vec![], fronts: 0, latest: VecDeque::new(), id: 0, given: 0, handed: vec![], who: 0, who_at: 0.0, live: String::new() }
    }
    fn run(mut self, rx: Receiver<Vec<f32>>) {
        for a in rx {
            if self.s.gone.load(SeqCst) { return; }
            self.s.queued.fetch_sub(a.len() as i64, SeqCst);
            if self.s.reset.swap(false, SeqCst) { self.vad.reset(); self.close(); self.idle(); self.tail.clear(); }
            self.tail.extend(a); let n = self.tail.len() / WIN * WIN; let all: Vec<f32> = self.tail.drain(..n).collect();
            for w in all.chunks_exact(WIN) { self.step(w) }
        }
    }
    /// My own phrases go on being numbered when my English is turned off and on again: the window finds the lines by these numbers.
    fn number(&mut self) -> i64 { static MINE: AtomicI64 = AtomicI64::new(1); if self.mine { MINE.fetch_add(1, SeqCst) } else { self.next += 1; self.next - 1 } }
    fn say(&self, n: News) { let _ = self.news.send(n); }
    fn live(&mut self, t: String) { if t != self.live { self.live = t.clone(); self.say(News::Live(t)) } }
    fn quick(&self) -> bool { self.s.queued.load(SeqCst) < RATE as i64 / 2 }

    /// The program may be turned down in the mixer: even out the level before looking for pauses.
    fn level(&mut self, w: &[f32]) -> Vec<f32> {
        let m = w.iter().fold(0f32, |m, s| m.max(s.abs())); self.peak = (if m > self.peak { m } else { self.peak * 0.998 }).max(0.01);
        let g = (0.4 / self.peak).clamp(1.0, 25.0); w.iter().map(|s| s * g).collect()
    }
    /// The last 0.12 s are nearly silent compared with the second before.
    fn fading(&self) -> bool {
        let (l, n) = (self.buf.len(), RATE * 12 / 100); if l < n * 4 { return false; }
        let top = |a: &[f32]| a.iter().fold(0f32, |m, s| m.max(s.abs()));
        top(&self.buf[l - n..]) < top(&self.buf[l - l.min(RATE * 12 / 10)..l - n]) * 0.07
    }

    fn step(&mut self, w: &[f32]) {
        let v = self.level(w); let mut speech = self.vad.talking(&v);
        // One's own pauses are longer: 0.6 s, except when the translation cannot begin before the end of the phrase.
        if speech { self.quiet = 0 } else { self.quiet += WIN; if self.mine && self.st == St::Speaking && !self.s.short.load(Relaxed) && self.quiet < RATE / 5 { speech = true } }
        if self.st == St::Idle {
            self.pre.extend(w); while self.pre.len() > RATE * 55 / 100 { self.pre.pop_front(); }
            if speech { self.buf.clear(); self.past.clear(); self.fronts = 0; self.buf.extend(self.pre.drain(..)); self.looked = 0; self.st = St::Speaking; }
            return;
        }
        self.buf.extend_from_slice(w);
        if self.st == St::Speaking {
            if !speech { return self.finish(true); }
            if !self.fading() { self.fade = None; if self.quick() && sec(self.buf.len() - self.looked) > (self.s.every.load(SeqCst) as f64 / 1000.0).max(self.cost * 2.2) { self.partial() } }
            else if self.quick() && self.fade.is_none() { self.faded() }
        } else if speech { self.st = St::Speaking; self.looked = self.buf.len(); self.fade = None } // it sounded unfinished, and the person went on
        else if self.buf.len() - self.held > (HOLD * RATE as f64) as usize { self.finish(false) }
    }

    /// Recognise what is in the buffer. After a cut inside a sentence the end of the last word may still be there: drop it.
    fn look(&mut self, pad: f64) -> Vec<Word> {
        // A second or two of what is known already goes along: started in the middle of a word the model often hears nothing at all.
        let start = self.solid.iter().enumerate().filter(|(_, w)| w.t < self.from - 0.9).max_by(|(i, a), (j, b)| { let g = |i: usize, w: &Word| if i == 0 { 1.0 } else { (w.t - self.solid[i - 1].end).min(0.4) } - (self.from - w.t - 1.5).abs() * 0.3; g(*i, a).total_cmp(&g(*j, b)) }).map_or(0.0, |(_, w)| (w.t - 0.12).max(0.0));
        let hear = |s: &Self, start: f64, front: f64| -> Vec<Word> {
            let mut a = vec![0.0; (front * RATE as f64) as usize]; a.extend_from_slice(&s.buf[((start * RATE as f64) as usize).min(s.buf.len())..]); a.resize(a.len() + (pad * RATE as f64) as usize, 0.0); // the model needs a little silence to hear the last word
            let mut w = words(&s.s.ear.hear(&a)); for w in &mut w { w.t = (w.t + start - front).max(start); w.end = (w.end + start - front).max(w.t + 0.02) } w
        };
        let with_past = |s: &Self| -> Vec<Word> { // the same with the sound before the buffer
            if s.past.len() < RATE / 2 { return vec![] } let k = sec(s.past.len()); let mut a = s.past.clone(); a.extend_from_slice(&s.buf); a.resize(a.len() + (pad * RATE as f64) as usize, 0.0);
            let mut w = words(&s.s.ear.hear(&a)); for w in &mut w { w.t -= k; w.end -= k } w.retain(|w| (w.t + w.end) / 2.0 > 0.04 && w.t > -0.1); for w in &mut w { w.t = w.t.max(0.0); w.end = w.end.max(w.t + 0.02) } w
        };
        let t = now(); let a = &self.buf[((start * RATE as f64) as usize).min(self.buf.len())..]; let mut fresh = hear(self, start, 0.0);
        if fresh.is_empty() && a.len() > RATE * 6 / 10 && (self.deaf < 3 || self.deaf % 3 == 0) && self.quick() { // it happens with a noisy sound: listen again a little differently
            if start == 0.0 { fresh = with_past(self) } if fresh.is_empty() { fresh = hear(self, start, 0.3) } if fresh.is_empty() && start > 0.0 && sec(self.buf.len()) < 9.0 { fresh = hear(self, 0.0, 0.0) }
            // from the middle of what was heard before: the words before that place stay as they were
            if fresh.is_empty() { let n = self.solid.len(); let (lo, end) = (start.max(self.from) + 0.6, self.seen.last().map_or(0.0, |w| w.end)); if let Some(k) = (n + 1..self.seen.len()).filter(|&k| self.seen[k].t > lo && self.seen[k].t < (end - 0.2).max(lo + 0.5)).max_by(|&a, &b| { let g = |k: usize| (self.seen[k].t - self.seen[k - 1].end).min(0.4) + if self.seen[k - 1].text.ends_with([',', '.', '?', '!']) { 0.3 } else { 0.0 } - (end - self.seen[k].t - 1.2).abs() * 0.1; g(a).total_cmp(&g(b)) }) {
                let more = hear(self, (self.seen[k].t - 0.12).max(self.seen[k - 1].t + 0.05), 0.0); if !more.is_empty() { trace(|| format!("from the middle, {k}: {}", more.len())); fresh = self.seen[n..k].to_vec(); fresh.extend(more) }
            } }
            trace(|| format!("again: {}", fresh.len()));
        }
        // Somebody was talking before the first word that has been heard.
        if start == 0.0 && self.solid.is_empty() && self.fronts < 3 && self.past.len() > RATE / 2 && self.quick() && let Some(f) = fresh.first() && f.t > 0.8 {
            let loud = |a: &[f32]| (a.iter().map(|x| x * x).sum::<f32>() / a.len().max(1) as f32).sqrt(); let n = |s: f64| ((s * RATE as f64) as usize).min(self.buf.len());
            if loud(&self.buf[n(0.1)..n(f.t - 0.15)]) > loud(&self.buf[n(f.t)..]) * 0.3 { self.fronts += 1; let more = with_past(self); trace(|| format!("the front: {:.1} s, {} words instead of {}: {}", f.t, more.len(), fresh.len(), more.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "))); if more.len() > fresh.len() && more[0].t < f.t - 0.4 { fresh = more } }
        }
        self.deaf = if fresh.is_empty() { self.deaf + 1 } else { 0 }; let known = self.from; fresh.retain(|w| (w.t + w.end) / 2.0 > known); self.cost = self.cost * 0.7 + (now() - t) * 0.3; trace(|| format!("heard {:.1} s in {:.0} ms, {:.2} s wait: {}", sec(a.len()), (now() - t) * 1000.0, self.s.queued.load(SeqCst) as f64 / RATE as f64, fresh.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")));
        if let Some(l) = self.solid.last() { // the edge: a tail of the last solid word, and a capital letter that is there only because the sound begins here
            let b = bare(&l.text); if fresh.first().is_some_and(|f| f.t < self.from + 0.3 && b.ends_with(&bare(&f.text)) && bare(&f.text).chars().count() > 1) { fresh.remove(0); }
            if !l.text.ends_with(['.', '?', '!']) && let Some(f) = fresh.first_mut() && f.text != "I" && !f.text.starts_with("I'") && f.text.chars().skip(1).all(|c| !c.is_uppercase()) && !self.seen.iter().any(|w| w.text == f.text) { f.text = f.text.to_lowercase() }
        }
        // Deaf for long: what is known is known, listen only to what comes after it, from another place.
        if self.deaf == 2 && self.seen.len() > self.solid.len() + 4 { let k = self.seen.len(); self.from = self.seen[k - 1].end + 0.02; self.solid = self.seen.clone(); trace(|| format!("settled {k} words")) }
        if fresh.is_empty() && self.seen.len() > self.solid.len() { self.looked = self.buf.len(); return self.seen.clone() } // better what was heard before than nothing
        let mut w = self.solid.clone(); w.extend(mend(fresh, &self.seen[self.solid.len().min(self.seen.len())..])); self.looked = self.buf.len();
        // Words that two looks agree on and that are far behind are settled.
        let len = sec(self.buf.len());
        if len - self.from > 5.0 {
            let same = w.iter().zip(&self.seen).take_while(|(a, b)| bare(&a.text) == bare(&b.text)).count();
            let far = w.iter().take_while(|w| w.end < len - 2.6).count().min(same);
            // where the words stand furthest apart
            if let Some(k) = (self.solid.len() + 3..=far).filter(|&k| k < w.len()).max_by(|&a, &b| { let g = |k: usize| (w[k].t - w[k - 1].end).min(0.4) + if w[k - 1].text.ends_with([',', '.', '?', '!']) { 0.2 } else { 0.0 } + k as f64 * 0.02; g(a).total_cmp(&g(b)) }) {
                self.from = (w[k].t - 0.12).max(w[k - 1].t + 0.05); self.solid = w[..k].to_vec();
            }
        }
        self.seen = w.clone();
        if self.cut_word.chars().count() >= 2 && let Some(f) = w.first() { let b = bare(&f.text); if f.t < 0.4 && b.chars().count() > 1 && self.cut_word.ends_with(&b) { w.remove(0); } }
        w
    }

    fn sents(&self, w: Vec<Word>) -> Vec<Sent> { let s = split(w); if self.mine { s } else { by_language(s) } }

    fn partial(&mut self) {
        let w = self.look(0.0); let mut s = self.sents(w); let len = sec(self.buf.len());
        if s.is_empty() { if len > 6.0 { self.cut(len - 3.0) } self.live(String::new()); return; } // only noise so far; what was on the screen has been handed on
        if !self.mine { // a Russian has finished and somebody else is already talking: straight to the words that matter
            let k = s.iter().take_while(|x| x.russian()).count(); if k > 0 && k < s.len() && s[k].w.len() >= 2 { for x in s.drain(..k) { self.emit(&x) } let c = s[0].cut; self.cut(c); for x in &mut s { x.cut -= c; for w in &mut x.w { w.t -= c; w.end -= c } } }
        }
        let len = sec(self.buf.len()); let l = s.len() - 1;
        if len - s[l].end() > if self.deaf > 0 { 3.0 } else { 1.6 } { for x in &s { self.emit(x) } let c = s[l].end() + 0.1; self.cut(c); self.live(String::new()); return; } // the sound goes on, but nobody says anything
        // Breath and noise close to a microphone look like speech, so go by the words: none for a while means the phrase is over.
        if self.mine && len - s[l].end() > 0.75 && s[l].last().ends_with(['.', '?', '!']) && !self.unfinished(&s[l].text()) {
            for x in &s { self.emit(x) }
            self.cut(len - 0.25); self.live(String::new()); return;
        }
        let done = s[..l].iter().map(Sent::text).collect::<Vec<_>>().join(" ");
        let mut settled = l > 0 && (done == self.done_before && s[l].w.len() >= 2 || s[l].w.len() >= 4);
        if (self.mine || self.s.short.load(Relaxed)) && l > 0 && s[l - 1].w.len() >= 3 && (s[l].w.len() >= 2 || s[l].start() - s[l - 1].end() > 0.25) { settled = true }
        if !self.mine && l > 0 && s[l].w.len() >= 2 && s[l].russian() != s[l - 1].russian() { settled = true } // another language: another person
        self.done_before = done;
        if settled { // a full sentence is behind and the next one is under way: do not wait for a pause
            for x in &s[..l] { self.emit(x) }
            let c = s[l].cut; self.cut(c); s = vec![s.pop().unwrap()]; for w in &mut s[0].w { w.t -= c; w.end -= c }
        }
        let len = sec(self.buf.len()); let live = s.iter().map(Sent::text).collect::<Vec<_>>().join(" ");
        if s.len() == 1 {
            let long = len - s[0].start(); let short = self.s.short.load(Relaxed); let at = if long > if short { 2.0 } else { 3.5 } { turn(&s[0], if short { 5 } else { 9 }) } else { 0 }; let at = if at == 0 && short && !self.mine && long > 3.0 { seam(&s[0]) } else { at };
            let at = if at > 0 { at } else if long > MOST && s[0].w.len() > 8 { self.given.clamp(s[0].w.len() / 2, s[0].w.len() - 1) } else { 0 };
            if at > 0 {
                let (a, b) = cut_at(&s[0], at);
                if a.text() == self.left_before || long > MOST {
                    self.emit(&a); self.cut(b.cut); self.cut_word = bare(a.last()); self.live(live); return;
                }
                self.left_before = a.text(); self.grow(&a, a.w.len(), false); self.live(live); return; // look once more before deciding, but do not hand on what is beyond
            }
        }
        let n = s[0].w.len(); let n = if s.len() == 1 && len - s[0].end() < 0.3 || s[0].last().ends_with('-') { n - 1 } else { n }; // the last word may be only half said
        self.grow(&s[0], n, s.len() > 1); self.live(live);
    }

    /// The voice has just gone quiet: everything said so far can be translated at once.
    fn faded(&mut self) {
        let w = self.look(0.25); let s = self.sents(w.clone()); self.fade = Some(w);
        if s.is_empty() { return; }
        self.grow(&s[0], s[0].w.len(), true); self.live(s.iter().map(Sent::text).collect::<Vec<_>>().join(" "));
    }

    fn finish(&mut self, may_hold: bool) {
        let w = match self.fade.take() { Some(w) if !self.mine => w, _ => self.look(0.2) }; let mut s = self.sents(w);
        let Some(last) = s.last().cloned() else { self.close(); return self.idle(); };
        if may_hold && (self.mine || !last.russian()) && self.unfinished(&last.text()) {
            s.pop(); for x in &s { self.emit(x) }
            let c = if s.is_empty() { 0.0 } else { last.cut }; if c > 0.0 { self.cut(c) }
            let mut l = last; for w in &mut l.w { w.t -= c; w.end -= c }
            self.grow(&l, l.w.len(), true); self.live(l.text()); self.held = self.buf.len(); self.st = St::Holding; return;
        }
        for x in &s { self.emit(x) }
        self.idle();
    }

    fn idle(&mut self) { self.st = St::Idle; self.buf.clear(); self.past.clear(); self.pre.clear(); self.clean(); self.live(String::new()) }
    fn clean(&mut self) { self.fade = None; self.solid.clear(); self.from = 0.0; self.seen.clear(); self.done_before.clear(); self.cut_word.clear(); self.left_before.clear() }
    fn cut(&mut self, at: f64) { let n = ((at.max(0.0) * RATE as f64) as usize).min(self.buf.len()); self.past.extend(self.buf.drain(..n)); let k = self.past.len().saturating_sub(RATE * 2); self.past.drain(..k); self.fronts = 0; self.looked = self.buf.len(); self.clean() }

    fn unfinished(&self, t: &str) -> bool {
        if lead_in(t) || t.ends_with("...") || t.ends_with('…') { return true; }
        let last = bare(t.split(' ').next_back().unwrap_or("")); let many = t.contains(' ');
        if self.mine { // the Russian recogniser often leaves the full stop out, so its absence means nothing
            if t.ends_with(',') { return true; }
            if t.ends_with(['?', '!']) { return false; }
            return many && DANGLING.contains(last.as_str()) && !(t.ends_with('.') && MAY_END.contains(last.as_str()));
        }
        if t.ends_with(['?', '!']) { return false; }
        many && DANGLING.contains(last.as_str()) || !t.ends_with('.')
    }

    // ---- handing on ----

    fn piece(&self, w: &[Word]) -> &[f32] { let n = self.buf.len(); let a = (((w[0].t - 0.1).max(0.0) * RATE as f64) as usize).min(n); let b = (((w[w.len() - 1].end + 0.15) * RATE as f64) as usize).clamp(a, n); &self.buf[a..b] }
    fn when(&self, end: f64) -> f64 { now() - ((self.buf.len() as i64 + self.s.queued.load(SeqCst)) as f64 / RATE as f64 - end).max(0.0) }

    /// Is it said in Russian? Then it is not for us. Short words that are the same everywhere are judged by the voice, and if it tells nothing, by who has been talking lately.
    fn native(&self, s: &Sent) -> bool {
        if self.mine { return false } if s.russian() { return true } if !s.few() && !s.vague() { return false }
        let Some(sp) = &self.s.speakers else { return false }; if let Some(x) = sp.russian(self.piece(&s.w)) { return x } if !s.vague() { return false }
        let mut l = self.latest.iter().rev().take_while(|x| now() - x.0 < 40.0).take(2).peekable(); l.peek().is_some() && l.all(|x| x.1)
    }
    fn note(&mut self, ru: bool) { self.latest.push_back((now(), ru)); if self.latest.len() > 4 { self.latest.pop_front(); } }
    fn retract(&mut self) { if self.id > 0 { self.say(News::Gone(self.id)); self.id = 0; self.given = 0; } }

    /// The first `n` words of the phrase are certain enough to go on with.
    fn grow(&mut self, s: &Sent, n: usize, quiet: bool) {
        if n < 2 { return; } let same: Vec<String> = s.w[..n].iter().map(|w| bare(&w.text)).collect();
        if self.id > 0 && self.handed.starts_with(&same) { return } // nothing new; a correction goes on even if it is shorter
        let w = &s.w[..n]; let t = join(w); if FILLER.is_match(&t) { return; }
        if !self.mine { if s.russian() { self.retract(); return } if self.id == 0 { let p = Sent { w: w.to_vec(), cut: 0.0 }; if self.native(&p) { return }
            // a Russian's voice: foreign words from it must be more than a slip of the recogniser
            if (n < 6 || p.end() - p.start() < 1.6) && let Some(sp) = &self.s.speakers && sp.sounds_russian(self.piece(&p.w)) { return } } }
        if self.id == 0 { self.id = self.number(); self.who_at = 0.0; }
        self.given = n; self.handed = same; let long = w[n - 1].end - w[0].t;
        if let Some(sp) = &self.s.speakers && (self.who_at == 0.0 || long > self.who_at + 1.5 && self.who_at < 2.5) { self.who = sp.guess(self.piece(w)); self.who_at = long.max(0.1); }
        let whole = quiet && n == s.w.len(); let text = if whole { t } else { t.trim_end_matches(['.', '!', '?']).to_string() };
        self.say(News::Grow { id: self.id, speaker: self.who, text, heard: self.when(w[n - 1].end) });
    }

    fn emit(&mut self, s: &Sent) {
        let t = s.text(); if self.id == 0 && (!t.chars().any(char::is_alphanumeric) || FILLER.is_match(&t)) { return; }
        if self.native(s) { trace(|| format!("in Russian, not for us: {t}")); if s.russian() && let Some(sp) = &self.s.speakers { sp.remember_russian(self.piece(&s.w)) } self.retract(); if s.russian() { self.note(true) } return }
        if !self.mine && !s.vague() { self.note(false) }
        let a = self.piece(&s.w).to_vec(); let heard = self.when(s.end());
        let speaker = match &self.s.speakers { None => 0, Some(sp) => { let (id, same) = sp.identify(&a); if let Some((from, into)) = same { self.say(News::Same { from, into }) } id } };
        if self.id == 0 { self.id = self.number(); }
        self.say(News::Done { id: self.id, speaker, text: t, heard, audio: Arc::new(a) }); self.id = 0; self.given = 0; self.who = speaker;
    }
    /// Nothing more will come of the phrase that has been begun.
    fn close(&mut self) { if self.id > 0 { self.say(News::Done { id: self.id, speaker: self.who, text: String::new(), heard: now(), audio: Arc::new(vec![]) }); self.id = 0; self.given = 0; } }
}
