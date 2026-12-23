//! Tells voices apart by "voice prints". Numbers are given in order of appearance.
use crate::{sherpa::*, util::*};
use std::sync::Mutex;

const SAME: f32 = 0.54;        // similar enough to be the same person
const SAME_BRIEF: f32 = 0.42;  // same, for phrases under 2.5 s
const SAME_SHORT: f32 = 0.25;  // short remarks give a blurry print, so be lenient
const MERGE: f32 = 0.68;
const MIN_NEW: f64 = 1.6;      // seconds needed before a new person may be introduced

struct Sp { id: i32, sum: Vec<f32> }
#[derive(Default)] struct All { list: Vec<Sp>, next: i32, last: i32, /** voices that speak Russian: nobody translates them */ native: Vec<Vec<f32>> }
pub struct Speakers { ex: Prints, all: Mutex<All> }

fn dot(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(x, y)| x * y).sum() }

impl Speakers {
    pub fn new() -> Res<Self> { Ok(Speakers { ex: Prints::new()?, all: Mutex::new(All { next: 1, ..Default::default() }) }) }

    /// Who said this phrase; the second value: two numbers turned out to be one person (from, into).
    pub fn identify(&self, a: &[f32]) -> (i32, Option<(i32, i32)>) {
        let sec = a.len() as f64 / RATE as f64;
        if sec < 0.35 { return (lock(&self.all).last, None); }
        let Some(e) = self.ex.of(a) else { return (lock(&self.all).last, None) };
        let mut g = lock(&self.all); let g = &mut *g;
        let best = g.list.iter().enumerate().map(|(i, s)| (i, dot(&norm(&s.sum), &e))).max_by(|a, b| a.1.total_cmp(&b.1));
        let mut add = || { g.list.push(Sp { id: g.next, sum: vec![0.0; e.len()] }); g.next += 1; g.list.len() - 1 };
        let at = match best {
            None => add(),
            Some((i, s)) if s < if sec >= 2.5 { SAME } else { SAME_BRIEF } => {
                if sec >= MIN_NEW { add() } else if s < SAME_SHORT { return (0, None) } else { g.last = g.list[i].id; return (g.last, None) }
            }
            Some((i, s)) if s < 0.5 => { g.last = g.list[i].id; return (g.last, None) } // probably the same person, but do not blur the print
            Some((i, _)) => i,
        };
        let w = sec.min(6.0) as f32; for (x, y) in g.list[at].sum.iter_mut().zip(&e) { *x += y * w }
        let mut id = g.list[at].id; let mut merged = None; let me = norm(&g.list[at].sum);
        if let Some(o) = (0..g.list.len()).find(|&o| o != at && dot(&norm(&g.list[o].sum), &me) > MERGE) {
            let (keep, drop) = if g.list[o].id < id { (o, at) } else { (at, o) };
            let gone = g.list[drop].sum.clone(); for (x, y) in g.list[keep].sum.iter_mut().zip(&gone) { *x += y }
            merged = Some((g.list[drop].id, g.list[keep].id)); id = g.list[keep].id; g.list.remove(drop);
        }
        g.last = id; (id, merged)
    }

    /// Somebody has been speaking Russian.
    pub fn remember_russian(&self, a: &[f32]) {
        let sec = a.len() as f64 / RATE as f64; if sec < 1.0 { return } let Some(e) = self.ex.of(a) else { return }; let w = sec.min(6.0) as f32; let mut g = lock(&self.all);
        match g.native.iter_mut().map(|s| (dot(&norm(s), &e), s)).max_by(|a, b| a.0.total_cmp(&b.0)) { Some((x, s)) if x > SAME_BRIEF => for (x, y) in s.iter_mut().zip(&e) { *x += y * w }, _ => { if g.native.len() > 30 { g.native.remove(0); } g.native.push(e.iter().map(|x| x * w).collect()) } }
    }
    /// Whose voice is it: of somebody who speaks Russian, or of one of the others? None: hard to say.
    pub fn russian(&self, a: &[f32]) -> Option<bool> { let (r, o) = self.near(a)?; if r.max(o) < 0.26 || (r - o).abs() < 0.06 { None } else { Some(r > o) } }
    pub fn sounds_russian(&self, a: &[f32]) -> bool { self.near(a).is_some_and(|(r, o)| r > 0.36 && r > o + 0.12) }
    /// How near is the voice to the nearest Russian and to the nearest of the others?
    fn near(&self, a: &[f32]) -> Option<(f32, f32)> {
        if a.len() < RATE * 35 / 100 { return None } { let g = lock(&self.all); if g.native.is_empty() { return if g.list.is_empty() { None } else { Some((-1.0, 1.0)) } } }
        let e = self.ex.of(a)?; let g = lock(&self.all); let top = |x: &mut dyn Iterator<Item = f32>| x.fold(-1.0f32, f32::max); let r = top(&mut g.native.iter().map(|s| dot(&norm(s), &e))); let o = top(&mut g.list.iter().map(|s| dot(&norm(&s.sum), &e)));
        trace(|| format!("whose voice: a Russian {r:.2}, others {o:.2}")); Some((r, o))
    }

    /// Quick look: who does this sound like? Changes nothing.
    pub fn guess(&self, a: &[f32]) -> i32 {
        if a.len() < RATE { return lock(&self.all).last; }
        let Some(e) = self.ex.of(a) else { return lock(&self.all).last };
        let g = lock(&self.all); g.list.iter().map(|s| (s.id, dot(&norm(&s.sum), &e))).filter(|x| x.1 > SAME_BRIEF).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(g.next, |b| b.0)
    }
    /// The user said that two numbers are the same person.
    pub fn merge(&self, from: i32, into: i32) {
        let mut g = lock(&self.all); let (Some(f), Some(t)) = (g.list.iter().position(|s| s.id == from), g.list.iter().position(|s| s.id == into)) else { return }; if f == t { return }
        let gone = g.list[f].sum.clone(); for (x, y) in g.list[t].sum.iter_mut().zip(&gone) { *x += y }
        g.list.remove(f); if g.last == from { g.last = into }
    }
    pub fn clear(&self) { *lock(&self.all) = All { next: 1, ..Default::default() } }
}
