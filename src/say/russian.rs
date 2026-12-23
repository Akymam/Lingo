//! The clean Russian voice (Silero v5.6, xenia): stressed text in, sound at 48 kHz out.
use super::stress::Stress;
use crate::{ort::*, util::*};
use realfft::{RealFftPlanner, ComplexToReal, num_complex::Complex32};
use std::sync::{Arc, LazyLock};
use regex::Regex;

const SYMBOLS: &str = "_~|!+,-.:;?абвгдежзийклмнопрстуфхцчшщъыьэюяё–… ";
const N: usize = 2400; const HOP: usize = 600;

pub struct Russian { pre: Net, say: Net, back: Arc<dyn ComplexToReal<f32>>, window: Vec<f32> }
impl Russian {
    pub fn new() -> Res<Russian> {
        let d = ROOT.join("models/voice"); let p = On::Processor(4);
        Ok(Russian { pre: Net::new(&d.join("pre.onnx"), "x ty", "l p", p, &[])?, say: Net::new(&d.join("say.onnx"), "x p k", "re im", p, &[])?, back: RealFftPlanner::new().plan_fft_inverse(N), window: (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).collect() })
    }
    pub fn say(&self, s: &Stress, t: &str) -> Res<Vec<f32>> {
        // the kind of every sentence sets its melody
        let kinds: Vec<i64> = sentences(t.trim()).iter().filter(|x| !x.trim().is_empty()).map(|x| kind(x)).collect();
        let c: String = t.to_lowercase().chars().map(|c| match c { '—' => '–', '\u{2011}' => '-', c => c }).filter(|&c| c.is_whitespace() || SYMBOLS[3..].contains(c)).collect(); let mut c = c.split_whitespace().collect::<Vec<_>>().join(" "); if c.is_empty() { c = ".".into() }
        let c = s.put(&c); let parts = sentences(&c); let kinds = if kinds.len() == parts.len() { kinds } else { parts.iter().map(|x| kind(&x.replace('+', ""))).collect() };
        let id = |c: char| SYMBOLS.chars().position(|s| s == c).map(|i| i as i64); let mut x = vec![2]; let mut ty = vec![*kinds.first().unwrap_or(&0)];
        for (p, k) in parts.iter().zip(&kinds) { for i in p.chars().filter_map(id) { x.push(i); ty.push(*k) } } x.push(1); ty.push(*kinds.last().unwrap_or(&0));
        let n = x.len(); let r = self.pre.run(&[In::I(&x, &[1, n as i64]), In::I(&ty, &[1, n as i64])])?; let (l, mut p) = (&r[0], r[1].clone()); for v in &mut p { if v.abs() < 0.001 { *v = 0.0 } }
        let mut d: Vec<usize> = l.iter().map(|v| (v.exp() - 1.0).max(0.0).round_ties_even() as usize).collect(); d[0] = d[0].min(5); d[n - 1] = d[n - 1].min(7); if n > 2 { d[n - 2] = 13; } if n > 3 { d[n - 3] = d[n - 3].min(13) }
        let take: Vec<i64> = d.iter().enumerate().flat_map(|(i, &k)| std::iter::repeat_n(i as i64, k)).collect(); let f = take.len(); if f == 0 { return Ok(vec![]) }
        let r = self.say.run(&[In::I(&x, &[1, n as i64]), In::F(&p, &[n as i64]), In::I(&take, &[f as i64])])?; self.sound(&r[0], &r[1], f)
    }
    /// From the spectrum of every frame to the sound.
    fn sound(&self, re: &[f32], im: &[f32], f: usize) -> Res<Vec<f32>> {
        let b = N / 2 + 1; let cut = (N - HOP) / 2; let mut o = vec![0f32; (f - 1) * HOP + N]; let mut e = vec![0f32; o.len()]; let mut s = vec![Complex32::default(); b]; let mut w = vec![0f32; N]; let mut tmp = self.back.make_scratch_vec();
        for i in 0..f {
            for k in 0..b { s[k] = Complex32::new(re[i * b + k], im[i * b + k]) } s[0].im = 0.0; s[b - 1].im = 0.0; self.back.process_with_scratch(&mut s, &mut w, &mut tmp).map_err(|e| e.to_string())?;
            for k in 0..N { let h = self.window[k]; o[i * HOP + k] += w[k] * h / N as f32; e[i * HOP + k] += h * h }
        }
        Ok((cut..o.len() - cut).map(|i| o[i] / e[i].max(1e-11)).collect())
    }
}

/// With the space after each sentence.
fn sentences(t: &str) -> Vec<String> {
    let c: Vec<char> = t.chars().collect(); let mut o = vec![]; let mut a = 0; let mut i = 1;
    while i < c.len() { if c[i].is_whitespace() && ".!?".contains(c[i - 1]) { while i < c.len() && c[i].is_whitespace() { i += 1 } o.push(c[a..i].iter().collect()); a = i; } i += 1; } o.push(c[a.min(c.len())..].iter().collect()); o
}
const ASKING: &str = " кто кого кому кем ком что чего чему чем чём чё чо где куда откуда когда почему зачем как почём отчего насколько сколько скольких скольким сколькими какой какая какое какие какого каких какому каким какими каком какую чей чья чьё чье чьи чьего чьей чьих чьему чьим чьими чьём чьем чью который которая которое которые которого которой которых которому которым которыми котором которую каков какова каково каковы ";
const FILL: &str = " а ну и так вот слышь слушай скажите скажи пожалуйста вобще вообще типа короче ";
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)[,\s]+(?:правда|верно|да|не\s+так\s+ли|не\s+правда\s+ли|разве\s+не\s+так|ведь\s+так|ведь|а)\s*\?$").unwrap());
static OR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bили\b").unwrap());
/// 0 plain, 1 what/where, 2 yes or no, 3 this or that, 4 "..., да?", 5 "!"
fn kind(s: &str) -> i64 {
    let s = s.trim().trim_start_matches(['"', '«', '“', '„', ' ']).trim_end_matches(['"', '»', '”', '’', ' ']); let q = if ["?!", "?.."].iter().any(|e| s.ends_with(e)) || s.ends_with("?...") { s.trim_end_matches(['.', '!']) } else { s };
    if q.ends_with('?') {
        let q = q.replace('+', "").replace('ё', "е").replace('Ё', "Е").split_whitespace().collect::<Vec<_>>().join(" "); let l = q.to_lowercase(); let has = |list: &str, w: &str| list.contains(&format!(" {w} "));
        return if TAG.is_match(&q) { 4 } else if l.split(|c: char| !matches!(c, 'а'..='я' | 'ё' | 'a'..='z')).filter(|w| !w.is_empty()).take(8).filter(|w| !has(FILL, w)).take(4).any(|w| has(ASKING, w)) { 1 } else if OR.is_match(&q) { 3 } else { 2 };
    }
    if s.ends_with('!') { 5 } else { 0 }
}
