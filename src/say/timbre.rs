//! Any clean speech in the voice of Lingo's author: the words, stress and pace stay, the timbre and the height of the voice are the author's.
//! A small model trained on the author's own recording; the heavy last part runs on the video card.
use super::data::Map;
use crate::{ort::*, util::*};
use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex32};
use std::sync::{Arc, Mutex};

const PAD: usize = 4800; const MIDDLE: f32 = 4.595409393310547; const LIVELY: f32 = 1.15;
const HEADS: usize = 2; const NEAR: i64 = 10; // how far a frame looks around
const PART: usize = 64; const EDGE: usize = 10; // the sound is made in windows of 64 frames; ten at each side only help their neighbours

pub struct Timbre { words: Net, pitch: Net, flow: Net, sound: Mutex<Net>, mel: Map, fft: Arc<dyn RealToComplex<f32>>, hann: Vec<f32>, pub on: Mutex<On> }
impl Timbre {
    fn last(on: On) -> Res<Net> { Net::new(&ROOT.join(if on == On::Card { "models/voice/sound.onnx" } else { "models/voice/sound-cpu.onnx" }), "x s", "a", on, &[("t", PART as i64), ("n", PART as i64 * 400), ("m", PART as i64 * 400)]) }
    pub fn new() -> Res<Timbre> {
        let d = ROOT.join("models/voice"); let p = On::Processor(4); let mut on = if var("LT_CARD").as_deref() == Some("0") { p } else { On::Card };
        let sound = Self::last(on).or_else(|e| { log(format!("voice on the video card: {e}")); on = p; Self::last(p) })?;
        Ok(Timbre { words: Net::new(&d.join("words.onnx"), "x", "h", p, &[])?, pitch: Net::new(&d.join("pitch.onnx"), "mel", "p", p, &[])?, flow: Net::new(&d.join("flow.onnx"), "h c z near back", "x", p, &[])?, sound: Mutex::new(sound), mel: Map::open(&d.join("mel.bin"))?, fft: RealFftPlanner::new().plan_fft_forward(1024), hann: (0..1024).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / 1024.0).cos()).collect(), on: Mutex::new(on) })
    }
    pub fn turn(&self, a: &[f32], rate: usize) -> Res<Vec<f32>> {
        let s = resample(a, rate, 16000); let long = s.len(); let mut x = vec![0f32; PAD]; x.extend(&s); x.resize(PAD + long + PAD + (160 - long % 160) % 160, 0.0);
        let (h, f) = std::thread::scope(|t| { let h = t.spawn(|| self.what(&x)); let f = self.height(&x); (h.join().unwrap_or_else(|_| Err("words".into())), f) }); let (h, mut f) = (h?, f?);
        let n = (h.len() / 768 * 2).min(f.len()).min(x.len() / 160); f.truncate(n);
        let mut l: Vec<f32> = f.iter().filter(|v| **v > 1.0).map(|v| v.ln()).collect(); if !l.is_empty() { let k = (l.len() - 1) / 2; let m = *l.select_nth_unstable_by(k, f32::total_cmp).1; for v in &mut f { if *v > 1.0 { *v = ((v.ln() - m) * LIVELY + MIDDLE).exp() } } }
        let mel = |y: f32| 1127.0 * (1.0 + y / 700.0).ln(); let (lo, hi) = (mel(50.0), mel(1100.0)); let c: Vec<i64> = f.iter().map(|&v| { let c = mel(v); (if c > 0.0 { (c - lo) * 254.0 / (hi - lo) + 1.0 } else { c }).clamp(1.0, 255.0).round_ties_even() as i64 }).collect();
        let mut two = Vec::with_capacity(n * 768); for i in 0..n { two.extend_from_slice(&h[i / 2 * 768..(i / 2 + 1) * 768]) }
        let mut r = Rand(0x9E37_79B9_7F4A_7C15); let z: Vec<f32> = (0..192 * n).map(|_| r.normal()).collect(); let k = n as i64; let (near, back) = tables(k);
        let v = self.flow.run(&[In::F(&two, &[1, k, 768]), In::I(&c, &[1, k]), In::F(&z, &[1, 192, k]), In::I(&near, &[1, HEADS as i64, k, k]), In::I(&back, &[1, HEADS as i64, k, 2 * NEAR + 1])])?.remove(0);
        // the hum of the voice itself: a sine that follows the height
        let mut hum = vec![0f32; (n + PART) * 400]; let hum0 = EDGE * 400; let mut at = 0f64;
        for i in 0..n { let step = f[i] as f64 / 40000.0; for j in 0..400 { at += step; at -= at.floor(); hum[hum0 + i * 400 + j] = if f[i] > 0.0 { (at * std::f64::consts::TAU).sin() as f32 * 0.1 + 0.003 * r.normal() } else { 0.1 / 3.0 * r.normal() } } }
        let mut wave = Vec::with_capacity(n * 400 + PART * 400); let mut i = 0; let mut w = vec![0f32; 192 * PART];
        while i < n {
            for c in 0..192 { for t in 0..PART { let p = i + t; w[c * PART + t] = if p >= EDGE && p - EDGE < n { v[c * n + p - EDGE] } else { 0.0 } } }
            let s = &hum[i * 400..((i + PART) * 400).min(hum.len())]; let mut s = s.to_vec(); s.resize(PART * 400, 0.0);
            let o = self.part(&w, &s)?; wave.extend_from_slice(&o[EDGE * 400..(PART - EDGE) * 400]); i += PART - 2 * EDGE;
        }
        wave.truncate(n * 400); let o = resample(&wave, 40000, 48000); let mut o: Vec<f32> = o[PAD * 3..((PAD + long) * 3).min(o.len())].to_vec();
        // silence stays silence
        let e: Vec<f32> = s.chunks(160).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / 160.0).sqrt()).collect(); let top = e.iter().fold(1e-4f32, |a, &b| a.max(b)); let e: Vec<f32> = e.iter().map(|x| 20.0 * (x / top + 1e-6).log10()).collect(); let m = e.len() as i64;
        let g: Vec<f32> = (0..m).map(|i| ((e[(i - 3).max(0) as usize..=(i + 3).min(m - 1) as usize].iter().fold(f32::MIN, |a, &b| a.max(b)) + 60.0) / 12.0).clamp(0.0, 1.0)).collect(); let g: Vec<f32> = (0..m).map(|i| (-2..=2).map(|d| g[(i + d).clamp(0, m - 1) as usize]).sum::<f32>() / 5.0).collect();
        let k = m as f32 / o.len() as f32; for (i, v) in o.iter_mut().enumerate() { let p = ((i as f32 + 0.5) * k - 0.5).max(0.0); let a = (p as usize).min(g.len() - 1); let b = (a + 1).min(g.len() - 1); *v *= g[a] + (g[b] - g[a]) * (p - a as f32) } Ok(o)
    }
    /// If the video card is taken away (a driver restart, no memory left), the processor goes on with the same net.
    fn part(&self, x: &[f32], s: &[f32]) -> Res<Vec<f32>> {
        let v = [In::F(x, &[1, 192, PART as i64]), In::F(s, &[1, 1, PART as i64 * 400])]; let mut g = lock(&self.sound);
        match g.run(&v) { Ok(mut o) => Ok(o.remove(0)), Err(e) if *lock(&self.on) == On::Card => { log(format!("voice on the video card: {e}")); *g = Self::last(On::Processor(4))?; *lock(&self.on) = On::Processor(4); Ok(g.run(&v)?.remove(0)) } Err(e) => Err(e) }
    }
    fn what(&self, x: &[f32]) -> Res<Vec<f32>> { let mut a = vec![0f32; 40]; a.extend(x); a.resize(a.len() + 40, 0.0); let n = a.len() as i64; Ok(self.words.run(&[In::F(&a, &[1, n])])?.remove(0)) }
    /// The height of the voice, 100 times a second; 0 where there is none.
    fn height(&self, x: &[f32]) -> Res<Vec<f32>> {
        let n = x.len() / 160 + 1; let q = n.div_ceil(32) * 32; let basis: &[f32] = unsafe { std::slice::from_raw_parts(self.mel.as_ptr() as *const f32, 128 * 513) }; let mut m = vec![0f32; 128 * q]; let mut b = vec![0f32; 1024]; let mut s = vec![Complex32::default(); 513]; let mut tmp = self.fft.make_scratch_vec(); let last = x.len() as i64 - 1;
        let from: Vec<(usize, usize)> = basis.chunks_exact(513).map(|r| (r.iter().position(|v| *v != 0.0).unwrap_or(0), r.iter().rposition(|v| *v != 0.0).map_or(0, |p| p + 1))).collect();
        for t in 0..n {
            for i in 0..1024 { let mut p = (t * 160 + i) as i64 - 512; if p < 0 { p = -p } if p > last { p = 2 * last - p } b[i] = x[p as usize] * self.hann[i] } self.fft.process_with_scratch(&mut b, &mut s, &mut tmp).map_err(|e| e.to_string())?; let a: Vec<f32> = s.iter().map(|c| c.norm()).collect();
            for k in 0..128 { let (y, z) = from[k]; m[k * q + t] = basis[k * 513 + y..k * 513 + z.max(y)].iter().zip(&a[y..]).map(|(a, b)| a * b).sum::<f32>().max(1e-5).ln() }
        }
        let p = self.pitch.run(&[In::F(&m, &[1, 128, q as i64])])?.remove(0);
        Ok(p.chunks_exact(360).take(n).map(|r| { let k = (0..360).fold(0, |a, i| if r[i] > r[a] { i } else { a }); if r[k] <= 0.03 { return 0.0 } let (mut a, mut b) = (0f64, 0f64); for i in k.saturating_sub(4)..=(k + 4).min(359) { a += r[i] as f64 * (20.0 * i as f64 + 1997.3794084376191); b += r[i] as f64 } (10.0 * 2f64.powf(a / b / 1200.0)) as f32 }).collect())
    }
}

fn tables(t: i64) -> (Vec<i64>, Vec<i64>) {
    let w = 2 * NEAR + 1; let one: Vec<i64> = (0..t).flat_map(|i| (0..t).map(move |j| { let o = j - i + NEAR; if o >= 0 && o < w { o } else { w } })).collect(); let two: Vec<i64> = (0..t).flat_map(|i| (0..w).map(move |k| { let b = i + k - NEAR; if b >= 0 && b < t { b } else { t } })).collect(); (one.repeat(HEADS), two.repeat(HEADS))
}

struct Rand(u64);
impl Rand {
    fn next(&mut self) -> f32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; ((self.0 >> 40) as f32 + 0.5) / 16777216.0 }
    fn normal(&mut self) -> f32 { let (a, b) = (self.next(), self.next()); (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos() }
}

/// Another rate without distortion (a windowed sine, six waves to each side).
pub fn resample(a: &[f32], from: usize, to: usize) -> Vec<f32> {
    if from == to || a.is_empty() { return a.to_vec() }
    let gcd = { let (mut x, mut y) = (from, to); while y > 0 { (x, y) = (y, x % y) } x }; let (o, n) = (from / gcd, to / gcd); let base = o.min(n) as f64 * 0.99; let wide = (6.0 * o as f64 / base).ceil() as i64; let len = 2 * wide as usize + o;
    let k: Vec<f32> = (0..n).flat_map(|i| (0..len).map(move |j| { let t = ((j as i64 - wide) as f64 / o as f64 - i as f64 / n as f64) * base; let t = t.clamp(-6.0, 6.0); let w = (t * std::f64::consts::PI / 12.0).cos().powi(2); let p = t * std::f64::consts::PI; ((if p == 0.0 { 1.0 } else { p.sin() / p }) * w * base / o as f64) as f32 })).collect();
    let all = (a.len() * n).div_ceil(o); let mut x = vec![0f32; wide as usize]; x.extend(a); x.resize(a.len() + 2 * wide as usize + 2 * o, 0.0);
    (0..all).map(|i| { let s = &x[i / n * o..]; k[i % n * len..(i % n + 1) * len].iter().zip(s).map(|(a, b)| a * b).sum() }).collect()
}
