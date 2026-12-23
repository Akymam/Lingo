//! The voice of the program, made on this computer without any other program: text -> how it is read -> clean Russian speech -> the voice of the author.
mod data; mod genuine; mod read; mod russian; mod stress; mod timbre;
pub use genuine::genuine;
use crate::util::*;
use std::sync::Mutex;

struct Made { read: read::Reader, stress: stress::Stress, russian: russian::Russian }
/// Two voices share it: the translation of the others and the user's own.
#[derive(Default)] pub struct Maker { made: Mutex<Option<Made>>, own: Mutex<Option<timbre::Timbre>>, rest: Mutex<f64> }
pub const RATE: usize = 48000;

impl Maker {
    pub fn new() -> Self { Self::default() }
    fn with<T>(&self, f: impl FnOnce(&mut Made) -> Res<T>) -> Res<T> { let mut g = lock(&self.made); if g.is_none() { *g = Some(Made { read: read::Reader::new()?, stress: stress::Stress::new()?, russian: russian::Russian::new()? }) } f(g.as_mut().unwrap()) }
    /// `go`: the phrase goes on after these words, so no falling tone and no pause at the end. The sound comes sentence by sentence.
    pub fn text(&self, t: &str, go: bool, got: &mut dyn FnMut(Vec<f32>)) -> Res<()> {
        genuine()?; let p = self.with(|m| Ok(read::pieces(&m.read.read(t), go)))?; if t.is_empty() { return self.warm() }
        for p in p { let a = self.plain(&p)?; got(tidy(self.mine(a, RATE), go)) } Ok(())
    }
    fn plain(&self, p: &str) -> Res<Vec<f32>> { self.with(|m| { let s = m.stress.mark(p); m.russian.say(&m.stress, &s) }) }
    /// Loads everything and says a word to itself, so that the first phrase does not wait.
    pub fn warm(&self) -> Res<()> { genuine()?; let a = self.plain("Прив+ет.")?; self.mine(a, RATE); Ok(()) }
    /// Somebody's speech in this voice.
    pub fn own(&self, a: &[f32], rate: usize, go: bool, got: &mut dyn FnMut(Vec<f32>)) { if genuine().is_ok() && a.iter().any(|x| x.abs() > 1e-4) { got(tidy(self.mine(a.to_vec(), rate), go)) } }
    /// If something is wrong with the own voice, the plain one for half a minute, never silence.
    fn mine(&self, a: Vec<f32>, rate: usize) -> Vec<f32> {
        if now() >= *lock(&self.rest) {
            let mut g = lock(&self.own); let r = (|| { if g.is_none() { *g = Some(timbre::Timbre::new()?) } g.as_ref().unwrap().turn(&a, rate) })();
            match r { Ok(o) => return o, Err(e) => { log(format!("own voice: {e}")); *g = None; *lock(&self.rest) = now() + 30.0 } }
        }
        timbre::resample(&a, rate, RATE)
    }
    pub fn stop(&self) { if let Ok(mut g) = self.own.try_lock() { *g = None } if let Ok(mut g) = self.made.try_lock() { *g = None } }
    /// For checks: how the line is read, piece by piece.
    pub fn look(&self, t: &str) -> Res<Vec<(String, String)>> { self.with(|m| Ok(read::pieces(&m.read.read(t), false).into_iter().map(|p| { let s = m.stress.mark(&p); (p, s) }).collect())) }
    pub fn steps(&self, p: &str) -> Res<(Vec<f32>, Vec<f32>)> { let a = self.plain(p)?; let b = self.mine(a.clone(), RATE); Ok((a, b)) }
}

/// Cuts the silence at the ends and makes all voices equally loud.
fn tidy(mut w: Vec<f32>, go: bool) -> Vec<f32> {
    let n = RATE / 100; let f: Vec<f32> = w.chunks_exact(n).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt()).collect(); let top = f.iter().fold(0f32, |a, &b| a.max(b)); let loud: Vec<usize> = (0..f.len()).filter(|&i| f[i] > (top * 0.02).max(1e-4)).collect();
    if let (Some(&a), Some(&b)) = (loud.first(), loud.last()) {
        let k = 0.09 / (loud.iter().map(|&i| f[i] * f[i]).sum::<f32>() / loud.len() as f32).sqrt().max(1e-3); w.truncate((b + if go { 4 } else { 14 }) * n); w.drain(..a.saturating_sub(if go { 1 } else { 3 }) * n); for x in &mut w { *x *= k }
    }
    if w.iter().any(|x| x.abs() > 0.97) { for x in &mut w { *x = x.tanh() } } w
}
