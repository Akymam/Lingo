//! Sound files for the checks.
use crate::util::*;
pub fn read(f: &str) -> Res<(Vec<f32>, usize)> {
    let b = std::fs::read(f)?; let u16_ = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize; let u32_ = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
    let (mut i, mut ch, mut rate, mut bits, mut kind) = (12, 1, 16000, 16, 1);
    while i + 8 <= b.len() {
        let n = u32_(i + 4); let d = i + 8;
        if &b[i..i + 4] == b"fmt " { kind = u16_(d); ch = u16_(d + 2); rate = u32_(d + 4); bits = u16_(d + 14); }
        if &b[i..i + 4] == b"data" {
            let e = (d + n).min(b.len());
            let all: Vec<f32> = if bits == 32 && kind != 1 { b[d..e].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect() } else { b[d..e].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect() };
            return Ok((all.chunks_exact(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect(), rate));
        }
        i = d + n + (n & 1);
    }
    Err("not a wav".into())
}
/// channels: sounds of the same length side by side
pub fn write(f: &str, ch: &[&[f32]], rate: usize) -> Res<()> {
    let n = ch.iter().map(|c| c.len()).max().unwrap_or(0); let (c, bytes) = (ch.len(), n * ch.len() * 2); let mut b = Vec::with_capacity(44 + bytes);
    b.extend(b"RIFF"); b.extend(((36 + bytes) as u32).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend((c as u16).to_le_bytes());
    b.extend((rate as u32).to_le_bytes()); b.extend(((rate * c * 2) as u32).to_le_bytes()); b.extend(((c * 2) as u16).to_le_bytes()); b.extend(16u16.to_le_bytes()); b.extend(b"data"); b.extend((bytes as u32).to_le_bytes());
    for i in 0..n { for x in ch { b.extend(((x.get(i).copied().unwrap_or(0.0).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()) } }
    std::fs::write(f, b)?; Ok(())
}
/// Another rate, smoothly (a windowed sinc).
pub fn rate(a: &[f32], from: usize, to: usize) -> Vec<f32> {
    if from == to { return a.to_vec(); }
    let mut r = Resampler::new(from, to); let mut v = r.push(a); v.extend(r.push(&vec![0.0; from / 100])); v.truncate(a.len() * to / from); v
}

/// Changes the rate of a sound that comes piece by piece.
pub struct Resampler { step: f64, pos: f64, buf: Vec<f32>, table: Vec<f32>, half: usize }
const PHASES: usize = 128;
impl Resampler {
    pub fn new(from: usize, to: usize) -> Self {
        let step = from as f64 / to as f64; let cut = (1.0 / step).min(1.0) * 0.94; let half = (12.0 / cut).ceil() as usize; let mut table = Vec::with_capacity((PHASES + 1) * half * 2);
        for p in 0..=PHASES { for k in 0..half * 2 {
            let x = k as f64 - (half as f64 - 1.0) - p as f64 / PHASES as f64; let s = if x.abs() < 1e-9 { cut } else { (std::f64::consts::PI * x * cut).sin() / (std::f64::consts::PI * x) };
            let w = x / half as f64; table.push(if w.abs() < 1.0 { s * (0.42 + 0.5 * (std::f64::consts::PI * w).cos() + 0.08 * (2.0 * std::f64::consts::PI * w).cos()) } else { 0.0 } as f32);
        } }
        Resampler { step, pos: half as f64 - 1.0, buf: vec![0.0; half - 1], table, half }
    }
    pub fn push(&mut self, a: &[f32]) -> Vec<f32> {
        if self.step == 1.0 { return a.to_vec(); }
        self.buf.extend_from_slice(a); let n = self.half * 2; let mut out = Vec::with_capacity((a.len() as f64 / self.step) as usize + 2);
        loop {
            let i = self.pos as usize; if i + self.half + 1 > self.buf.len() { break }
            let from = i + 1 - self.half; let p = ((self.pos - i as f64) * PHASES as f64).round() as usize; let t = &self.table[p * n..(p + 1) * n];
            out.push(self.buf[from..from + n].iter().zip(t).map(|(x, y)| x * y).sum()); self.pos += self.step;
        }
        let gone = (self.pos as usize + 1).saturating_sub(self.half).min(self.buf.len()); self.buf.drain(..gone); self.pos -= gone as f64; out
    }
}

// ---- for checks: with LT_REC=file nothing is heard, everything goes into a file: left the talk, right the voice, in real time ----

static TAPE: std::sync::Mutex<[Vec<f32>; 4]> = std::sync::Mutex::new([vec![], vec![], vec![], vec![]]);
pub static SILENT: std::sync::LazyLock<Option<String>> = std::sync::LazyLock::new(|| var("LT_REC"));
/// ch: 0 - what is said to me, 1 - its translation, 2 - what I say, 3 - its translation. `third`: 48 kHz instead of 16.
pub fn tape(ch: usize, b: &[f32], third: bool) {
    if SILENT.is_none() { return } let mut g = lock(&TAPE); let v = &mut g[ch]; let at = (now() * 16000.0) as usize; if at > v.len() + 3200 { v.resize(at, 0.0) }
    if third { v.extend(b.chunks_exact(3).map(|c| (c[0] + c[1] + c[2]) / 3.0)) } else { v.extend_from_slice(b) }
}
/// Fills the buffer of the headphones; when checking, takes it away again.
pub fn heard(ch: usize, b: &mut [f32], read: impl FnOnce(&mut [f32]) -> bool) -> bool { let r = read(b); if SILENT.is_some() { tape(ch, b, true); b.fill(0.0) } r }
pub fn tape_save() { if let Some(f) = &*SILENT { let g = lock(&TAPE); for (i, n) in ["in", "me"].into_iter().enumerate() { if !g[i * 2 + 1].is_empty() { let _ = write(&format!("{f}_{n}.wav"), &[&g[i * 2], &g[i * 2 + 1]], 16000); } } } }
/// Both sides of a recording apart.
pub fn sides(f: &str) -> Res<(Vec<f32>, Vec<f32>)> { let b = std::fs::read(f)?; let v: Vec<f32> = b[44.min(b.len())..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect(); Ok((v.iter().step_by(2).copied().collect(), v.iter().skip(1).step_by(2).copied().collect())) }
