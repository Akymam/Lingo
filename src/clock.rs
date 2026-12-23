//! Local date and time, straight from Windows.
#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct When { pub year: u16, pub month: u16, pub week: u16, pub day: u16, pub hour: u16, pub min: u16, pub sec: u16, pub ms: u16 }

#[link(name = "kernel32")]
unsafe extern "system" { fn GetLocalTime(t: *mut When); }

pub fn local() -> When { let mut t = When::default(); unsafe { GetLocalTime(&mut t) }; t }
pub fn stamp() -> String { let t = local(); format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.year, t.month, t.day, t.hour, t.min, t.sec) }
impl When {
    /// 23 декабря 2026
    pub fn day_name(&self) -> String { format!("{} {} {}", self.day, ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"][(self.month as usize).clamp(1, 12) - 1], self.year) }
    pub fn short(&self) -> String { format!("{:02}:{:02}", self.hour, self.min) }
    pub fn file(&self) -> String { format!("{:04}-{:02}-{:02} {:02}-{:02}", self.year, self.month, self.day, self.hour, self.min) }
    pub fn time(&self) -> String { format!("{:02}:{:02}:{:02}", self.hour, self.min, self.sec) }
}
