//! The window: shows what the engine tells and passes on what the person presses. All of it lives on the window's own thread.
use crate::{audio, brains, clock::*, engine::*, settings::*, util::*, words::*};
use slint::{Color, ComponentHandle, Model, ModelRc, VecModel, winit_030::{WinitWindowAccessor, winit}};
use std::{cell::RefCell, collections::{HashMap, VecDeque}, path::PathBuf, rc::Rc, sync::{Arc, Mutex}, time::Duration};
slint::include_modules!();

const COLORS: [u32; 8] = [0x64D2FF, 0xFF9F0A, 0x30D158, 0xFF85A1, 0xDA8FFF, 0xFF6961, 0x66D4CF, 0xFFD60A];
const VOLUME: [f64; 3] = [0.35, 0.65, 1.0]; const LETTERS: [f64; 3] = [15.0, 18.0, 22.0]; const BACK: [f64; 3] = [1.0, 0.8, 0.55]; const SHOWN: usize = 300;
const TALK_HINT: &str = "Ты говоришь по-русски, а в программе, выбранной сверху, слышат английский";
fn color(c: u32) -> Color { Color::from_argb_encoded(0xFF00_0000 | c) }
fn near(all: [f64; 3], v: f64) -> i32 { (0..3).min_by(|a, b| (all[*a] - v).abs().total_cmp(&(all[*b] - v).abs())).unwrap() as i32 }

/// One phrase of the talk.
#[derive(Default)] struct Line { id: i64, mine: bool, speaker: i32, at: When, t: f64, said: String, next: String, note: String, src: String, by: String, strong: bool, run: u32, glow: bool }

const WARMING: &str = "Можно начинать, голос ещё загружается…";
const PREPARE: &str = "Готовлю голос…";
struct State {
    w: App, e: Arc<Engine>, s: Settings, talk: Vec<Line>, at: HashMap<(bool, i64), usize>, gone: usize, rows: Rc<VecModel<Row>>, names: HashMap<i32, String>, sources: Vec<audio::Source>,
    unsaved: bool, file: Option<PathBuf>, after: Option<fn()>, choice: u64, ai_done: u32, ai_told: bool, ai_note: String, before: String, ready: bool, closing: bool,
}
thread_local!(static ST: RefCell<Option<State>> = const { RefCell::new(None) });
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> { ST.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f))) }
/// From any thread to the window.
fn ui(f: impl FnOnce(&mut State) + Send + 'static) { let _ = slint::invoke_from_event_loop(move || { with(f); }); }
fn back(f: impl FnOnce() + Send + 'static) { std::thread::spawn(f); }

static EVENTS: Mutex<VecDeque<Ev>> = Mutex::new(VecDeque::new());
/// Everything that came together is shown together: the window is drawn once.
fn told(e: Ev) { let mut g = lock(&EVENTS); g.push_back(e); if g.len() == 1 { drop(g); ui(|s| { let all = std::mem::take(&mut *lock(&EVENTS)); for e in all { s.on(e) } }); } }

impl State {
    // ---- the talk ----
    fn label(&self, l: &Line) -> String { if l.mine { "Я".into() } else if l.speaker == 0 { "Кто-то".into() } else { self.names.get(&l.speaker).cloned().unwrap_or(format!("Голос {}", l.speaker)) } }
    fn row(&self, i: usize) -> Row {
        let l = &self.talk[i]; let empty = l.said.is_empty() && l.next.is_empty(); let lang = language(&l.src); let gap = if i == self.gone { 0.0 } else if l.run == 0 { 14.0 } else { 4.0 };
        let c = if l.mine { color(COLORS[7]) } else if l.speaker == 0 { color(0x808080) } else { color(COLORS[(l.speaker as usize - 1) % 8]) };
        let base = Row { id: l.id as i32, mine: l.mine, speaker: if l.mine { -1 } else { l.speaker }, who: self.label(l).into(), color: c, time: if l.mine || lang.is_empty() { l.at.time() } else { format!("{}  {lang}", l.at.time()) }.into(), head: l.run == 0, gap, note: l.note.as_str().into(), by: l.by.as_str().into(), strong: l.strong, glow: l.glow, ..Default::default() };
        if l.mine { Row { said: l.src.as_str().into(), src: if empty { "…".into() } else { format!("{}{}", l.said, l.next).into() }, show_src: true, ..base } }
        else { Row { said: if empty { "…".into() } else { l.said.trim_start().into() }, next: if empty { "".into() } else { l.next.as_str().into() }, waiting: empty, src: l.src.as_str().into(), show_src: self.s.show_english && l.src != l.said, ..base } }
    }
    fn fresh(&self, i: usize) { if i >= self.gone && i < self.talk.len() { self.rows.set_row_data(i - self.gone, self.row(i)) } }
    fn all_fresh(&self) { for i in self.gone..self.talk.len() { self.fresh(i) } }
    /// One person goes on talking: keep the phrases separate, but do not repeat the name every time.
    fn group(&mut self, i: usize) { let r = match i.checked_sub(1).map(|p| &self.talk[p]) { Some(p) if p.mine == self.talk[i].mine && p.speaker == self.talk[i].speaker && (p.speaker != 0 || p.mine) && p.run < 6 && self.talk[i].t - p.t < 12.0 => p.run + 1, _ => 0 }; self.talk[i].run = r }

    fn line(&mut self, mine: bool, id: i64) -> Option<usize> { self.at.get(&(mine, id)).copied() }
    /// The phrase with this number; begins it if it is new.
    fn begin(&mut self, mine: bool, id: i64, speaker: i32, src: String) -> usize {
        self.changed();
        if let Some(i) = self.line(mine, id) { self.talk[i].src = src; if self.talk[i].speaker != speaker { self.talk[i].speaker = speaker; self.group(i); if i + 1 < self.talk.len() { self.group(i + 1); self.fresh(i + 1) } } self.fresh(i); return i }
        let i = self.talk.len(); self.at.insert((mine, id), i); self.talk.push(Line { id, mine, speaker, at: local(), t: now(), src, by: if mine { "перевожу…" } else { "" }.into(), ..Default::default() }); self.group(i); self.rows.push(self.row(i));
        if self.rows.row_count() > SHOWN { self.rows.remove(0); self.gone += 1; self.w.set_naming(-1); self.fresh(self.gone) } i
    }
    fn edit(&mut self, mine: bool, id: i64, f: impl FnOnce(&mut Line)) { if let Some(i) = self.line(mine, id) { f(&mut self.talk[i]); self.changed(); self.fresh(i) } }
    fn changed(&mut self) { if !self.unsaved || !self.w.get_can_save() { self.unsaved = true; self.w.set_can_save(true) } }
    fn note(&self, t: impl AsRef<str>, bad: bool) { self.w.set_status(t.as_ref().into()); self.w.set_trouble(bad) }
    /// A short yellow glow: the text has just been replaced with the AI's.
    fn glow(&mut self, id: i64) { self.edit(false, id, |l| l.glow = true); slint::Timer::single_shot(Duration::from_millis(80), move || { with(|s| s.edit(false, id, |l| l.glow = false)); }); }
    fn drop_line(&mut self, mine: bool, id: i64) { if let Some(i) = self.line(mine, id) && i >= self.gone { self.talk.remove(i); self.at.remove(&(mine, id)); for v in self.at.values_mut() { if *v > i { *v -= 1 } } self.rows.remove(i - self.gone); if i < self.talk.len() { self.group(i); self.fresh(i) } } }

    fn on(&mut self, e: Ev) {
        match e {
            Ev::Status(t, bad) => {
                if t.starts_with("Слушаю") && !self.w.get_list_open() && self.w.get_source_title().ends_with("(не запущен)") { self.fill() }
                if bad || self.ai_note.is_empty() { self.note(t, bad) } // trouble with the AI stays visible
            }
            Ev::VoiceReady => { if self.before == WARMING { self.before = "Готово, можно начинать".into() } if self.w.get_status() == WARMING { self.note("Готово, можно начинать", false) } }
            Ev::Sample => if self.w.get_status() == PREPARE { let t = self.before.clone(); self.note(t, false) },
            Ev::Src { id, speaker, text } => { self.begin(false, id, speaker, text); }
            Ev::Text { id, said, next, done } => self.edit(false, id, |l| { l.said = said; l.next = next; if done && l.by == "говорит…" { l.by.clear() } else if !done { l.by = "говорит…".into() } }),
            Ev::By { id, who, sure } => { if sure && !who.is_empty() { self.ai_done += 1; if !self.ai_told { self.ai_look(None) } } self.edit(false, id, |l| { if l.strong { return } l.strong = sure && !who.is_empty(); l.by = if who.is_empty() { "компьютер".into() } else if sure { format!("✓ {who}") } else { format!("{who} уточняет…") } }) }
            Ev::Better { id, text, note, who } => { let same = self.line(false, id).is_some_and(|i| self.talk[i].said.trim() == text); self.edit(false, id, |l| { l.said = text; l.note = note; l.by = format!("✓ {who}"); l.strong = true }); if !same { self.glow(id) } self.ai_done += 1; if !self.ai_told { self.ai_look(None) } }
            Ev::Note(id, n) => self.edit(false, id, |l| l.note = n), Ev::Drop(id) => self.drop_line(false, id), Ev::Same(a, b) => self.relabel(a, b),
            Ev::Ai(t, bad) => { self.ai_note = if bad { t.clone() } else { String::new() }; self.ai_told = bad || t.starts_with("Лимит"); self.ai_look(Some(t)) }
            Ev::MineState(t, bad) => { if bad { self.w.set_talk(false); self.w.set_my_live("".into()); self.note(&t, true) } self.w.set_talk_hint(if bad { TALK_HINT.into() } else { t.into() }) }
            Ev::MineLive(t) => if self.w.get_talk() { self.w.set_my_live(if self.talk.last().is_some_and(|l| l.mine && l.by == "перевожу…" && !l.src.is_empty()) { "".into() } else { live_until(t.is_empty()); t.into() }) },
            Ev::MineSrc { id, text } => { self.begin(true, id, -1, text); self.w.set_my_live("".into()) }
            Ev::MineText { id, said, next, done } => self.edit(true, id, |l| { l.said = said; l.next = next; if done && l.by == "перевожу…" { l.by = "озвучиваю…".into() } }),
            Ev::MineSpoken(id, all) => self.edit(true, id, |l| { l.by = if all { "✓ сказано" } else { "звучит…" }.into(); l.strong = all }), Ev::MineNote(id, n) => self.edit(true, id, |l| l.note = n), Ev::MineDrop(id) => { self.drop_line(true, id); self.w.set_my_live("".into()) }
        }
    }

    fn relabel(&mut self, from: i32, into: i32) {
        if from != into { if let Some(n) = self.names.remove(&from) { self.names.entry(into).or_insert(n); } self.e.set_names(self.names.clone()) } if !self.talk.is_empty() { self.changed() }
        for l in &mut self.talk { if l.speaker == from && !l.mine { l.speaker = into } } self.all_fresh();
    }
    fn named(&mut self, name: &str) {
        let i = self.w.get_naming(); self.w.set_naming(-1); let name = name.trim(); if i < 0 || name.is_empty() { return } let Some(l) = self.talk.get(self.gone + i as usize) else { return }; let sp = l.speaker; if sp <= 0 { return }
        if let Some(o) = self.names.iter().find(|(k, v)| **k != sp && v.to_lowercase() == name.to_lowercase()).map(|x| *x.0) { if let Some(s) = self.e.speech() && let Some(x) = &s.s.speakers { x.merge(sp, o) } self.relabel(sp, o) } else { self.names.insert(sp, name.into()); self.e.set_names(self.names.clone()); self.relabel(sp, sp) }
    }
    fn clear(&mut self) { self.talk.clear(); self.at.clear(); self.gone = 0; self.rows.set_vec(vec![]); self.names.clear(); self.file = None; self.unsaved = false; self.w.set_can_save(false); let e = self.e.clone(); back(move || e.clear()); }

    // ---- the talk as a text file ----
    fn dir() -> PathBuf { var("LT_LOOK").map(PathBuf::from).unwrap_or_else(|| ROOT.join("Разговоры")) }
    /// One file for one talk: saving again adds what was said since.
    fn save(&mut self) -> bool {
        let r = (|| -> Res<PathBuf> {
            let (a, b) = (self.talk.first().ok_or("нечего сохранять")?.at, self.talk.last().unwrap().at); let from = self.w.get_source_title().replace(" (не запущен)", ""); let mut t = format!("\u{feff}Разговор {}, {}–{}\r\nОткуда: {from}\r\n\r\n", a.day_name(), a.short(), b.short());
            for l in &self.talk {
                let (one, two) = if l.mine { (l.src.trim(), l.said.trim()) } else if l.said.trim().is_empty() { (l.src.trim(), "") } else { (l.said.trim(), l.src.trim()) }; if one.is_empty() { continue }
                t += &format!("[{}] {}: {one}{}\r\n", l.at.time(), self.label(l), if l.note.is_empty() { String::new() } else { format!(" ({})", l.note) }); if !two.is_empty() && two != one { t += &format!("           {two}\r\n") } t += "\r\n";
            }
            let f = match &self.file { Some(f) => f.clone(), None => { let d = Self::dir(); std::fs::create_dir_all(&d)?; let n = format!("{} {}", a.file(), from.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "")); let n = n.trim(); let mut f = d.join(format!("{n}.txt")); let mut i = 2; while f.exists() { f = d.join(format!("{n} ({i}).txt")); i += 1 } f } };
            std::fs::write(&f, t)?; Ok(f)
        })();
        match r { Ok(f) => { self.note(format!("Сохранено: {}", f.file_name().unwrap_or_default().to_string_lossy()), false); self.file = Some(f); self.unsaved = false; true } Err(e) => { log(format!("save: {e}")); self.note(format!("Не получилось сохранить: {e}"), true); false } }
    }
    fn ask(&mut self, after: fn()) { self.after = Some(after); self.w.set_asking(true) }

    // ---- the outside AI: who translates is always visible ----
    fn ai_look(&self, text: Option<String>) {
        let on = !self.e.ai.kind().is_empty(); let wait = self.e.ai.connecting() && !on; let n = self.ai_done;
        let text = match text { Some(t) if !(on && t.contains("подключён")) => t, _ => if n == 0 { format!("{} на связи, жду первую фразу", self.e.ai.name()) } else { format!("{} на связи, проверил {n} {}", self.e.ai.name(), phrases(n)) } };
        self.w.set_ai_line(if !self.ai_note.is_empty() { self.ai_note.as_str().into() } else if !on && !wait { if self.s.online { "Выбери нейросеть, без неё переводить некому" } else { "Перевожу сам, без интернета" }.into() } else { text.into() });
        self.w.set_ai_look(if !self.ai_note.is_empty() { 3 } else if on { 2 } else if wait { 1 } else if self.s.online { 3 } else { 0 })
    }
    fn use_ai(&mut self, kind: &str, ask: bool) {
        self.choice += 1; let mine = self.choice; self.w.set_ai(kind.into()); self.ai_note.clear(); self.ai_done = 0; self.ai_told = false; self.w.set_need_key(false); let (e, k) = (self.e.clone(), kind.to_string());
        if kind == "gemini" && !brains::has_key() { back(move || { e.ai.choose("", false); }); if ask { self.w.set_need_key(true); self.note("Для Gemini нужен ключ", false) } else { self.w.set_ai("".into()) } return }
        self.w.set_ai_look(if kind.is_empty() { 0 } else { 1 });
        back(move || {
            let ok = e.ai.choose(&k, ask); let e2 = e.clone(); let k2 = k.clone();
            ui(move |s| { if s.choice != mine { return } if !ok { s.w.set_ai("".into()); if k == "gemini" && !brains::has_key() { s.w.set_ai("gemini".into()); s.w.set_need_key(true) } } s.s.ai = if ok { k } else { String::new() }; s.s.save(); if ok { s.ai_look(None) } });
            if e2.mine.on() { e2.mine.ai.choose(if ok { &k2 } else { "" }, false); } // the same one translates me
        });
    }

    // ---- choices ----
    fn fill(&mut self) {
        let keep = self.s.source.clone(); self.sources = std::thread::spawn(move || audio::sources(&keep)).join().unwrap_or_default(); let now = self.sources.iter().position(|x| x.key.eq_ignore_ascii_case(&self.s.source)).unwrap_or(0);
        self.w.set_sources(ModelRc::new(VecModel::from(self.sources.iter().enumerate().map(|(i, x)| Item { title: x.title.as_str().into(), picked: i == now }).collect::<Vec<_>>()))); if let Some(x) = self.sources.get(now) { self.w.set_source_title(x.title.as_str().into()) }
    }
    fn source(&self) -> Option<audio::Source> { self.sources.iter().find(|x| x.key.eq_ignore_ascii_case(&self.s.source)).or(self.sources.first()).cloned() }
    fn hint(&self) { self.w.set_empty(if self.w.get_running() { "Слушаю. Английскую и французскую речь переведу сразу, русскую пропускаю." } else { "Выбери, кого слушать, и нажми «Начать». Перевод появится здесь." }.into()) }
    fn toggle(&mut self) {
        let Some(src) = self.source().filter(|_| self.ready) else { return }; let on = !self.w.get_running(); self.w.set_running(on); self.hint(); let e = self.e.clone();
        if on { back(move || e.listen(src)) } else { back(move || { e.stop(); ui(|s| s.note("Остановлено", false)) }) }
    }
    fn take(&mut self) {
        let (w, s) = (&self.w, &mut self.s); s.speak = w.get_speak(); s.on_the_fly = w.get_fly(); let online = s.online != w.get_online(); s.online = w.get_online(); s.show_english = w.get_show_src(); s.top_most = w.get_pin(); s.topic = w.get_topic().into();
        if near(VOLUME, s.volume) != w.get_volume() { s.volume = VOLUME[w.get_volume() as usize] } if near(LETTERS, s.font_size) != w.get_letters() { s.font_size = LETTERS[w.get_letters() as usize] } if near(BACK, s.opacity) != w.get_back() { s.opacity = BACK[w.get_back() as usize] } s.mic_filter = w.get_filter() as f64;
        self.apply(); self.s.save(); if online { self.ai_look(None) }
    }
    fn apply(&self) {
        let (w, s, e) = (&self.w, &self.s, &self.e); w.set_glass(s.opacity as f32); w.set_size(s.font_size as f32); self.all_fresh(); e.voice.out.volume(s.volume as f32); if self.ready { e.voice.turn(s.speak) }
        e.fly.store(s.on_the_fly, std::sync::atomic::Ordering::Relaxed); e.set_only(s.online); e.mine.aim(&s.source); if e.topic() != s.topic { e.set_topic(&s.topic) } e.mine.own.strength.store(s.mic_filter as u8, std::sync::atomic::Ordering::Relaxed);
    }
    fn talk(&mut self) {
        let on = !self.w.get_talk(); self.w.set_talk(on); let e = self.e.clone(); if !on { self.w.set_talk_hint(TALK_HINT.into()); self.w.set_my_live("".into()); return back(move || e.mine.turn_off()) }
        self.w.set_talk_hint("Готовлю английский голос…".into()); back(move || if let Err(x) = e.mine.turn_on() { log(format!("my microphone: {x}")); let t = x.to_string(); ui(move |s| { s.w.set_talk(false); s.w.set_talk_hint(TALK_HINT.into()); s.note(t, true) }) });
    }
}
/// The words being said now change all the time; if they stand still for seconds, nothing more is coming, and they must not stay under the talk.
fn live_until(empty: bool) {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed}; static N: AtomicU32 = AtomicU32::new(0); let n = N.fetch_add(1, Relaxed) + 1; if empty { return }
    slint::Timer::single_shot(Duration::from_secs(4), move || if N.load(Relaxed) == n { with(|s| s.w.set_my_live("".into())); });
}
fn phrases(n: u32) -> &'static str { match (n % 100, n % 10) { (11..=14, _) => "фраз", (_, 1) => "фразу", (_, 2..=4) => "фразы", _ => "фраз" } }

/// True: may be closed.
fn close() -> bool {
    if with(|s| { if s.unsaved && !s.closing { s.w.window().set_minimized(false); s.ask(|| { close(); }); return true } s.closing }).unwrap_or(true) { return false }
    with(|s| { s.closing = true; let w = s.w.window(); if !w.is_minimized() { let k = w.scale_factor(); let (p, z) = (w.position().to_logical(k), w.size().to_logical(k)); s.s.left = Some(p.x as f64); s.s.top = Some(p.y as f64); s.s.width = z.width as f64; s.s.height = z.height as f64; } s.s.save(); let _ = s.w.hide(); let e = s.e.clone(); back(move || { e.close(); let _ = slint::quit_event_loop(); }) }); true
}

pub fn run() -> Res<()> {
    let w = App::new()?; let e = Engine::new(told); let s = Settings::load(); let rows = Rc::new(VecModel::default()); w.set_rows(ModelRc::from(rows.clone())); place(&w, &s);
    w.set_speak(s.speak); w.set_fly(s.on_the_fly); w.set_online(s.online); w.set_show_src(s.show_english); w.set_pin(s.top_most); w.set_topic(s.topic.as_str().into()); w.set_volume(near(VOLUME, s.volume)); w.set_letters(near(LETTERS, s.font_size)); w.set_back(near(BACK, s.opacity)); w.set_filter(s.mic_filter as i32); w.set_talk_hint(TALK_HINT.into());
    w.on_run(|| { with(State::toggle); }); w.on_open_list(|| { with(|s| { s.fill(); s.w.set_list_open(true) }); }); w.on_changed_setting(|| { with(State::take); }); w.on_choose_ai(|k| { with(|s| if s.w.get_ai() != k || k.is_empty() { s.use_ai(&k, true) }); }); w.on_toggle_talk(|| { with(State::talk); });
    w.on_pick(|i| { with(|s| if let Some(x) = s.sources.get(i as usize).cloned() { s.s.source = x.key.clone(); s.s.save(); s.e.mine.aim(&x.key); s.w.set_source_title(x.title.as_str().into()); if s.w.get_running() { let e = s.e.clone(); back(move || e.listen(x)) } }); });
    w.on_forget_ai(|k| { with(|s| { s.choice += 1; s.w.set_ai("".into()); s.w.set_need_key(false); s.s.ai.clear(); s.s.save(); let e = s.e.clone(); back(move || e.ai.forget(&k)) }); });
    w.on_key_page(|| if let Err(e) = brains::open_page(brains::KEY_PAGE) { with(|s| s.note(e.to_string(), true)); }); w.on_key_ok(|k| { with(|s| if k.trim().len() < 20 { s.note("Вставь ключ целиком", false) } else { match brains::save_key(&k) { Ok(()) => s.use_ai("gemini", true), Err(e) => s.note(e.to_string(), true) } }); });
    w.on_save(|| { with(State::save); }); w.on_folder(|| { let d = State::dir(); let _ = std::fs::create_dir_all(&d); if let Err(e) = brains::show(&d.to_string_lossy()) { with(|s| s.note(e.to_string(), true)); } });
    w.on_try_voice(|| { with(|s| if s.ready { let t = s.w.get_status(); if t != PREPARE { s.before = t.into() } s.note(PREPARE, false); s.e.voice.silence(); s.e.voice.push(-1, "Привет! Вот так я буду озвучивать перевод. Встречаемся в 16:30, ссылку скину в Discord.", true, now()) }); });
    w.on_clear(|| { with(|s| { s.w.set_settings(false); if s.unsaved { s.ask(|| { with(State::clear); }) } else { s.clear() } }); });
    w.on_ask_save(|| { let f = with(|s| { s.w.set_asking(false); if s.save() { s.after.take() } else { None } }).flatten(); if let Some(f) = f { f() } }); w.on_ask_drop(|| { let f = with(|s| { s.w.set_asking(false); s.unsaved = false; s.after.take() }).flatten(); if let Some(f) = f { f() } });
    w.on_minimize(|| { with(|s| s.w.window().set_minimized(true)); }); w.on_close(|| { close(); }); w.window().on_close_requested(|| { close(); slint::CloseRequestResponse::KeepWindowShown });
    w.on_rename(|i| { with(|s| if let Some(l) = s.talk.get(s.gone + i as usize) && l.speaker > 0 { s.w.set_old_name(s.names.get(&l.speaker).cloned().unwrap_or_default().into()); s.w.set_naming(i) }); }); w.on_named(|t| { with(|s| s.named(&t)); });
    w.on_copy(|i| { with(|s| if let Some(l) = s.talk.get(s.gone + i as usize) { let t = if l.mine { format!("Я: {}\n{}", l.src, l.said) } else { format!("{}: {}\n{}", s.label(l), l.said, l.src) }; copy(&t) }); });
    let ai = !s.ai.is_empty() && (s.ai != "gemini" || brains::has_key()); e.set_topic(&s.topic); w.show()?; end_of_windows(&w);
    ST.with(|st| *st.borrow_mut() = Some(State { w, e: e.clone(), s, talk: vec![], at: HashMap::new(), gone: 0, rows, names: HashMap::new(), sources: vec![], unsaved: false, file: None, after: None, choice: 0, ai_done: 0, ai_told: false, ai_note: String::new(), before: String::new(), ready: false, closing: false }));
    with(|s| { s.fill(); s.hint(); s.apply() });
    if let Some(d) = var("LT_LOOK") { look(d.into()) } else {
        back(move || { let r = e.load(ai).map_err(|x| x.to_string()); let why = if r.is_err() { e.llm.trouble() } else { String::new() }; ui(move |s| match r {
            Ok(()) => { s.ready = true; s.w.set_ready(true); s.w.set_talk_ready(true); s.w.set_ai_ready(true); s.apply(); s.note(if s.e.voice.on() && !s.e.voice.loaded() { WARMING } else { "Готово, можно начинать" }, false); if !s.s.ai.is_empty() { let k = s.s.ai.clone(); s.use_ai(&k, false) } else if s.s.online { s.ai_look(None) } if let Some(x) = var("LT_SHOT") { shot(s, x) } }
            Err(x) => { log(format!("{x}\n{why}")); s.note(x, true) }
        }) });
    }
    slint::run_event_loop_until_quit()?; ST.with(|s| s.borrow_mut().take()); Ok(())
}

/// Where the window was the last time, if that place still exists; otherwise the middle of the screen.
fn place(w: &App, s: &Settings) {
    #[link(name = "user32")] unsafe extern "system" { fn GetSystemMetrics(i: i32) -> i32; fn GetDpiForSystem() -> u32; } let m = |i| unsafe { GetSystemMetrics(i) } as f64; let k = unsafe { GetDpiForSystem() } as f64 / 96.0; let (x0, y0, x1, y1) = (m(76) / k, m(77) / k, (m(76) + m(78)) / k - 80.0, (m(77) + m(79)) / k - 80.0);
    let (x, y) = match (s.left, s.top) { (Some(x), Some(y)) if var("LT_SHOT").is_some() => (x, y), (Some(x), Some(y)) if x >= x0 && x < x1 && y >= y0 && y < y1 => (x, y), _ => ((m(0) / k - s.width) / 2.0, (m(1) / k - s.height) / 2.0) };
    w.window().set_size(slint::LogicalSize::new(s.width.max(400.0) as f32, s.height.max(300.0) as f32)); w.window().set_position(slint::LogicalPosition::new(x as f32, y as f32));
}
/// Windows is turning off: no time to ask, save the talk.
fn end_of_windows(w: &App) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle}; type P = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;
    #[link(name = "comctl32")] unsafe extern "system" { fn SetWindowSubclass(h: isize, p: P, id: usize, d: usize) -> i32; fn DefSubclassProc(h: isize, m: u32, w: usize, l: isize) -> isize; }
    unsafe extern "system" fn hear(h: isize, m: u32, w: usize, l: isize, _: usize, _: usize) -> isize { if m == 0x16 && w != 0 { audio::restore_mic_apart(); with(|s| { if s.unsaved { s.save(); } s.s.save() }); } unsafe { DefSubclassProc(h, m, w, l) } }
    slint::Timer::single_shot(Duration::from_millis(300), { let w = w.as_weak(); move || if let Some(w) = w.upgrade() { w.window().with_winit_window(|x| if let Ok(h) = x.window_handle() && let RawWindowHandle::Win32(h) = h.as_raw() { unsafe { SetWindowSubclass(h.hwnd.get(), hear, 1, 0); } }); } });
}
fn copy(t: &str) {
    #[link(name = "user32")] unsafe extern "system" { fn OpenClipboard(h: isize) -> i32; fn EmptyClipboard() -> i32; fn SetClipboardData(f: u32, h: *mut u16) -> isize; fn CloseClipboard() -> i32; } #[link(name = "kernel32")] unsafe extern "system" { fn GlobalAlloc(f: u32, n: usize) -> *mut u16; fn GlobalLock(h: *mut u16) -> *mut u16; fn GlobalUnlock(h: *mut u16) -> i32; }
    let v: Vec<u16> = t.replace('\n', "\r\n").encode_utf16().chain([0]).collect(); unsafe { if OpenClipboard(0) == 0 { return } EmptyClipboard(); let h = GlobalAlloc(2, v.len() * 2); let p = GlobalLock(h); if !p.is_null() { std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len()); GlobalUnlock(h); SetClipboardData(13, h); } CloseClipboard(); }
}

// ---- pictures of the window, for checking how it looks ----

fn snap(w: &App, f: PathBuf) { match w.window().take_snapshot() { Ok(b) => { let _ = std::fs::write(f, png(b.width(), b.height(), b.as_bytes())); } Err(e) => log(format!("snapshot: {e}")) } }
fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let crc = |d: &[u8]| { let mut c = !0u32; for b in d { c ^= *b as u32; for _ in 0..8 { c = if c & 1 == 1 { c >> 1 ^ 0xEDB88320 } else { c >> 1 } } } !c }; let mut raw = vec![]; for r in rgba.chunks((w * 4) as usize) { raw.push(0); raw.extend_from_slice(r) }
    let mut z = vec![0x78, 1]; let n = raw.chunks(65535).count(); for (i, c) in raw.chunks(65535).enumerate() { z.push((i + 1 == n) as u8); z.extend((c.len() as u16).to_le_bytes()); z.extend((!(c.len() as u16)).to_le_bytes()); z.extend_from_slice(c) } let (mut a, mut b) = (1u32, 0u32); for x in &raw { a = (a + *x as u32) % 65521; b = (b + a) % 65521 } z.extend((b << 16 | a).to_be_bytes());
    let mut o = b"\x89PNG\r\n\x1a\n".to_vec(); let mut add = |k: &[u8], d: &[u8]| { o.extend((d.len() as u32).to_be_bytes()); let mut x = k.to_vec(); x.extend_from_slice(d); o.extend_from_slice(&x); o.extend(crc(&x).to_be_bytes()) }; let mut head = vec![]; head.extend(w.to_be_bytes()); head.extend(h.to_be_bytes()); head.extend([8, 6, 0, 0, 0]); add(b"IHDR", &head); add(b"IDAT", &z); add(b"IEND", &[]); o
}
fn steps(mut all: VecDeque<(u64, Box<dyn FnOnce()>)>) { if let Some((ms, f)) = all.pop_front() { slint::Timer::single_shot(Duration::from_millis(ms), move || { f(); steps(all) }) } }

/// Made-up phrases in all states: LT_LOOK=folder; LT_PLAIN: without the AI from the internet.
fn look(d: PathBuf) {
    let _ = std::fs::create_dir_all(&d); let take = move |n: &'static str| -> (u64, Box<dyn FnOnce()>) { let f = d.join(format!("{n}.png")); (700, Box::new(move || { with(|s| snap(&s.w, f)); })) }; let act = |f: fn(&mut State)| -> (u64, Box<dyn FnOnce()>) { (60, Box::new(move || { with(f); })) };
    steps([act(|s| { s.w.set_ready(true); s.w.set_ai_ready(true); s.w.set_talk_ready(true); if var("LT_PLAIN").is_none() { s.w.set_ai("gemini".into()) } s.note("Готово, можно начинать", false) }), take("empty"), act(|s| {
        s.w.set_running(true); s.hint(); s.note("Слушаю: Discord", false); if var("LT_PLAIN").is_none() { s.w.set_ai_look(2); s.w.set_ai_line("Gemini на связи, проверил 4 фразы".into()) } s.w.set_talk(true); s.w.set_talk_hint("Включено, говори по-русски. Тебя слышно в Discord".into());
        for (i, (sp, en, ru, note)) in [(1, "Dude, did you see what happened last night?", "Чувак, ты видел, что вчера было?", ""), (1, "The whole block lost power for like three hours.", "Весь квартал часа на три остался без света.", ""), (2, "So the meeting is not on Friday anymore, they moved it to Monday.", "Встреча уже не в пятницу, её перенесли на понедельник.", "встреча не в пятницу"), (3, "Attends, on commence quand ?", "Погоди, а начинаем когда?", "")].into_iter().enumerate() { let id = i as i64 + 1; s.on(Ev::Src { id, speaker: sp, text: en.into() }); s.on(Ev::Text { id, said: ru.into(), next: "".into(), done: true }); if var("LT_PLAIN").is_none() { s.on(Ev::By { id, who: "Gemini".into(), sure: true }) } s.on(Ev::Note(id, note.into())) }
        s.on(Ev::MineSrc { id: 1, text: "Слушай, у меня тоже свет вырубило.".into() }); s.on(Ev::MineText { id: 1, said: "Yeah, my power went out too.".into(), next: "".into(), done: true }); s.on(Ev::MineSpoken(1, true));
        s.on(Ev::Src { id: 5, speaker: 1, text: "Give me five minutes, I need to restart the game, it keeps crashing every".into() }); s.on(Ev::Text { id: 5, said: "Дай пять минут, мне надо перезапустить игру".into(), next: ", она всё время вылетает".into(), done: false }) }), take("talk"),
        act(|s| s.w.window().set_size(slint::LogicalSize::new(560.0, 960.0))), take("tall"), act(|s| s.w.window().set_size(slint::LogicalSize::new(560.0, 640.0))), act(|s| s.w.set_letters(2)), act(State::take), take("big"), act(|s| s.w.set_letters(1)), act(State::take), act(|s| s.w.set_settings(true)), take("set"), act(|s| s.w.window().set_size(slint::LogicalSize::new(560.0, 1150.0))), take("set2"), act(|s| { s.w.set_settings(false); s.w.window().set_size(slint::LogicalSize::new(400.0, 640.0)) }), take("narrow"),
        act(|s| s.w.set_need_key(true)), take("key"), act(|s| { s.w.set_need_key(false); s.fill(); s.w.set_list_open(true) }), take("list"), act(|s| { s.w.set_list_open(false); s.w.set_old_name("Макс".into()); s.w.set_naming(2) }), take("name"), act(|s| { s.named("Макс"); s.w.set_asking(true) }), take("ask"), act(|s| { s.save(); s.unsaved = false; s.w.set_asking(false) }), (100, Box::new(|| { if var("LT_STAY").is_none() { close(); } }))].into())
}
/// The real thing for some seconds: LT_SHOT=picture.png|program|seconds. LT_AGAIN=second: my English is turned off and on then.
fn shot(s: &mut State, x: String) {
    let p: Vec<String> = x.split('|').map(String::from).collect(); s.s.source = p[1].clone(); s.fill(); s.toggle(); if var("LT_MIC").is_some() || var("LT_TALK").is_some() { s.talk() } if let Some(k) = var("LT_AGAIN").and_then(|v| v.parse::<u64>().ok()) { for d in [0, 2] { slint::Timer::single_shot(Duration::from_secs(k + d), || { with(State::talk); }); } } let n: u64 = p[2].parse().unwrap_or(20); let f = PathBuf::from(&p[0]);
    slint::Timer::single_shot(Duration::from_secs(n), move || { with(|s| { snap(&s.w, f); s.unsaved = false }); close(); });
}
