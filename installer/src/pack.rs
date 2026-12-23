//! Makes the parts for a release: pack <list> <folder> <processor threads> <name>. The program and the models are packed apart, so a new version of the program does not need the models again.
//! The list has lines "name in the package<TAB>file on the disk". Nothing about this computer gets in: no owner, no dates, no paths.
use sha2::{Digest, Sha256};
use std::{fs::File, io::{Read, Write}, path::PathBuf};

const PART: u64 = 1_900_000_000; // GitHub takes files up to 2 GiB
struct Parts { dir: PathBuf, name: String, n: u32, f: Option<File>, left: u64, sum: Sha256, list: String }
impl Parts {
    fn close(&mut self) { if self.f.take().is_some() { let s = std::mem::take(&mut self.sum).finalize(); let h: String = s.iter().map(|b| format!("{b:02x}")).collect(); self.list += &format!("part {}-{}.bin {} {h}\n", self.name, self.n, PART - self.left); println!("part {} ready", self.n); } }
}
impl Write for Parts {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.f.is_none() { self.n += 1; self.f = Some(File::create(self.dir.join(format!("{}-{}.bin", self.name, self.n)))?); self.left = PART; }
        let n = (b.len() as u64).min(self.left) as usize; self.f.as_mut().unwrap().write_all(&b[..n])?; self.sum.update(&b[..n]); self.left -= n as u64; if self.left == 0 { self.close() } Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}
struct Count<R>(R, u64); impl<R: Read> Read for Count<R> { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { let n = self.0.read(b)?; self.1 += n as u64; Ok(n) } }

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect(); let dir = PathBuf::from(&a[2]); std::fs::create_dir_all(&dir)?;
    let mut z = zstd::Encoder::new(Parts { dir: dir.clone(), name: a[4].clone(), n: 0, f: None, left: 0, sum: Sha256::new(), list: String::new() }, std::env::var("LEVEL").ok().and_then(|l| l.parse().ok()).unwrap_or(9))?; z.multithread(a[3].parse()?)?; z.include_checksum(true)?;
    let mut t = tar::Builder::new(z); let (mut all, mut files) = (0u64, 0);
    for l in std::fs::read_to_string(&a[1])?.lines().filter(|l| !l.is_empty()) {
        let (name, from) = l.split_once('\t').ok_or("list")?; let f = File::open(from)?; let n = f.metadata()?.len(); let mut h = tar::Header::new_gnu(); h.set_size(n); h.set_mode(0o644); h.set_mtime(1_700_000_000); h.set_uid(0); h.set_gid(0); h.set_entry_type(tar::EntryType::Regular);
        let mut c = Count(f, 0); t.append_data(&mut h, name, &mut c)?; if c.1 != n { return Err(format!("{from} has changed").into()) } all += n; files += 1; if n > 100_000_000 { println!("{name}") }
    }
    let mut p = t.into_inner()?.finish()?; p.close(); std::fs::write(dir.join(format!("{}.txt", a[4])), format!("whole {all}\n{}", p.list))?; println!("{files} files, {all} bytes"); Ok(())
}
