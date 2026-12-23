//! The program is packed into several parts of one stream. A part lies next to the installer or comes from the net; it is checked before it is used.
use sha2::{Digest, Sha256};
use std::{fs::{self, File}, io::{Read, Seek, SeekFrom, Write}, path::{Path, PathBuf}, sync::atomic::{AtomicBool, Ordering::Relaxed}, time::{Duration, Instant}};

pub type Res<T> = Result<T, String>;
pub static STOP: AtomicBool = AtomicBool::new(false);
pub const CANCELLED: &str = "отменено";
#[derive(Clone)] pub struct Part { pub name: String, pub size: u64, sum: String }
pub struct List { pub whole: u64, pub url: String, pub parts: Vec<Part> }
impl List {
    pub fn new() -> List {
        let mut l = List { whole: 0, url: String::new(), parts: vec![] };
        for t in include_str!("../parts.txt").lines() { let w: Vec<&str> = t.split_whitespace().collect(); match w[..] { ["whole", n] => l.whole += n.parse().unwrap_or(0), ["url", u] => l.url = u.into(), ["part", n, s, h] => l.parts.push(Part { name: n.into(), size: s.parse().unwrap_or(0), sum: h.into() }), _ => {} } } l
    }
    pub fn packed(&self) -> u64 { self.parts.iter().map(|p| p.size).sum() }
    pub fn missing(&self, near: &Path) -> Vec<Part> { self.parts.iter().filter(|p| !here(near, p)).cloned().collect() }
}
fn here(near: &Path, p: &Part) -> bool { fs::metadata(near.join(&p.name)).is_ok_and(|m| m.len() == p.size) }
/// None if it cannot be read or the person has pressed "cancel".
pub fn hash(f: &Path) -> Option<String> {
    let mut f = File::open(f).ok()?; let mut s = Sha256::new(); let mut b = vec![0; 1 << 20];
    loop { if STOP.load(Relaxed) { return None } match f.read(&mut b).ok()? { 0 => return Some(s.finalize().iter().map(|b| format!("{b:02x}")).collect()), n => s.update(&b[..n]) } }
}
fn right(f: &Path, p: &Part) -> bool { hash(f).is_some_and(|h| h == p.sum) }
pub fn gb(n: u64) -> String { format!("{:.1} ГБ", n as f64 / 1e9).replace('.', ",") }

/// All parts one after another, as if they were one file.
pub struct Stream<'a> { l: &'a List, near: PathBuf, tmp: PathBuf, at: usize, now: Option<(File, Option<PathBuf>)>, load: u64, loaded: u64, used: u64, pub trouble: Option<String>, tell: &'a dyn Fn(f32, String) }
impl<'a> Stream<'a> {
    pub fn new(l: &'a List, near: &Path, tmp: &Path, tell: &'a dyn Fn(f32, String)) -> Self { Stream { l, near: near.into(), tmp: tmp.into(), at: 0, now: None, load: l.missing(near).iter().map(|p| p.size).sum(), loaded: 0, used: 0, trouble: None, tell } }
    fn share(&self) -> f32 { (self.loaded * 8 + self.used) as f32 / (self.load * 8 + self.l.packed()) as f32 }
    fn open(&mut self) -> Res<bool> {
        let Some(p) = self.l.parts.get(self.at).cloned() else { return Ok(false) }; self.at += 1; let near = self.near.join(&p.name);
        let (f, gone) = if here(&self.near, &p) {
            (self.tell)(self.share(), format!("Проверяю файл {} из {}", self.at, self.l.parts.len())); if !right(&near, &p) { return Err(if STOP.load(Relaxed) { CANCELLED.into() } else { format!("Файл {} повреждён. Скачай его ещё раз", p.name) }) } (near, None)
        } else { let f = self.fetch(&p)?; (f.clone(), Some(f)) };
        (self.tell)(self.share(), "Распаковываю…".into()); self.now = Some((File::open(&f).map_err(|e| format!("{}: {e}", p.name))?, gone)); Ok(true)
    }
    /// Goes on from where it stopped if the connection breaks.
    fn fetch(&mut self, p: &Part) -> Res<PathBuf> {
        if self.l.url.is_empty() { return Err(format!("Рядом с установщиком нет файла {}. Скачай его с той же страницы и положи в ту же папку", p.name)) }
        fs::create_dir_all(&self.tmp).map_err(|e| e.to_string())?; let f = self.tmp.join(&p.name); let before = self.loaded; let mut bad = 0; let mut spoiled = 0;
        let web: ureq::Agent = ureq::Agent::config_builder().tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build()).timeout_connect(Some(Duration::from_secs(20))).timeout_recv_body(None).build().into();
        loop {
            let have = fs::metadata(&f).map_or(0, |m| m.len());
            if have >= p.size { (self.tell)(self.share(), format!("Проверяю файл {} из {}", self.at, self.l.parts.len())); if have == p.size && right(&f, p) { self.loaded = before + p.size; return Ok(f) } if STOP.load(Relaxed) { return Err(CANCELLED.into()) } let _ = fs::remove_file(&f); spoiled += 1; if spoiled > 1 { return Err(format!("Файл {} скачивается повреждённым", p.name)) } continue }
            match self.piece(&web, p, &f, have, before) { Ok(()) => bad = 0, Err(e) if STOP.load(Relaxed) => { let _ = e; return Err(CANCELLED.into()) } Err(e) => {
                if fs::metadata(&f).map_or(0, |m| m.len()) > have { bad = 0 } bad += 1; if bad > 12 { return Err(format!("Не получается скачать: {e}. Проверь интернет и нажми «Повторить», скачанное не пропадёт")) }
                (self.tell)(self.share(), "Нет связи, пробую ещё раз…".into()); for _ in 0..(bad * 10).min(100) { if STOP.load(Relaxed) { return Err(CANCELLED.into()) } std::thread::sleep(Duration::from_millis(100)) }
            } }
        }
    }
    fn piece(&mut self, web: &ureq::Agent, p: &Part, f: &Path, have: u64, before: u64) -> Res<()> {
        let e = |e: &dyn std::fmt::Display| e.to_string(); let r = web.get(format!("{}{}", self.l.url, p.name)).header("Range", format!("bytes={have}-")).header("User-Agent", "Lingo-Setup").call().map_err(|x| e(&x))?;
        let mut o = fs::OpenOptions::new().create(true).write(true).truncate(false).open(f).map_err(|x| e(&x))?; let mut at = if r.status() == 206 { have } else { 0 }; o.set_len(at).map_err(|x| e(&x))?; o.seek(SeekFrom::Start(at)).map_err(|x| e(&x))?;
        let mut b = r.into_body(); let mut b = b.as_reader(); let mut buf = vec![0; 1 << 18]; let (mut t, mut from, mut speed) = (Instant::now(), at, 0.0);
        while at < p.size {
            if STOP.load(Relaxed) { return Err(CANCELLED.into()) } let n = b.read(&mut buf).map_err(|x| e(&x))?; if n == 0 { break } o.write_all(&buf[..n]).map_err(|_| "Не хватает места на диске".to_string())?; at += n as u64;
            let s = t.elapsed().as_secs_f64(); if s > 1.0 {
                let v = (at - from) as f64 / s; speed = if speed == 0.0 { v } else { speed * 0.8 + v * 0.2 }; t = Instant::now(); from = at; self.loaded = before + at.min(p.size); let left = (self.load - self.loaded) as f64 / speed.max(1.0) / 60.0;
                (self.tell)(self.share(), format!("Скачиваю: {} из {}, {:.0} МБ/с, {}", gb(self.loaded), gb(self.load), speed / 1e6, if left < 1.0 { "меньше минуты".into() } else if left < 90.0 { format!("ещё около {left:.0} мин") } else { format!("ещё около {:.0} ч", left / 60.0) }));
            }
        } Ok(())
    }
}
impl Read for Stream<'_> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { loop {
        let no = |s: &mut Self, e: String| { s.trouble = Some(e); std::io::Error::other("stopped") }; if STOP.load(Relaxed) { return Err(no(self, CANCELLED.into())) }
        if self.now.is_none() { match self.open() { Ok(true) => {} Ok(false) => return Ok(0), Err(e) => return Err(no(self, e)) } }
        let n = self.now.as_mut().unwrap().0.read(b)?; if n > 0 { self.used += n as u64; (self.tell)(self.share(), String::new()); return Ok(n) }
        if let Some((f, Some(p))) = self.now.take() { drop(f); let _ = fs::remove_file(p); }
    } }
}
