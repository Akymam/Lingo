#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(clippy::too_many_arguments)]
mod assist; mod audio; mod brains; mod chain; mod child; mod clock; mod engine; mod ffi; mod flow; mod lab; mod llm; mod mine; mod ort; mod own; mod quiet; mod room; mod say; mod sherpa; mod settings; mod speaker; mod speech; mod topic; mod util; mod voice; mod wav; mod win; mod words;

use util::log;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if let [g, pid] = &a[..] && g == "--mic-guard" { return audio::run_guard(pid.parse().unwrap_or(0)); }
    if a.first().is_some_and(|x| x.starts_with("--lab")) { child::full_speed(std::process::id()); if let Err(e) = lab::run(&a) { eprintln!("ERROR {e}"); std::process::exit(1); } return; }
    child::full_speed(std::process::id());
    if let Err(e) = win::run() { log(format!("window: {e}")) }
    wav::tape_save();
}
