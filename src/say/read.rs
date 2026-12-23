//! Turns a written Russian line into words that can be read aloud: numbers, times, dates, money, Latin words, abbreviations.
use super::data::List;
use crate::util::*;
use fancy_regex::{Captures, Regex};
use std::{collections::HashMap, path::PathBuf, sync::LazyLock, time::SystemTime};

macro_rules! re { ($($n:ident = $p:expr;)*) => { $(static $n: LazyLock<Regex> = LazyLock::new(|| Regex::new(&$p).unwrap());)* } }
const NUM: &str = r"\d{1,3}(?: \d{3})+|\d+"; const W: &str = r"(?:([А-Яа-яЁёA-Za-z]+)( +))?"; const NX: &str = r"(?=(?: +([А-Яа-яЁё]+))?)";
const MONTH: &str = "января|февраля|марта|апреля|мая|июня|июля|августа|сентября|октября|ноября|декабря";

/// Every match is replaced by what `f` makes of it; it also gets the text before and after.
fn sub(r: &Regex, t: &str, mut f: impl FnMut(&Captures, &str, &str) -> String) -> String {
    let mut o = String::with_capacity(t.len() + 16); let mut at = 0;
    for c in r.captures_iter(t) { let Ok(c) = c else { break }; let m = c.get(0).unwrap(); o.push_str(&t[at..m.start()]); o.push_str(&f(&c, &t[..m.start()], &t[m.end()..])); at = m.end(); }
    o.push_str(&t[at..]); o
}
fn put(r: &Regex, t: &str, s: &str) -> String { r.replace_all(t, s).into_owned() }
fn g<'a>(c: &'a Captures, i: usize) -> &'a str { c.get(i).map_or("", |m| m.as_str()) }
fn low(s: &str) -> String { s.to_lowercase() }

// ---- tables ----

type Unit = ([Vec<&'static str>; 2], &'static str, char);
struct Tables { terms: HashMap<&'static str, &'static str>, abbr: HashMap<&'static str, &'static str>, letters: HashMap<char, &'static str>, sounds: HashMap<&'static str, &'static str>, small: HashMap<u64, Vec<&'static str>>, ordinal: HashMap<u64, &'static str>, units: HashMap<&'static str, Unit>, names: Vec<&'static str>, alias: HashMap<&'static str, &'static str> }
static T: LazyLock<Tables> = LazyLock::new(|| {
    let mut t = Tables { terms: HashMap::new(), abbr: HashMap::new(), letters: HashMap::new(), sounds: HashMap::new(), small: HashMap::new(), ordinal: HashMap::new(), units: HashMap::new(), names: vec![], alias: HashMap::new() }; let mut part = "";
    for l in include_str!("terms.txt").lines() {
        if let Some(p) = l.strip_prefix("# ") { part = p; continue }
        let Some((k, v)) = l.split_once('=') else { continue };
        match part {
            "terms" => { t.terms.insert(k, v); } "abbr" => { t.abbr.insert(k, v); } "letters" => { t.letters.insert(k.chars().next().unwrap(), v); } "sounds" => { t.sounds.insert(k, v); }
            "small" => { t.small.insert(k.parse().unwrap(), v.split(' ').collect()); } "ordinal" => { t.ordinal.insert(k.parse().unwrap(), v); }
            "units" => { let p: Vec<&str> = v.split('|').collect(); t.units.insert(k, ([p[0].split(' ').collect(), p[2].split(' ').collect()], p[1], p[3].chars().next().unwrap())); t.names.push(k); }
            _ => { t.alias.insert(k, v); t.names.push(k); }
        }
    }
    t.names.sort_by_key(|n| std::cmp::Reverse(chars(n))); t
});

// ---- numbers (cases: n g d a i p) ----

fn case(c: char) -> usize { "ngdaip".find(c).unwrap_or(0) }
const ONE: [&str; 3] = ["один одного одному один одним одном", "одна одной одной одну одной одной", "одно одного одному одно одним одном"];
const TWO: [&str; 2] = ["два двух двум два двумя двух", "две двух двум две двумя двух"];
const ZERO: &str = "ноль ноля нолю ноль нолём ноле"; const TWELVE: &str = "двенадцать двенадцати двенадцати двенадцать двенадцатью двенадцати";
const BIG: [(u64, &str); 3] = [(1_000_000_000, "млрд"), (1_000_000, "млн"), (1000, "тыс")];
fn nth(s: &str, c: char) -> &str { s.split(' ').nth(case(c)).unwrap_or("") }

/// Which form of a noun goes with n.
fn form(n: u64, c: char, u: &Unit) -> &'static str {
    let n = n % 100; let k = case(c);
    if n % 10 == 1 && n != 11 { u.0[0][k] } else if (2..=4).contains(&(n % 10)) && !(12..15).contains(&n) && "na".contains(c) { u.1 } else { u.0[1][k] }
}
fn number(mut n: u64, c: char, gender: char) -> String {
    if n == 0 { return nth(ZERO, c).into() }
    let mut o: Vec<String> = vec![]; let small = |k: u64| T.small[&k][case(c)].to_string();
    for (size, name) in BIG { let q = n / size; n %= size; if q > 0 { let u = &T.units[name]; if !(q == 1 && size == 1000 && o.is_empty()) { o.push(number(q, c, u.2)) } o.push(form(q, c, u).into()); } }
    if n >= 100 { o.push(small(n / 100 * 100)) } n %= 100;
    if n >= 20 { o.push(small(n / 10 * 10)); n %= 10 }
    match n { 0 => {} 1 => o.push(nth(ONE[match gender { 'f' => 1, 'n' => 2, _ => 0 }], c).into()), 2 => o.push(nth(TWO[(gender == 'f') as usize], c).into()), _ => o.push(small(n)) }
    o.join(" ")
}
fn plain(n: u64) -> String { number(n, 'n', 'm') }

fn ordinal(n: u64, e: &str) -> String {
    let mut end = match e { "g" => "ого", "d" => "ому", "i" => "ым", "p" => "ом", "fn" => "ая", "fg" => "ой", "fa" => "ую", "nn" => "ое", "pl" => "ые", "plg" => "ых", _ => "ый" };
    if n == 0 { return if e == "n" { "нулевой".into() } else { format!("нулев{end}") } }
    let r = n % 100; let mut p: Vec<u64> = [n / 1000 * 1000, n % 1000 / 100 * 100, if r < 20 { r } else { r / 10 * 10 }, if r < 20 { 0 } else { r % 10 }].into_iter().filter(|&x| x > 0).collect(); let last = p.pop().unwrap();
    let Some(s) = T.ordinal.get(&last) else { return plain(n) };
    if last == 3 { end = match end { "ый" => "ий", "ого" => "ьего", "ому" => "ьему", "ым" => "ьим", "ом" => "ьем", "ая" => "ья", "ой" => "ьей", "ую" => "ью", "ое" => "ье", "ые" => "ьи", x => if x == "ых" { "ьих" } else { x } } }
    else if e == "n" && [2, 6, 7, 8, 40].contains(&last) { end = "ой" }
    if p.is_empty() { format!("{s}{end}") } else { format!("{} {s}{end}", plain(p.iter().sum())) }
}

fn is(w: &str, list: &str) -> bool { !w.is_empty() && list.split(' ').any(|x| x == w) }
fn ends(w: &str, list: &str) -> bool { list.split(' ').any(|x| w.ends_with(x)) }
const GEN: &str = "до от после около из изо без для более менее больше меньше свыше с со у кроме против порядка старше младше выше ниже дороже дешевле раньше позже";
fn case_of(prev: &str, next: &str) -> char {
    if !next.is_empty() {
        if ends(next, "ами ями") { return 'i' }
        if ends(next, "ах ях") && is(prev, "в на о при во") { return 'p' }
        if ends(next, "ам ям") && !is(prev, GEN) { return 'd' }
    }
    if is(prev, GEN) { 'g' } else if is(prev, "к ко благодаря") { 'd' } else if is(prev, "между над перед") { 'i' } else if is(prev, "о об") { 'p' } else { 'n' }
}
fn gender_of(n: u64, next: &str) -> char {
    if next.is_empty() { return 'm' }
    match n % 10 {
        2 if ends(next, "ы и") && !is(next, "или и при мы вы ты если") => 'f',
        1 if ends(next, "а я у ю ой ей сть чь") && !is(next, "дня утра вечера часа на а за для") => 'f',
        1 if ends(next, "о е") && !is(next, "не но же до по все") => 'n', _ => 'm'
    }
}
fn digits(s: &str) -> String { s.chars().filter(char::is_ascii_digit).collect() }
fn n_of(s: &str) -> u64 { digits(s).parse().unwrap_or(0) }
fn say_int(s: &str, prev: &str, next: &str) -> String {
    let d = digits(s); let n = d.len();
    if n > 12 || n > 1 && d.starts_with('0') || n > 6 && !s.contains(' ') && !d.ends_with("000") { // a phone, a code: digit by digit
        return d.as_bytes().chunks(3).map(|p| p.iter().map(|&c| plain((c - b'0') as u64)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(", ");
    }
    let v = n_of(s); let (mut c, g) = (case_of(prev, next), gender_of(v, next)); if c == 'n' && g == 'f' && v % 10 == 1 && ends(next, "у ю") { c = 'a' } number(v, c, g)
}

re! {
    BETWEEN = r"\b([Мм]ежду) (\d+) и (\d+)\b"; CARD = r"\b((?:RTX|GTX|RX) ?)(\d\d)(\d\d)\b"; CLOCK = format!(r"{W}\b(\d{{1,2}}):(\d{{2}})\b(?!:){NX}");
    DAY = format!(r"\b(\d{{1,2}}) (?=(?:{MONTH}|числа)\b)"); NTH = r"\b(\d{1,4})-([а-яё]{1,3})\b"; YEAR = r"\b([12]\d{3}) (год|года|году|годом|годе)\b"; MONEY = r"([$€£₽]) ?(\d+(?: \d{3})*(?:[.,]\d+)?)";
    VERSION = r"\b\d+(?:\.\d+){2,}\b"; FRAC = r"\b(\d+)[.,](\d+)\b(?![.,]\d)"; HALF_OF = r"^ *(?:минут|секунд|недел|тысяч)";
    UNIT = format!(r"(?i){W}({NUM}) ?({})\.?(?![А-Яа-яЁёA-Za-z\d]){NX}", T.names.iter().map(|n| regex::escape(n)).collect::<Vec<_>>().join("|"));
    PART = r"(с половиной|полтора|десятых|сотых|целых \w+ \w+) ?([%$€£₽])"; RANGE = format!(r"({NUM}) ?[-–—] ?({NUM}){NX}"); GLUED = r"(?<=[A-Za-z])-?(?=\d)|(?<=\d)(?=[A-Za-z])"; ANY = format!(r"{W}({NUM}){NX}"); LAST = r"([А-Яа-яЁё]+) *$";
}

fn numbers(t: &str) -> String {
    let t = sub(&BETWEEN, t, |m, _, _| format!("{} {} и {}", g(m, 1), number(n_of(g(m, 2)), 'i', 'm'), number(n_of(g(m, 3)), 'i', 'm')));
    let t = sub(&CARD, &t, |m, _, _| { let b = n_of(g(m, 3)); format!("{}{} {}", g(m, 1), plain(n_of(g(m, 2))), if b > 0 { plain(b) } else { "сот".into() }) });
    let hour = &T.units["ч"];
    let t = sub(&CLOCK, &t, |m, _, _| {
        let (p, h, mi, after) = (low(g(m, 1)), n_of(g(m, 3)), n_of(g(m, 4)), low(g(m, 5))); let pre = if p.is_empty() { String::new() } else { format!("{} ", g(m, 1)) };
        if h > 24 || mi > 59 { return format!("{pre}{} {}", plain(h), plain(mi)) }
        if mi > 0 { return format!("{pre}{} {}{}", plain(h), if mi < 10 { "ноль " } else { "" }, plain(mi)) }
        let c = case_of(&p, ""); if h % 24 == 0 { return format!("{pre}{} ночи", nth(TWELVE, c)) }
        let part = if is(&after, "утра вечера дня ночи") { "" } else if h < 4 { "ночи" } else if h < 12 { "утра" } else if h < 17 { "дня" } else { "вечера" };
        let h12 = if h > 12 { h - 12 } else { h }; let word = if h12 == 1 { form(1, c, hour).to_string() } else { number(h12, c, 'm') };
        let tail = if !part.is_empty() && h != 12 { format!(" {part}") } else if h == 12 && after.is_empty() { " дня".into() } else { String::new() }; format!("{pre}{word}{tail}")
    });
    let t = sub(&DAY, &t, |m, _, _| ordinal(n_of(g(m, 1)), "g") + " ");
    let t = sub(&NTH, &t, |m, _, _| match match g(m, 2) { "го" | "ого" => "g", "му" | "ому" => "d", "й" | "ый" | "ой" | "ий" => "n", "м" | "ом" => "p", "ым" => "i", "я" | "ая" => "fn", "ю" | "ую" => "fa", "е" | "ое" => "nn", "х" | "ых" => "plg", "ые" => "pl", _ => "" } { "" => g(m, 0).into(), e => ordinal(n_of(g(m, 1)), e) });
    let t = sub(&YEAR, &t, |m, _, _| format!("{} {}", ordinal(n_of(g(m, 1)), match g(m, 2) { "год" => "n", "года" => "g", "годом" => "i", _ => "p" }), g(m, 2)));
    let t = put(&MONEY, &t, "$2 $1");
    let t = sub(&VERSION, &t, |m, _, _| g(m, 0).split('.').map(|x| plain(n_of(x))).collect::<Vec<_>>().join(" точка "));
    let t = sub(&FRAC, &t, |m, _, after| {
        let (a, b) = (n_of(g(m, 1)), g(m, 2));
        if b == "5" { return if a == 1 { if HALF_OF.is_match(after).unwrap_or(false) { "полторы".into() } else { "полтора".into() } } else { plain(a) + " с половиной" } }
        if b.trim_matches('0').is_empty() { return a.to_string() }
        let z = match b.len() { 1 => ("десятая", "десятых"), 2 => ("сотая", "сотых"), 3 => ("тысячная", "тысячных"), _ => return format!("{} точка {}", plain(a), b.chars().map(|c| plain(c as u64 - 48)).collect::<Vec<_>>().join(" ")) };
        let one = |n: u64| n % 10 == 1 && n % 100 != 11; let n = n_of(b); format!("{} {} {} {}", number(a, 'n', 'f'), if one(a) { "целая" } else { "целых" }, number(n, 'n', 'f'), if one(n) { z.0 } else { z.1 })
    });
    let t = sub(&UNIT, &t, |m, _, _| {
        let (p, n, k) = (low(g(m, 1)), n_of(g(m, 3)), low(g(m, 4))); let u = &T.units[T.alias.get(k.as_str()).copied().unwrap_or(&k)]; let mut c = case_of(&p, ""); if c == 'n' && is(&p, "в на за через") { c = 'a' }
        format!("{}{} {}", if p.is_empty() { String::new() } else { format!("{} ", g(m, 1)) }, number(n, c, u.2), form(n, c, u))
    });
    let t = sub(&PART, &t, |m, _, _| format!("{} {}", g(m, 1), T.units[g(m, 2)].1));
    let t = sub(&RANGE, &t, |m, _, _| format!("{}-{}", say_int(g(m, 1), "", ""), say_int(g(m, 2), "", &low(g(m, 3)))));
    let t = put(&GLUED, &t, " ");
    sub(&ANY, &t, |m, before, _| {
        let mut p = low(g(m, 1)); let had = !p.is_empty();
        if !had && (before.ends_with(' ')) && let Ok(Some(q)) = LAST.captures(before) { p = low(g(&q, 1)) }
        format!("{}{}", if had { format!("{}{}", g(m, 1), g(m, 2)) } else { String::new() }, say_int(g(m, 3), &p, &low(g(m, 4))))
    })
}

// ---- Latin words ----

const VOWELS: &str = "аэиоуыеёюя";
fn vowel_of(w: &str, k: usize) -> char {
    let (mut n, mut inside) = (0, false);
    for c in w.chars() { let v = "aeiouy".contains(c); if v && !inside { if n == k { return c } n += 1 } inside = v; } ' '
}
/// English words by their real pronunciation, written with Russian letters.
fn by_sound(ph: &str, w: &str) -> String {
    let p: Vec<&str> = ph.split_whitespace().collect(); let voiced = |x: &str| x.ends_with(|c: char| c.is_ascii_digit()); let many = p.iter().filter(|x| voiced(x)).count() > 1; let mut o = String::new(); let mut k = 0;
    for (i, x) in p.iter().enumerate() {
        let b = x.trim_end_matches(['0', '1', '2']); let mut c = T.sounds.get(b).copied().unwrap_or(""); let end = o.chars().last();
        match b {
            "ER" => c = if x.ends_with('0') { "ер" } else { "ёр" },
            "AH" if x.ends_with('0') => c = match vowel_of(w, k) { 'e' => "е", 'o' => "о", 'i' => "и", 'u' => "у", _ => "а" },
            "AA" if vowel_of(w, k) == 'o' => c = "о",
            "EH" if end.is_some_and(|e| !VOWELS.contains(e) && e != '+') => c = "е",
            "EY" if end.is_none_or(|e| VOWELS.contains(e)) => c = "эй",
            "UW" if i > 0 && p[i - 1] == "Y" => { o.pop(); c = "ю" }
            "W" if p.get(i + 1).is_some_and(|n| n.starts_with("UH") || n.starts_with("UW")) => c = "в", _ => {}
        }
        if x.ends_with('1') && many { let j = c.find(|h| VOWELS.contains(h)).unwrap_or(0); o.push_str(&c[..j]); o.push('+'); o.push_str(&c[j..]) } else { o.push_str(c) }
        if voiced(x) { k += 1 }
    } o
}
/// An unknown word (a French name, a nickname): letter by letter with the usual pairs.
fn by_letter(w: &str) -> String {
    let mut w: String = w.chars().map(|c| match c { 'à' | 'â' => 'a', 'é' | 'è' | 'ê' | 'ë' | 'œ' => 'e', 'î' | 'ï' => 'i', 'ô' | 'ö' => 'o', 'û' | 'ù' | 'ü' => 'u', 'ç' => 's', c => c }).collect(); w = w.replace('ñ', "нь");
    for p in "eaux=о eau=о ough=о tion=шен sch=ш tch=ч sh=ш ch=ч th=т ph=ф ck=к qu=кв oo=у ee=и ou=у oi=уа ai=ай ay=ей ey=ей ya=я yu=ю yo=ё kh=х zh=ж wh=в ce=се ci=си cy=си ge=дже gi=джи x=кс".split(' ') { let (a, b) = p.split_once('=').unwrap(); w = w.replace(a, b) }
    let mut o: Vec<char> = vec![];
    for c in w.chars() { if c == 'j' { o.extend("дж".chars()) } else { o.push(match c { 'a' => 'а', 'b' => 'б', 'c' => 'к', 'd' => 'д', 'e' => 'е', 'f' => 'ф', 'g' => 'г', 'h' => 'х', 'i' => 'и', 'k' => 'к', 'l' => 'л', 'm' => 'м', 'n' => 'н', 'o' => 'о', 'p' => 'п', 'q' => 'к', 'r' => 'р', 's' => 'с', 't' => 'т', 'u' => 'у', 'v' | 'w' => 'в', 'y' => 'и', 'z' => 'з', c => c }) } }
    let mut r = String::new(); let mut i = 0; while i < o.len() { r.push(o[i]); i += if o.get(i + 1) == Some(&o[i]) && "бвгджзклмнпрстфхцчшщ".contains(o[i]) { 2 } else { 1 } }
    let k: String = r.chars().filter(|c| matches!(c, 'а'..='я' | 'ё' | '+' | '-')).collect(); if k.is_empty() { r } else { k }
}

// ---- the whole line ----

re! {
    SHORT_TE = r"(?i)\bт\. ?е\."; SHORT_TK = r"(?i)\bт\. ?к\."; SHORT_ITD = r"(?i)\bи т\. ?д\."; SHORT_ITP = r"(?i)\bи т\. ?п\."; SHORT_TD = r"(?i)\bт\. ?д\."; SHORT_TP = r"(?i)\bт\. ?п\."; SHORT_NAPR = r"(?i)\bнапр\."; SHORT_OK = r"(?i)\bок\b"; SHORT_RUB = r"(?i)\bруб\."; SHORT_NO = r"№ ?"; SHORT_AT = r"(?<=\w)@(?=\w)"; SHORT_GG = r"(?i)\bгг\b";
    ABBR = r"\b[А-ЯЁ]{2,5}\b"; PHRASE = r"(?i)\b(jean-pierre|new york|pull request|sql server|c\+\+|c#|wi-fi|e-mail|counter-strike)(?!\w)"; LATIN = r"[A-Za-zÀ-ÿœ][A-Za-zÀ-ÿœ'’]*";
    DROP = r#"[«»“”„"*_`~<>\[\]{}|\\^=]"#; DASH = r"\s*[—–]\s*|\s+-\s+"; ODD = r"[^\w\s.,!?:+\-]"; PLUS = r"\+(?![а-яёА-ЯЁ])"; COMMAS = r"([,.!?:])(?:\s*[,:])+"; MARKS = r"([!?])[!?.]+"; SPACE = r"\s+";
}

pub struct Reader { english: List, own_path: PathBuf, own: HashMap<String, String>, own_re: Option<Regex>, stamp: Option<SystemTime> }
impl Reader {
    pub fn new() -> Res<Reader> { Ok(Reader { english: List::open(&ROOT.join("models/voice/english.txt"))?, own_path: ROOT.join("Произношение.txt"), own: HashMap::new(), own_re: None, stamp: None }) }
    /// The user's own list of words.
    fn load_own(&mut self) {
        let Ok(t) = std::fs::metadata(&self.own_path).and_then(|m| m.modified()) else { return }; if self.stamp == Some(t) { return } self.stamp = Some(t); self.own.clear(); self.own_re = None;
        for l in std::fs::read_to_string(&self.own_path).unwrap_or_default().trim_start_matches('\u{feff}').lines() { if let Some((a, b)) = l.split('#').next().unwrap_or("").split_once('=') { let (a, b) = (a.trim(), b.trim()); if !a.is_empty() && !b.is_empty() { self.own.insert(low(a), b.replace('\u{301}', "")); } } }
        if !self.own.is_empty() { let mut k: Vec<&String> = self.own.keys().collect(); k.sort_by_key(|x| std::cmp::Reverse(chars(x))); self.own_re = Regex::new(&format!(r"(?i)(?<!\w)({})(?!\w)", k.iter().map(|x| regex::escape(x)).collect::<Vec<_>>().join("|"))).ok(); }
    }
    fn word(&self, w: &str) -> String {
        let k = low(w).replace('’', "'"); if let Some(t) = T.terms.get(k.as_str()) { return t.to_string() }
        let known = self.english.get(&k); let n = chars(w); let upper = w.chars().any(char::is_uppercase) && !w.chars().any(char::is_lowercase);
        if upper && n > 1 && n <= 5 && !(n > 3 && known.is_some()) { return k.chars().filter_map(|c| T.letters.get(&c).copied()).collect::<Vec<_>>().join("-") }
        if n == 1 { return k.chars().next().and_then(|c| T.letters.get(&c)).map_or(w.into(), |s| s.to_string()) }
        if let Some(s) = k.strip_suffix("'s") && self.english.has(s) { return self.word(&w[..w.char_indices().rev().nth(1).unwrap().0]) + "с" }
        match known { Some(p) => by_sound(p.first().unwrap_or(&""), &k), None => by_letter(&k) }
    }
    pub fn read(&mut self, t: &str) -> String {
        self.load_own(); let mut t = t.replace(['\u{a0}', '\u{202f}'], " ").replace('…', "...").replace('\u{301}', "");
        if let Some(r) = &self.own_re { t = sub(r, &t, |m, _, _| self.own.get(&low(g(m, 0))).cloned().unwrap_or_else(|| g(m, 0).into())) }
        for (r, s) in [(&SHORT_TE, "то есть"), (&SHORT_TK, "так как"), (&SHORT_ITD, "и так далее"), (&SHORT_ITP, "и тому подобное"), (&SHORT_TD, "так далее"), (&SHORT_TP, "тому подобное"), (&SHORT_NAPR, "например"), (&SHORT_OK, "окей"), (&SHORT_RUB, "рублей"), (&SHORT_NO, "номер ")] { t = put(r, &t, s) }
        t = t.replace('&', " и "); t = put(&SHORT_AT, &t, " собака "); t = put(&SHORT_GG, &t, "гэ-г+э");
        t = sub(&ABBR, &t, |m, _, _| T.abbr.get(g(m, 0)).copied().unwrap_or(g(m, 0)).into()); t = numbers(&t);
        t = sub(&PHRASE, &t, |m, _, _| T.terms[low(g(m, 0)).as_str()].into()); t = sub(&LATIN, &t, |m, _, _| self.word(g(m, 0)));
        t = put(&DROP, &t, ""); t = put(&DASH, &t, " - "); t = t.replace('/', " ").replace(';', ",").replace(['(', ')'], ", ");
        t = put(&ODD, &t, ""); t = put(&PLUS, &t, " плюс "); t = put(&COMMAS, &t, "$1"); t = put(&MARKS, &t, "$1"); put(&SPACE, &t, " ").trim_matches([' ', ',', '-']).into()
    }
}

/// Sentences. `go`: the phrase goes on after these words, so the tone must not fall. A very long one is cut at a comma so that the voice can start sooner.
pub fn pieces(t: &str, go: bool) -> Vec<String> {
    let c: Vec<char> = t.chars().collect(); let mut out = vec![]; let mut i = 0; let mark = |c: char| ".!?".contains(c);
    while i < c.len() {
        if mark(c[i]) { i += 1; continue }
        let a = i; while i < c.len() && !mark(c[i]) { i += 1 } if c[i..].starts_with(&['.', '.', '.']) { i += 3 } else if i < c.len() { i += 1 }
        let mut s: Vec<char> = c[a..i].iter().collect::<String>().trim().chars().collect();
        while s.len() > 170 {
            let last = |p: &[char]| (60..=150 - p.len()).rev().find(|&k| s[k..].starts_with(p)); let Some(k) = [last(&[',']), last(&[' ', '-', ' ']), last(&[':'])].into_iter().flatten().max().or_else(|| last(&[' '])) else { break };
            out.push(s[..=k].iter().collect::<String>().trim().to_string()); s = s[k + 1..].iter().collect::<String>().trim().chars().collect();
        }
        if s.iter().any(|c| c.is_alphanumeric()) { let mut p: String = s.iter().collect(); if !p.ends_with(['.', '!', '?', ',']) { p.push(if go { ',' } else { '.' }) } out.push(p) }
    } out
}
