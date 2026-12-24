//! Connects sound, recognition, translation and voice.
use crate::{assist::*, audio::*, chain::*, flow::*, llm::*, mine::*, room, say::Maker, speech::*, util::*, voice::*, words::*};
use crossbeam_channel::{Receiver, Sender, unbounded};
use std::{collections::HashMap, sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, AtomicU64, Ordering::*}}, time::Duration};

/// What the window is told. `id` is the number of a phrase; the user's own phrases are counted apart.
pub enum Ev {
    Status(String, bool), /** the sample of the voice sounds */ Sample, VoiceReady, Src { id: i64, speaker: i32, text: String }, Text { id: i64, said: String, next: String, done: bool },
    /// Who has made the translation: the name of an AI, or nobody: this computer. `sure`: it is not going to change.
    By { id: i64, who: String, sure: bool }, Better { id: i64, text: String, note: String, who: String }, Note(i64, String), Same(i32, i32), Drop(i64), Ai(String, bool),
    MineState(String, bool), MineLive(String), MineSrc { id: i64, text: String }, MineText { id: i64, said: String, next: String, done: bool }, MineSpoken(i64, bool), MineNote(i64, String), MineDrop(i64),
}

type Audio = Arc<Vec<f32>>;
struct Late { id: i64, speaker: i32, text: String, heard: f64, audio: Audio, better: Receiver<Option<Better>> }

pub struct Engine {
    ui: Box<dyn Fn(Ev) + Send + Sync>, pub llm: Arc<Llm>, pub maker: Arc<Maker>, pub voice: Arc<Voice>, pub ai: Arc<Assist>, pub mine: Mine, speech: OnceLock<Arc<Speech>>, flow: OnceLock<Flow>,
    names: Mutex<HashMap<i32, String>>, topic: Mutex<String>, pub fly: AtomicBool, /** The person wants only the outside AI: the model never takes the video card. */ pub only: AtomicBool, model: Mutex<()>, quit: AtomicBool, stay: AtomicU64, forced: AtomicU64, audio: Mutex<HashMap<i64, Audio>>, pub mine_audio: Mutex<HashMap<i64, Audio>>, listen: Mutex<Arc<AtomicBool>>, cap: Mutex<Option<Capture>>, sound: AtomicU64,
}

const MODEL_GB: f64 = 8.6; const VOICE_GB: f64 = 0.3;

impl Engine {
    pub fn new(ui: impl Fn(Ev) + Send + Sync + 'static) -> Arc<Engine> {
        for _ in 0..20 { if let Some(f) = mic_keeper() { static HELD: OnceLock<std::fs::File> = OnceLock::new(); let _ = HELD.set(f); break } std::thread::sleep(Duration::from_millis(50)) } restore_mic_apart(); if mic_left() { start_guard() } let maker = Arc::new(Maker::new());
        Arc::new_cyclic(|me: &std::sync::Weak<Engine>| {
            let (a, b, c) = (me.clone(), me.clone(), me.clone());
            Engine { ui: Box::new(ui), llm: Arc::new(var("LT_SERVER").and_then(|u| Llm::at(&u).ok()).unwrap_or_else(Llm::new)), voice: Voice::new(maker.clone(), Kind::Russian, move |t| match t { Told::Trouble(t) => if let Some(e) = a.upgrade() { e.tell(Ev::Status(t, true)) }, Told::Loaded => if let Some(e) = a.upgrade() { e.tell(Ev::VoiceReady) }, Told::Start(-1, ..) => if let Some(e) = a.upgrade() { e.tell(Ev::Sample) }, Told::Start(id, t, ago) => trace(|| format!("[{id}] voice +{ago:.2} {t}")), Told::Skipped(id) => trace(|| format!("[{id}] skipped")), Told::End(_) => {} }), maker,
                ai: Assist::new(false, move |t, bad| if let Some(e) = b.upgrade() { e.tell(Ev::Ai(t, bad)) }, move || c.upgrade().map_or(0.0, |e| e.voice.behind())), mine: Mine::new(me.clone()), speech: OnceLock::new(), flow: OnceLock::new(), names: Default::default(), topic: Default::default(),
                fly: AtomicBool::new(true), only: AtomicBool::new(false), model: Mutex::new(()), quit: AtomicBool::new(false), stay: AtomicU64::new(0), forced: AtomicU64::new(0), audio: Default::default(), mine_audio: Default::default(), listen: Default::default(), cap: Default::default(), sound: AtomicU64::new(0) }
        })
    }
    pub fn tell(&self, e: Ev) { (self.ui)(e) }
    fn status(&self, t: impl Into<String>, bad: bool) { self.tell(Ev::Status(t.into(), bad)) }
    pub fn speech(&self) -> Option<&Arc<Speech>> { self.speech.get() }
    pub fn topic(&self) -> String { lock(&self.topic).clone() }
    pub fn set_topic(&self, t: &str) { *lock(&self.topic) = t.into(); if let Some(f) = self.flow.get() { f.topic(t) } self.ai.topic(t); self.mine.topic(t); }
    pub fn name(&self, speaker: i32) -> String { if speaker == 0 { "Someone".into() } else { lock(&self.names).get(&speaker).cloned().unwrap_or(format!("Speaker {speaker}")) } }
    pub fn set_names(&self, n: HashMap<i32, String>) { *lock(&self.names) = n }
    pub fn clear(&self) { if let Some(s) = self.speech.get() && let Some(x) = &s.s.speakers { x.clear() } if let Some(f) = self.flow.get() { f.clear() } self.ai.clear(); self.mine.clear(); self.voice.silence(); lock(&self.names).clear(); }

    /// Loads everything. `ai`: an outside AI is going to be connected right after this. Takes seconds.
    pub fn load(self: &Arc<Self>, ai: bool) -> Res<()> {
        self.status("Загружаю модели…", false); let (tx, news) = unbounded(); let (show, shown) = unbounded();
        let (a, b) = std::thread::scope(|s| { let a = s.spawn(|| Speech::new(false, tx)); let b = s.spawn(|| if self.only.load(SeqCst) || ai && self.busy() { Ok(()) } else { self.here("start") }); (a.join(), b.join()) });
        b.map_err(|_| "Модель перевода не запустилась")??; let speech = Arc::new(a.map_err(|_| "Распознавание речи не запустилось")??);
        let flow = Flow::new(Chain::new(self.llm.clone(), false), Some(self.voice.clone()), show, { let w = Arc::downgrade(self); move || w.upgrade().is_some_and(|e| e.here("a phrase was cut").is_ok()) }); flow.topic(&self.topic()); let _ = self.speech.set(speech); let _ = self.flow.set(flow);
        let go = |name: &str, f: Box<dyn FnOnce(&Arc<Engine>) + Send>| { let e = self.clone(); std::thread::Builder::new().name(name.into()).spawn(move || f(&e)).unwrap(); }; let (late, lates) = unbounded();
        go("words", Box::new(move |e| e.words(news, late))); go("late", Box::new(move |e| e.late(lates))); go("shown", Box::new(move |e| e.shown(shown))); go("light", Box::new(|e| e.keep_light())); go("headphones", Box::new(|e| e.play()));
        crate::child::trim_self(); self.status("Готово", false); Ok(())
    }

    // ---- next to a heavy program ----
    // The translation model takes 9 GB of the video card. When an outside AI is on and a game or a heavy project needs the room, the model leaves
    // and the AI translates; it comes back when the room is free or the AI is gone.

    /// For tests: 1 - as if a heavy program were open, 0 - as if there were none; or a file with one of these.
    fn forced() -> Option<bool> { let v = var("LT_LIGHT")?; let v = if v.len() > 1 { std::fs::read_to_string(v).unwrap_or("0".into()) } else { v }; Some(v.trim() == "1") }
    fn others(&self, r: room::Room) -> f64 { r.used - if self.llm.up() { MODEL_GB } else { 0.0 } - if self.voice.on() || self.mine.on() { VOICE_GB } else { 0.0 } }
    fn busy(&self) -> bool { if let Some(f) = Self::forced() { return f } let (r, up) = (room::look(), self.llm.up()); self.others(r) > 8.0 || r.free < if up { 2.0 } else { MODEL_GB + 2.0 } || r.ram < if up { 3.0 } else { 5.0 } || r.reserve < if up { 5.0 } else { 17.0 } }
    fn free(&self) -> bool { if let Some(f) = Self::forced() { return !f } let r = room::look(); self.others(r) < 6.5 && r.free > MODEL_GB + 3.0 && r.ram > 8.0 && r.reserve > 20.0 }

    /// "Translate through the internet" in the settings. Turned off: the model comes back at once, if there is room.
    pub fn set_only(self: &Arc<Self>, on: bool) {
        self.ai.only.store(on, SeqCst); if self.only.swap(on, SeqCst) == on || self.flow.get().is_none() { return }
        if on { self.status("Освобождаю видеокарту…", false); return }
        let e = self.clone(); std::thread::spawn(move || { if e.ai.on() && e.busy() { return } e.status("Загружаю перевод на этом компьютере…", false); match e.here("the internet is not the only way any more") { Ok(()) => e.status("Перевожу на этом компьютере", false), Err(x) => { log(format!("model: {x}")); e.status(x.to_string(), true) } } });
    }

    fn keep_light(&self) {
        let (mut busy, mut free, mut low, mut retry, mut rested) = (0, 0, 0, 0.0, false);
        while !self.quit.load(SeqCst) {
            std::thread::sleep(Duration::from_secs(3)); let up = self.llm.up(); if self.quit.load(SeqCst) { return }
            // nobody has talked for a while: the memory is for other programs, the models come back from the disk in a moment
            let rest = crate::quiet::idle() > 45.0; if rest && !rested { crate::child::trim_self(); if let Some(p) = self.llm.pid() { crate::child::trim(p) } } rested = rest;
            if let Some(s) = self.speech.get() { s.short(!up); } self.mine.short(!up); if mic_left() && !self.mine.on() { route_mic(ALL, "", &|| !self.mine.on()); }
            low = if Self::forced().is_none() && room::look().ram < 2.5 { low + 1 } else { 0 }; if low == 3 { self.ai.one_ear() } // almost nothing left
            if up {
                free = 0; let only = self.only.load(SeqCst); let sure = |a: &Assist| a.on() && a.healthy() && !a.connecting(); // who translates instead must be there first
                busy = if sure(&self.ai) && (!self.mine.on() || sure(&self.mine.ai)) && now() > f64::from_bits(self.stay.load(SeqCst)) && self.busy() { busy + 1 } else { 0 }; if only && !self.ai.connecting() { busy = 2 } if busy < 2 { continue }
                self.llm.leave(); for _ in 0..1000 { if !self.flow.get().is_some_and(|f| f.at_work()) && !self.mine.at_work() || !self.llm.leaving() { break } std::thread::sleep(Duration::from_millis(20)) } // the phrases that have begun
                { let _g = lock(&self.model); if !self.llm.leaving() { busy = 0; continue } self.llm.stop(); } busy = 0; log("light mode: the model has left the video card"); self.status(if !only { format!("Освободил память для других программ, переводит {}", self.ai.name()) } else if self.ai.on() { format!("Видеокарта свободна, переводит {}", self.ai.name()) } else { "Видеокарта свободна. Выбери нейросеть, чтобы было кому переводить".into() }, false);
            } else if self.only.load(SeqCst) { free = 0 } else {
                free = if self.free() { free + 1 } else { 0 }; if self.ai.connecting() || self.ai.on() && free < if Self::forced().is_none() { 20 } else { 2 } || now() < retry { continue }
                if let Err(e) = self.here("there is room") { log(format!("model: {e}\n{}", self.llm.trouble())); self.status(e.to_string(), true) } retry = now() + 30.0; free = 0;
            }
        }
    }
    /// The model is needed now.
    pub fn here(&self, why: &str) -> Res<()> {
        if self.only.load(SeqCst) { return Err("Нейросеть не ответила, фраза осталась без перевода".into()) } let _g = lock(&self.model); if self.llm.up() || self.llm.remain() { return Ok(()) } let again = self.flow.get().is_some(); if again && !self.ai.on() { self.status("Загружаю перевод на этом компьютере…", false) }
        self.llm.start()?; if let Some(p) = self.llm.pid() { crate::child::first_on_card(p); crate::child::trim(p) } if again { log(format!("the model is back on the video card: {why}")); if self.ai.on() { let n = self.forced.fetch_add(1, SeqCst).min(3); self.stay.store((now() + 60.0 * (1 << n) as f64).to_bits(), SeqCst) } if !self.ai.on() { self.status("Перевожу на этом компьютере", false) } } Ok(())
    }

    // ---- the way of the words ----

    fn words(&self, news: Receiver<News>, late: Sender<Late>) {
        let jobs = self.flow.get().unwrap().sender(); let mut waits = 0i64; // the last phrase that went the slow way: the following ones keep behind it
        for n in news { match n {
            News::Live(_) => {} News::Same { from, into } => self.tell(Ev::Same(from, into)),
            News::Gone(id) => { self.tell(Ev::Drop(id)); let _ = jobs.send(Job { id, who: String::new(), text: String::new(), heard: now(), done: true, ready: None, gone: true }); }
            News::Grow { id, speaker, text, heard } => if self.fly.load(Relaxed) && self.llm.up() && waits == 0 { self.tell(Ev::Src { id, speaker, text: text.clone() }); let _ = jobs.send(Job { id, who: self.name(speaker), text, heard, done: false, ready: None, gone: false }); },
            News::Done { id, speaker, text, heard, audio } => {
                if !text.is_empty() { self.tell(Ev::Src { id, speaker, text: text.clone() }); if language(&text) != "RU" { self.mine.ai.note(format!("# {}: {text}", self.name(speaker))) } }
                if self.llm.up() && (waits == 0 || late.is_empty()) || text.is_empty() { waits = 0; if self.ai.on() { lock(&self.audio).insert(id, audio); } let _ = jobs.send(Job { id, who: self.name(speaker), text, heard, done: true, ready: None, gone: false }); continue }
                let (tx, better) = crossbeam_channel::bounded(1); waits = id; if quick(&text).is_some() || language(&text) == "RU" { let _ = tx.send(None); } else { self.ai.improve(Phrase { id, who: self.name(speaker), src: text.clone(), said: String::new(), audio: Some(audio.clone()), then: Some(Box::new(move |b| { let _ = tx.send(b); })) }) }
                let _ = late.send(Late { id, speaker, text, heard, audio, better });
            }
        } }
    }
    /// The local model has left: the outside AI is the translator.
    fn late(&self, all: Receiver<Late>) {
        let jobs = self.flow.get().unwrap().sender();
        for l in all {
            let who = self.name(l.speaker); let mut b = l.better.recv().ok().flatten(); let easy = quick(&l.text).is_some() || language(&l.text) == "RU"; if b.is_none() && !easy { self.ai.wait_connected() }
            if b.is_none() && !easy && self.ai.on() && !self.llm.up() { let (tx, rx) = crossbeam_channel::bounded(1); self.ai.improve(Phrase { id: l.id, who: who.clone(), src: l.text.clone(), said: String::new(), audio: Some(l.audio.clone()), then: Some(Box::new(move |b| { let _ = tx.send(b); })) }); b = rx.recv().ok().flatten() }
            if b.is_none() && !easy && let Err(e) = self.here("no answer for a phrase") { self.status(e.to_string(), true) }
            if b.is_some() { self.tell(Ev::By { id: l.id, who: self.ai.name().into(), sure: true }) } let _ = jobs.send(Job { id: l.id, who, text: l.text, heard: l.heard, done: true, ready: b.map(|b| b.text), gone: false });
        }
    }

    fn shown(self: &Arc<Self>, all: Receiver<Show>) {
        for s in all { match s {
            Show::Trouble(t) => self.status(if self.only.load(SeqCst) { "Нейросеть не ответила, фраза осталась без перевода".into() } else { t }, true),
            Show::Text { id, said, next, done, src, who, ready, early } => {
                self.tell(Ev::Text { id, said: said.clone(), next, done }); if !done || ready { continue } let audio = lock(&self.audio).remove(&id); if language(&src) == "RU" || said.is_empty() { continue }
                let heard = self.voice.on(); let on = self.ai.on(); self.tell(Ev::By { id, who: if on { self.ai.name().into() } else { String::new() }, sure: false }); let e = Arc::downgrade(self); let (a, b) = (src.clone(), said.clone());
                let after = move |x: Option<Better>| {
                    let Some(e) = e.upgrade() else { return };
                    match x {
                        Some(x) => { if let Some(f) = e.flow.get() { f.fix(id, &x.text) } e.tell(Ev::Better { id, text: x.text, note: if heard { x.note } else { String::new() }, who: e.ai.name().into() }) }
                        None => { e.tell(Ev::By { id, who: String::new(), sure: true }); if heard && early && e.llm.up() && a.split(' ').count() > 4 { std::thread::spawn(move || if let Some(n) = check(&e.llm, &a, &b) { e.tell(Ev::Note(id, n)) }); } }
                    }
                };
                self.ai.improve(Phrase { id, who, src, said: if heard { said } else { String::new() }, audio, then: Some(Box::new(after)) });
            }
        } }
    }

    fn play(&self) {
        let o = &self.voice.out;
        while !self.quit.load(SeqCst) {
            { let g = lock(&o.wake.0); let mut g = o.wake.1.wait_timeout_while(g, Duration::from_secs(1), |w| !*w).unwrap_or_else(|e| e.into_inner()).0; if !*g { continue } *g = false; }
            o.wake_up(); if let Err(e) = play(None, 60, &mut |b| crate::wav::heard(1, b, |b| o.read(b)), &|| !self.quit.load(Relaxed)) { log(format!("headphones: {e}")); std::thread::sleep(Duration::from_millis(500)); *lock(&o.wake.0) = !o.empty() } else if !o.empty() { *lock(&o.wake.0) = true }
        }
    }

    // ---- what to listen to ----

    /// Listens to a program. If it is not running yet, or gets restarted, connects by itself.
    pub fn listen(self: &Arc<Self>, src: Source) {
        self.stop(); let stop = lock(&self.listen).clone(); let e = self.clone();
        std::thread::Builder::new().name("source".into()).spawn(move || {
            let (mut cur, mut shown) = (None, String::new()); let all = src.key == ALL; let name = if all { "весь компьютер".to_string() } else { src.title.replace(" (не запущен)", "") }; let lost = Arc::new(AtomicBool::new(false));
            while !stop.load(SeqCst) && !e.quit.load(SeqCst) {
                let pid = if all { Some(std::process::id()) } else { find_root(&src.key) }; let mut bad = false;
                let mut t = if pid != cur || lost.swap(false, SeqCst) || lock(&e.cap).is_none() && pid.is_some() {
                    let mut g = lock(&e.cap); *g = None; cur = pid; let (a, b, l) = (e.clone(), stop.clone(), lost.clone());
                    match pid.filter(|_| !stop.load(SeqCst)).map(|p| Capture::start(p, all, move |s| if !b.load(Relaxed) { a.heard(s) }, move |t| { log(format!("sound: {t}")); l.store(true, SeqCst) })) { Some(Ok(c)) => { *g = Some(c); String::new() } Some(Err(x)) => { cur = None; bad = true; format!("Не получилось подключиться к звуку: {x}") } None => String::new() }
                } else { String::new() };
                if t.is_empty() { t = if pid.is_none() { format!("Жду, когда запустится {name}") } else if now() - f64::from_bits(e.sound.load(Relaxed)) < 4.0 { format!("Слушаю: {name}") } else { format!("Слушаю: {name} (пока тихо)") } }
                if t != shown && !stop.load(SeqCst) { e.status(t.clone(), bad); shown = t }
                for _ in 0..15 { if stop.load(SeqCst) { return } std::thread::sleep(Duration::from_millis(100)) }
            }
        }).unwrap();
    }
    fn heard(&self, a: Vec<f32>) { crate::wav::tape(0, &a, false); if a.iter().any(|s| s.abs() > 0.004) { self.sound.store(now().to_bits(), Relaxed) } if let Some(s) = self.speech.get() {
        // While there is still a lot to listen to, or nothing is translated on the go, fewer looks are enough: the processor rests.
        s.every(if !self.llm.up() { 400 } else if !self.fly.load(Relaxed) || self.voice.on() && self.voice.hungry() < -2.2 { 650 } else { 300 }); s.feed(a)
    } }
    pub fn stop(&self) { let mut g = lock(&self.listen); g.store(true, SeqCst); *g = Arc::new(AtomicBool::new(false)); drop(g); *lock(&self.cap) = None; if let Some(s) = self.speech.get() { s.reset() } self.voice.silence(); }

    /// The program is closing.
    pub fn close(&self) { self.quit.store(true, SeqCst); self.mine.turn_off(); self.stop(); self.ai.choose("", false); self.voice.stop(); self.maker.stop(); self.llm.stop(); }
}
