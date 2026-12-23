//! Lets only the person at the microphone through. The microphone also hears the headphones: the translation, a video, the others.
//! What plays in the headphones is known, so it is known how loud it can be in the microphone; the person is much louder than that.
//! (The voice itself says nothing: the translation is read in the user's own timbre.)
use crate::util::*;
use std::{collections::VecDeque, sync::{Mutex, atomic::{AtomicBool, AtomicU8, Ordering::*}}};

const RATE: usize = 16000; const HOP: usize = RATE / 50; // everything is measured in steps of 20 ms
const LATE: i64 = 3; const BEFORE: usize = 15; const KEEP: usize = 512; // steps: waiting for the headphones' sound; what is given back from before the first word; memory
const QUIET: f32 = -100.0; const USUAL_LEAK: f32 = -39.0; // dB; how loud the headphones are in the microphone at 0 dB of both volumes, until it is measured

struct Biquad { b: [f64; 3], a: [f64; 2], x: [f64; 2], y: [f64; 2] }
impl Biquad {
    fn new(high: bool, f: f64) -> Self { let w = 2.0 * std::f64::consts::PI * f / RATE as f64; let (c, al) = (w.cos(), w.sin() / (2.0 * 0.707)); let a0 = 1.0 + al; let k = if high { 1.0 + c } else { 1.0 - c }; Biquad { b: [k / 2.0 / a0, if high { -k } else { k } / a0, k / 2.0 / a0], a: [-2.0 * c / a0, (1.0 - al) / a0], x: [0.0; 2], y: [0.0; 2] } }
    fn next(&mut self, x: f64) -> f64 { let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1]; self.x = [x, self.x[0]]; self.y = [y, self.y[0]]; y }
}
/// 200-4000 Hz: speech without hum and hiss.
struct Band(Biquad, Biquad);
impl Band { fn new() -> Self { Band(Biquad::new(true, 200.0), Biquad::new(false, 4000.0)) } fn next(&mut self, x: f32) -> f64 { let y = self.0.next(x as f64); self.1.next(y) } }
fn db(p: f64) -> f32 { (10.0 * (p + 1e-10).log10()) as f32 }

struct Inner {
    mic: Vec<f32>, refs: Vec<f32>, ref_at: Vec<i64>, mic_band: Band, ref_band: Band, part: Vec<f32>, held: VecDeque<Vec<f32>>, wait: VecDeque<Vec<f32>>,
    ref_sum: f64, ref_n: usize, ref_pos: i64, step: i64, leak: f32, me: Option<f32>, me_steps: u32, low: f32, low_now: f32, smooth: f32,
    open: i32, hits: u32, cand: Option<(f32, i64)>, rnd: u32, mic_db: f32, out_db: f32,
}
pub struct Own { i: Mutex<Inner>, /** 0 - everything passes, 1 - usual, 2 - strict */ pub strength: AtomicU8 }

impl Own {
    pub fn new() -> Self {
        Own { strength: AtomicU8::new(1), i: Mutex::new(Inner { mic: vec![QUIET; KEEP], refs: vec![QUIET; KEEP], ref_at: vec![0; KEEP], mic_band: Band::new(), ref_band: Band::new(), part: vec![], held: VecDeque::new(), wait: VecDeque::new(), ref_sum: 0.0, ref_n: 0, ref_pos: -1, step: 0,
            leak: USUAL_LEAK, me: None, me_steps: 0, low: 0.0, low_now: 0.0, smooth: QUIET, open: 0, hits: 0, cand: None, rnd: 1, mic_db: 0.0, out_db: 0.0 }) }
    }
    pub fn open(&self) -> bool { lock(&self.i).open > 0 }
    pub fn mic_db(&self, v: f32) { lock(&self.i).mic_db = v }
    pub fn out_db(&self, v: f32) { lock(&self.i).out_db = v }
    /// A new start; what was learned about the headphones and the person stays.
    pub fn reset(&self) { let mut g = lock(&self.i); let g = &mut *g; g.part.clear(); g.held.clear(); g.wait.clear(); g.ref_sum = 0.0; g.ref_n = 0; g.ref_pos = -1; g.step = 0; g.open = 0; g.hits = 0; g.low = 0.0; g.low_now = 0.0; g.smooth = QUIET; g.ref_at.fill(0); g.mic.fill(QUIET); }

    /// What has just played in the headphones.
    pub fn heard(&self, a: &[f32]) {
        let mut g = lock(&self.i); let g = &mut *g; let start = g.step * HOP as i64 + g.part.len() as i64 - a.len() as i64;
        if g.ref_pos < 0 || (start - g.ref_pos).abs() > RATE as i64 / 20 { g.ref_pos = start.max(0); g.ref_sum = 0.0; g.ref_n = 0; } // after a silence nothing comes at all
        for s in a {
            let x = g.ref_band.next(*s); g.ref_sum += x * x; g.ref_n += 1; g.ref_pos += 1; if g.ref_pos % HOP as i64 != 0 { continue }
            let i = g.ref_pos / HOP as i64 - 1; g.refs[i as usize % KEEP] = db(g.ref_sum / g.ref_n as f64); g.ref_at[i as usize % KEEP] = i + 1; g.ref_sum = 0.0; g.ref_n = 0;
        }
    }
    /// The microphone's sound in, the same without strangers out: there is quiet noise instead of them.
    pub fn pass(&self, a: &[f32]) -> Vec<f32> {
        let s = self.strength.load(Relaxed); let mut g = lock(&self.i); g.part.extend_from_slice(a); let mut res = Vec::with_capacity(a.len() + HOP);
        let n = g.part.len() / HOP * HOP; let all: Vec<f32> = g.part.drain(..n).collect(); for w in all.chunks_exact(HOP) { g.step(w, s, &mut res) } res
    }
    /// Listens to what plays in the headphones until stopped. Without it only the loudness is left to go by.
    pub fn follow(&self, stop: &AtomicBool) {
        let mut told = String::new();
        while !stop.load(Relaxed) {
            let r = (|| -> Res<()> { let id = crate::audio::main_out()?; crate::audio::listen(&id, true, &mut |a| self.heard(a), &mut |db| { self.out_db(db); !stop.load(Relaxed) && crate::audio::main_out().is_ok_and(|n| n == id) }) })();
            if let Err(e) = r { let e = e.to_string(); if e != told { log(format!("headphones: {e}")); told = e } if !stop.load(Relaxed) { std::thread::sleep(std::time::Duration::from_secs(1)) } }
        }
    }
}

impl Inner {
    /// For the first seconds it is not known yet, and the person may be talking already: then a usual quiet room.
    fn noise(&self) -> f32 { (self.low.min(self.low_now) + 3.0).min(if self.step < 400 { self.mic_db - 76.0 } else { 0.0 }).max(-75.0) }
    fn r(&self, i: i64) -> f32 { if i >= 0 && self.ref_at[i as usize % KEEP] == i + 1 { self.refs[i as usize % KEEP] } else { QUIET } }
    fn m(&self, i: i64) -> f32 { if i >= 0 { self.mic[i as usize % KEEP] } else { QUIET } }
    fn release(&mut self, res: &mut Vec<f32>) { for h in self.held.drain(..) { res.extend(h) } }

    fn step(&mut self, w: &[f32], strength: u8, res: &mut Vec<f32>) {
        let mut e = 0.0; for s in w { let x = self.mic_band.next(*s); e += x * x; }
        let k = self.step as usize % KEEP; self.mic[k] = db(e / HOP as f64); self.wait.push_back(w.to_vec()); self.step += 1; self.learn();
        if self.wait.len() <= LATE as usize { return }
        let i = self.step - 1 - LATE; let now = self.wait.pop_front().unwrap();
        if strength == 0 { self.release(res); res.extend(now); return }

        let m = self.m(i); let (limit, plays, by_me) = self.limit(i, strength > 1);
        self.hits = (self.hits << 1 | (m > limit) as u32) & 0xF; let enough = self.hits.count_ones() >= 3; // a click is shorter
        if enough || self.open > 0 && m > limit - 3.0 { self.open = if plays { 11 } else { 18 } } else if self.open > 0 { self.open -= 1 } // the soft end of a word
        if self.open > 0 {
            self.release(res); res.extend(now);
            if m > limit && !plays { let x = m - self.mic_db; self.me = Some(match self.me { None => x, Some(me) => me + (x - me) * if x > me { 0.05 } else { 0.005 } }); self.me_steps += 1 }
            return;
        }
        if by_me && !plays && let Some(me) = &mut self.me { *me -= 0.01 } // speaks lower than before: get used to it
        self.held.push_back(now); if self.held.len() > BEFORE { self.held.pop_front(); }
        for _ in 0..HOP { self.rnd = self.rnd.wrapping_mul(1664525).wrapping_add(1013904223); res.push((self.rnd >> 8) as f32 / (1 << 24) as f32 * 0.0006 - 0.0003) }
    }

    /// Louder than this is the person.
    fn limit(&self, i: i64, strict: bool) -> (f32, bool, bool) {
        let loud = (-LATE..=18).map(|k| self.r(i - k) - 1.2 * (k - 5).max(0) as f32).fold(QUIET, f32::max);
        let noise = self.noise() + if strict { 12.0 } else { 9.0 }; let leak = loud + self.leak + self.mic_db + self.out_db + if strict { 14.0 } else { 9.0 };
        let me = match self.me { Some(me) if self.me_steps > 100 => me + self.mic_db - if strict { 14.0 } else { 22.0 }, _ => QUIET };
        (noise.max(leak).max(me), leak > noise, me > noise && me > leak)
    }

    /// Finds out from the sound itself how loud the headphones are in the microphone, and how noisy the room is.
    fn learn(&mut self) {
        let t = self.step - 1; let m = self.m(t); self.smooth = if t == 0 { m } else { self.smooth + (m - self.smooth) * 0.2 };
        if t > 10 { self.low_now = self.low_now.min(self.smooth) } else { self.low = self.smooth; self.low_now = self.smooth }
        if t % 200 == 199 { self.low = self.low_now; self.low_now = self.smooth }
        const N: i64 = 100; const FAR: i64 = 12; if t % 50 != 49 || t < N + FAR + LATE { return }

        // Two seconds in which the microphone goes up and down together with the headphones are the headphones, nobody else.
        let end = t - LATE; if (0..N).filter(|k| self.r(end - k) > -50.0).count() < 30 { return }
        let floor = self.noise(); let (mut best, mut lag) = (0.0f64, 0);
        for d in -LATE..=FAR {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0f64, 0f64, 0f64, 0f64, 0f64);
            for k in 0..N { let (x, y) = (self.r(end - k - d).max(-60.0) as f64, self.m(end - k).max(floor) as f64); sa += x; sb += y; saa += x * x; sbb += y * y; sab += x * y }
            let n = N as f64; let (va, vb) = (saa - sa * sa / n, sbb - sb * sb / n); if va < n || vb < n { continue }
            let c = (sab - sa * sb / n) / (va * vb).sqrt(); if c > best { best = c; lag = d }
        }
        let mut top: Vec<i64> = (0..N).filter(|k| self.r(end - k - lag) > -60.0).collect(); top.sort_by(|a, b| self.r(end - b - lag).total_cmp(&self.r(end - a - lag))); top.truncate(30);
        let mut d: Vec<f32> = top.iter().map(|k| self.m(end - k) - self.r(end - k - lag)).collect(); if d.is_empty() { return } d.sort_by(f32::total_cmp);
        let now = d[d.len() / 2] - self.mic_db - self.out_db;
        if best > 0.75 {
            if let Some((c, l)) = self.cand && (now - c).abs() < 5.0 && (lag - l).abs() <= 2 { self.leak = ((now + c) / 2.0).clamp(-90.0, 0.0) }
            self.cand = Some((now, lag));
        } else if now < self.leak - 1.0 { self.leak += (now - self.leak) * 0.15 } // quieter than thought
    }
}
