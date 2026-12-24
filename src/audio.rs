//! Sound devices: the sound of one program, the microphone, the headphones, the virtual microphone. All of it is 32-bit sound, one channel; Windows converts.
use crate::util::*;
use std::{collections::{HashMap, HashSet}, mem::ManuallyDrop, sync::{Arc, Condvar, Mutex, atomic::{AtomicBool, Ordering::*}}, time::Instant};
use windows::{Win32::{Devices::FunctionDiscovery::*, Foundation::*, Media::Audio::{Endpoints::*, *}, System::{Com::{StructuredStorage::*, *}, Diagnostics::ToolHelp::*, Threading::*}}, core::*};

pub const ALL: &str = "*";
#[derive(Clone, PartialEq, Debug)] pub struct Source { pub key: String, pub title: String }

/// Every thread that touches a device says so once.
fn com() { thread_local!(static ON: () = unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }); ON.with(|_| ()) }
fn devices() -> Res<IMMDeviceEnumerator> { com(); Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? }) }
fn id(d: &IMMDevice) -> Res<String> { unsafe { let p = d.GetId()?; let s = p.to_string()?; CoTaskMemFree(Some(p.0 as _)); Ok(s) } }
fn device(id: &str) -> Res<IMMDevice> { Ok(unsafe { devices()?.GetDevice(&HSTRING::from(id))? }) }
fn list(flow: EDataFlow) -> Vec<IMMDevice> { (|| -> Res<Vec<IMMDevice>> { unsafe { let c = devices()?.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?; Ok((0..c.GetCount()?).filter_map(|i| c.Item(i).ok()).collect()) } })().unwrap_or_default() }
/// The headphones that Windows uses now.
pub fn main_out() -> Res<String> { id(&unsafe { devices()?.GetDefaultAudioEndpoint(eRender, eConsole)? }) }
fn volume(d: &IMMDevice) -> Res<IAudioEndpointVolume> { Ok(unsafe { d.Activate(CLSCTX_ALL, None)? }) }

// ---- programs ----

const NICE: [(&str, &str); 16] = [("Discord", "Discord"), ("DiscordPTB", "Discord PTB"), ("DiscordCanary", "Discord Canary"), ("chrome", "Google Chrome"), ("msedge", "Microsoft Edge"), ("firefox", "Firefox"), ("browser", "Яндекс Браузер"),
    ("opera", "Opera"), ("Telegram", "Telegram"), ("Zoom", "Zoom"), ("ms-teams", "Microsoft Teams"), ("vlc", "VLC"), ("Spotify", "Spotify"), ("steam", "Steam"), ("slack", "Slack"), ("deadlock", "Deadlock")];
pub fn title(k: &str) -> String { nice(k).unwrap_or(k).into() }
fn nice(k: &str) -> Option<&'static str> { NICE.iter().find(|n| n.0.eq_ignore_ascii_case(k)).map(|n| n.1) }
fn same(a: &str, b: &str) -> bool { a.to_lowercase() == b.to_lowercase() }

struct Proc { name: String, parent: u32 }
fn programs() -> HashMap<u32, Proc> {
    let mut r = HashMap::new();
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return r };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() }; let mut ok = Process32FirstW(h, &mut e).is_ok();
        while ok { let n = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|c| *c == 0).unwrap_or(260)]); r.insert(e.th32ProcessID, Proc { name: n.strip_suffix(".exe").or(n.strip_suffix(".EXE")).unwrap_or(&n).into(), parent: e.th32ParentProcessID }); ok = Process32NextW(h, &mut e).is_ok(); }
        let _ = CloseHandle(h);
    }
    r
}
/// Names of the programs that are running, in small letters.
pub fn running() -> HashSet<String> { programs().into_values().map(|p| p.name.to_lowercase()).collect() }
/// Programs that use the device: (process, sounds right now).
fn sessions(d: &IMMDevice) -> Vec<(u32, bool)> {
    (|| -> Res<Vec<(u32, bool)>> { unsafe {
        let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?; let e = m.GetSessionEnumerator()?; let mut r = vec![];
        for i in 0..e.GetCount()? { let s = e.GetSession(i)?; let on = s.GetState()? == AudioSessionStateActive; let s: IAudioSessionControl2 = s.cast()?; if s.IsSystemSoundsSession() == S_OK { continue } if let Ok(p) = s.GetProcessId() && p != 0 { r.push((p, on)) } }
        Ok(r)
    } })().unwrap_or_default()
}
fn sounding() -> Vec<u32> { let mut a: Vec<(u32, bool)> = list(eRender).iter().flat_map(sessions).collect(); a.sort_by_key(|x| !x.1); let mut seen = HashSet::new(); a.into_iter().map(|x| x.0).filter(|p| seen.insert(*p)).collect() }

/// What can be listened to. `keep`: the one chosen before stays in the list.
pub fn sources(keep: &str) -> Vec<Source> {
    let p = programs(); let mut keys: Vec<String> = vec!["Discord".into()]; let mut add = |k: &str| if !k.is_empty() && !keys.iter().any(|x| same(x, k)) { keys.push(k.into()) };
    for x in p.values() { if x.name.starts_with("Discord") && nice(&x.name).is_some() { add(&x.name) } }
    for i in sounding() { if i != std::process::id() && let Some(x) = p.get(&i) { add(&x.name) } }
    if keep != ALL { add(keep) }
    let mut r: Vec<Source> = keys.into_iter().map(|k| { let on = p.values().any(|x| same(&x.name, &k)); let t = nice(&k).unwrap_or(&k).to_string(); Source { title: if on { t } else { t + " (не запущен)" }, key: k } }).collect();
    r.sort_by_key(|s| (!s.key.starts_with("Discord"), s.title.to_lowercase())); r.push(Source { key: ALL.into(), title: "Весь компьютер".into() }); r
}

/// Top process of the program: its whole tree is captured (Discord plays sound from a child process).
pub fn find_root(key: &str) -> Option<u32> {
    let p = programs(); let is = |i: &u32| p.get(i).is_some_and(|x| same(&x.name, key));
    let mut i = sounding().into_iter().find(is).or_else(|| p.keys().copied().find(is))?;
    for _ in 0..20 { let x = &p[&i]; match p.get(&x.parent) { Some(q) if same(&q.name, &x.name) => i = x.parent, _ => break } }
    Some(i)
}

// ---- sound in ----

const CONVERT: u32 = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
fn format(rate: u32) -> WAVEFORMATEX { WAVEFORMATEX { wFormatTag: 3, nChannels: 1, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 } }
struct Event(HANDLE); impl Event { fn new() -> Res<Event> { Ok(Event(unsafe { CreateEventW(None, false, false, None)? })) } fn wait(&self, ms: u32) { unsafe { WaitForSingleObject(self.0, ms); } } } impl Drop for Event { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }

/// Takes everything that has come; gives how many samples.
fn drain(c: &IAudioCaptureClient, got: &mut dyn FnMut(&[f32])) -> Res<usize> {
    let mut all = 0;
    unsafe { while c.GetNextPacketSize()? > 0 {
        let (mut p, mut n, mut f) = (std::ptr::null_mut(), 0, 0); c.GetBuffer(&mut p, &mut n, &mut f, None, None)?; let k = n as usize;
        if f & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() { got(&vec![0.0; k]) } else { got(std::slice::from_raw_parts(p as *const f32, k)) }
        c.ReleaseBuffer(n)?; all += k;
    } }
    Ok(all)
}

type Ready = Arc<(Mutex<bool>, Condvar)>;
#[implement(IActivateAudioInterfaceCompletionHandler)] struct Handler(Ready);
impl IActivateAudioInterfaceCompletionHandler_Impl for Handler_Impl { fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> { *lock(&self.0.0) = true; self.0.1.notify_all(); Ok(()) } }

fn program_sound(pid: u32, exclude: bool) -> Res<IAudioClient> {
    com();
    let mut a = AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: if exclude { PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE } else { PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } } } };
    // a "blob" property; it points to our own memory, so it must not be freed as one
    let mut v = ManuallyDrop::new(PROPVARIANT::default()); unsafe { let b = &mut *v as *mut PROPVARIANT as *mut u8; (b as *mut u16).write(65); (b.add(8) as *mut u32).write(size_of_val(&a) as u32); (b.add(16) as *mut *mut u8).write(&mut a as *mut _ as *mut u8); }
    let r: Ready = Default::default(); let h: IActivateAudioInterfaceCompletionHandler = Handler(r.clone()).into();
    unsafe {
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*v), &h)?;
        if r.1.wait_timeout_while(lock(&r.0), std::time::Duration::from_secs(5), |d| !*d).map_or(true, |x| x.1.timed_out()) { return Err("Windows не открыла захват звука.".into()); }
        let mut hr = HRESULT(0); let mut o = None; op.GetActivateResult(&mut hr, &mut o)?; hr.ok()?; Ok(o.ok_or("нет звука")?.cast()?)
    }
}

/// The sound of one program with its children (or of everything except it), 16000 a second.
pub struct Capture { stop: Arc<AtomicBool>, t: Option<std::thread::JoinHandle<()>> }
impl Capture {
    pub fn start(pid: u32, exclude: bool, mut got: impl FnMut(Vec<f32>) + Send + 'static, failed: impl FnOnce(String) + Send + 'static) -> Res<Capture> {
        let stop = Arc::new(AtomicBool::new(false)); let s = stop.clone(); let (tx, rx) = crossbeam_channel::bounded::<std::result::Result<(), String>>(1);
        let t = std::thread::Builder::new().name("program sound".into()).spawn(move || {
            let r = (|| -> Res<()> { unsafe {
                let c = program_sound(pid, exclude)?; c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | CONVERT, 2_000_000, 0, &format(16000), None)?;
                let e = Event::new()?; c.SetEventHandle(e.0)?; let cap: IAudioCaptureClient = c.GetService()?; c.Start()?; let _ = tx.send(Ok(()));
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
                // A silent program may give nothing at all: fill the gap, so that pauses are noticed and the last phrase gets finished.
                let t = Instant::now(); let mut sent = 0i64;
                while !s.load(Relaxed) {
                    e.wait(40); sent += drain(&cap, &mut |a| got(a.to_vec()))? as i64;
                    let due = (t.elapsed().as_secs_f64() * 16000.0) as i64;
                    if due - sent > 4800 { let n = due - sent - 1600; got(vec![0.0; n as usize]); sent += n; } else if sent > due { sent = due }
                }
                let _ = c.Stop(); Ok(())
            } })();
            if let Err(e) = r && tx.send(Err(e.to_string())).is_err() { failed(e.to_string()) }
        })?;
        match rx.recv() { Ok(Ok(())) => Ok(Capture { stop, t: Some(t) }), Ok(Err(e)) => Err(e.into()), Err(_) => Err("захват звука не открылся".into()) }
    }
}
impl Drop for Capture { fn drop(&mut self) { self.stop.store(true, Relaxed); if let Some(t) = self.t.take() && t.thread().id() != std::thread::current().id() { let _ = t.join(); } } }

/// Listens to a device, 16000 a second, until `tick` says no. `out`: to what plays in it. `tick` is called twice a second with the volume in dB.
pub fn listen(dev: &str, out: bool, got: &mut dyn FnMut(&[f32]), tick: &mut dyn FnMut(f32) -> bool) -> Res<()> {
    let d = device(dev)?; let v = volume(&d)?;
    unsafe {
        let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?; c.Initialize(AUDCLNT_SHAREMODE_SHARED, CONVERT | if out { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 }, 200_000, 0, &format(16000), None)?;
        let e = Event::new()?; c.SetEventHandle(e.0)?; let cap: IAudioCaptureClient = c.GetService()?; c.Start()?; let mut t = Instant::now() - std::time::Duration::from_secs(1);
        loop {
            if t.elapsed().as_millis() > 500 { t = Instant::now(); let db = if v.GetMute().is_ok_and(|m| m.as_bool()) && out { -90.0 } else { v.GetMasterVolumeLevel()? }; if !tick(db) { let _ = c.Stop(); return Ok(()); } }
            e.wait(100); drain(&cap, got)?;
        }
    }
}

// ---- sound out ----

/// Plays, 48000 a second, until `read` says that there is nothing more or `go` says no. No device: the one that Windows uses, and it follows the choice of another one.
pub fn play(dev: Option<&str>, ms: i64, read: &mut dyn FnMut(&mut [f32]) -> bool, go: &dyn Fn() -> bool) -> Res<()> {
    let name = match dev { Some(d) => d.to_string(), None => main_out()? }; let d = device(&name)?;
    unsafe {
        let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?; c.Initialize(AUDCLNT_SHAREMODE_SHARED, CONVERT, ms * 10_000, 0, &format(48000), None)?;
        let e = Event::new()?; c.SetEventHandle(e.0)?; let r: IAudioRenderClient = c.GetService()?; let size = c.GetBufferSize()?; let mut t = Instant::now(); let mut on = false;
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        loop {
            let n = size - c.GetCurrentPadding()?;
            if n > 0 { let p = r.GetBuffer(n)?; let more = read(std::slice::from_raw_parts_mut(p as *mut f32, n as usize)); r.ReleaseBuffer(n, 0)?; if !more { std::thread::sleep(std::time::Duration::from_millis(ms as u64)); break } }
            if !on { c.Start()?; on = true }
            e.wait(200); if !go() { break }
            if dev.is_none() && t.elapsed().as_millis() > 700 { t = Instant::now(); if main_out()? != name { break } }
        }
        let _ = c.Stop(); Ok(())
    }
}

// ---- the virtual microphone: what is played into its "speaker" is heard by other programs as a microphone ----

const CABLES: [&str; 5] = ["VB-Audio Virtual Cable", "MagicMic Virtual Audio Device", "Virtual Audio Driver", "Virtual Audio Cable", "Steam Streaming Microphone"];
#[derive(Clone)] pub struct Cable { pub speaker: String, pub mic: String }

fn driver(d: &IMMDevice) -> String { (|| -> Res<String> { unsafe { let v = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_DeviceInterface_FriendlyName)?; Ok(v.to_string()) } })().unwrap_or_default() }
fn is_cable(d: &IMMDevice) -> bool { let n = driver(d); CABLES.iter().any(|k| n.contains(k)) }

pub fn cable() -> Option<Cable> {
    let (a, b) = (list(eRender), list(eCapture)); let find = |l: &[IMMDevice], k: &str| l.iter().find(|d| driver(d).contains(k)).and_then(|d| id(d).ok());
    CABLES.iter().find_map(|k| Some(Cable { speaker: find(&a, k)?, mic: find(&b, k)? }))
}
pub fn full_volume(dev: &str) -> Res<()> { let v = volume(&device(dev)?)?; unsafe { v.SetMute(false, std::ptr::null())?; v.SetMasterVolumeLevelScalar(1.0, std::ptr::null())?; } Ok(()) }
/// Programs that are listening to this microphone right now.
pub fn listeners(mic: &str) -> Vec<String> {
    let Ok(d) = device(mic) else { return vec![] }; let p = programs(); let mut r: Vec<String> = sessions(&d).into_iter().filter(|s| s.1).filter_map(|s| p.get(&s.0)).map(|x| x.name.clone()).filter(|n| !["Idle", "svchost", "audiodg", "Lingo", "System"].contains(&n.as_str())).collect(); r.dedup(); r
}

// ---- which microphone Windows gives to programs. While the user speaks through the app it is the virtual one, afterwards the real one again ----

const ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];
fn kept() -> std::path::PathBuf { ROOT.join("mic.txt") } // the real microphones: is there only while they are replaced
fn mic_now(r: ERole) -> Option<IMMDevice> { unsafe { devices().ok()?.GetDefaultAudioEndpoint(eCapture, r).ok() } }

pub fn given_mic() -> Option<String> { mic_now(eCommunications).and_then(|d| id(&d).ok()) }
/// The microphone the person really speaks into.
pub fn default_is(mic: &str) -> bool { ROLES.iter().all(|r| mic_now(*r).and_then(|d| id(&d).ok()).is_some_and(|i| i == mic)) }
pub fn real_mic() -> Option<String> {
    for r in [eCommunications, eConsole] { if let Some(d) = mic_now(r) && !is_cable(&d) { return id(&d).ok(); } }
    if let Ok(t) = std::fs::read_to_string(kept()) && let Some(l) = t.lines().rev().find(|l| !l.is_empty()) { return Some(l.into()); }
    list(eCapture).iter().find(|d| !is_cable(d)).and_then(|d| id(d).ok())
}
pub fn replace_mic(with: &str) -> Res<()> {
    if !kept().exists() { std::fs::write(kept(), ROLES.map(|r| mic_now(r).and_then(|d| id(&d).ok()).unwrap_or_default()).join("\n"))?; }
    set_mic_all(with)
}
/// Also called at the start: after a crash the real microphone must not stay replaced.
pub fn restore_mic() { restore_default(); route_mic(ALL, "", &|| true); }
pub fn restore_default() {
    let Ok(t) = std::fs::read_to_string(kept()) else { return };
    for (r, old) in ROLES.into_iter().zip(t.lines()) { if !old.is_empty() && mic_now(r).is_some_and(|d| is_cable(&d)) && let Err(e) = set_mic(old, r) { return log(format!("microphone: {e}")); } } // if the person chose something else meanwhile, it stays
    let _ = std::fs::remove_file(kept());
}

// ---- the same for one program: Windows keeps a microphone for every program apart ("App volume and device preferences") ----

#[interface("ab3d4648-e242-459f-b02f-541c70306324")] // Windows 11
unsafe trait IAppDevices: IUnknown {
    fn a(&self); fn b(&self); fn c(&self); fn d(&self); fn e(&self); fn f(&self); fn g(&self); fn h(&self); fn i(&self); fn j(&self); fn k(&self); fn l(&self); fn m(&self); fn n(&self); fn o(&self); fn p(&self); fn q(&self); fn r(&self); fn s(&self); fn t(&self); fn u(&self); fn v(&self);
    fn set(&self, pid: u32, flow: EDataFlow, role: ERole, dev: *mut std::ffi::c_void) -> HRESULT; fn get(&self, pid: u32, flow: EDataFlow, role: ERole, dev: *mut *mut std::ffi::c_void) -> HRESULT;
}
fn app_devices() -> Res<IAppDevices> {
    com(); let n = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
    unsafe { let mut p: *mut std::ffi::c_void = std::ptr::null_mut(); let f: IUnknown = windows::Win32::System::WinRT::RoGetActivationFactory(&n)?;
        for i in [IAppDevices::IID, GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258)] { if f.query(&i, &mut p).is_ok() && !p.is_null() { return Ok(IAppDevices::from_raw(p)) } } } // the second one is Windows 10
    Err("эта Windows не умеет выбирать микрофон для одной программы".into())
}
fn app_mic(a: &IAppDevices, pid: u32, r: ERole) -> Res<String> { unsafe { let mut p = std::ptr::null_mut(); a.get(pid, eCapture, r, &mut p).ok()?; Ok(std::mem::transmute::<*mut std::ffi::c_void, HSTRING>(p).to_string()) } }
fn set_app_mic(a: &IAppDevices, pid: u32, r: ERole, dev: &str) -> Res<()> { let h = HSTRING::from(dev); unsafe { a.set(pid, eCapture, r, std::mem::transmute_copy(&h)).ok()? } Ok(()) }
fn long_name(mic: &str) -> String { format!(r"\\?\SWD#MMDEVAPI#{mic}#{{2eef81be-33fa-4800-9670-1cd474972c3f}}") }

fn path(pid: u32) -> Option<String> { unsafe { let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?; let (mut b, mut n) = ([0u16; 1024], 1024); let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n); let _ = CloseHandle(h); r.ok()?; Some(String::from_utf16_lossy(&b[..n as usize])) } }

/// The processes that may take the microphone for this program. A game from Steam often leaves its voice chat to Steam.
/// All processes of each of them: Windows agrees only to those that have already used sound (a browser, Discord or Steam has one or two of them among many).
fn takers(key: &str) -> Vec<(Vec<u32>, String)> {
    let p = programs(); let mut names = vec![key.to_lowercase()];
    if p.values().any(|x| same(&x.name, key) && p.get(&x.parent).is_some_and(|q| same(&q.name, "steam"))) { names.push("steam".into()) }
    if names.iter().any(|n| n == "steam") { names.push("steamwebhelper".into()) } if same(key, "ms-teams") { names.push("msedgewebview2".into()) }
    let loud = sounding(); let mut r: Vec<(Vec<u32>, String)> = vec![]; for n in &names { for (i, x) in &p { if x.name.to_lowercase() == *n && let Some(f) = path(*i) { match r.iter_mut().find(|y| same(&y.1, &f)) { Some(y) => y.0.push(*i), None => r.push((vec![*i], f)) } } } }
    for y in &mut r { y.0.sort_by_key(|i| (!loud.contains(i), *i)) } r
}
/// The first process of the program that Windows agrees to. An error: all of them were refused.
fn agreed<T>(all: &[u32], f: impl Fn(u32) -> Res<T>) -> Res<T> { let mut r = Err("программа закрыта".into()); for i in all { r = f(*i); if r.is_ok() { break } } r }
/// For checks: which processes Windows agrees to change; gives them what they have already.
pub fn may_route(key: &str) { let Ok(a) = app_devices() else { return println!("no") }; for (all, f) in takers(key) { println!("{f}"); for i in all { let was = app_mic(&a, i, eConsole); println!("  {i}: {was:?} {:?}", was.as_ref().ok().map(|w| set_app_mic(&a, i, eConsole, w).map_err(|e| e.to_string()))) } } }
/// Is `name` heard as the program `key`?
pub fn speaks_for(name: &str, key: &str) -> bool { same(name, key) || takers(key).iter().any(|t| t.1.to_lowercase().ends_with(&format!("\\{}.exe", name.to_lowercase()))) }

/// Some program that is closed now has not got its microphone back yet.
pub fn mic_left() -> bool { kept_apps().exists() }
/// Only one Lingo at a time gives microphones back: the running one, otherwise its guard. None: somebody else holds it.
pub fn mic_keeper() -> Option<std::fs::File> { use std::os::windows::fs::OpenOptionsExt; std::fs::OpenOptions::new().create(true).write(true).truncate(false).share_mode(0).open(ROOT.join("mic.lock")).ok() }
fn log_once(t: String) { static SAID: Mutex<Vec<String>> = Mutex::new(vec![]); let mut g = lock(&SAID); if !g.contains(&t) { log(&t); g.push(t) } }
fn kept_apps() -> std::path::PathBuf { ROOT.join("mic-apps.txt") } // program, what it had for the three roles: is there only while it is replaced
/// The chosen program is closed or has not touched sound yet, so it has no microphone to change.
pub static WAITS: AtomicBool = AtomicBool::new(false);
/// False: this Windows cannot do it at all. Only the program `key` gets the microphone `mic`, the others get back what they had. ALL: everybody gets back.
pub fn route_mic(key: &str, mic: &str, go: &dyn Fn() -> bool) -> bool {
    static ONE: Mutex<()> = Mutex::new(()); let _one = lock(&ONE); if !go() { return false }
    let was: Vec<Vec<String>> = std::fs::read_to_string(kept_apps()).unwrap_or_default().lines().map(|l| l.split('\t').map(String::from).collect()).filter(|l: &Vec<String>| l.len() == 4).collect();
    if key == ALL && was.is_empty() { return true } let a = match app_devices() { Ok(a) => a, Err(e) => { log(format!("microphone of a program: {e}")); return false } };
    let write = |v: &[Vec<String>]| if v.is_empty() { let _ = std::fs::remove_file(kept_apps()); Ok(()) } else { std::fs::write(kept_apps(), v.iter().map(|l| l.join("\t")).collect::<Vec<_>>().join("\n")) };
    let want = if key == ALL { vec![] } else { takers(key) }; let mut left = vec![];
    for l in &was { if want.iter().any(|w| same(&w.1, &l[0])) { left.push(l.clone()); continue }
        let alive: Vec<u32> = programs().into_iter().filter(|(i, x)| l[0].to_lowercase().ends_with(&format!("\\{}.exe", x.name.to_lowercase())) && path(*i).is_some_and(|f| same(&f, &l[0]))).map(|x| x.0).collect();
        for (r, old) in ROLES.into_iter().zip(&l[1..]) { if let Err(e) = if alive.is_empty() { forget_app_mic(&l[0], r, old) } else { agreed(&alive, |i| set_app_mic(&a, i, r, old)) } { log_once(format!("microphone of {}: {e}", l[0])); if !left.contains(l) { left.push(l.clone()) } } }
        if alive.is_empty() && !left.contains(l) && std::path::Path::new(&l[0]).exists() { left.push(l.clone()) } // closed: Windows may still remember it, so once more when the program is opened
    }
    let dev = long_name(mic); let mut wait = true;
    for (n, (all, f)) in want.iter().enumerate() {
        let was_new = !left.iter().any(|l| same(&l[0], f));
        if !left.iter().any(|l| same(&l[0], f)) { let mut l = vec![f.clone()]; for r in ROLES { l.push(agreed(all, |i| app_mic(&a, i, r)).ok().filter(|d| !same(d, &dev)).unwrap_or_default()) } left.push(l); if let Err(e) = write(&left) { log(format!("mic-apps.txt: {e}")); return false } }
        let mut bad = false; let one = all.iter().copied().find(|i| app_mic(&a, *i, eConsole).is_ok());
        for r in ROLES { let Some(i) = one else { bad = true; break }; if app_mic(&a, i, r).is_ok_and(|d| same(&d, &dev)) { continue } if let Err(e) = set_app_mic(&a, i, r, &dev) { log_once(format!("microphone of {f}: {e}")); bad = true } }
        if !bad && n == 0 { wait = false } if bad && was_new { left.retain(|l| !same(&l[0], f)) } // no sound in it yet: once more a little later
    }
    let _ = write(&left); WAITS.store(wait, Relaxed); true
}
/// The program is closed, so Windows cannot be asked through it: its own note about the program is changed.
fn forget_app_mic(exe: &str, r: ERole, old: &str) -> Res<()> {
    use windows::Win32::System::Registry::*; let tail = exe.split_once(':').map_or(exe, |x| x.1).to_lowercase();
    unsafe {
        let mut root = HKEY::default(); RegOpenKeyExW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Multimedia\Audio\DefaultEndpoint"), None, KEY_READ, &mut root).ok()?;
        for i in 0.. {
            let mut n = [0u16; 256]; let mut k = 256; if RegEnumKeyExW(root, i, Some(PWSTR(n.as_mut_ptr())), &mut k, None, None, None, None).is_err() { break }
            let (mut b, mut size) = ([0u16; 1024], 2048u32); if RegGetValueW(root, PCWSTR(n.as_ptr()), None, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut size)).is_err() { continue }
            let f = String::from_utf16_lossy(&b[..(size as usize / 2).saturating_sub(1)]).to_lowercase(); if !f.ends_with(&tail) { continue }
            let mut h = HKEY::default(); RegOpenKeyExW(root, PCWSTR(n.as_ptr()), None, KEY_SET_VALUE, &mut h).ok()?; let v = HSTRING::from(format!("{:03}_{:03}", r.0, eCapture.0));
            if old.is_empty() { let _ = RegDeleteValueW(h, &v); let _ = RegDeleteValueW(h, &HSTRING::from(format!("{v}_p"))); } else { let o: Vec<u16> = old.encode_utf16().chain([0]).collect(); let _ = RegSetValueExW(h, &v, None, REG_SZ, Some(std::slice::from_raw_parts(o.as_ptr() as *const u8, o.len() * 2))); }
            let _ = RegCloseKey(h);
        }
        let _ = RegCloseKey(root);
    }
    Ok(())
}

/// The same from the window's thread, which has its own way with Windows.
pub fn restore_mic_apart() { let _ = std::thread::spawn(restore_mic).join(); }

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown { fn a(&self); fn b(&self); fn c(&self); fn d(&self); fn e(&self); fn f(&self); fn g(&self); fn h(&self); fn i(&self); fn j(&self); fn set_default(&self, id: PCWSTR, role: ERole) -> HRESULT; }
fn set_mic(id: &str, r: ERole) -> Res<()> { com(); unsafe { let c: IPolicyConfig = CoCreateInstance(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL)?; c.set_default(PCWSTR(HSTRING::from(id).as_ptr()), r).ok()?; } Ok(()) }

pub fn set_mic_all(id: &str) -> Res<()> { for r in ROLES { set_mic(id, r)? } Ok(()) }

/// If the app is killed while the microphone is replaced, this second tiny copy of it gives the real one back.
pub fn start_guard() {
    use std::os::windows::process::CommandExt; static P: Mutex<Option<std::process::Child>> = Mutex::new(None); let mut g = lock(&P);
    if g.as_mut().is_some_and(|p| matches!(p.try_wait(), Ok(None))) { return }
    if let Ok(exe) = std::env::current_exe() { match std::process::Command::new(exe).args(["--mic-guard", &std::process::id().to_string()]).creation_flags(0x0800_0000).spawn() { Ok(p) => *g = Some(p), Err(e) => log(format!("guard: {e}")) } }
}
pub fn run_guard(pid: u32) { crate::child::trim_self(); unsafe { if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) { WaitForSingleObject(h, INFINITE); let _ = CloseHandle(h); } }
    restore_mic(); while mic_left() { std::thread::sleep(std::time::Duration::from_secs(1)); let Some(_one) = mic_keeper() else { return }; route_mic(ALL, "", &|| true); }
}
