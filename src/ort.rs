//! Runs small neural nets with ONNX Runtime, either on the processor or on the video card (DirectML).
//! The card needs another build of the library than the speech recognition uses, so it is a file of its own: app\lingo-net.dll.
use crate::util::*;
use std::{ffi::{CStr, CString, c_char, c_void}, path::Path, ptr::null_mut, sync::OnceLock};

type P = *mut c_void;
type Status = P;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(n: *const u16, f: P, flags: u32) -> P;
    fn GetProcAddress(m: P, n: *const c_char) -> P;
}

/// The table of functions; the places are from onnxruntime_c_api.h and never change.
struct Api { t: *const P, env: P, info: P, run: P }
unsafe impl Send for Api {} unsafe impl Sync for Api {}
static API: [OnceLock<Result<Api, String>>; 2] = [const { OnceLock::new() }; 2];

macro_rules! call { ($a:expr, $n:literal, ($($t:ty),*) $(, $v:expr)*) => { $a.check(std::mem::transmute::<P, unsafe extern "system" fn($($t),*) -> Status>(*$a.t.add($n))($($v),*)) } }
impl Api {
    unsafe fn check(&self, s: Status) -> Res<()> { unsafe {
        if s.is_null() { return Ok(()) }
        let m = CStr::from_ptr(std::mem::transmute::<P, unsafe extern "system" fn(P) -> *const c_char>(*self.t.add(2))(s)).to_string_lossy().into_owned(); self.free(93, s); Err(m.into())
    } }
    unsafe fn free(&self, n: usize, x: P) { unsafe { if !x.is_null() { std::mem::transmute::<P, unsafe extern "system" fn(P)>(*self.t.add(n))(x) } } }
}
fn wide(p: &Path) -> Vec<u16> { p.to_string_lossy().encode_utf16().chain([0]).collect() }
/// The processor's nets run in the library of the speech recognition, those of the card in the other one.
fn api(on: On) -> Res<&'static Api> {
    let name = if on == On::Card { "lingo-net.dll" } else { "onnxruntime.dll" };
    API[(on == On::Card) as usize].get_or_init(|| unsafe {
        let p = std::env::current_exe().unwrap_or_default().with_file_name(name); let lib = LoadLibraryExW(wide(&p).as_ptr(), null_mut(), 0x1100); // its own folder first, then the system
        if lib.is_null() { return Err(format!("{} does not load: {}", p.display(), std::io::Error::last_os_error())) }
        let f = GetProcAddress(lib, c"OrtGetApiBase".as_ptr()); if f.is_null() { return Err(format!("{name} is not ONNX Runtime")) }
        let base = std::mem::transmute::<P, unsafe extern "system" fn() -> *const P>(f)(); let t = std::mem::transmute::<P, unsafe extern "system" fn(u32) -> *const P>(*base)(20); if t.is_null() { return Err(format!("{name} is too old")) }
        let mut a = Api { t, env: null_mut(), info: null_mut(), run: null_mut() };
        let r = (|| -> Res<()> { let mut e = null_mut(); call!(a, 3, (i32, *const c_char, *mut P), 3, c"lingo".as_ptr(), &mut e)?; a.env = e; let mut i = null_mut(); call!(a, 69, (i32, i32, *mut P), 0, 0, &mut i)?; a.info = i;
            if on != On::Card {
                let mut o = null_mut(); call!(a, 39, (*mut P), &mut o)?; call!(a, 165, (P, *const c_char, *const c_char), o, c"memory.enable_memory_arena_shrinkage".as_ptr(), c"cpu:0".as_ptr())?; a.run = o; // after every run the memory goes back
            }
            Ok(()) })();
        r.map(|_| a).map_err(|e| e.to_string())
    }).as_ref().map_err(|e| e.clone().into())
}

#[derive(Clone, Copy, PartialEq, Debug)] pub enum On { Processor(i32), Card }

pub enum In<'a> { F(&'a [f32], &'a [i64]), I(&'a [i64], &'a [i64]) }

pub struct Net { s: P, ins: Vec<CString>, outs: Vec<CString>, name: String, a: &'static Api }
unsafe impl Send for Net {} unsafe impl Sync for Net {}
impl Net {
    /// `ins`, `outs`: names of what goes in and what comes out, with spaces between. `fixed`: sizes that never change (the card then prepares its work once).
    pub fn new(p: &Path, ins: &str, outs: &str, on: On, fixed: &[(&str, i64)]) -> Res<Net> {
        let a = api(on)?; unsafe {
            let mut o = null_mut(); call!(a, 10, (*mut P), &mut o)?;
            let r = (|| -> Res<P> {
                let set = |k: &CStr, v: &CStr| call!(a, 130, (P, *const c_char, *const c_char), o, k.as_ptr(), v.as_ptr());
                call!(a, 22, (P, i32), o, 3)?; for (n, v) in fixed { let n = CString::new(*n)?; call!(a, 124, (P, *const c_char, i64), o, n.as_ptr(), *v)?; }
                match on {
                    On::Processor(n) => {
                        call!(a, 24, (P, i32), o, n)?; for (k, v) in crate::quiet::SET { set(k, v)? }
                       
                    }
                    On::Card => {
                        call!(a, 17, (P), o)?; call!(a, 13, (P, i32), o, 0)?;
                        let (k, v) = ([c"performance_preference".as_ptr(), c"device_filter".as_ptr()], [c"high_performance".as_ptr(), c"gpu".as_ptr()]);
                        call!(a, 216, (P, *const c_char, *const *const c_char, *const *const c_char, usize), o, c"DML".as_ptr(), k.as_ptr(), v.as_ptr(), 2)?;
                    }
                }
                let mut s = null_mut(); let p = if on == On::Card { p.into() } else { crate::quiet::fast(p, false) }; call!(a, 7, (P, *const u16, P, *mut P), a.env, wide(&p).as_ptr(), o, &mut s)?; Ok(s)
            })();
            a.free(100, o); let names = |s: &str| s.split(' ').map(|n| CString::new(n).unwrap()).collect(); let e = |e| format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy());
            Ok(Net { s: r.map_err(e)?, ins: names(ins), outs: names(outs), name: p.file_stem().unwrap_or_default().to_string_lossy().into(), a })
        }
    }
    pub fn run(&self, v: &[In]) -> Res<Vec<Vec<f32>>> {
        let a = self.a; struct Vals(Vec<P>, &'static Api); impl Drop for Vals { fn drop(&mut self) { for v in &self.0 { unsafe { self.1.free(96, *v) } } } }
        unsafe {
            let mut i = Vals(vec![], a); let mut o = Vals(vec![null_mut(); self.outs.len()], a);
            for x in v {
                let mut t = null_mut(); let (d, n, s, k) = match x { In::F(d, s) => (d.as_ptr() as P, d.len() * 4, s, 1), In::I(d, s) => (d.as_ptr() as P, d.len() * 8, s, 7) };
                debug_assert_eq!(s.iter().product::<i64>() as usize * if k == 1 { 4 } else { 8 }, n);
                call!(a, 49, (P, P, usize, *const i64, usize, i32, *mut P), a.info, d, n, s.as_ptr(), s.len(), k, &mut t)?; i.0.push(t);
            }
            let t0 = now(); let names = |n: &[CString]| n.iter().map(|n| n.as_ptr()).collect::<Vec<_>>(); let (ni, no) = (names(&self.ins), names(&self.outs));
            call!(a, 9, (P, P, *const *const c_char, *const P, usize, *const *const c_char, usize, *mut P), self.s, a.run, ni.as_ptr(), i.0.as_ptr(), i.0.len(), no.as_ptr(), no.len(), o.0.as_mut_ptr())?; trace(|| format!("net {} {:.0} ms", self.name, (now() - t0) * 1000.0));
            o.0.iter().map(|&x| {
                let mut t = null_mut(); call!(a, 65, (P, *mut P), x, &mut t)?; let mut n = 0usize; let r = call!(a, 64, (P, *mut usize), t, &mut n); a.free(99, t); r?;
                let mut d: P = null_mut(); call!(a, 51, (P, *mut P), x, &mut d)?; Ok(if n == 0 { vec![] } else { std::slice::from_raw_parts(d as *const f32, n).to_vec() })
            }).collect()
        }
    }
}
impl Drop for Net { fn drop(&mut self) { unsafe { self.a.free(95, self.s) } } }

/// Writes the model once more, prepared for this very processor: what usually is worked out and copied into memory at every start then lies in a file and is only looked into.
pub fn prepare(from: &Path, to: &Path, packed: bool) -> Res<()> {
    let a = api(On::Processor(4))?; unsafe {
        let mut o = null_mut(); call!(a, 10, (*mut P), &mut o)?; let set = |k: &CStr, v: &CStr| call!(a, 130, (P, *const c_char, *const c_char), o, k.as_ptr(), v.as_ptr());
        let data = CString::new(format!("{}.data", to.file_name().unwrap_or_default().to_string_lossy()))?; let _ = std::fs::remove_file(to.with_file_name(data.to_string_lossy().as_ref()));
        call!(a, 11, (P, *const u16), o, wide(to).as_ptr())?; set(c"session.optimized_model_external_initializers_file_name", &data)?; set(c"session.optimized_model_external_initializers_min_size_in_bytes", c"1024")?;
        call!(a, 23, (P, i32), o, 2)?; // without the steps that fit one kind of processor only: those are made at the start
        if packed { set(c"session.save_external_prepacked_constant_initializers", c"1")? }
        let mut s = null_mut(); let r = call!(a, 7, (P, *const u16, P, *mut P), a.env, wide(from).as_ptr(), o, &mut s); a.free(100, o); r?; a.free(95, s); Ok(())
    }
}
