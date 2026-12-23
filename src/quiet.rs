//! The speech library lets its worker threads spin idly long after each piece of work: about ten processor threads burn for one thread's
//! worth of work, which is bad next to a game. ONNX Runtime has settings against it, but the speech library does not pass them on,
//! so they are added here, right before a model is opened.
//! It also reads the whole file of a model into memory and keeps a second copy of it there. Instead it gets a tiny file with the address of the
//! prepared model (models/fast, see `ort::prepare`), whose numbers stay on the disk: Windows shows them to the program and may drop them at any moment.
use crate::util::*;
use std::{ffi::{CStr, c_char, c_void}, path::{Path, PathBuf}, sync::{Mutex, Once, OnceLock, atomic::{AtomicU64, Ordering::Relaxed}}};

type P = *mut c_void;
type Create = unsafe extern "system" fn(P, *const u16, P, *mut P) -> P;
type CreateArray = unsafe extern "system" fn(P, *const c_void, usize, P, *mut P) -> P;
type Run = unsafe extern "system" fn(P, P, *const *const c_char, *const P, usize, *const *const c_char, usize, *mut P) -> P;
type Add = unsafe extern "system" fn(P, *const c_char, *const c_char) -> P;
// Places in the OrtApi table (onnxruntime_c_api.h). The table only ever grows at the end, so they do not change.
const CREATE: usize = 7; const CREATE_ARRAY: usize = 8; const ADD: usize = 130; const RUN: usize = 9;

struct Old { create: Create, array: CreateArray, add: Add, run: Run, rest: usize, why: unsafe extern "system" fn(P) -> *const c_char, free: unsafe extern "system" fn(P) }
static OLD: OnceLock<Old> = OnceLock::new();
pub const SET: [(&CStr, &CStr); 3] = [(c"session.intra_op.spin_duration_us", c"500"), (c"session.intra_op.spin_backoff_max", c"4"), (c"session.force_spinning_stop", c"1")];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(n: *const u16) -> P;
    fn GetProcAddress(m: P, n: *const c_char) -> P;
    fn VirtualProtect(at: P, n: usize, mode: u32, old: *mut u32) -> i32;
}
unsafe fn tune(o: P) { for (k, v) in SET { unsafe { (OLD.get().unwrap().add)(o, k.as_ptr(), v.as_ptr()); } } }
unsafe extern "system" fn create(e: P, p: *const u16, o: P, s: *mut P) -> P { unsafe {
    tune(o); let mut n = 0; while *p.add(n) != 0 { n += 1 } let t = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
    if t.ends_with(".link") && let Ok(t) = std::fs::read_to_string(&t) && let Some(r) = open(e, &t, o, s) { return r } (OLD.get().unwrap().create)(e, p, o, s)
} }
/// Opens the prepared model whose address is in the text.
unsafe fn open(e: P, t: &str, o: P, s: *mut P) -> Option<P> { unsafe {
    let p = ROOT.join("models/fast").join(t.strip_prefix(LINK)?.trim()); let p = p.display(); let old = OLD.get().unwrap(); let w: Vec<u16> = p.to_string().encode_utf16().chain([0]).collect(); let r = (old.create)(e, w.as_ptr(), o, s);
    if !r.is_null() { log(format!("prepared model {p}: {}", CStr::from_ptr((old.why)(r)).to_string_lossy())) }
    if r.is_null() && std::fs::metadata(format!("{p}.data")).is_ok_and(|m| m.len() > 50_000_000) { lock(&BIG).push(*s as usize) } Some(r)
} }
unsafe extern "system" fn array(e: P, d: *const c_void, n: usize, o: P, s: *mut P) -> P { unsafe {
    tune(o); let old = OLD.get().unwrap(); if d.is_null() || n > 4096 { return (old.array)(e, d, n, o, s) }
    let t = String::from_utf8_lossy(std::slice::from_raw_parts(d as *const u8, n)); open(e, &t, o, s).unwrap_or_else(|| (old.array)(e, d, n, o, s))
} }
/// Big models give the memory of their work back after every phrase.
unsafe extern "system" fn run(s: P, o: P, a: *const *const c_char, b: *const P, c: usize, d: *const *const c_char, e: usize, f: *mut P) -> P { unsafe {
    let old = OLD.get().unwrap(); let o = if o.is_null() && lock(&BIG).contains(&(s as usize)) { old.rest as P } else { o }; if !o.is_null() { LAST.store(now().to_bits(), Relaxed) } (old.run)(s, o, a, b, c, d, e, f)
} }
static LAST: AtomicU64 = AtomicU64::new(0);
/// Seconds since a big model worked.
pub fn idle() -> f64 { now() - f64::from_bits(LAST.load(Relaxed)) }
static BIG: Mutex<Vec<usize>> = Mutex::new(vec![]);
const LINK: &str = "LINGO-NET:";

fn place(p: &Path) -> PathBuf { ROOT.join("models/fast").join(format!("{}-{}", p.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy(), p.file_name().unwrap_or_default().to_string_lossy())) }
/// The prepared model if there is one: for the speech library (`outside`) the tiny file with its name. The prepared one has everything in it, so the
/// original need not be kept; on another processor it works too, only takes more memory.
pub fn fast(p: &Path, outside: bool) -> PathBuf {
    let l = place(p).with_extension("link"); if l.exists() && !(var("LT_FAST").as_deref() == Some("0") && p.exists()) { if outside { l } else { place(p) } } else { p.into() }
}
pub fn there(p: &Path) -> bool { fast(p, false).exists() }
/// Prepares the models whose originals are there: --lab fast. After that the originals can go.
pub fn prepare() -> Res<()> {
    std::fs::create_dir_all(ROOT.join("models/fast"))?; let mut all: Vec<PathBuf> = ["my/ear/encoder.int8.onnx", "my/voice/model.onnx", "speaker/campplus.onnx", "voice/words.onnx", "voice/pitch.onnx", "voice/say.onnx", "voice/flow.onnx", "voice/homo.onnx", "voice/sound-cpu.onnx"].iter().map(|n| ROOT.join("models").join(n)).collect();
    for d in std::fs::read_dir(ROOT.join("models/asr"))?.flatten() { all.push(d.path().join("encoder.int8.onnx")) }
    for p in all { let to = place(&p); if !p.exists() || to.with_extension("link").exists() { continue } let t = now(); crate::ort::prepare(&p, &to, !p.ends_with("voice/model.onnx"))?; // the English voice crashes when it is also packed
        std::fs::write(to.with_extension("link"), format!("{LINK}{}", to.file_name().unwrap_or_default().to_string_lossy()))?; println!("{} {:.1} s", to.display(), now() - t); } Ok(())
}

pub fn apply() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let path = std::env::current_exe().unwrap_or_default().with_file_name("onnxruntime.dll"); let w: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
        let lib = LoadLibraryW(w.as_ptr()); if lib.is_null() { return log("quiet threads: no onnxruntime.dll"); }
        let f = GetProcAddress(lib, c"OrtGetApiBase".as_ptr()); if f.is_null() { return; }
        let base = std::mem::transmute::<P, unsafe extern "system" fn() -> *const P>(f)();
        let version = CStr::from_ptr(std::mem::transmute::<P, unsafe extern "system" fn() -> *const c_char>(*base.add(1))()).to_string_lossy().into_owned();
        let api = std::mem::transmute::<P, unsafe extern "system" fn(u32) -> *mut P>(*base)(17);
        if !version.starts_with("1.") || api.is_null() { return log(format!("quiet threads: unknown ONNX Runtime {version}")); }
        let mut rest: P = std::ptr::null_mut(); std::mem::transmute::<P, unsafe extern "system" fn(*mut P) -> P>(*api.add(39))(&mut rest); std::mem::transmute::<P, Add>(*api.add(165))(rest, c"memory.enable_memory_arena_shrinkage".as_ptr(), c"cpu:0".as_ptr());
        let _ = OLD.set(Old { create: std::mem::transmute::<P, Create>(*api.add(CREATE)), array: std::mem::transmute::<P, CreateArray>(*api.add(CREATE_ARRAY)), add: std::mem::transmute::<P, Add>(*api.add(ADD)), run: std::mem::transmute::<P, Run>(*api.add(RUN)), rest: rest as usize, why: std::mem::transmute::<P, unsafe extern "system" fn(P) -> *const c_char>(*api.add(2)), free: std::mem::transmute::<P, unsafe extern "system" fn(P)>(*api.add(93)) });
        let at = api.add(CREATE); let mut old = 0;
        if VirtualProtect(at as P, 24, 4, &mut old) == 0 { return; }
        *at = create as *const () as P; *at.add(1) = array as *const () as P; *at.add(2) = run as *const () as P;
        VirtualProtect(at as P, 24, old, &mut old);
    });
}
