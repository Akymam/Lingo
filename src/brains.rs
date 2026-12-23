//! The outside AIs: each keeps one running conversation. Only text is sent to them, never sound.
use crate::util::*;
use serde_json::{Value, json};
use std::{collections::HashMap, fs, io::{BufRead, BufReader}, os::windows::process::CommandExt, path::PathBuf, process::Command, sync::{Arc, LazyLock, atomic::{AtomicBool, Ordering::*}}, time::Duration};


pub enum Fail { /** the person has to sign in first */ SignIn(String), Limit(String), Slow, Net, Stopped, Other(String) }
pub type Out<T> = Result<T, Fail>;
fn bad(e: impl std::fmt::Display) -> Fail { Fail::Other(e.to_string()) }
impl Fail { pub fn text(&self, name: &str) -> String { match self { Fail::SignIn(t) | Fail::Limit(t) | Fail::Other(t) => t.clone(), Fail::Slow => format!("{name} не ответил вовремя"), Fail::Net => format!("{name}: нет связи с интернетом"), Fail::Stopped => String::new() } } }

/// Until when to wait, and whether the person has chosen something else meanwhile.
#[derive(Clone)] pub struct Stop { pub flag: Arc<AtomicBool>, pub until: f64 }
impl Stop {
    pub fn within(&self, sec: f64) -> Stop { Stop { flag: self.flag.clone(), until: now() + sec } }
    fn check(&self) -> Out<()> { if self.flag.load(Relaxed) { Err(Fail::Stopped) } else if now() > self.until { Err(Fail::Slow) } else { Ok(()) } }
}

pub trait Brain: Send {
    fn name(&self) -> &'static str;
    /// Gets ready to answer.
    fn start(&mut self, rules: &str, s: &Stop) -> Out<()>;
    /// The person signs in on the company's own page in the browser.
    fn sign_in(&mut self, s: &Stop) -> Out<()>;
    fn say(&mut self, text: &str, rules: &str, so_far: &mut dyn FnMut(&str), s: &Stop) -> Out<String>;
    /// Starts the conversation anew.
    fn fresh(&mut self, rules: &str, s: &Stop) -> Out<()>;
    fn sign_out(&mut self) -> Out<()>;
    /// How much of the subscription is used up, for the person to see; the fullest limit, 0..1.
    fn used(&self) -> String { String::new() }
    fn share(&self) -> f64 { 0.0 }
}
/// `side`: two conversations at once must not share a file with rules.
pub fn make(kind: &str, side: &'static str) -> Box<dyn Brain> {
    let _ = (kind, side); Box::new(Gemini::new())
}

/// The key and the rules kept by this app.
static HOME: LazyLock<PathBuf> = LazyLock::new(|| ROOT.join("ai"));
fn home(what: &str, sign: &str) -> PathBuf {
    let _ = sign; HOME.join(what)
}

fn registry(key: &str, args: &[&str]) -> String { Command::new("reg").args(["query", key]).args(args).creation_flags(0x0800_0000).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default() }
pub fn open_page(url: &str) -> Res<()> { if !url.starts_with("https://") || url.contains(['"', ' ', '\n']) { return Err("Странный адрес страницы".into()); } show(url) }
/// Opens a page, a folder or a file the way Windows does it.
pub fn show(what: &str) -> Res<()> {
    #[link(name = "shell32")] unsafe extern "system" { fn ShellExecuteW(h: isize, verb: *const u16, f: *const u16, a: *const u16, d: *const u16, show: i32) -> isize; }
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>(); let r = unsafe { ShellExecuteW(0, w("open").as_ptr(), w(what).as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
    if r > 32 { Ok(()) } else { Err(format!("не открылось: {what}").into()) }
}

// ---- Gemini through Google's official address with the person's own key (Google does not let other programs use its subscription) ----

pub const KEY_PAGE: &str = "https://aistudio.google.com/apikey";
const GEMINI: [&str; 5] = ["gemini-3.8-flash", "gemini-3.6-flash", "gemini-3-flash-preview", "gemini-3.5-flash-lite", "gemini-3.1-flash-lite"];
static API: LazyLock<String> = LazyLock::new(|| var("LT_GEMINI").filter(|t| t.starts_with("http://127.0.0.1:")).unwrap_or("https://generativelanguage.googleapis.com/v1beta/".into()));
fn key_name() -> &'static str { if API.starts_with("https") { "gemini.key" } else { "test.key" } }
fn key_file() -> PathBuf { home("", key_name()).join(key_name()) }
pub fn has_key() -> bool { key_file().exists() }

fn crypt(b: &[u8], open: bool) -> Res<Vec<u8>> {
    use windows::Win32::{Foundation::{HLOCAL, LocalFree}, Security::Cryptography::*}; let i = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }; let mut o = CRYPT_INTEGER_BLOB::default();
    unsafe { if open { CryptUnprotectData(&i, None, None, None, None, 0, &mut o)? } else { CryptProtectData(&i, None, None, None, None, 0, &mut o)? } let r = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec(); LocalFree(Some(HLOCAL(o.pbData as _))); Ok(r) }
}
/// Kept encrypted, only this Windows user can read it.
pub fn save_key(k: &str) -> Res<()> { fs::create_dir_all(&*HOME)?; fs::write(HOME.join(key_name()), crypt(k.trim().as_bytes(), false)?)?; Ok(()) }

struct Gemini { web: ureq::Agent, talk: Vec<(&'static str, String)>, rest: HashMap<String, f64>, level: HashMap<String, &'static str>, models: Vec<String>, key: String, good: String }
impl Gemini {
    fn new() -> Self {
        let mut c = ureq::Agent::config_builder().http_status_as_error(false);
        // the same way to the internet as the browser has
        let r = registry(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", &[]); let v = |k: &str| r.lines().find(|l| l.trim_start().starts_with(&format!("{k} "))).and_then(|l| l.split_whitespace().last()).unwrap_or("").to_string();
        if API.starts_with("https") { if v("ProxyEnable") == "0x1" { let p = v("ProxyServer"); let p = p.split(';').find_map(|x| x.strip_prefix("https=")).unwrap_or(p.split(';').next().unwrap_or("")).to_string(); if let Ok(p) = ureq::Proxy::new(&if p.contains("://") { p } else { format!("http://{p}") }) { c = c.proxy(Some(p)) } } } else { c = c.proxy(None) }
        Gemini { web: c.build().into(), talk: vec![], rest: HashMap::new(), level: HashMap::new(), models: vec![], key: String::new(), good: fs::read_to_string(HOME.join("gemini.txt")).unwrap_or_default() } // the model that answered last time goes first
    }
    fn net(e: ureq::Error) -> Fail { match e { ureq::Error::Timeout(_) => Fail::Slow, ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) => Fail::Net, e => bad(e) } }
    fn forget() { let _ = fs::remove_file(HOME.join(key_name())); }
}
impl Brain for Gemini {
    fn name(&self) -> &'static str { "Gemini" }
    fn start(&mut self, rules: &str, s: &Stop) -> Out<()> {
        if !has_key() { return Err(Fail::SignIn("Нужен бесплатный ключ Gemini".into())); }
        self.key = fs::read(key_file()).ok().and_then(|b| crypt(&b, true).ok()).and_then(|b| String::from_utf8(b).ok()).ok_or(Fail::SignIn("Ключ Gemini не читается, вставь его заново".into()))?;
        let mut r = self.web.get(format!("{}models?pageSize=200", *API)).header("x-goog-api-key", &self.key).config().timeout_global(Some(Duration::from_secs(20))).build().call().map_err(Self::net)?;
        if matches!(r.status().as_u16(), 400 | 401 | 403) { Self::forget(); return Err(Fail::SignIn("Google не принял этот ключ. Проверь, что он скопирован целиком".into())); }
        if r.status() != 200 { return Err(Fail::Other(format!("Gemini: {}", r.status().as_u16()))); }
        let v: Value = r.body_mut().read_json().map_err(Self::net)?; let have: Vec<String> = v["models"].as_array().map(|l| l.iter().filter_map(|m| m["name"].as_str()).map(|n| n.replace("models/", "")).collect()).unwrap_or_default();
        self.models = GEMINI.iter().filter(|m| have.iter().any(|h| h == *m)).map(|m| m.to_string()).collect();
        if self.models.is_empty() { self.models = have.into_iter().filter(|m| m.contains("flash") && !["image", "tts", "live", "audio"].iter().any(|x| m.contains(x))).collect(); self.models.sort_by(|a, b| b.cmp(a)); self.models.truncate(3) }
        if self.models.is_empty() { return Err(Fail::Other("У Gemini не нашлось подходящей модели".into())); }
        // The key may be good and the models silent all the same: "connected" is said only after a real answer.
        self.talk.clear(); self.rest.clear(); self.say("1 | Speaker 1 | Hey, how is it going?", rules, &mut |_| {}, s)?; self.talk.clear(); Ok(())
    }
    fn sign_in(&mut self, _: &Stop) -> Out<()> { Err(Fail::SignIn("Нужен бесплатный ключ Gemini".into())) }
    fn sign_out(&mut self) -> Out<()> { Self::forget(); Ok(()) }
    fn fresh(&mut self, _: &str, _: &Stop) -> Out<()> { self.talk.clear(); Ok(()) }
    fn say(&mut self, text: &str, rules: &str, so_far: &mut dyn FnMut(&str), s: &Stop) -> Out<String> {
        let mut silent = false; let mut models = self.models.clone(); models.sort_by_key(|m| *m != self.good);
        for m in models {
            if self.rest.get(&m).is_some_and(|t| now() < *t) { continue } // its free allowance is used up for now
            let known = self.level.get(&m).copied(); let levels = match known { Some(l) => vec![l], None => vec!["minimal", "low", ""] };
            for level in levels {
                s.check()?; let mut talk: Vec<Value> = self.talk.iter().map(|(r, t)| json!({"role": r, "parts": [{"text": t}]})).collect(); talk.push(json!({"role": "user", "parts": [{"text": text}]}));
                let safe: Vec<Value> = ["HARASSMENT", "HATE_SPEECH", "SEXUALLY_EXPLICIT", "DANGEROUS_CONTENT"].iter().map(|c| json!({"category": format!("HARM_CATEGORY_{c}"), "threshold": "BLOCK_NONE"})).collect(); // people swear, and it has to be translated
                let body = json!({"systemInstruction": {"parts": [{"text": rules}]}, "contents": talk, "generationConfig": if level.is_empty() { json!({}) } else { json!({"thinkingConfig": {"thinkingLevel": level}}) },
                    "safetySettings": safe});
                let t = now(); let left = Duration::from_secs_f64((s.until - now()).max(0.1)); let mut rest = |sec: f64| { self.rest.insert(m.clone(), now() + sec); };
                // A model that keeps silent is left alone for a while, and the next one is asked.
                let r = match self.web.post(format!("{}models/{m}:streamGenerateContent?alt=sse", *API)).header("x-goog-api-key", &self.key).config().timeout_recv_response(Some(Duration::from_secs(5))).timeout_global(Some(left)).build().send_json(&body) {
                    Ok(r) => r, Err(ureq::Error::Timeout(_)) => { log(format!("Gemini: {m} is silent")); rest(600.0); silent = true; break } Err(e) => return Err(Self::net(e)) };
                let code = r.status().as_u16(); if code != 200 { log(format!("Gemini: {m} {level} {code}")) }
                match code { 200 => {} 500 => { rest(180.0); silent = true; break } 400 if !level.is_empty() && known.is_none() => continue, 429 => { rest(60.0); break } 404 | 503 => { rest(180.0); break } 401 | 403 => return Err(Fail::SignIn("Google больше не принимает этот ключ Gemini".into())), _ => return Err(Fail::Other(format!("Gemini: {code}"))) }
                self.level.insert(m.clone(), level); let mut acc = String::new();
                for l in BufReader::new(r.into_body().into_reader()).lines() {
                    s.check()?; let l = l.map_err(|_| Fail::Net)?; let Some(d) = l.strip_prefix("data: ") else { continue }; let Ok(v) = serde_json::from_str::<Value>(d) else { continue };
                    if let Some(p) = v["candidates"][0]["content"]["parts"].as_array() { for p in p { if p["thought"] != true { acc += p["text"].as_str().unwrap_or("") } } so_far(&acc) }
                }
                if acc.is_empty() { return Err(Fail::Other("Gemini ничего не ответил".into())); }
                if self.good != m { self.good = m.clone(); let _ = fs::create_dir_all(&*HOME); let _ = fs::write(HOME.join("gemini.txt"), &m); }
                if known.is_none() { log(format!("Gemini: {m} {level} answered in {:.1}s", now() - t)) }
                self.talk.push(("user", text.into())); self.talk.push(("model", acc.clone())); return Ok(acc);
            }
        }
        Err(if silent { Fail::Other("Gemini сейчас не отвечает".into()) } else { Fail::Limit("У Gemini закончился бесплатный лимит".into()) })
    }
}
