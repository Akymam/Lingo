//! What the person has chosen; kept in settings.json next to the models.
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)] #[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub source: String, pub topic: String, pub speak: bool, pub volume: f64, pub ai: String, /** 0 - everything passes, 1 - only my voice, 2 - strict */ pub mic_filter: f64, pub on_the_fly: bool, /** only an outside AI translates, the video card stays free */ pub online: bool, pub show_english: bool, pub top_most: bool, pub font_size: f64, pub opacity: f64,
    pub left: Option<f64>, pub top: Option<f64>, pub width: f64, pub height: f64,
}
impl Default for Settings { fn default() -> Self { Settings { source: "Discord".into(), topic: String::new(), speak: false, volume: 0.9, ai: String::new(), mic_filter: 1.0, on_the_fly: true, online: false, show_english: true, top_most: true, font_size: 17.0, opacity: 0.92, left: None, top: None, width: 560.0, height: 640.0 } } }

impl Settings {
    fn file() -> PathBuf { var("LT_SETTINGS").map(PathBuf::from).unwrap_or_else(|| ROOT.join("settings.json")) }
    pub fn load() -> Settings {
        let read = |f: PathBuf| std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok()).and_then(|mut v| { for k in ["Left", "Top"] { if v[k].is_string() { v[k] = serde_json::Value::Null } } serde_json::from_value(v).ok() });
        if let Some(s) = read(Self::file()) { return s }
        Settings::default()
    }
    pub fn save(&self) { if let Ok(t) = serde_json::to_string_pretty(self) { let _ = std::fs::write(Self::file(), t); } }
}
