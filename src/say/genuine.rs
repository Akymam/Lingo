//! The voice of Lingo belongs to its author and is part of the program: there is no setting for another one, and other files in its place are not accepted.
use crate::util::*;
use sha2::{Digest, Sha256};
use std::{io::Read, sync::OnceLock};

/// Looks once, takes about a tenth of a second.
pub fn genuine() -> Res<()> {
    static GOOD: OnceLock<bool> = OnceLock::new();
    let good = GOOD.get_or_init(|| std::thread::scope(|s| { let all: Vec<_> = include_str!("voice.txt").lines().filter_map(|l| l.split_once(' ')).map(|(sum, name)| s.spawn(move || { let ok = hash(name).is_ok_and(|h| h == sum); if !ok { log(format!("not the voice of Lingo: {name}")) } ok })).collect(); all.into_iter().fold(true, |a, h| h.join().unwrap_or(false) && a) }));
    if *good { Ok(()) } else { Err("Файлы голоса Lingo изменены или повреждены, поэтому озвучка выключена. Установи программу заново".into()) }
}
fn hash(name: &str) -> Res<String> {
    let mut f = std::fs::File::open(ROOT.join(name))?; let mut s = Sha256::new(); let mut b = vec![0; 1 << 20];
    loop { match f.read(&mut b)? { 0 => return Ok(s.finalize().iter().map(|x| format!("{x:02x}")).collect()), n => s.update(&b[..n]) } }
}
