//! The user speaks Russian, the others hear English in the user's own voice:
//! real microphone -> recognition -> translation, a few words at a time -> English voice -> the user's timbre -> virtual microphone.
use crate::{assist::*, audio::*, chain::*, engine::*, flow::*, own::Own, sherpa::Mouth, speech::*, util::*, voice::*, words::quick_english};
use std::{collections::HashSet, sync::{Arc, Mutex, Weak, atomic::{AtomicBool, Ordering::*}}, time::Duration};

struct Run { stop: Arc<AtomicBool>, voice: Arc<Voice>, flow: Flow, cable: Cable, speech: Arc<Speech> }
pub struct Mine { pub e: Weak<Engine>, run: Mutex<Option<Arc<Run>>>, switch: Mutex<()>, pub own: Arc<Own>, pub ai: Arc<Assist>, /** For tests: a recording instead of the microphone; Windows' own choice of microphone is left alone. */ instead: Option<String>, /** The only program that hears English. */ to: Mutex<String> }

const IDLE: &str = "Включено, говори по-русски";

impl Mine {
    pub fn new(e: Weak<Engine>) -> Mine { Mine { e, run: Mutex::new(None), switch: Mutex::new(()), own: Arc::new(Own::new()), ai: Assist::new(true, |t, bad| if bad { log(format!("my AI: {t}")) }, || 0.0), instead: var("LT_MIC"), to: Mutex::new(ALL.into()) } }
    /// Who is to hear English: one program, or ALL. The others go on hearing the real microphone.
    pub fn aim(&self, key: &str) { *lock(&self.to) = key.into() }
    /// Windows' choice of microphones is changed; in tests only when asked.
    fn gives(&self) -> bool { self.instead.is_none() || var("LT_ROUTE").is_some() }
    /// The local model is away: the phrases must be shorter, their translation begins only after the end.
    pub fn short(&self, on: bool) { if let Some(r) = &*lock(&self.run) { r.speech.short(on) } }
    pub fn on(&self) -> bool { lock(&self.run).is_some() }
    pub fn at_work(&self) -> bool { lock(&self.run).as_ref().is_some_and(|r| r.flow.at_work()) }
    fn installed() -> bool { ROOT.join("models/my/ear/tokens.txt").exists() && crate::quiet::there(&ROOT.join("models/my/voice/model.onnx")) }
    pub fn topic(&self, t: &str) { self.ai.topic(t); if let Some(r) = &*lock(&self.run) { r.flow.topic(t) } }
    pub fn clear(&self) { self.ai.clear(); if let Some(r) = &*lock(&self.run) { r.flow.clear() } }

    /// Takes seconds: not for the window's thread.
    pub fn turn_on(&self) -> Res<()> {
        let _one = lock(&self.switch); if self.on() { return Ok(()) } let e = self.e.upgrade().ok_or("")?;
        if !Self::installed() { return Err("Не хватает файлов для английского голоса".into()); }
        crate::say::genuine()?; let cable = cable().ok_or("Не нашёл виртуальный микрофон. Нужна программа MagicMic или VB-Cable")?; let mic = if self.instead.is_none() { real_mic().ok_or("Не нашёл твой микрофон")? } else { String::new() };
        e.tell(Ev::MineState("Готовлю английский голос…".into(), false));
        let (tx, news) = crossbeam_channel::unbounded(); let (show, shown) = crossbeam_channel::unbounded();
        let (speech, mouth) = std::thread::scope(|s| { let a = s.spawn(|| Speech::new(true, tx).map(Arc::new)); let b = s.spawn(Mouth::english); s.spawn(|| { e.maker.own(&vec![0.01; 12000], 24000, false, &mut |_| {}); }); s.spawn(|| { e.ai.wait_connected(); let kind = e.ai.kind(); if !kind.is_empty() { self.ai.choose(&kind, false); } }); (a.join(), b.join()) });
        let (speech, mouth) = (speech.map_err(|_| "распознавание не запустилось")??, mouth.map_err(|_| "голос не запустился")??); speech.every(350); speech.short(!e.llm.up());
        self.ai.ear(e.speech().map(|s| s.s.ear.clone())); let w = self.e.clone();
        let voice = Voice::new(e.maker.clone(), Kind::English(mouth), move |t| if let Some(e) = w.upgrade() { match t { Told::Loaded => {} Told::Start(id, t, ago) => { trace(|| format!("to the others +{ago:.2} {t}")); e.tell(Ev::MineSpoken(id, false)) } Told::End(id) | Told::Skipped(id) => e.tell(Ev::MineSpoken(id, true)), Told::Trouble(t) => log(t) } });
        let flow = Flow::new(Chain::new(e.llm.clone(), true), Some(voice.clone()), show, { let w = self.e.clone(); move || w.upgrade().is_some_and(|e| e.here("my phrase was cut").is_ok()) }); flow.topic(&e.topic());
        let r = Arc::new(Run { stop: Arc::new(AtomicBool::new(false)), voice, flow, cable, speech });
        let go = |name: &str, f: fn(&Engine, &Run, &str), a: String| { let (r, w) = (r.clone(), self.e.clone()); std::thread::Builder::new().name(name.into()).spawn(move || if let Some(e) = w.upgrade() { f(&e, &r, &a) }).unwrap(); };
        go("virtual microphone", play_loop, String::new()); go("microphone", listen_loop, self.instead.clone().map(|f| format!("file:{f}")).unwrap_or(mic)); go("who listens", who_listens, String::new());
        { let (r, w) = (r.clone(), self.e.clone()); std::thread::spawn(move || words(w, &r, news)); } { let w = self.e.clone(); std::thread::spawn(move || shown_loop(w, shown)); }
        if self.gives() {
            let (o, s) = (self.own.clone(), r.stop.clone()); std::thread::Builder::new().name("headphones".into()).spawn(move || o.follow(&s)).unwrap();
            start_guard(); if let Err(x) = give(&lock(&self.to).clone(), &r) { restore_mic(); stop(&r); return Err(x); }
        }
        *lock(&self.run) = Some(r); let k = e.ai.kind(); if k != self.ai.kind() { self.ai.choose(&k, false); } // it was connected meanwhile
        crate::child::trim_self(); e.tell(Ev::MineState(IDLE.into(), false)); Ok(())
    }
    pub fn turn_off(&self) { let _one = lock(&self.switch); self.end() }
    fn end(&self) { let Some(r) = lock(&self.run).take() else { return }; r.stop.store(true, SeqCst); if self.gives() { restore_mic() } stop(&r); self.ai.choose("", false); std::thread::spawn(crate::child::trim_self); } // the real microphone first of all
    fn trouble(&self, r: &Run, t: &str) { if r.stop.load(SeqCst) { return } self.end(); if let Some(e) = self.e.upgrade() { e.tell(Ev::MineState(t.into(), true)) } }
}
/// The virtual microphone goes to the program that was chosen, the real one to all the others.
fn give(key: &str, r: &Run) -> Res<()> {
    let go = || !r.stop.load(SeqCst); if key == ALL { route_mic(ALL, "", &go); return replace_mic(&r.cable.mic) }
    restore_default(); if route_mic(key, &r.cable.mic, &go) || !go() { Ok(()) } else { Err("Windows не дала выбрать микрофон для одной программы. Выбери сверху «Весь компьютер»".into()) }
}
fn stop(r: &Run) { r.stop.store(true, SeqCst); r.voice.stop(); }

/// Gives the virtual microphone to the chosen program, also when it is started or chosen later, and shows who really takes it, so that nobody talks into the void.
fn who_listens(e: &Engine, r: &Run, _: &str) {
    let (mut was, mut to, mut n, mut bad) = (IDLE.to_string(), lock(&e.mine.to).clone(), 0, 0);
    while !r.stop.load(SeqCst) {
        std::thread::sleep(Duration::from_millis(400)); let key = lock(&e.mine.to).clone(); n += 1; if key == to && n % 5 != 0 { continue }
        if e.mine.gives() && (key != ALL || key != to) { if r.stop.load(SeqCst) { return } match give(&key, r) { Ok(()) => bad = 0, Err(x) => { bad += 1; if bad == 3 { return e.mine.trouble(r, &x.to_string()) } } } } to = key;
        let mut l: Vec<String> = listeners(&r.cable.mic).into_iter().map(|n| title(if to != ALL && speaks_for(&n, &to) { &to } else { &n })).collect(); l.sort(); l.dedup();
        let t = if !l.is_empty() { format!("{IDLE}. Английский слышат в {}", l.join(", ")) } else if to == ALL { format!("{IDLE}. Пока тебя никто не слушает") } else if WAITS.load(Relaxed) { format!("Включено. Жду, когда {} запустится и включит звук", title(&to)) } else { format!("{IDLE}. Английский услышат только в {}", title(&to)) };
        if t != was && !r.stop.load(SeqCst) { e.tell(Ev::MineState(t.clone(), false)); was = t }
    }
}

fn listen_loop(e: &Engine, r: &Run, mic: &str) {
    let own = e.mine.own.clone(); let go = || !r.stop.load(SeqCst); let mut bad = 0;
    if let Some(f) = mic.strip_prefix("file:") { // a recording as if it were being said
        let Ok((a, rate)) = crate::wav::read(f) else { return log("no recording") }; let a = crate::wav::rate(&a, rate, 16000); let t = now(); let mut i = 0;
        while go() { let w = if i + 320 <= a.len() { a[i..i + 320].to_vec() } else { vec![0.0; 320] }; crate::wav::tape(2, &w, false); r.speech.feed(own.pass(&w)); i += 320; let wait = t + i as f64 / 16000.0 - now(); if wait > 0.001 { std::thread::sleep(Duration::from_secs_f64(wait)) } } return;
    }
    while go() {
        own.reset(); let mut any = false; let x = listen(mic, false, &mut |a| { any = true; let v = own.pass(a); crate::wav::tape(2, &v, false); if !v.is_empty() { r.speech.feed(v) } }, &mut |db| { own.mic_db(db); go() }); // Discord likes to change the volume by itself
        if any { bad = 0 } if let Err(x) = x && go() { log(format!("microphone: {x}")); bad += 1; if bad > 5 { return e.mine.trouble(r, "Микрофон не отвечает. Вернул всё как было"); } std::thread::sleep(Duration::from_millis(700)); }
    }
}
fn play_loop(e: &Engine, r: &Run, _: &str) {
    let go = || !r.stop.load(SeqCst); let mut bad = 0;
    while go() {
        let t = now(); let x = full_volume(&r.cable.speaker).and_then(|_| full_volume(&r.cable.mic)).and_then(|_| play(Some(&r.cable.speaker), 40, &mut |b| crate::wav::heard(3, b, |b| r.voice.out.read(b)), &go)); if !go() { return }
        if let Err(x) = x { log(format!("virtual microphone: {x}")) } if now() - t > 3.0 { bad = 0 } bad += 1; if bad > 5 { return e.mine.trouble(r, "Виртуальный микрофон не отвечает. Вернул твой обычный"); } std::thread::sleep(Duration::from_millis(500));
    }
}

/// From what was heard to the translation.
fn words(e: Weak<Engine>, r: &Run, news: crossbeam_channel::Receiver<News>) {
    let mut echo: HashSet<i64> = HashSet::new(); let jobs = r.flow.sender();
    // The answers of the outside AI are awaited apart, in the order of the phrases: the next phrase is sent to it without waiting for them.
    let (jobs, wait) = { let (tx, rx) = crossbeam_channel::unbounded::<(Job, Option<crossbeam_channel::Receiver<Option<Better>>>)>(); let w = e.clone(); std::thread::spawn(move || for (mut j, a) in rx {
        if let Some(a) = a { j.ready = a.recv().ok().flatten().map(|b| b.text); let Some(e) = w.upgrade() else { return }; if j.ready.is_none() && let Err(x) = e.here("no answer for my phrase") { log(format!("model: {x}")) } } let _ = jobs.send(j);
    }); (tx.clone(), tx) };
    for n in news {
        let Some(e) = e.upgrade() else { return }; if r.stop.load(SeqCst) { return }
        let (id, text, heard, audio) = match n { News::Live(t) => { e.tell(Ev::MineLive(t)); continue } News::Grow { id, text, heard, .. } => (id, text, heard, None), News::Done { id, text, heard, audio, .. } => (id, text, heard, Some(audio)), News::Same { .. } | News::Gone(_) => continue }; let done = audio.is_some();
        // The words are the ones that Lingo is reading aloud at this moment: the microphone has heard the translation.
        if e.mine.own.strength.load(Relaxed) > 0 && e.voice.on() {
            let n = text.split(' ').count(); let aloud = !e.voice.out.empty() || now() - e.voice.out.silent_since() < 1.5; if echo.contains(&id) { continue }
            if e.voice.saying(&text, heard - n as f64 * 0.4 - 1.0, heard) { trace(|| format!("echo: {text}")); echo.insert(id); e.tell(Ev::MineDrop(id)); let _ = jobs.send((Job { id, who: String::new(), text, heard, done: true, ready: Some(String::new()), gone: false }, None)); continue }
            if aloud && !done && n < 4 { continue } // too early to tell
        }
        if !e.llm.up() { if !done { continue } } else if text.is_empty() && !done { continue }
        let mut answer = None;
        if done && !text.is_empty() {
            e.ai.note(format!("# Я (по-русски): {text}")); e.tell(Ev::MineSrc { id, text: text.clone() });
            if !e.llm.up() && quick_english(&text).is_none() { // the local model has made room for another program
                let (tx, rx) = crossbeam_channel::bounded(1); e.mine.ai.improve(Phrase { id, who: "Me".into(), src: text.clone(), said: String::new(), audio: audio.clone(), then: Some(Box::new(move |b| { let _ = tx.send(b); })) });
                answer = Some(rx);
            } else if let Some(a) = audio { lock(&e.mine_audio).insert(id, a); }
        } else if !text.is_empty() { e.tell(Ev::MineSrc { id, text: text.clone() }) }
        let _ = wait.send((Job { id, who: "Me".into(), text, heard, done, ready: None, gone: false }, answer));
    }
}
fn shown_loop(e: Weak<Engine>, shown: crossbeam_channel::Receiver<Show>) {
    for s in shown {
        let Some(e) = e.upgrade() else { return };
        match s {
            Show::Trouble(t) => log(format!("my translation: {t}")),
            Show::Text { id, said, next, done, src, ready, early, .. } => {
                e.tell(Ev::MineText { id, said: said.clone(), next, done }); if !done || ready || said.is_empty() { continue }
                let audio = lock(&e.mine_audio).remove(&id); let w = Arc::downgrade(&e); let (a, b) = (src.clone(), said.clone());
                let after = move |x: Option<Better>| { let Some(e) = w.upgrade() else { return }; match x { Some(x) => { if let Some(r) = &*lock(&e.mine.run) { r.flow.fix(id, &x.text) } if !x.note.is_empty() { e.tell(Ev::MineNote(id, x.note)) } } None if early && e.llm.up() && a.split(' ').count() > 4 => { std::thread::spawn(move || if let Some(n) = check(&e.llm, &a, &b) { e.tell(Ev::MineNote(id, n)) }); } None => {} } };
                e.mine.ai.improve(Phrase { id, who: "Me".into(), src, said, audio, then: Some(Box::new(after)) });
            }
        }
    }
}
