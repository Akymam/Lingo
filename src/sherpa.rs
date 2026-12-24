//! Safe wrappers of the speech library: recognition, pauses, voice prints, simple voices. Everything runs on the processor.
use crate::{ffi::*, quiet::fast, util::*};
use std::{ffi::{CStr, CString, c_int}, path::Path, sync::Mutex};

/// Keeps the strings alive while the library reads its settings.
#[derive(Default)] struct Keep(Vec<CString>);
impl Keep {
    fn s(&mut self, s: impl AsRef<str>) -> Str { self.0.push(CString::new(s.as_ref()).unwrap_or_default()); self.0.last().unwrap().as_ptr() }
    fn p(&mut self, p: impl AsRef<Path>) -> Str { self.s(p.as_ref().to_string_lossy()) }
}
fn blank<T>() -> T { unsafe { std::mem::zeroed() } }
unsafe fn text(p: Str) -> String { if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() } }

pub const RATE: usize = 16000;

#[derive(Clone, Debug)] pub struct Tok { pub s: String, pub t: f64, pub end: f64 }

pub struct Ear { p: *const Asr, one: Mutex<()> }
unsafe impl Send for Ear {} unsafe impl Sync for Ear {}

#[derive(Clone, Copy, PartialEq)] pub enum Kind { /** English and French */ World, /** another opinion about English */ Second, /** the user's Russian */ Mine }

impl Ear {
    pub fn new(kind: Kind) -> Res<Ear> {
        crate::quiet::apply();
        let mine = kind == Kind::Mine;
        let d = if mine { ROOT.join("models/my/ear") } else {
            let what = if kind == Kind::World { "-v3-" } else { "ultra" };
            std::fs::read_dir(ROOT.join("models/asr"))?.flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains(what)).ok_or("Нет файлов распознавания речи")?
        };
        if !crate::quiet::there(&d.join("encoder.int8.onnx")) { return Err("Нет файлов распознавания речи".into()) }
        let mut k = Keep::default(); let mut c: OfflineRecognizerConfig = blank();
        c.feat_config = FeatureConfig { sample_rate: RATE as c_int, feature_dim: if mine { 64 } else { 80 } };
        let m = &mut c.model_config;
        m.transducer.encoder = k.p(fast(&d.join("encoder.int8.onnx"), true));
        m.transducer.decoder = k.p(d.join(if mine { "decoder.onnx" } else { "decoder.int8.onnx" }));
        m.transducer.joiner = k.p(d.join(if mine { "joiner.onnx" } else { "joiner.int8.onnx" }));
        m.tokens = k.p(d.join("tokens.txt")); m.model_type = k.s("nemo_transducer"); m.provider = k.s("cpu"); m.num_threads = 4;
        c.decoding_method = k.s("greedy_search"); c.blank_penalty = var("LT_BLANK").and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let p = unsafe { SherpaOnnxCreateOfflineRecognizer(&c) };
        if p.is_null() { return Err("Распознавание речи не запустилось".into()); }
        let e = Ear { p, one: Mutex::new(()) }; e.hear(&vec![0.0; RATE]); Ok(e)
    }
    fn run<T>(&self, a: &[f32], f: impl FnOnce(&OfflineRecognizerResult) -> T) -> T {
        unsafe {
            let s = SherpaOnnxCreateOfflineStream(self.p);
            SherpaOnnxAcceptWaveformOffline(s, RATE as c_int, a.as_ptr(), a.len() as c_int);
            { let _g = lock(&self.one); SherpaOnnxDecodeOfflineStream(self.p, s); }
            let r = SherpaOnnxGetOfflineStreamResult(s); let v = f(&*r);
            SherpaOnnxDestroyOfflineRecognizerResult(r); SherpaOnnxDestroyOfflineStream(s); v
        }
    }
    pub fn hear(&self, a: &[f32]) -> Vec<Tok> {
        self.run(a, |r| unsafe {
            if r.tokens_arr.is_null() || r.timestamps.is_null() { return vec![]; }
            (0..r.count as usize).map(|i| {
                let t = *r.timestamps.add(i) as f64; let d = if r.durations.is_null() { 0.0 } else { *r.durations.add(i) as f64 };
                Tok { s: text(*r.tokens_arr.add(i)).replace('\u{2581}', " "), t, end: t + if d > 0.0 { d.min(0.6) } else { 0.1 } }
            }).collect()
        })
    }
    /// Just the words of a finished phrase.
    pub fn text(&self, a: &[f32]) -> String {
        if a.len() < 8000 { return String::new(); }
        let mut b = a.to_vec(); b.resize(a.len() + 3200, 0.0); self.run(&b, |r| unsafe { text(r.text) }).trim().into()
    }
}
impl Drop for Ear { fn drop(&mut self) { unsafe { SherpaOnnxDestroyOfflineRecognizer(self.p) } } }

pub struct Pauses(*const Vad);
unsafe impl Send for Pauses {}
impl Pauses {
    pub fn new(silence: f32) -> Res<Pauses> {
        let mut k = Keep::default(); let mut c: VadModelConfig = blank();
        c.sample_rate = RATE as c_int; c.num_threads = 1; c.provider = k.s("cpu");
        c.silero_vad = SileroVadModelConfig { model: k.p(ROOT.join("models/vad/silero_vad.onnx")), threshold: 0.5, min_silence_duration: silence, min_speech_duration: 0.15, window_size: 512, max_speech_duration: 600.0 };
        let p = unsafe { SherpaOnnxCreateVoiceActivityDetector(&c, 60.0) };
        if p.is_null() { Err("Не нашёл models/vad".into()) } else { Ok(Pauses(p)) }
    }
    /// Takes 512 samples; is somebody talking?
    pub fn talking(&mut self, w: &[f32]) -> bool { unsafe {
        SherpaOnnxVoiceActivityDetectorAcceptWaveform(self.0, w.as_ptr(), w.len() as c_int);
        while SherpaOnnxVoiceActivityDetectorEmpty(self.0) == 0 { SherpaOnnxVoiceActivityDetectorPop(self.0) }
        SherpaOnnxVoiceActivityDetectorDetected(self.0) != 0
    } }
    pub fn reset(&mut self) { unsafe { SherpaOnnxVoiceActivityDetectorReset(self.0); SherpaOnnxVoiceActivityDetectorClear(self.0) } }
}
impl Drop for Pauses { fn drop(&mut self) { unsafe { SherpaOnnxDestroyVoiceActivityDetector(self.0) } } }

pub struct Prints { p: *const Ex, dim: usize }
unsafe impl Send for Prints {} unsafe impl Sync for Prints {}
impl Prints {
    pub fn new() -> Res<Prints> {
        let mut k = Keep::default(); let c = SpeakerEmbeddingExtractorConfig { model: k.p(fast(&ROOT.join("models/speaker/campplus.onnx"), true)), num_threads: 2, debug: 0, provider: k.s("cpu") };
        unsafe { let p = SherpaOnnxCreateSpeakerEmbeddingExtractor(&c); if p.is_null() { return Err("Не нашёл models/speaker".into()); } Ok(Prints { p, dim: SherpaOnnxSpeakerEmbeddingExtractorDim(p) as usize }) }
    }
    /// The print of a voice, of length one.
    pub fn of(&self, a: &[f32]) -> Option<Vec<f32>> { unsafe {
        let s = SherpaOnnxSpeakerEmbeddingExtractorCreateStream(self.p);
        SherpaOnnxOnlineStreamAcceptWaveform(s, RATE as c_int, a.as_ptr(), a.len() as c_int); SherpaOnnxOnlineStreamInputFinished(s);
        let mut r = None;
        if SherpaOnnxSpeakerEmbeddingExtractorIsReady(self.p, s) != 0 {
            let v = SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding(self.p, s);
            if !v.is_null() { r = Some(norm(std::slice::from_raw_parts(v, self.dim))); SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding(v); }
        }
        SherpaOnnxDestroyOnlineStream(s); r
    } }
}
impl Drop for Prints { fn drop(&mut self) { unsafe { SherpaOnnxDestroySpeakerEmbeddingExtractor(self.p) } } }
pub fn norm(v: &[f32]) -> Vec<f32> { let k = 1.0 / (v.iter().map(|x| x * x).sum::<f32>().sqrt() + 1e-9); v.iter().map(|x| x * k).collect() }

/// A ready-made voice: clean English for the user's microphone, or the simple Russian one for emergencies.
pub struct Mouth { p: *const Tts, one: Mutex<()>, pub rate: usize }
unsafe impl Send for Mouth {} unsafe impl Sync for Mouth {}
impl Mouth {
    fn make(k: Keep, mut c: OfflineTtsConfig, provider: Str) -> Res<Mouth> {
        c.model.num_threads = var("LT_THREADS").and_then(|v| v.parse().ok()).unwrap_or(4); c.model.provider = provider; c.max_num_sentences = 1; if c.silence_scale == 0.0 { c.silence_scale = 0.2 }
        unsafe { let p = SherpaOnnxCreateOfflineTts(&c); drop(k); if p.is_null() { return Err("Голос не запустился".into()); } Ok(Mouth { p, one: Mutex::new(()), rate: SherpaOnnxOfflineTtsSampleRate(p) as usize }) }
    }
    pub fn english() -> Res<Mouth> {
        crate::quiet::apply();
        let d = ROOT.join("models/my/voice"); let mut k = Keep::default(); let mut c: OfflineTtsConfig = blank(); let q = &mut c.model.kokoro;
        q.model = k.p(fast(&d.join("model.onnx"), true)); q.voices = k.p(d.join("voices.bin")); q.tokens = k.p(d.join("tokens.txt")); q.data_dir = k.p(d.join("espeak-ng-data")); q.lexicon = k.p(d.join("lexicon-us-en.txt")); q.length_scale = 1.0;
        let cpu = k.s("cpu"); Self::make(k, c, cpu)
    }
    /// A French voice, only to check that French is understood.
    pub fn french() -> Res<Mouth> {
        crate::quiet::apply(); let d = ROOT.join("models/my/voice"); let mut k = Keep::default(); let mut c: OfflineTtsConfig = blank(); let q = &mut c.model.kokoro;
        q.model = k.p(fast(&d.join("model.onnx"), true)); q.voices = k.p(d.join("voices.bin")); q.tokens = k.p(d.join("tokens.txt")); q.data_dir = k.p(d.join("espeak-ng-data")); q.lang = k.s("fr"); q.length_scale = 1.0;
        let cpu = k.s("cpu"); Self::make(k, c, cpu)
    }
    /// The simple voice for emergencies is not in every copy.
    pub fn spare() -> bool { ROOT.join("models/tts").is_dir() }
    pub fn plain_russian() -> Res<Mouth> {
        let d = std::fs::read_dir(ROOT.join("models/tts"))?.flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("irina")).ok_or("Нет запасного голоса")?;
        let model = std::fs::read_dir(&d)?.flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "onnx")).ok_or("Нет запасного голоса")?;
        let mut k = Keep::default(); let mut c: OfflineTtsConfig = blank(); let v = &mut c.model.vits;
        v.model = k.p(model); v.tokens = k.p(d.join("tokens.txt")); v.data_dir = k.p(ROOT.join("models/my/voice/espeak-ng-data")); v.noise_scale = 0.667; v.noise_scale_w = 0.8; v.length_scale = 1.0;
        let cpu = k.s("cpu"); Self::make(k, c, cpu)
    }
    pub fn say(&self, t: &str, who: i32, speed: f32) -> Vec<f32> { unsafe {
        let _g = lock(&self.one); let c = CString::new(t.replace('\0', " ")).unwrap();
        let a = SherpaOnnxOfflineTtsGenerate(self.p, c.as_ptr(), who, speed); if a.is_null() { return vec![]; }
        let r = if (*a).samples.is_null() { vec![] } else { std::slice::from_raw_parts((*a).samples, (*a).n as usize).to_vec() };
        SherpaOnnxDestroyOfflineTtsGeneratedAudio(a); r
    } }
}
impl Drop for Mouth { fn drop(&mut self) { unsafe { SherpaOnnxDestroyOfflineTts(self.p) } } }
