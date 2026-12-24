//! Checks and measurements, run by hand: Lingo --lab <what> ...
use crate::{assist::*, audio, chain::*, flow::*, llm::*, say::Maker, voice::*, sherpa::Mouth, speech::*, util::*, wav};
use std::{sync::Arc, time::Instant};

pub fn run(a: &[String]) -> Res<()> {
    let arg = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
    match arg(1) {
        "serve" => { let l = Llm::new(); let t = Instant::now(); l.start()?; println!("up {:.1}s pid {:?}", t.elapsed().as_secs_f64(), l.pid()); std::thread::sleep(std::time::Duration::from_secs(arg(2).parse().unwrap_or(60))); }
        "cards" => { let l = Llm::new(); let a = crate::room::look().used; let t = Instant::now(); l.start()?; println!("up in {:.1} s", t.elapsed().as_secs_f64()); let l = Arc::new(l); std::thread::sleep(std::time::Duration::from_secs(1)); println!("video memory {:.2} GB", crate::room::look().used - a); for (m, f) in [(false, "lab/en2.txt"), (true, "lab/ru2.txt")] { chain_with(l.clone(), m, f, false)? } println!("video memory {:.2} GB", crate::room::look().used - a); l.stop() }
        "chain" => chain_text(arg(2), arg(3) == "en", arg(4), arg(5) == "show")?,
        // which words of a trade are found in every line, and when the talk is taken to be about them: --lab terms file [mine]
        "terms" => { crate::topic::look("", false); std::thread::sleep(std::time::Duration::from_millis(400)); let t = Instant::now(); let s = std::fs::read_to_string(arg(2))?; let mut n = 0; for l in s.lines().filter(|l| !l.trim().is_empty()) { n += 1; let (a, b) = crate::topic::look(l, arg(3) == "mine"); println!("{l}{}\n  {}", if a == l { String::new() } else { format!("  ==> {a}") }, b.trim()) } println!("{:.2} ms a line", t.elapsed().as_secs_f64() * 1000.0 / n as f64) }
        "say" => say(arg(2), arg(3), arg(4))?,
        "hear" => hear(arg(2), arg(3) == "mine", arg(4).parse().unwrap_or(1.0))?,
        "flow" => flow(arg(2), arg(3), arg(4) == "mine", arg(5), arg(6).parse().unwrap_or(999.0))?,
        "ai" => ask_ai(arg(2)),
        "check" => { let l = model(arg(2))?; for x in std::fs::read_to_string(arg(3))?.lines() { if let Some((a, b)) = x.split_once(" => ") { let t = Instant::now(); let r = check(&l, a, b); println!("{:4.0} ms {:40} {a} => {b}", t.elapsed().as_secs_f64() * 1000.0, r.unwrap_or("=".into())) } } }
        "play" => play(arg(2), arg(3).parse().unwrap_or(0.0), arg(4).parse().unwrap_or(9999.0))?,
        "carry" => carry(arg(2))?,
        "empty" => empty(arg(2), arg(3) == "mine")?,
        "mic" => mic()?,
        "own" => own(arg(2), arg(3))?,
        "slice" => { let (a, r) = wav::read(arg(2))?; let a = wav::rate(&a, r, 16000); let ear = crate::sherpa::Ear::new(crate::sherpa::Kind::World)?; for p in arg(3).split(',') { let (x, y) = p.split_once('-').ok_or("from-to")?; let n = |s: &str| -> Res<usize> { Ok((s.parse::<f64>()? * 16000.0) as usize) }; let w = ear.hear(&a[n(x)?..n(y)?.min(a.len())]); println!("{p}: {}", w.iter().map(|t| format!("{}", t.s)).collect::<String>()); } }
        "french" => { let m = Mouth::french()?; let mut a: Vec<f32> = vec![]; for l in std::fs::read_to_string(arg(2))?.lines().filter(|l| !l.is_empty()) { a.extend(m.say(l, 30, 1.0)); a.extend(vec![0.0; m.rate * 7 / 10]) } let a = wav::rate(&a, m.rate, 16000); wav::write(arg(3), &[&a], 16000)?; println!("{:.1} s", a.len() as f64 / 16000.0) }
        "script" => script(arg(2), arg(3).parse().unwrap_or(0.0))?,
        "holes" => holes(arg(2))?,
        "devices" => devices(),
        "may" => audio::may_route(&a[2]), "follow" => follow(a[2].parse()?)?, "route" => println!("routed: {}", audio::route_mic(&a[2], &audio::cable().ok_or("no cable")?.mic, &|| true)),
        "fast" => crate::quiet::prepare()?,
        "all" => all(arg(2), arg(3), arg(4).parse().unwrap_or(30.0))?,
        "ears" => ears(arg(2), arg(3), arg(4))?,
        "read" => { let m = Maker::new(); for l in std::fs::read_to_string(arg(2))?.lines().filter(|l| !l.trim().is_empty()) { for (p, s) in m.look(l.trim())? { println!("{p}\t{s}") } } }
        "voice" => voice_steps(arg(2), arg(3))?,
        _ => println!("?"),
    }
    Ok(())
}

fn model(at: &str) -> Res<Arc<Llm>> { if at.starts_with("http") { Ok(Arc::new(Llm::at(at)?)) } else { let l = Llm::new(); l.start()?; Ok(Arc::new(l)) } }

/// Text that arrives a word at a time: --lab chain http://127.0.0.1:9101 ru|en file [show]
fn chain_text(at: &str, mine: bool, file: &str, show: bool) -> Res<()> {
    chain_with(model(at)?, mine, file, show)
}
fn chain_with(llm: Arc<Llm>, mine: bool, file: &str, show: bool) -> Res<()> {
    let text = std::fs::read_to_string(file)?; let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut w = Chain::new(llm.clone(), mine); let mut whole = vec![];
    for (i, l) in lines.iter().enumerate() { let t = w.whole("Speaker 1", l)?; w.suppose(i as i64, "Speaker 1", l, &t); whole.push(t); }
    // The clock of the talk: 2.7 words a second, a word is known 0.6 s after it was said; the voice says 15.5 letters a second and needs 0.3 s to be made.
    let mut c = Chain::new(llm, mine); let (mut times, mut score) = (vec![], 0.0); let (mut silence, mut talk, mut lags, mut holes) = (0.0, 0.0, vec![], vec![]);
    let mut t = 0.0f64; let mut free = 0.0f64; let mut first = true;
    for (i, l) in lines.iter().enumerate() {
        let words: Vec<&str> = l.split_whitespace().collect(); let (mut out, mut said) = (vec![], String::new());
        for n in 1..=words.len() {
            let done = n == words.len(); t += 1.0 / 2.7; talk += 1.0 / 2.7; let known = t + if done { 0.3 } else { 0.6 };
            if n % 2 == 1 && !done && n > 2 { continue } // the recogniser looks about every 0.5 s
            let k = Instant::now(); c.look(i as i64, "Speaker 1", &words[..n].join(" "), done)?; let took = k.elapsed().as_secs_f64(); if n > 1 { times.push(took * 1000.0) }
            let at = known + took; let new = c.take(if first { 0.3 } else { at - free });
            if new.trim().is_empty() { continue }
            said += &new; out.push(new.trim().to_string()); let start = (at + 0.3).max(free);
            if !first && start > free { silence += start - free; holes.push(start - free); }
            first = false; free = start + chars(new.trim()) as f64 / 15.5; lags.push(start - t);
        }
        score += alike(said.trim(), &whole[i]);
        if show { println!("{l}\n  {}\n  цельно: {}", out.join(" | "), whole[i]); }
    }
    times.sort_by(f64::total_cmp); lags.sort_by(f64::total_cmp); holes.sort_by(f64::total_cmp);
    println!("alike {:.1}; silence {:.0}% of the talk, holes {} (90% {:.1} s, max {:.1} s); voice behind {:.1} s, 90% {:.1} s; step {:.0} ms, 95% {:.0} ms", score / lines.len() as f64, silence / talk * 100.0, holes.len(), holes.get(holes.len() * 9 / 10).unwrap_or(&0.0), holes.last().unwrap_or(&0.0), lags[lags.len() / 2], lags[lags.len() * 9 / 10], times[times.len() / 2], times[times.len() * 95 / 100]);
    Ok(())
}

/// Makes a recording of a text: --lab say file.txt voice out.wav
fn say(file: &str, who: &str, out: &str) -> Res<()> {
    let t = Instant::now(); let mut a = vec![]; let text = std::fs::read_to_string(file)?; let lines = text.lines().filter(|l| !l.trim().is_empty());
    if who == "ru" { let h = Maker::new(); for l in lines { h.text(l, false, &mut |p| a.extend(wav::rate(&p, 48000, 16000)))?; a.extend(vec![0.0; 16000 * 4 / 10]); } }
    else if who == "spare" { let m = Mouth::plain_russian()?; for l in lines { a.extend(wav::rate(&m.say(l, 0, 1.0), m.rate, 16000)); } }
    else { let m = Mouth::english()?; for l in lines { a.extend(wav::rate(&m.say(l, who.parse().unwrap_or(16), 1.12), m.rate, 16000)); a.extend(vec![0.0; 3200]); } }
    wav::write(out, &[&a], 16000)?; println!("{:.1} s of sound in {:.1} s, memory {:?}", a.len() as f64 / 16000.0, t.elapsed().as_secs_f64(), crate::child::memory()); Ok(())
}

/// A recording goes in as if it were being said: --lab hear file.wav world|mine speed
fn hear(file: &str, mine: bool, speed: f64) -> Res<()> {
    let (a, r) = wav::read(file)?; let a = wav::rate(&a, r, 16000); let (tx, rx) = crossbeam_channel::unbounded(); let s = Speech::new(mine, tx)?; let n = a.len(); let start = now();
    std::thread::spawn(move || { for c in a.chunks(320) { s.feed(c.to_vec()); std::thread::sleep(std::time::Duration::from_secs_f64(0.02 / speed)); } for _ in 0..100 { s.feed(vec![0.0; 320]); std::thread::sleep(std::time::Duration::from_secs_f64(0.02 / speed)); } std::thread::sleep(std::time::Duration::from_millis(500)); });
    let (mut lag, mut last) = (vec![], String::new());
    for x in rx { match x {
        News::Grow { id, speaker, text, heard } => { lag.push(now() - heard); println!("{:6.2} [{id}] {speaker} +{:.2} {text}", now() - start, now() - heard); last = text; }
        News::Done { id, speaker, text, heard, .. } => { let keep = last.split(' ').zip(text.split(' ')).take_while(|(a, b)| key(a) == key(b)).count(); let g = last.split(' ').count(); println!("{:6.2} [{id}] {speaker} DONE +{:.2} {text}{}", now() - start, now() - heard, if keep < g && !last.is_empty() { format!("   <<< {} words changed", g - keep) } else { String::new() }); last.clear(); }
        News::Same { from, into } => println!("same {from} {into}"), News::Live(_) => {} News::Gone(id) => println!("{:6.2} [{id}] GONE", now() - start),
    } }
    lag.sort_by(f64::total_cmp); println!("{:.1} s; words known after {:.2} s, 90% {:.2} s", n as f64 / 16000.0, lag[lag.len() / 2], lag[lag.len() * 9 / 10]); Ok(())
}

/// The whole way in real time: --lab flow http://127.0.0.1:9101 file.wav world|mine out.wav seconds. Left in the result: the talk, right: the voice.
fn flow(at: &str, file: &str, mine: bool, out: &str, most: f64) -> Res<()> {
    let llm = model(at)?; let (a, r) = wav::read(file)?; let mut a = wav::rate(&a, r, 16000); a.truncate((most * 16000.0) as usize); let long = a.len() as f64 / 16000.0;
    let maker = Arc::new(Maker::new()); let lags: Arc<std::sync::Mutex<Vec<f64>>> = Default::default(); let l = lags.clone(); let zero = Arc::new(std::sync::OnceLock::new()); let z: Arc<std::sync::OnceLock<f64>> = zero.clone();
    let voice = Voice::new(maker.clone(), if mine { Kind::English(Mouth::english()?) } else { Kind::Russian }, move |t| match t { Told::Start(id, t, ago) => { lock(&l).push(ago); println!("{:6.2} [{id}] voice +{ago:.2} {t}", now() - z.get().copied().unwrap_or(0.0)) } Told::Trouble(t) => println!("!! {t}"), Told::Skipped(i) => println!("skipped {i}"), _ => {} });
    if mine { maker.own(&vec![0.01; 12000], 24000, false, &mut |_| {}); } else { voice.turn(true); }
    let (tx, rx) = crossbeam_channel::unbounded(); let s = Speech::new(mine, tx)?; let (show, shown) = crossbeam_channel::unbounded();
    let f = Flow::new(Chain::new(llm, mine), Some(voice.clone()), show, || false); voice.push(0, "", true, 0.0); while !voice.loaded() { std::thread::sleep(std::time::Duration::from_millis(50)) }
    let feed = f.sender(); std::thread::spawn(move || for n in rx { match n { News::Grow { id, speaker, text, heard } => { let _ = feed.send(Job { id, who: format!("Speaker {speaker}"), text, heard, done: false, ready: None, gone: false }); } News::Done { id, speaker, text, heard, .. } => { let _ = feed.send(Job { id, who: format!("Speaker {speaker}"), text, heard, done: true, ready: None, gone: false }); } _ => {} } });
    let start = Instant::now(); let _ = zero.set(now()); let mut rec: Vec<f32> = vec![]; let mut i = 0; let mut b = [0f32; 480]; let tail = 12.0;
    while start.elapsed().as_secs_f64() < long + tail {
        let t = start.elapsed().as_secs_f64(); let due = ((t * 16000.0) as usize).min(a.len() + (tail * 16000.0) as usize); while i + 320 <= due { s.feed(if i + 320 <= a.len() { a[i..i + 320].to_vec() } else { vec![0.0; 320] }); i += 320; }
        while rec.len() < (t * 48000.0) as usize { voice.out.wake_up(); voice.out.read(&mut b); rec.extend_from_slice(&b); }
        for x in shown.try_iter() { if let Show::Text { id, said, done: true, .. } = x { println!("{t:6.2} [{id}] = {said}") } }
        if t > long + 2.0 && voice.behind() == 0.0 { break }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // silence while the person talks: 50 ms windows, holes longer than 0.35 s after the first word
    let quiet: Vec<bool> = rec.chunks(2400).map(|c| c.iter().fold(0f32, |m, x| m.max(x.abs())) < 0.004).collect(); let from = quiet.iter().position(|q| !q).unwrap_or(0); let to = ((long * 20.0) as usize).min(quiet.len()); let mut holes = vec![]; let mut n = 0;
    for q in &quiet[from.min(to)..to] { if *q { n += 1 } else { if n > 7 { holes.push(n as f64 / 20.0) } n = 0 } } holes.sort_by(f64::total_cmp);
    let src = wav::rate(&a, 16000, 48000); wav::write(out, &[&src, &rec], 48000)?; let mut l = lock(&lags).clone(); l.sort_by(f64::total_cmp);
    println!("talk {long:.0} s; first voice at {:.1} s; holes over 0.35 s: {} with {:.1} s in all, longest {:.1} s; words sound after {:.1} s, 90% {:.1} s; pieces {}", from as f64 / 20.0, holes.len(), holes.iter().sum::<f64>(), holes.last().unwrap_or(&0.0), l[l.len() / 2], l[l.len() * 9 / 10], l.len());
    voice.stop(); Ok(())
}

/// Like a program with voice chat: takes the microphone that Windows gives to it, again and again; says which one it is: --lab follow seconds
fn follow(sec: f64) -> Res<()> {
    let t = Instant::now(); let mut was = String::new(); let c = audio::cable().ok_or("no cable")?.mic;
    while t.elapsed().as_secs_f64() < sec { let m = audio::given_mic().unwrap_or("none".into()); let n = if m == c { "virtual".to_string() } else if audio::real_mic().as_ref() == Some(&m) { "real".into() } else { m }; if n != was { println!("{:6.2} {n}", t.elapsed().as_secs_f64()); was = n } std::thread::sleep(std::time::Duration::from_millis(50)) } Ok(())
}
fn devices() {
    let t = Instant::now(); for s in audio::sources("Discord") { println!("{s:?} {:?}", audio::find_root(&s.key)); } println!("{:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    println!("out {:?}\nmic {:?}", audio::main_out(), audio::real_mic()); let c = audio::cable(); println!("cable {}", c.is_some()); if let Some(c) = c { println!("listeners {:?}", audio::listeners(&c.mic)); if let Some(m) = audio::real_mic() { println!("real microphone is used by {:?}; it is the default: {}", audio::listeners(&m), audio::default_is(&m)) } println!("the virtual one is the default: {}", audio::default_is(&c.mic)); }
}

/// The outside AI with phrases that were said wrong or right: --lab ai claude
fn ask_ai(kind: &str) {
    let a = Assist::new(false, |t, bad| println!("{:6.2} {}{t}", now(), if bad { "!! " } else { "" }), || 0.0); if !a.choose(kind, false) { return } let (tx, rx) = crossbeam_channel::unbounded(); let mut n = 0;
    for (src, said) in [("Okay, so the meeting is not on Friday anymore, they moved it to Monday.", "Так, встреча в пятницу, её перенесли на понедельник."), ("She left the company because of him, not me.", "Она ушла из компании из-за него, а не из-за меня."), ("I told him he should not touch the settings before the demo.", "Я сказал ему, что он должен потрогать настройки перед демо."),
        ("We have about forty thousand for this quarter.", "У нас около сорока тысяч на этот квартал."), ("Can you send me the file by five?", "Ты можешь прислать мне файл к пяти?"), ("He's not the one who broke it, it was already broken when he joined.", "Он не тот, кто это сломал, оно уже было сломано, когда он пришёл."), ("And that is why we lost", "")] {
        n += 1; let tx = tx.clone(); let (s, d, t) = (src.to_string(), said.to_string(), now()); a.improve(Phrase { id: n, who: "Speaker 1".into(), src: src.into(), said: said.into(), audio: None, then: Some(Box::new(move |b| { println!("{:5.2} s  {s}\n         было  {d}\n         стало {}", now() - t, b.map_or("-".into(), |b| format!("{}   [{}]", b.text, b.note))); let _ = tx.send(()); })) }); let _ = rx.recv();
    }
}

/// Another program that is talking: plays a recording into the virtual cable, where nobody hears it. --lab play file.wav wait seconds
fn play(file: &str, wait: f64, most: f64) -> Res<()> {
    let c = audio::cable().ok_or("no cable")?; let l = audio::listeners(&c.mic); if !l.is_empty() { return Err(format!("somebody is listening: {l:?}").into()) }
    let (a, r) = wav::read(file)?; let a = wav::rate(&a, r, 48000); let quiet = (wait * 48000.0) as usize; let end = quiet + a.len().min((most * 48000.0) as usize); let mut i = 0;
    audio::play(Some(&c.speaker), 40, &mut |b| { for x in b { *x = if i < quiet || i >= end { 0.0 } else { a[i - quiet] }; i += 1 } i < end + 48000 * 3 }, &|| true)
}

/// Silences of the voice in a recording made with LT_REC: --lab holes file_in.wav
fn holes(f: &str) -> Res<()> {
    let (a, b) = wav::sides(f)?; let on = |v: &[f32], min: f32| -> Vec<f64> { v.chunks(320).enumerate().filter(|(_, c)| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt() > min).map(|(i, _)| i as f64 * 0.02).collect() }; let (t, v) = (on(&a, 0.006), on(&b, 0.004)); if t.is_empty() || v.is_empty() { return Err("nothing".into()) }
    let gaps = |v: &[f64]| -> Vec<(f64, f64)> { v.windows(2).filter(|w| w[1] - w[0] > 0.35).map(|w| (w[0], w[1] - w[0])).collect() }; let (g, h) = (gaps(&v), gaps(&t)); let sum = |g: &[(f64, f64)]| g.iter().map(|x| x.1).sum::<f64>(); let most = |g: &[(f64, f64)]| g.iter().map(|x| x.1).fold(0.0, f64::max);
    println!("talk {:.1}-{:.1} with {} pauses, {:.1} s, longest {:.1}\nvoice {:.1}-{:.1}: first after {:.1} s, ends {:+.1} s; {} pauses, {:.1} s, longest {:.1}", t[0], t[t.len() - 1], h.len(), sum(&h), most(&h), v[0], v[v.len() - 1], v[0] - t[0], v[v.len() - 1] - t[t.len() - 1], g.len(), sum(&g), most(&g));
    println!("{}", g.iter().filter(|x| x.1 > 0.7).map(|x| format!("{:.1}+{:.1}", x.0, x.1)).collect::<Vec<_>>().join("  ")); Ok(())
}

/// A long phrase gets cut in two after the voice has already begun the second part.
fn carry(at: &str) -> Res<()> {
    let l = model(at)?;
    for (mine, all, a, b) in [(false, "But somebody pushed straight to main on Tuesday night and we spent half of", "But somebody pushed straight to main on Tuesday night,", "and we spent half of Wednesday cleaning it up."), (false, "I was going to call you yesterday but my phone died and then", "I was going to call you yesterday, but my phone died,", "and then I just fell asleep on the couch."), (true, "Я хотел тебе вчера позвонить но у меня телефон сел а потом я", "Я хотел тебе вчера позвонить, но у меня телефон сел,", "а потом я просто уснул на диване.")] {
        let mut c = Chain::new(l.clone(), mine); let mut said = vec![]; for _ in 0..2 { c.look(4, "Speaker 1", all, false)?; } said.push(c.take(5.0)); let over = c.passes_on(4, a); if !over { c.look(4, "Speaker 1", a, true)?; said.push(c.take(0.0)); } said.push("||".into());
        let w: Vec<&str> = b.split(' ').collect(); for n in [w.len() / 2, w.len() / 2 + 1] { c.look(5, "Speaker 1", &w[..n].join(" "), false)?; said.push(c.take(1.0)); } c.look(5, "Speaker 1", b, true)?; said.push(c.take(0.0)); println!("{a} {b}\n   passes on: {over}; {}", said.join(" | "));
    }
    Ok(())
}

/// Sometimes the recogniser hears nothing where somebody is talking: how often, and what helps? --lab empty file.wav world|mine
fn empty(f: &str, mine: bool) -> Res<()> {
    let (a, r) = wav::read(f)?; let a = wav::rate(&a, r, 16000); let ear = crate::sherpa::Ear::new(if mine { crate::sherpa::Kind::Mine } else { crate::sherpa::Kind::World })?; let n = |s: f64| (s * 16000.0) as usize; let t0 = Instant::now();
    let words = |x: &[f32], most: f64| -> Vec<String> { ear.hear(x).iter().filter(|t| t.end < most).map(|t| t.s.clone()).collect::<String>().split_whitespace().map(key).filter(|k| !k.is_empty()).collect() }; let hit = |x: &[String], y: &[String]| y.iter().filter(|w| x.contains(w)).count() as f64 / y.len().max(1) as f64;
    type V = (&'static str, fn(&[f32], &[f32], usize) -> Vec<f32>); let pad = |_: ()| (); let _ = pad;
    let tries: Vec<V> = vec![("tail 0.3", |w, _, _| { let mut v = w.to_vec(); v.extend([0.0; 4800]); v }), ("front 0.3", |w, _, _| { let mut v = vec![0.0; 4800]; v.extend(w); v }), ("both", |w, _, _| { let mut v = vec![0.0; 4800]; v.extend(w); v.extend([0.0; 4800]); v }), ("later 0.25", |w, _, _| w[4000..].to_vec()), ("later 0.5", |w, _, _| w[8000..].to_vec()), ("earlier 0.4", |w, a, i| { let b = i.saturating_sub(6400); let mut v = a[b..i].to_vec(); v.extend(w); v }), ("earlier 1.2", |w, a, i| { let b = i.saturating_sub(19200); let mut v = a[b..i].to_vec(); v.extend(w); v }), ("louder x4", |w, _, _| w.iter().map(|s| (s * 4.0).clamp(-1.0, 1.0)).collect()), ("quieter x0.25", |w, _, _| w.iter().map(|s| s * 0.25).collect())];
    let (mut all, mut none, mut good) = (0, 0, 0.0); let mut score = vec![(0, 0.0); tries.len()]; let mut pair = vec![0.0; tries.len() * tries.len()]; let mut at = 2.0;
    while at + 7.0 < a.len() as f64 / 16000.0 && t0.elapsed().as_secs() < 50 {
        let long = [1.2, 1.9, 2.7, 3.6][all % 4]; let i = n(at); let w = &a[i..n(at + long)]; at += 0.53; let truth = words(&a[i..n(at - 0.53 + long + 1.6)], long - 0.25); if truth.len() < 2 { continue } all += 1; let x = words(w, 99.0); if !x.is_empty() { good += hit(&x, &truth); continue } none += 1;
        let h: Vec<f64> = tries.iter().map(|t| { let v = words(&(t.1)(w, &a, i), 99.0); hit(&v, &truth) }).collect(); for (k, h) in h.iter().enumerate() { if *h > 0.0 { score[k].0 += 1 } score[k].1 += h } for i in 0..h.len() { for j in 0..h.len() { pair[i * h.len() + j] += if h[i] > 0.0 { h[i] } else { h[j] } } }
    }
    println!("windows {all}, empty {none} ({:.0}%), right words in the others {:.0}%", none as f64 / all as f64 * 100.0, good / (all - none) as f64 * 100.0); for (k, t) in tries.iter().enumerate() { println!("  {:14} heard in {:3} of {none}, right words {:.0}%", t.0, score[k].0, score[k].1 / none.max(1) as f64 * 100.0) }
    let mut p: Vec<(f64, String)> = (0..pair.len()).map(|i| (pair[i] / none.max(1) as f64 * 100.0, format!("{} then {}", tries[i / tries.len()].0, tries[i % tries.len()].0))).collect(); p.sort_by(|a, b| b.0.total_cmp(&a.0)); for x in &p[..5] { println!("  {:.0}% {}", x.0, x.1) } Ok(())
}

/// The microphones without disturbing anybody: a tone through the virtual one, how loud the real one is (nothing is kept), and Windows is asked to keep the default as it is.
fn mic() -> Res<()> {
    let c = audio::cable().ok_or("no cable")?; let go = |dev: &str| -> Res<(usize, f32)> { let (mut n, mut p) = (0, 0f64); let t = now(); audio::listen(dev, false, &mut |a| { if now() - t > 0.7 { n += a.len(); p += a.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() } }, &mut |_| now() - t < 2.0)?; Ok((n, (p / n.max(1) as f64).sqrt() as f32)) };
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false)); let (s, d) = (stop.clone(), c.speaker.clone()); let mut i = 0f32; let h = std::thread::spawn(move || audio::play(Some(&d), 40, &mut |b| { for x in b { *x = (i * 0.0576).sin() * 0.3; i += 1.0 } true }, &|| !s.load(std::sync::atomic::Ordering::SeqCst)));
    println!("virtual, with a tone (0.21 is right): {:?}", go(&c.mic)?); stop.store(true, std::sync::atomic::Ordering::SeqCst); println!("player: {:?}", h.join().is_ok_and(|r| r.is_ok())); println!("virtual, silent: {:?}", go(&c.mic)?);
    let m = audio::real_mic().ok_or("no microphone")?; println!("real one: {:?}", go(&m)?); if audio::default_is(&m) { println!("switching to the same one: {:?}; still the default: {}", audio::set_mic_all(&m).map_err(|e| e.to_string()), audio::default_is(&m)) }
    println!("whole computer, 2 s:"); let n = Arc::new(std::sync::atomic::AtomicUsize::new(0)); let k = n.clone(); let cap = audio::Capture::start(std::process::id(), true, move |a| { k.fetch_add(a.len(), std::sync::atomic::Ordering::SeqCst); }, |e| println!("{e}"))?; std::thread::sleep(std::time::Duration::from_secs(2)); drop(cap); println!("  {} samples (about 32000 is right)", n.load(std::sync::atomic::Ordering::SeqCst)); Ok(())
}

/// Does only my voice get through? The user talks for 14 s, is silent for 14 s and talks again, and the headphones leak into the microphone all the time: --lab own me.wav others.wav
fn own(me: &str, others: &str) -> Res<()> {
    let load = |f: &str| -> Res<Vec<f32>> { let (a, r) = wav::read(f)?; Ok(wav::rate(&a, r, 16000)) }; let (mut a, b) = (load(me)?, load(others)?); let n = a.len().min(b.len()); a.truncate(n); let leak = 0.05f32;
    let mine: Vec<f32> = (0..n).map(|i| if (14 * 16000..28 * 16000).contains(&i) { 0.0 } else { a[i] * 0.5 }).collect(); let mut mic: Vec<f32> = (0..n).map(|i| mine[i] + if i >= 320 { b[i - 320] * leak } else { 0.0 } + if i >= 1100 { b[i - 1100] * leak * 0.4 } else { 0.0 }).collect(); for (i, x) in mic.iter_mut().enumerate() { *x += ((i as u32).wrapping_mul(2654435761) as f32 / u32::MAX as f32 - 0.5) * 0.001 }
    let dir = std::path::Path::new("lab/look"); wav::write(&dir.join("own_mic.wav").to_string_lossy(), &[&mic], 16000)?; wav::write(&dir.join("own_ref.wav").to_string_lossy(), &[&b[..n]], 16000)?;
    for strength in [1u8, 2] {
        let o = crate::own::Own::new(); o.strength.store(strength, std::sync::atomic::Ordering::Relaxed); o.mic_db(23.0); o.out_db(-6.0); o.reset(); let (mut open, mut all, mut line) = (0, 0, String::new()); let mut part = [[0usize; 2]; 2];
        for i in (0..n / 320).map(|i| i * 320) { if i + 320 >= 640 + 320 { let q = i - 320; o.heard(&b[q - 320..q]) } o.pass(&mic[i..i + 320]); all += 1; let on = o.open(); if on { open += 1 } if all % 10 == 0 { line.push(if on { '#' } else { '.' }) }
            let talking = (mine[i..i + 320].iter().map(|x| x * x).sum::<f32>() / 320.0).sqrt() > 0.01; part[talking as usize][0] += 1; if on { part[talking as usize][1] += 1 } }
        println!("strength {strength}: open {:.0}%; my words get through {:.0}%, the rest {:.0}%\n{line}", open as f64 / all as f64 * 100.0, part[1][1] as f64 / part[1][0] as f64 * 100.0, part[0][1] as f64 / part[0][0] as f64 * 100.0);
    }
    Ok(())
}

/// In which letters is speech written when only a little of it has been heard? --lab script file [from]
fn script(f: &str, from: f64) -> Res<()> {
    let (a, r) = wav::read(f)?; let a = wav::rate(&a, r, 16000); let ear = crate::sherpa::Ear::new(crate::sherpa::Kind::World)?; let n = |s: f64| (s * 16000.0) as usize; let t0 = Instant::now();
    let (mut at, mut k) = (from, 0); let long = [0.7, 1.0, 1.5, 2.2, 3.2]; let mut c = [[0; 5]; 5]; let mut odd = vec![];
    while at + 3.3 < a.len() as f64 / 16000.0 && t0.elapsed().as_secs() < 45 {
        let l = long[k % 5]; let w = &a[n(at)..n(at + l)]; at += 0.37; let rms = (w.iter().map(|x| x * x).sum::<f32>() / w.len() as f32).sqrt(); if rms < 0.004 { continue }
        let t: String = ear.hear(w).iter().map(|t| t.s.clone()).collect::<String>().trim().into(); let words: Vec<bool> = t.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).map(|w| w.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c))).collect(); let ru = words.iter().filter(|x| **x).count();
        let q = if words.is_empty() { 0 } else if ru == words.len() { 1 } else if ru == 0 { 2 } else if ru * 2 >= words.len() { 3 } else { 4 }; c[k % 5][q] += 1; if q > 2 || q == 1 && f.contains("en") || q == 2 { odd.push((q, l, t)) } k += 1;
    }
    println!("{f}\nlength   nothing  russian  latin  mostly russian  mostly latin"); for i in 0..5 { println!("{:4.1} s  {:7}  {:7}  {:5}  {:14}  {:12}", long[i], c[i][0], c[i][1], c[i][2], c[i][3], c[i][4]) }
    let step = (odd.len() / 24).max(1); for o in odd.iter().step_by(step).take(30) { println!("   {} {:.1}: {}", ["", "R", "L", "Rl", "Lr"][o.0], o.1, o.2) } Ok(())
}

/// Every line as the clean voice and as the user's own, with the time each step takes: --lab voice file folder
fn voice_steps(file: &str, to: &str) -> Res<()> {
    let m = Maker::new(); let t = Instant::now(); m.warm()?; println!("ready in {:.2} s, memory {:?}", t.elapsed().as_secs_f64(), crate::child::memory()); let (mut i, mut all, mut sound) = (0, vec![], 0.0);
    for l in std::fs::read_to_string(file)?.lines().filter(|l| !l.trim().is_empty()) { for (p, _) in m.look(l.trim())? {
        let t = Instant::now(); let (a, b) = m.steps(&p)?; all.push(t.elapsed().as_secs_f64() * 1000.0); sound += a.len() as f64 / 48000.0;
        if !to.is_empty() { for (n, x) in [("plain", &a), ("own", &b)] { std::fs::write(format!("{to}/{i:03}_{n}.f32"), x.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?; } } i += 1;
    } }
    let mean = all.iter().sum::<f64>() / all.len() as f64; all.sort_by(f64::total_cmp); println!("{i} pieces, {sound:.0} s of sound; one piece {mean:.0} ms, longest {:.0} ms; memory {:?}", all.last().unwrap_or(&0.0), crate::child::memory()); crate::child::trim_self(); println!("after rest {:?}", crate::child::memory()); Ok(())
}

/// What is heard in every sound file of a folder: --lab ears world|second|mine folder ending
fn ears(kind: &str, dir: &str, end: &str) -> Res<()> {
    use crate::sherpa::*; let t = Instant::now(); let e = Ear::new(match kind { "mine" => Kind::Mine, "second" => Kind::Second, _ => Kind::World })?; eprintln!("ready in {:.1} s, memory {:?}", t.elapsed().as_secs_f64(), crate::child::memory());
    let mut f: Vec<_> = std::fs::read_dir(dir)?.flatten().map(|f| f.path()).filter(|p| p.to_string_lossy().ends_with(end)).collect(); f.sort(); let (mut n, mut took) = (0.0, 0.0);
    for p in f { let a: Vec<f32> = if end.ends_with("wav") { let (a, r) = wav::read(&p.to_string_lossy())?; wav::rate(&a, r, 16000) } else { wav::rate(&std::fs::read(&p)?.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>(), 48000, 16000) };
        for c in a.chunks(16000 * 12) { let t = Instant::now(); let s = e.text(c); took += t.elapsed().as_secs_f64(); n += c.len() as f64 / 16000.0; println!("{}\t{s}", p.file_stem().unwrap_or_default().to_string_lossy()); } }
    eprintln!("{n:.0} s of sound in {took:.1} s; memory {:?}", crate::child::memory()); crate::child::trim_self(); eprintln!("after rest {:?}", crate::child::memory());
    let w = vec![0.01; 16000 * 3]; for i in 0..4 { let t = Instant::now(); e.text(&w); eprintln!("three seconds of sound, time {}: {:.0} ms", i + 1, t.elapsed().as_secs_f64() * 1000.0) } Ok(())
}

/// Everything the program does at once, but without a window, the translation model and the net: --lab all en.wav ru.wav seconds
fn all(en: &str, ru: &str, long: f64) -> Res<()> {
    use crate::sherpa::*; let mem = |w: &str| println!("{:5.1} {w:28} in memory {:4}, most {:4}, reserved {:4} MB", now(), crate::child::memory().0, crate::child::memory().1, crate::child::memory().2); mem("start");
    let (t1, r1) = crossbeam_channel::unbounded(); let (t2, r2) = crossbeam_channel::unbounded(); let a = Speech::new(false, t1)?; mem("their speech"); let b = Speech::new(true, t2)?; mem("my speech"); let c = Ear::new(Kind::Second)?; mem("second opinion"); let m = Mouth::english()?; mem("English voice"); let k = Maker::new(); k.warm()?; mem("own voice"); crate::child::trim_self(); mem("after loading");
    let end = now() + long; let load = |f: &str| -> Res<Vec<f32>> { let (a, r) = wav::read(f)?; Ok(wav::rate(&a, r, 16000)) }; let (x, y) = (load(en)?, load(ru)?); let slow = std::sync::Mutex::new((vec![], vec![]));
    std::thread::scope(|s| {
        for (e, w) in [(&a, &x), (&b, &y)] { s.spawn(move || for c in w.chunks(320).cycle() { if now() > end { break } e.feed(c.to_vec()); std::thread::sleep(std::time::Duration::from_millis(20)); }); }
        s.spawn(|| for w in x.chunks(16000 * 9).cycle() { if now() > end { break } c.text(w); std::thread::sleep(std::time::Duration::from_secs(5)); });
        s.spawn(|| for t in ["Сегодня мы закрыли больше половины задач, и это хорошая новость.", "Мне пришлось писать это заново, потому что старый код был полным бардаком.", "Да, понял."].iter().cycle() { if now() > end { break } let t0 = now(); let _ = k.text(t, false, &mut |_| {}); lock(&slow).0.push(now() - t0); std::thread::sleep(std::time::Duration::from_secs(3)); });
        s.spawn(|| for t in ["I am a level artist and I work in Unreal Engine.", "We finished the big map yesterday, and tomorrow I will fix the lights."].iter().cycle() { if now() > end { break } let t0 = now(); let p = m.say(t, 16, 1.05); k.own(&p, m.rate, false, &mut |_| {}); lock(&slow).1.push(now() - t0); std::thread::sleep(std::time::Duration::from_secs(4)); });
        while now() < end { std::thread::sleep(std::time::Duration::from_secs(6)); mem("everybody talks"); }
    });
    let n = |r: &crossbeam_channel::Receiver<News>| r.try_iter().filter(|n| matches!(n, News::Done { .. })).count(); println!("phrases heard: {} and {}", n(&r1), n(&r2)); let g = lock(&slow); for (w, v) in [("Russian voice", &g.0), ("English voice", &g.1)] { println!("{w}: {} times, {:.0} ms on average, {:.0} at most", v.len(), v.iter().sum::<f64>() / v.len() as f64 * 1000.0, v.iter().fold(0.0f64, |a, &b| a.max(b)) * 1000.0) }
    crate::child::trim_self(); std::thread::sleep(std::time::Duration::from_secs(2)); mem("after rest"); Ok(())
}
