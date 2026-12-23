//! Helper programs: they close together with the app even after a crash, and Windows does not slow them down behind a game.
use std::{ffi::c_void, os::windows::io::AsRawHandle, process::Child, sync::LazyLock};
type H = *mut c_void;

#[repr(C)] #[derive(Default)] struct Basic { a: i64, b: i64, flags: u32, min: usize, max: usize, active: u32, aff: usize, pri: u32, sched: u32 }
#[repr(C)] #[derive(Default)] struct Ext { basic: Basic, io: [u64; 6], mem: [usize; 4] }
#[repr(C)] struct State { version: u32, control: u32, state: u32 }

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(a: *const c_void, n: *const u16) -> H;
    fn SetInformationJobObject(j: H, c: i32, i: *const Ext, l: u32) -> i32;
    fn AssignProcessToJobObject(j: H, p: H) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> H;
    fn CloseHandle(h: H) -> i32;
    fn SetPriorityClass(p: H, c: u32) -> i32;
    fn SetProcessInformation(p: H, c: i32, s: *const State, l: u32) -> i32;
    fn K32EmptyWorkingSet(p: H) -> i32;
    fn GetCurrentProcess() -> H;
    fn K32GetProcessMemoryInfo(p: H, m: *mut Memory, n: u32) -> i32;
}
#[link(name = "gdi32")] unsafe extern "system" { fn D3DKMTSetProcessSchedulingPriorityClass(p: H, c: i32) -> i32; }

struct Job(H); unsafe impl Send for Job {} unsafe impl Sync for Job {}
static JOB: LazyLock<Job> = LazyLock::new(|| unsafe {
    let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
    let e = Ext { basic: Basic { flags: 0x2000, ..Default::default() }, ..Default::default() };
    SetInformationJobObject(j, 9, &e, size_of::<Ext>() as u32); Job(j)
});

pub fn guard(p: &Child) { unsafe { AssignProcessToJobObject(JOB.0, p.as_raw_handle() as H); } }

fn with(pid: u32, f: impl FnOnce(H)) { unsafe { if pid == std::process::id() { return f(GetCurrentProcess()); } let h = OpenProcess(0x1F_FFFF, 0, pid); if !h.is_null() { f(h); CloseHandle(h); } } }
/// Live subtitles cannot wait: opt out of the slow cores for our own processes.
pub fn full_speed(pid: u32) { with(pid, |h| unsafe { SetPriorityClass(h, 0x8000); let s = State { version: 1, control: 5, state: 0 }; SetProcessInformation(h, 4, &s, size_of::<State>() as u32); }) }
/// Ahead of a game on the video card. Works only after the process has opened the card.
pub fn first_on_card(pid: u32) { with(pid, |h| unsafe { for c in [4, 3] { if D3DKMTSetProcessSchedulingPriorityClass(h, c) == 0 { break } } }) }
/// Loading takes several times more memory than using: give the rest back.
pub fn trim(pid: u32) { with(pid, |h| unsafe { K32EmptyWorkingSet(h); }) }
pub fn trim_self() { trim(std::process::id()) }

#[repr(C)] #[derive(Default)] struct Memory { n: u32, faults: u32, peak: usize, now: usize, q: [usize; 4], file: usize, top: usize, own: usize }
/// Megabytes of this program: in memory now, the most so far, reserved.
pub fn memory() -> (usize, usize, usize) { let mut m = Memory::default(); unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size_of::<Memory>() as u32); } (m.now >> 20, m.peak >> 20, m.own >> 20) }
