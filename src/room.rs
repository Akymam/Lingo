//! How busy the computer is with other programs.
use std::sync::OnceLock;
use windows::{Win32::System::{LibraryLoader::{GetProcAddress, LoadLibraryW}, SystemInformation::*}, core::*};

/// Gigabytes: used on the video card by everything, free on it, free ordinary memory, free reserve (memory + page file).
#[derive(Clone, Copy, Debug)] pub struct Room { pub used: f64, pub free: f64, pub ram: f64, pub reserve: f64 }

type MemoryOf = unsafe extern "C" fn(usize, *mut [u64; 3]) -> i32;
fn card() -> Option<&'static (MemoryOf, usize)> {
    static C: OnceLock<Option<(MemoryOf, usize)>> = OnceLock::new();
    C.get_or_init(|| unsafe {
        let l = LoadLibraryW(w!("nvml.dll")).ok()?; let f = |n: PCSTR| GetProcAddress(l, n); let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(f(s!("nvmlInit_v2"))?); init();
        let get: unsafe extern "C" fn(u32, *mut usize) -> i32 = std::mem::transmute(f(s!("nvmlDeviceGetHandleByIndex_v2"))?); let mut h = 0; if get(0, &mut h) != 0 { return None } let m: MemoryOf = std::mem::transmute(f(s!("nvmlDeviceGetMemoryInfo"))?); Some((m, h))
    }).as_ref()
}
pub fn look() -> Room {
    const G: f64 = (1u64 << 30) as f64; let mut r = Room { used: 0.0, free: 99.0, ram: 99.0, reserve: 99.0 };
    unsafe {
        if let Some((f, h)) = card() { let mut m = [0; 3]; if f(*h, &mut m) == 0 { r.free = m[1] as f64 / G; r.used = m[2] as f64 / G } }
        let mut s = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() }; if GlobalMemoryStatusEx(&mut s).is_ok() { r.ram = s.ullAvailPhys as f64 / G; r.reserve = s.ullAvailPageFile as f64 / G }
    }
    r
}
