//! The language model: a hidden helper process that listens only on 127.0.0.1.
use crate::util::*;
use serde_json::{Value, json};
use std::{fs, io::{BufRead, BufReader}, os::windows::process::CommandExt, path::PathBuf, process::{Child, Command, Stdio}, sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, Ordering}}, time::Duration};

/// One token of the answer and how sure the model is of it (0..1).
pub struct Tok { pub text: String, pub p: f32 }
pub struct Answer { pub text: String, pub toks: Vec<Tok>, /** The model itself decided to stop. */ pub ended: bool }

pub struct Llm {
    url: Mutex<String>, p: Mutex<Option<Child>>, web: ureq::Agent, ready: AtomicBool, leaving: AtomicBool, shape: OnceLock<[String; 3]>, said: Arc<Mutex<String>>,
}

/// Which place in the model's memory a kind of work uses: each keeps its own rules warm.
#[derive(Clone, Copy)]
pub enum Slot { Hear = 0, Speak = 1, Check = 2 }

fn free_port() -> u16 { if let Some(p) = var("LT_PORT").and_then(|p| p.parse().ok()) { return p }
    std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(9187) }

impl Llm {
    pub fn new() -> Self {
        let web = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).http_status_as_error(false).proxy(None).build().into();
        Llm { url: Default::default(), p: Default::default(), web, ready: AtomicBool::new(false), leaving: AtomicBool::new(false), shape: OnceLock::new(), said: Default::default() }
    }
    /// For tests: a server that is running already.
    pub fn at(url: &str) -> Res<Self> { let s = Self::new(); *lock(&s.url) = url.into(); s.learn_shape()?; s.ready.store(true, Ordering::SeqCst); Ok(s) }

    pub fn up(&self) -> bool { self.ready.load(Ordering::SeqCst) && lock(&self.p).as_mut().is_none_or(|p| matches!(p.try_wait(), Ok(None))) }
    pub fn pid(&self) -> Option<u32> { lock(&self.p).as_ref().map(|p| p.id()) }

    /// Frees the video card; `start` brings the model back.
    /// Going to leave: nothing new comes here, what has been begun is still finished.
    pub fn leave(&self) { self.leaving.store(true, Ordering::SeqCst); self.ready.store(false, Ordering::SeqCst) }
    pub fn leaving(&self) -> bool { self.leaving.load(Ordering::SeqCst) }
    /// Needed after all.
    pub fn remain(&self) -> bool { let l = self.leaving.swap(false, Ordering::SeqCst); if l { self.ready.store(true, Ordering::SeqCst) } l && self.up() }
    pub fn stop(&self) { self.leaving.store(false, Ordering::SeqCst); self.ready.store(false, Ordering::SeqCst); if let Some(mut p) = lock(&self.p).take() { let _ = p.kill(); let _ = p.wait(); } }

    fn model() -> Res<PathBuf> {
        let mut all: Vec<_> = fs::read_dir(ROOT.join("models/llm"))?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "gguf")).collect();
        all.sort_by_key(|f| std::cmp::Reverse(f.metadata().map(|m| m.len()).unwrap_or(0)));
        Ok(all.first().ok_or("Не нашёл модель перевода")?.path())
    }

    pub fn start(&self) -> Res<()> {
        self.stop();
        lock(&self.said).clear();
        let exe = ROOT.join("llama/llama-server.exe"); let port = free_port(); let url = format!("http://127.0.0.1:{port}");
        let model = match var("LT_LLM") { Some(m) => PathBuf::from(m), None => Self::model()? };
        let mut c = Command::new(&exe);
        c.arg("-m").arg(model).args(["--host", "127.0.0.1", "--port", &port.to_string(), "-ngl", "99", "-c", "9216", "-kvu", "-ctk", "q8_0", "-ctv", "q8_0", "-np", "3", "--jinja", "--reasoning-budget", "0", "--offline", "--load-mode", "mmap",
            "--swa-full", "-ub", "128", "-b", "512", "--cache-ram", "0", "-ctxcp", "0", "-t", "4"]);
        if let Some(x) = var("LT_LLM_ARGS") { c.args(x.split(' ')); }
        c.current_dir(exe.parent().unwrap()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).creation_flags(0x0800_0000);
        let mut p = c.spawn()?; crate::child::guard(&p); crate::child::full_speed(p.id()); let p_id = p.id();
        let err = p.stderr.take().unwrap(); let said = self.said.clone();
        std::thread::spawn(move || for l in BufReader::new(err).split(b'\n').map_while(Result::ok) { let mut s = lock(&said); s.push_str(&String::from_utf8_lossy(&l)); s.push('\n'); if s.len() > 60000 { let mut k = 30000; while !s.is_char_boundary(k) { k += 1 } s.drain(..k); } });
        *lock(&self.p) = Some(p); *lock(&self.url) = url.clone();
        for _ in 0..900 {
            match lock(&self.p).as_mut() { None => return Err("отменено".into()), Some(p) => if !matches!(p.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(100)); let l = self.trouble().to_lowercase();
                return Err(if l.contains("out of memory") || l.contains("failed to allocate") { "Не хватило видеопамяти: нужно около 9 ГБ свободно. Закрой игру или тяжёлую программу и попробуй снова." } else { "Модель перевода не запустилась. Подробности в файле log.txt." }.into());
            } }
            crate::child::trim(p_id); // what has already gone to the video card is not needed in memory
            if self.web.get(format!("{url}/health")).call().is_ok_and(|r| r.status() == 200) {
                self.learn_shape()?; self.ready.store(true, Ordering::SeqCst); return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("Модель перевода слишком долго загружается.".into())
    }

    /// The last lines of the helper's own log.
    pub fn trouble(&self) -> String { lock(&self.said).clone() }

    fn post(&self, path: &str, body: &Value) -> Res<Value> {
        let url = format!("{}{path}", lock(&self.url));
        let mut r = self.web.post(url).send_json(body)?;
        let v: Value = r.body_mut().read_json()?;
        if r.status() != 200 { return Err(format!("Ошибка модели: {v}").into()); }
        Ok(v)
    }

    /// How this model wants the rules and the request to be wrapped.
    fn learn_shape(&self) -> Res<()> {
        let v = self.post("/apply-template", &json!({"messages": [{"role": "system", "content": "[[RULES]]"}, {"role": "user", "content": "[[ASK]]"}], "chat_template_kwargs": {"enable_thinking": false}}))?;
        let t = v["prompt"].as_str().ok_or("no template")?;
        let (a, r) = t.split_once("[[RULES]]").ok_or("strange template")?; let (b, c) = r.split_once("[[ASK]]").ok_or("strange template")?;
        let _ = self.shape.set([a.into(), b.into(), c.into()]); Ok(())
    }

    /// Goes on writing the answer that begins with `begun`.
    pub fn go_on(&self, slot: Slot, rules: &str, ask: &str, begun: &str, most: u32, line: bool) -> Res<Answer> {
        let [a, b, c] = self.shape.get().ok_or("модель перевода ещё не готова")?;
        let mut body = json!({"prompt": format!("{a}{rules}{b}{ask}{c}{begun}"), "n_predict": most, "temperature": 0, "cache_prompt": true, "n_probs": 1, "id_slot": slot as i32});
        if line { body["stop"] = json!(["\n"]); }
        let r = self.post("/completion", &body)?;
        let toks = r["completion_probabilities"].as_array().map(|l| l.iter().map(|t| Tok { text: t["token"].as_str().unwrap_or("").into(), p: t["logprob"].as_f64().map(|x| x.exp()).unwrap_or(1.0) as f32 }).collect()).unwrap_or_default();
        Ok(Answer { text: r["content"].as_str().unwrap_or("").into(), toks, ended: r["stop_type"].as_str().is_some_and(|s| s == "eos" || s == "word") })
    }
}

impl Drop for Llm { fn drop(&mut self) { self.stop() } }
