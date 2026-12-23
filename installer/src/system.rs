//! What is asked from Windows: folders, free space, shortcuts, the list of programs.
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::{Path, PathBuf}};
use windows::{Win32::{Storage::FileSystem::*, System::{Com::*, LibraryLoader::*, Registry::*}, UI::Shell::*}, core::*};

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> { s.as_ref().encode_wide().chain([0]).collect() }
fn known(id: &GUID) -> Option<PathBuf> { unsafe { let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as *const c_void)); s.map(PathBuf::from) } }
pub fn free(p: &Path) -> u64 { let mut d = Some(p); while let Some(x) = d { if x.exists() { let mut n = 0; unsafe { let _ = GetDiskFreeSpaceExW(PCWSTR(wide(x).as_ptr()), Some(&mut n), None, None); } return n } d = x.parent() } 0 }
/// The usual place for programs of one person; if there is no room for it, the disk with the most room.
pub fn place(need: u64) -> PathBuf {
    let usual = known(&FOLDERID_LocalAppData).unwrap_or_else(|| "C:\\".into()).join("Programs").join("Lingo"); if free(&usual) > need + 20_000_000_000 { return usual }
    let disks = unsafe { GetLogicalDrives() }; (0..26).filter(|i| disks >> i & 1 == 1).map(|i| format!("{}:\\", (b'A' + i as u8) as char)).filter(|d| unsafe { GetDriveTypeW(PCWSTR(wide(d).as_ptr())) } == 3).max_by_key(|d| free(Path::new(d))).filter(|d| free(Path::new(d)) > free(&usual)).map(|d| PathBuf::from(d).join("Lingo")).unwrap_or(usual)
}
pub fn choose(now: &Path) -> Option<PathBuf> { unsafe {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?; d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?; d.SetTitle(w!("Куда поставить Lingo")).ok()?;
    if let Some(p) = now.ancestors().find(|p| p.is_dir()) && let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(p).as_ptr()), None) { let _ = d.SetFolder(&i); }
    d.Show(None).ok()?; let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as *const c_void)); s.map(PathBuf::from)
} }
/// Gigabytes of the NVIDIA card, if there is one.
pub fn card() -> Option<f64> { unsafe {
    let l = LoadLibraryW(w!("nvml.dll")).ok()?; let f = |n: PCSTR| GetProcAddress(l, n); let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(f(s!("nvmlInit_v2"))?); if init() != 0 { return None }
    let get: unsafe extern "C" fn(u32, *mut usize) -> i32 = std::mem::transmute(f(s!("nvmlDeviceGetHandleByIndex_v2"))?); let mem: unsafe extern "C" fn(usize, *mut [u64; 3]) -> i32 = std::mem::transmute(f(s!("nvmlDeviceGetMemoryInfo"))?);
    let (mut h, mut m) = (0, [0; 3]); (get(0, &mut h) == 0 && mem(h, &mut m) == 0).then_some(m[0] as f64 / (1u64 << 30) as f64)
} }

fn links() -> [Option<PathBuf>; 2] { [known(&FOLDERID_Programs), known(&FOLDERID_Desktop)].map(|d| d.map(|d| d.join("Lingo.lnk"))) }
fn target(l: &Path) -> Option<PathBuf> { unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); let s: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?; s.cast::<IPersistFile>().ok()?.Load(PCWSTR(wide(l).as_ptr()), STGM_READ).ok()?; let mut b = [0u16; 1024]; s.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?; Some(PathBuf::from(String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0)?]))) } }
/// In the Start menu, and on the desktop if wanted. A shortcut of another program with the same name is left alone.
pub fn shortcuts(dir: &Path, desktop: bool) { unsafe {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); let exe = dir.join("app").join("Lingo.exe");
    for l in links().into_iter().take(if desktop { 2 } else { 1 }).flatten() {
        let l = if l.exists() && target(&l).is_none_or(|t| t != exe) { l.with_file_name("Lingo 2.lnk") } else { l }; if l.exists() && target(&l).is_none_or(|t| t != exe) { continue }
        let _ = (|| -> Result<()> { let s: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?; s.SetPath(PCWSTR(wide(&exe).as_ptr()))?; s.SetWorkingDirectory(PCWSTR(wide(exe.parent().unwrap()).as_ptr()))?; s.SetDescription(w!("Переводит разговор на русский"))?; s.cast::<IPersistFile>()?.Save(PCWSTR(wide(&l).as_ptr()), true) })();
    }
} }
pub fn no_shortcuts(dir: &Path) { for l in links().into_iter().flatten() { for l in [l.with_file_name("Lingo 2.lnk"), l] { if target(&l).is_some_and(|t| t.starts_with(dir)) { let _ = std::fs::remove_file(l); } } } }

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Lingo");
/// So that Lingo is in "Installed apps" and can be removed from there.
pub fn register(dir: &Path, size: u64) {
    let text = |n: PCWSTR, v: String| unsafe { let v = wide(v); let _ = RegSetKeyValueW(HKEY_CURRENT_USER, KEY, n, REG_SZ.0, Some(v.as_ptr() as *const c_void), (v.len() * 2) as u32); }; let number = |n: PCWSTR, v: u32| unsafe { let _ = RegSetKeyValueW(HKEY_CURRENT_USER, KEY, n, REG_DWORD.0, Some(&v as *const u32 as *const c_void), 4); };
    text(w!("DisplayName"), "Lingo".into()); text(w!("DisplayVersion"), env!("CARGO_PKG_VERSION").into()); text(w!("DisplayIcon"), dir.join("app").join("Lingo.exe").display().to_string()); text(w!("InstallLocation"), dir.display().to_string());
    text(w!("UninstallString"), format!("\"{}\" --uninstall", dir.join("uninstall.exe").display())); number(w!("EstimatedSize"), (size / 1024) as u32); number(w!("NoModify"), 1); number(w!("NoRepair"), 1);
}
pub fn unregister() { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, KEY); } }
