//! Sends finished phrases to the chosen outside AI and gets back a translation that takes the whole conversation into account.
//! The phrase has been translated and said on this computer by then, so without the AI nothing is lost.
use crate::{brains::*, sherpa::*, util::*, words::*};
use crossbeam_channel::{Receiver, Sender, unbounded};
use regex::Regex;
use std::{collections::VecDeque, sync::{Arc, LazyLock, Mutex, atomic::{AtomicBool, Ordering::*}}};

pub struct Better { pub text: String, /** What was misunderstood by ear, a few words; usually empty. */ pub note: String }
pub struct Phrase { pub id: i64, pub who: String, pub src: String, /** What the listener has heard already; empty: nothing. */ pub said: String, pub audio: Option<Arc<Vec<f32>>>, pub then: Option<Box<dyn FnOnce(Option<Better>) + Send>> }
impl Phrase { fn answer(&mut self, b: Option<Better>) -> bool { match self.then.take() { Some(f) => { f(b); true } None => false } } }
impl Drop for Phrase { fn drop(&mut self) { self.answer(None); } }

const TURNS: u32 = 40; const CHARS: usize = 14000;
static TRIVIAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\W*((yeah|yes|yep|yup|no|nope|okay|ok|right|sure|mhm|mm-?hmm|uh-?huh|thanks|thank you|hello|hi|hey|bye|cool|nice|great|oui|non|ouais|merci|bonjour|salut|voilà|d'accord)\W*){1,3}$").unwrap());

#[derive(Default)] struct Talk { wait: VecDeque<Phrase>, talk: VecDeque<String>, quiet: Vec<String>, topic: String, fresh: bool, kind: String, name: &'static str, rest: f64, stop: Arc<AtomicBool>, bell: Option<Sender<()>> }
pub struct Assist { mine: bool, t: Mutex<Talk>, switch: Mutex<()>, ear: Mutex<Option<Arc<Ear>>>, connecting: AtomicBool, healthy: AtomicBool, /** Nobody else translates: every phrase is wanted. */ pub only: AtomicBool, state: Box<dyn Fn(String, bool) + Send + Sync>, behind: Box<dyn Fn() -> f64 + Send + Sync> }

impl Assist {
    /// `mine`: the user's Russian into English. `state`: text for the person, is it trouble. `behind`: seconds the voice is behind the talk.
    pub fn new(mine: bool, state: impl Fn(String, bool) + Send + Sync + 'static, behind: impl Fn() -> f64 + Send + Sync + 'static) -> Arc<Assist> { Arc::new(Assist { mine, t: Default::default(), switch: Mutex::new(()), ear: Mutex::new(None), connecting: AtomicBool::new(false), healthy: AtomicBool::new(false), only: AtomicBool::new(false), state: Box::new(state), behind: Box::new(behind) }) }
    pub fn kind(&self) -> String { lock(&self.t).kind.clone() }
    pub fn name(&self) -> &'static str { lock(&self.t).name }
    pub fn on(&self) -> bool { let g = lock(&self.t); !g.kind.is_empty() && now() >= g.rest }
    /// Connecting takes about as long as loading the model does, and costs nothing.
    pub fn wait_connected(&self) { let end = now() + 12.0; while self.connecting() && now() < end { std::thread::sleep(std::time::Duration::from_millis(50)) } }
    pub fn connecting(&self) -> bool { self.connecting.load(Relaxed) }
    /// The last thing that happened was a good answer.
    pub fn healthy(&self) -> bool { self.healthy.load(Relaxed) }
    pub fn topic(&self, t: &str) { let mut g = lock(&self.t); if g.topic != t.trim() { g.topic = t.trim().into(); g.fresh = true } }
    /// Another recogniser's opinion, instead of the usual second one.
    pub fn ear(&self, e: Option<Arc<Ear>>) { *lock(&self.ear) = e }

    fn rules(&self) -> String {
        let r = if self.mine { include_str!("rules_mine_ai.txt") } else { include_str!("rules_old.txt") }.replace("Выведи только перевод последней реплики.", ""); let topic = lock(&self.t).topic.clone();
        r.trim_end().to_string() + include_str!("rules_ai.txt").trim_end() + &if topic.is_empty() { String::new() } else { format!("\n\nПодсказка от пользователя (имена, термины, темы), используй её, только когда речь об этом:\n{topic}") }
    }

    /// Turns the AI on ("claude", "gpt", "gemini") or off (""). `ask`: the person may be sent to a sign-in page. Takes seconds: not for the window's thread.
    pub fn choose(self: &Arc<Self>, kind: &str, ask: bool) -> bool {
        lock(&self.t).stop.store(true, SeqCst); let _one = lock(&self.switch); let flag = Arc::new(AtomicBool::new(false));
        let old = { let mut g = lock(&self.t); g.kind.clear(); g.name = ""; g.bell = None; g.talk.clear(); g.quiet.clear(); g.stop = flag.clone(); std::mem::take(&mut g.wait) }; drop(old);
        if kind.is_empty() { self.ear(None); (self.state)(if self.only.load(Relaxed) { "Выбери нейросеть, без неё переводить некому" } else { "Перевожу только на этом компьютере" }.into(), false); return true; }
        self.connecting.store(true, SeqCst); let mut b = make(kind, if self.mine { "-my" } else { "" }); let name = b.name(); let s = Stop { flag: flag.clone(), until: 0.0 }; let tell = |t: String| (self.state)(t, false);
        tell(format!("Подключаю {name}…")); let rules = self.rules(); let mut r = b.start(&rules, &s.within(40.0));
        if matches!(r, Err(Fail::SignIn(_))) && ask && kind != "gemini" {
            tell(format!("Открыл браузер: войди в {name} и разреши доступ. Жду…")); r = b.sign_in(&s.within(300.0)); if r.is_ok() { tell(format!("Подключаю {name}…")); r = b.start(&rules, &s.within(40.0)); }
        }
        self.connecting.store(false, SeqCst);
        match r {
            Ok(()) => {
                let (tx, rx) = unbounded(); { let mut g = lock(&self.t); g.kind = kind.into(); g.name = name; g.rest = 0.0; g.fresh = false; g.bell = Some(tx); } self.healthy.store(true, SeqCst);
                let used = b.used(); let me = self.clone(); std::thread::Builder::new().name("assist".into()).spawn(move || me.work(b, rx, s)).unwrap();
                if !self.mine && lock(&self.ear).is_none() { let me = self.clone(); let f = flag.clone(); std::thread::spawn(move || match Ear::new(Kind::Second) { Ok(e) => { if !f.load(SeqCst) { me.ear(Some(Arc::new(e))) } crate::child::trim_self() } Err(e) => log(format!("second ear: {e}")) }); }
                tell(format!("{name} подключён и уточняет перевод{}", if used.is_empty() { String::new() } else { format!(". Твой {used}") })); true
            }
            Err(Fail::Stopped) => false, // another choice was made meanwhile
            Err(e) => { let t = e.text(name); log(format!("{name}: {t}")); (self.state)(t, true); false }
        }
    }

    /// The better translation comes to `then`, or nothing if there will be none.
    pub fn improve(&self, mut p: Phrase) {
        if !self.on() || !self.mine && language(&p.src) == "RU" { return p.answer(None).then_some(()).unwrap_or(()) }
        let mut g = lock(&self.t); if !self.mine && !self.only.load(Relaxed) && TRIVIAL.is_match(&p.src) { g.quiet.push(format!("# {}: {}", p.who, p.src)); drop(g); p.answer(None); return }
        g.wait.push_back(p); if let Some(b) = &g.bell { let _ = b.send(()); }
    }
    /// Something the AI should know about but not translate.
    pub fn note(&self, line: String) { let mut g = lock(&self.t); if !g.kind.is_empty() { g.quiet.push(line); if g.quiet.len() > 12 { g.quiet.remove(0); } } }
    pub fn clear(&self) { let mut g = lock(&self.t); g.talk.clear(); g.quiet.clear(); g.fresh = true }
    /// Forgets the sign-in or the key made for this app.
    pub fn forget(self: &Arc<Self>, kind: &str) { self.choose("", false); let mut b = make(kind, ""); let n = b.name(); match b.sign_out() { Ok(()) => (self.state)(format!("{n}: вход забыт"), false), Err(e) => (self.state)(e.text(n), true) } }
    /// Frees the second recogniser: 0.7 GB. The AI then works from what the first one heard.
    pub fn one_ear(&self) { if !self.mine && lock(&self.ear).take().is_some() { crate::child::trim_self(); log("memory is short: the second recogniser is off") } }

    fn work(&self, mut b: Box<dyn Brain>, bell: Receiver<()>, s: Stop) {
        let (mut turns, mut size, mut fails, mut trouble, mut warned) = (0u32, 0usize, 0, false, false); let name = b.name();
        for _ in &bell {
            if s.flag.load(SeqCst) { return } if lock(&self.t).wait.is_empty() { continue }
            let mut msg = String::new(); let mut start = Ok(());
            // A long conversation gets slow and expensive: start it anew from its last lines.
            if turns >= TURNS || size > CHARS || std::mem::take(&mut lock(&self.t).fresh) { start = b.fresh(&self.rules(), &s.within(20.0)); turns = 0; size = 0; let g = lock(&self.t); if !g.talk.is_empty() { msg = format!("# Раньше говорили:\n{}\n", g.talk.iter().cloned().collect::<Vec<_>>().join("\n")) } }
            let mut jobs: Vec<Phrase> = { let mut g = lock(&self.t); let n = g.wait.len().min(8); let q: Vec<String> = g.quiet.drain(..).collect(); for l in q.iter().skip(q.len().saturating_sub(6)) { msg += l; msg.push('\n') } g.wait.drain(..n).collect() }; // everything said while the previous answer was on its way goes together
            let r = start.and_then(|_| {
                if (self.behind)() > 7.0 && jobs.iter().any(|j| j.said.is_empty()) { msg += "# Озвучка отстаёт от разговора: реплики ниже переведи как можно короче, но сохрани суть, числа, имена и отрицания.\n" }
                let words = crate::topic::look(&jobs.iter().map(|j| j.src.as_str()).collect::<Vec<_>>().join(". "), self.mine).1; for l in words.lines().filter(|l| !l.is_empty()) { msg += "# "; msg += l; msg.push('\n') }
                let ear = lock(&self.ear).clone();
                for j in &jobs {
                    let other = match (&ear, &j.audio) { (Some(e), Some(a)) if a.len() >= 8000 => e.text(a), _ => String::new() }; let plain = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase();
                    msg += &format!("{} | {} | {}", j.id, j.who, j.src); if !other.is_empty() && plain(&other) != plain(&j.src) { msg += " ~ "; msg += &other } if !j.said.is_empty() { msg += " => "; msg += &j.said } msg.push('\n');
                }
                let text = msg.trim_end().to_string(); trace(|| format!("to {name}: {text}")); let res = b.say(&text, &self.rules(), &mut |t| if let Some(i) = t.rfind('\n') { self.hand(&t[..i], &mut jobs) }, &s.within(15.0))?;
                trace(|| format!("from {name}: {res}")); self.hand(&res, &mut jobs); turns += 1; size += text.len() / 2 + res.len() / 2; Ok(())
            });
            if s.flag.load(SeqCst) { return }
            match r {
                Ok(()) => {
                    fails = 0; self.healthy.store(true, SeqCst); if std::mem::take(&mut trouble) { (self.state)(format!("{name} снова на связи"), false) }
                    if b.share() >= 0.9 && !warned { warned = true; (self.state)(format!("Лимит {name} почти закончился: {:.0}%. {}", b.share() * 100.0, if self.only.load(Relaxed) { "Потом переводить будет некому" } else { "Потом буду переводить сам" }), false) }
                }
                Err(e) => {
                    log(format!("{name}: {}", e.text(name))); turns = TURNS; self.healthy.store(false, SeqCst); fails += 1; let then = if self.only.load(Relaxed) { "Пока переводить некому" } else { "Пока перевожу сам" };
                    let rest = match &e { Fail::Limit(t) => Some((300.0, format!("{t}. {then}"))), Fail::SignIn(t) => Some((f64::MAX, format!("{t}. {then}"))), _ if fails >= 3 => Some((30.0, format!("{name} не отвечает. {then}"))), _ => None };
                    if let Some((sec, t)) = rest { fails = 0; trouble = true; let old = { let mut g = lock(&self.t); g.rest = now() + sec; std::mem::take(&mut g.wait) }; drop(old); (self.state)(t, true) }
                }
            }
        }
    }

    fn hand(&self, text: &str, jobs: &mut [Phrase]) {
        for l in text.lines() {
            let mut p: Vec<&str> = l.split('|').map(str::trim).collect(); let Ok(id) = p[0].parse::<i64>() else { continue }; let Some(j) = jobs.iter_mut().find(|j| j.id == id) else { continue };
            if p.len() > 2 && p[1] == j.who { p.remove(1); } let Some(t) = p.get(1).filter(|t| !t.is_empty()) else { continue };
            let t = t.replace("**", ""); let t = if self.mine { t.trim_matches([' ', '"', '«', '»']).to_string() } else { hum(&unglue(t.trim_start_matches(['→', ' ']))) };
            if if self.mine { language(&t) == "RU" } else { !t.chars().any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | '0'..='9')) && chars(&t) > 12 } { continue } // not a translation
            let note = p.get(2).map(|n| n.trim_matches([' ', '(', ')', '.', '«', '»', '-', '—']).to_string()).filter(|n| chars(n) > 2 && chars(n) < 80 && !j.said.is_empty() && !n.to_lowercase().starts_with("нет")).unwrap_or_default();
            let line = format!("# {}: {} → {t}", j.who, j.src); if !j.answer(Some(Better { text: t, note })) { continue }
            let mut g = lock(&self.t); g.talk.push_back(line); if g.talk.len() > 14 { g.talk.pop_front(); }
        }
    }
}
impl Drop for Assist { fn drop(&mut self) { lock(&self.t).stop.store(true, SeqCst) } }
