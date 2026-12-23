//! Small things everybody needs: where the program lives, the log, words.
use std::{fs, io::Write, path::PathBuf, sync::{LazyLock, Mutex, MutexGuard}, time::Instant};

pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The folder with the models.
pub static ROOT: LazyLock<PathBuf> = LazyLock::new(|| {
    if let Some(r) = var("LT_ROOT") { return r.into() }
    let exe = std::env::current_exe().unwrap_or_default();
    let mut d = exe.parent();
    while let Some(p) = d {
        if p.join("models").join("llm").is_dir() { return p.to_path_buf(); }
        d = p.parent();
    }
    exe.parent().map(|p| p.to_path_buf()).unwrap_or_default()
});

pub fn var(k: &str) -> Option<String> { std::env::var(k).ok().filter(|v| !v.is_empty()) }

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// Seconds since the program started.
pub fn now() -> f64 { START.elapsed().as_secs_f64() }

/// A lock that does not care whether another thread has fallen while holding it.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

pub fn log(s: impl AsRef<str>) {
    static F: Mutex<()> = Mutex::new(());
    let _g = lock(&F);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(ROOT.join("log.txt")) {
        let _ = writeln!(f, "{} {}", crate::clock::stamp(), s.as_ref());
    }
}

/// Only letters and digits, small: for comparing words.
pub fn key(w: &str) -> String { w.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).map(|c| if c == 'ё' { 'е' } else { c }).collect() }

pub fn chars(s: &str) -> usize { s.chars().count() }

pub fn first_up(s: &str) -> String {
    let mut c = s.chars();
    match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() }
}

/// Printed only when looking for the cause of something (LT_TRACE=1).
pub fn trace(f: impl FnOnce() -> String) { static ON: LazyLock<bool> = LazyLock::new(|| var("LT_TRACE").is_some()); if *ON { println!("      {:7.2} {}", now(), f()) } }
