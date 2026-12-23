//! Big word lists stay in their files: Windows keeps in memory only the places that are looked at and drops them when another program needs room.
use crate::util::*;
use std::{ffi::c_void, fs::File, ops::Deref, os::windows::io::AsRawHandle, path::Path, ptr::null};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileMappingW(f: *mut c_void, a: *const c_void, protect: u32, hi: u32, lo: u32, name: *const u16) -> *mut c_void;
    fn MapViewOfFile(m: *mut c_void, access: u32, hi: u32, lo: u32, n: usize) -> *const u8;
    fn UnmapViewOfFile(p: *const u8) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
}
pub struct Map { p: *const u8, n: usize }
unsafe impl Send for Map {} unsafe impl Sync for Map {}
impl Map {
    pub fn open(p: &Path) -> Res<Map> {
        let e = |e: std::io::Error| format!("{}: {e}", p.display()); let f = File::open(p).map_err(e)?; let n = f.metadata()?.len() as usize;
        unsafe { let m = CreateFileMappingW(f.as_raw_handle() as _, null(), 2, 0, 0, null()); if m.is_null() { return Err(e(std::io::Error::last_os_error()).into()) } let v = MapViewOfFile(m, 4, 0, 0, 0); CloseHandle(m); if v.is_null() { return Err(e(std::io::Error::last_os_error()).into()) } Ok(Map { p: v, n }) }
    }
}
impl Deref for Map { type Target = [u8]; fn deref(&self) -> &[u8] { unsafe { std::slice::from_raw_parts(self.p, self.n) } } }
impl Drop for Map { fn drop(&mut self) { unsafe { UnmapViewOfFile(self.p); } } }

/// Lines sorted by their first column; columns are divided by tabs.
pub struct List(Map);
impl List {
    pub fn open(p: &Path) -> Res<List> { Ok(List(Map::open(p)?)) }
    fn line(&self, mut a: usize) -> (usize, &[u8], usize) { let d = &self.0; while a > 0 && d[a - 1] != b'\n' { a -= 1 } let n = d[a..].iter().position(|&c| c == b'\n').map_or(d.len(), |n| a + n); (a, &d[a..n], n + 1) }
    /// Where the first line with this word begins.
    fn find(&self, w: &str) -> Option<usize> {
        let (mut lo, mut hi) = (0, self.0.len());
        while lo < hi { let (a, l, next) = self.line((lo + hi) / 2); if first(l) < w.as_bytes() { lo = next } else { hi = a } }
        (lo < self.0.len() && first(self.line(lo).1) == w.as_bytes()).then_some(lo)
    }
    pub fn has(&self, w: &str) -> bool { self.find(w).is_some() }
    /// The other columns.
    pub fn get(&self, w: &str) -> Option<Vec<&str>> { self.all(w).into_iter().next() }
    pub fn all(&self, w: &str) -> Vec<Vec<&str>> {
        let mut v = vec![]; let Some(mut a) = self.find(w) else { return v };
        while a < self.0.len() { let (_, l, next) = self.line(a); if first(l) != w.as_bytes() { break } v.push(std::str::from_utf8(l).unwrap_or("").split('\t').skip(1).collect()); a = next; } v
    }
}
fn first(l: &[u8]) -> &[u8] { l.iter().position(|&c| c == b'\t').map_or(l, |n| &l[..n]) }
