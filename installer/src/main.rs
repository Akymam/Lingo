//! Puts Lingo on a computer. Without a window: Lingo-Setup.exe --quiet <folder>
#![windows_subsystem = "windows"]
mod parts; mod system;
use parts::*;
use std::{fs, io::Write, os::windows::process::CommandExt, path::{Component, Path, PathBuf}, process::Command, sync::atomic::Ordering::Relaxed};
slint::include_modules!();

const LISTED: &str = "installed.txt";
fn exe() -> PathBuf { std::env::current_exe().unwrap_or_default() }
fn safe(p: &Path) -> bool { p.components().next().is_some() && p.components().all(|c| matches!(c, Component::Normal(_))) }

fn install(dir: &Path, tell: &dyn Fn(f32, String)) -> Res<()> {
    let l = List::new(); let near = exe().parent().unwrap_or(Path::new(".")).to_path_buf(); if l.parts.is_empty() { return Err("В этом установщике нет списка файлов".into()) }
    let missing = l.missing(&near); if l.url.is_empty() && !missing.is_empty() { return Err(format!("Рядом с установщиком не хватает файлов: {}. Скачай их с той же страницы и положи в ту же папку", missing.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "))) }
    let need = l.whole + missing.iter().map(|p| p.size).max().unwrap_or(0) + 3_000_000_000; let free = system::free(dir) + if dir.join(LISTED).exists() { l.whole } else { 0 }; if free < need { return Err(format!("На этом диске свободно {}, а нужно {}. Выбери другую папку", gb(free), gb(need))) }
    fs::create_dir_all(dir).map_err(|e| format!("Не могу создать папку: {e}"))?; let tmp = dir.join("download"); let mut files: Vec<String> = fs::read_to_string(dir.join(LISTED)).unwrap_or_default().lines().map(String::from).collect();
    let mut s = Stream::new(&l, &near, &tmp, tell); let r = (|| -> std::io::Result<()> {
        let mut z = zstd::Decoder::new(&mut s)?; z.window_log_max(27)?; let mut t = tar::Archive::new(z); t.set_ignore_zeros(true); // the program and the models are packed apart, one goes after the other
        for e in t.entries()? {
            let mut e = e?; let p = e.path()?.into_owned(); if !safe(&p) { return Err(std::io::Error::other("bad name")) } let to = dir.join(&p); fs::create_dir_all(to.parent().unwrap())?; if to.exists() { fs::remove_file(&to)? } // not written over: it may be a link to a file of somebody else
            let mut o = fs::File::create(&to)?; std::io::copy(&mut e, &mut o)?; let n = p.to_string_lossy().replace('\\', "/"); if !files.contains(&n) { files.push(n); fs::write(dir.join(LISTED), files.join("\n"))?; }
        } Ok(())
    })();
    if let Err(e) = r { return Err(s.trouble.take().unwrap_or_else(|| match e.kind() { std::io::ErrorKind::PermissionDenied => "Файлы заняты. Закрой Lingo и нажми «Повторить»".into(), std::io::ErrorKind::StorageFull => "Не хватает места на диске".into(), _ => format!("Не получилось распаковать: {e}") })) }
    let _ = fs::remove_dir(&tmp);
    // the voice belongs to the author: only the real one is put on a computer
    for (sum, name) in include_str!("../../src/say/voice.txt").lines().filter_map(|l| l.split_once(' ')) { if hash(&dir.join(name)).as_deref() != Some(sum) { return Err(if STOP.load(Relaxed) { CANCELLED.into() } else { "Файлы голоса Lingo изменены, такую программу установить нельзя. Скачай Lingo с официальной страницы".into() }) } }
    tell(0.99, "Готовлю модели под этот компьютер…".into()); let _ = Command::new(dir.join("app").join("Lingo.exe")).args(["--lab", "fast"]).creation_flags(0x0800_0000).status(); // then they take three times less memory
    let mut add = |p: PathBuf| if let Ok(n) = p.strip_prefix(dir) { let n = n.to_string_lossy().replace('\\', "/"); if !files.contains(&n) { files.push(n) } };
    for f in fs::read_dir(dir.join("models/fast")).into_iter().flatten().flatten() { add(f.path()) }
    let mut old = vec![dir.join("models/my/ear/encoder.int8.onnx")]; for d in fs::read_dir(dir.join("models/asr")).into_iter().flatten().flatten() { old.push(d.path().join("encoder.int8.onnx")) }
    for p in old { let n = format!("{}-encoder.int8.link", p.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy()); if dir.join("models/fast").join(n).exists() { let _ = fs::remove_file(p); } } // the prepared ones have everything in them
    let me = dir.join("uninstall.exe"); if exe() != me { let _ = fs::copy(exe(), &me); } fs::write(dir.join(LISTED), files.join("\n")).map_err(|e| e.to_string())?; Ok(())
}

/// Only what the installer has put there and what the program keeps for itself; saved talks stay.
fn remove(dir: &Path, tell: &dyn Fn(f32, String)) -> Res<()> {
    let list = fs::read_to_string(dir.join(LISTED)).map_err(|_| "Не нашёл список файлов программы".to_string())?; if dir.join("app/Lingo.exe").exists() { fs::OpenOptions::new().write(true).open(dir.join("app/Lingo.exe")).map_err(|_| "Lingo открыт. Закрой его и нажми «Повторить»".to_string())?; }
    let files: Vec<PathBuf> = list.lines().map(PathBuf::from).filter(|p| safe(p)).collect(); let mut dirs: Vec<PathBuf> = vec![];
    for (i, p) in files.iter().enumerate() { tell(i as f32 / files.len() as f32, "Удаляю…".into()); let _ = fs::remove_file(dir.join(p)); for d in p.ancestors().skip(1) { if !d.as_os_str().is_empty() && !dirs.contains(&d.to_path_buf()) { dirs.push(d.into()) } } }
    for f in ["settings.json", "log.txt", "mic.txt", "mic-apps.txt", "mic.lock", LISTED] { let _ = fs::remove_file(dir.join(f)); } let _ = fs::remove_dir_all(dir.join("ai")); let _ = fs::remove_dir_all(dir.join("download"));
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count())); for d in dirs { let _ = fs::remove_dir(dir.join(d)); } system::no_shortcuts(dir); system::unregister(); Ok(())
}
/// A running program cannot delete itself: somebody else does it a moment later.
fn vanish(dir: &Path) { let _ = Command::new("cmd").raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", dir.join("uninstall.exe").display(), dir.display())).current_dir(std::env::temp_dir()).creation_flags(0x0800_0000).spawn(); }

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect(); let gone = a.first().is_some_and(|x| x == "--uninstall"); let quiet = a.iter().any(|x| x == "--quiet"); let l = List::new();
    if quiet {
        let dir = if gone { exe().parent().unwrap().to_path_buf() } else { PathBuf::from(a.iter().find(|x| !x.starts_with("--")).cloned().unwrap_or_default()) }; let log = std::env::temp_dir().join("Lingo-Setup.log"); let _ = fs::remove_file(&log);
        let last = std::cell::RefCell::new(String::new()); let say = |p: f32, t: String| if !t.is_empty() && *last.borrow() != t { if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&log) { let _ = writeln!(f, "{:.0}% {t}", p * 100.0); } *last.borrow_mut() = t };
        let r = if gone { remove(&dir, &say) } else { install(&dir, &say) }; match &r { Ok(()) => say(1.0, "готово".into()), Err(e) => say(0.0, format!("ошибка: {e}")) } if gone && r.is_ok() { vanish(&dir) } std::process::exit(r.is_err() as i32)
    }
    let w = Setup::new().unwrap(); let near = exe().parent().unwrap_or(Path::new(".")).to_path_buf(); let load: u64 = l.missing(&near).iter().map(|p| p.size).sum();
    let hello = if gone { "Программа и её модели будут удалены. Сохранённые разговоры останутся.".to_string() } else { format!("Переводит на русский живую речь из Discord, игр и видео. Всё работает прямо на этом компьютере.\n\n{}На диске займёт {}.", if load > 0 { format!("Скачается {}. ", gb(load)) } else { String::new() }, gb(l.whole + 1_300_000_000)) };
    if gone { w.set_head("Удаление Lingo".into()); w.set_choice(false); w.set_go("Удалить".into()); w.set_folder(near.display().to_string().into()); } else {
        w.set_folder(system::place(l.whole).display().to_string().into());
        w.set_warning(match system::card() { Some(g) if g > 11.0 => String::new(), Some(g) => format!("У видеокарты {g:.0} ГБ памяти, а для перевода нужно от 12. Он может не запуститься."), None => "Не нашёл видеокарту NVIDIA. Без неё перевод на этом компьютере работать не будет.".into() }.into());
    }
    w.set_text(hello.as_str().into()); let go = w.get_go();
    { let k = w.as_weak(); w.on_choose(move || { let w = k.unwrap(); if let Some(p) = system::choose(Path::new(w.get_folder().as_str())) { let full = fs::read_dir(&p).is_ok_and(|mut d| d.next().is_some()) && !p.join(LISTED).exists() || p.parent().is_none(); w.set_folder(if full { p.join("Lingo") } else { p }.display().to_string().into()) } }); }
    { let k = w.as_weak(); w.on_start(move || {
        let w = k.unwrap(); if w.get_step() == 3 { w.set_step(0); w.set_text(hello.as_str().into()); w.set_go(go.clone()); if !gone { return } }
        STOP.store(false, Relaxed); w.set_step(1); w.set_share(0.0); w.set_line("Начинаю…".into()); w.set_text(if gone { "" } else { "Можно свернуть это окно и заниматься своими делами." }.into()); let dir = PathBuf::from(w.get_folder().as_str()); let desktop = w.get_desktop(); let k = k.clone();
        std::thread::spawn(move || {
            let k2 = k.clone(); let last = std::cell::Cell::new(-1.0f32); let tell = move |p: f32, t: String| { if t.is_empty() && (p - last.get()).abs() < 0.002 { return } last.set(p); let _ = k2.upgrade_in_event_loop(move |w| { w.set_share(p); if !t.is_empty() { w.set_line(t.into()) } }); };
            let r = if gone { remove(&dir, &tell) } else { install(&dir, &tell).map(|_| { system::shortcuts(&dir, desktop); system::register(&dir, List::new().whole) }) };
            let _ = k.upgrade_in_event_loop(move |w| match r {
                Ok(()) => { w.set_step(2); w.set_head(if gone { "Lingo удалён" } else { "Lingo установлен" }.into()); w.set_text(if gone { "" } else { "Открой его, выбери, кого переводить, и нажми «Начать». Первый запуск идёт чуть дольше." }.into()); w.set_go(if gone { "Закрыть" } else { "Открыть Lingo" }.into()) }
                Err(e) if e == CANCELLED => { let _ = slint::quit_event_loop(); } Err(e) => { w.set_step(3); w.set_text(e.into()); w.set_go("Повторить".into()) }
            });
        });
    }); }
    w.on_cancel(|| STOP.store(true, Relaxed));
    { let k = w.as_weak(); let near = near.clone(); w.on_finish(move || { let w = k.unwrap(); if gone { vanish(&near) } else { let d = PathBuf::from(w.get_folder().as_str()).join("app"); let _ = Command::new(d.join("Lingo.exe")).current_dir(&d).spawn(); } let _ = slint::quit_event_loop(); }); }
    w.window().on_close_requested(|| { STOP.store(true, Relaxed); slint::CloseRequestResponse::HideWindow }); w.run().unwrap();
}
