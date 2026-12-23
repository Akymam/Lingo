//! What can be told from the words alone: the language, swearing, words that do not exist, one-word answers.
use crate::util::*;
use regex::Regex;
use std::{collections::{HashMap, HashSet}, sync::LazyLock};

macro_rules! re { ($n:ident, $p:expr) => { pub static $n: LazyLock<Regex> = LazyLock::new(|| Regex::new($p).unwrap()); } }
fn set(s: &'static str) -> HashSet<&'static str> { s.split(',').collect() }

static FR: LazyLock<HashSet<&str>> = LazyLock::new(|| set("le,la,les,un,une,des,du,de,et,est,sont,je,tu,il,elle,nous,vous,ils,elles,on,ce,cette,ça,ca,qui,que,quoi,mais,ou,où,donc,pas,plus,pour,avec,sans,dans,sur,très,bien,oui,non,merci,salut,bonjour,alors,voilà,ouais,faut,fait,suis,sommes,êtes,ont,mon,ton,son,mes,tes,ses,moi,toi,lui,leur,quand,comment,pourquoi,rien,tout,tous,aussi,encore,peut,peux,veux,veut,va,vais,allez,était,avait,être,avoir,faire,putain,merde,aux,au,si,ben,euh,quel,quelle,d'accord"));
static EN: LazyLock<HashSet<&str>> = LazyLock::new(|| set("the,a,an,and,is,are,was,were,i,you,he,she,we,they,it,this,that,what,who,but,or,so,not,no,yes,yeah,for,with,in,on,of,to,my,your,his,her,our,their,do,does,did,don't,it's,i'm,can,could,will,would,have,has,had,be,been,just,like,okay,ok,get,got,go,there,here,me,him,them,if,when,how,why,all,at,from,up,out,about,know,think,let's,around,good,sounds,sure,right,nice,well,maybe,really,please,thanks,guys,see,then,than,too,very,some,any,more,much,one,two,past"));
re!(WORD, r"\p{L}+(?:['’]\p{L}+)?");
re!(FR_START, r"(?i)^(j|t|l|d|n|m|s|c|qu)'");
re!(FR_LETTER, r"(?i)[éèêàùçœîôûëï]");

/// "EN", "FR", "RU" or "" when it cannot be told.
pub fn language(s: &str) -> &'static str {
    let letters = s.chars().filter(|c| c.is_alphabetic()).count();
    if letters == 0 { return ""; }
    if s.chars().filter(|c| ('\u{400}'..='\u{4ff}').contains(c)).count() * 2 > letters { return "RU"; }
    let (mut fr, mut en) = (0, 0);
    for m in WORD.find_iter(s) {
        let w = m.as_str().replace('’', "'").to_lowercase();
        if FR.contains(w.as_str()) { fr += 1 }
        if EN.contains(w.as_str()) { en += 1 }
        if FR_START.is_match(&w) { fr += 2 }
        if FR_LETTER.is_match(&w) { fr += 1 }
    }
    if fr == en { "" } else if fr > en { "FR" } else { "EN" }
}

re!(EN_SWEAR, r"(?i)\b(\w*fuck\w*|\w*shit\w*|bitch\w*|cunt\w*|asshole\w*|dick\w*|bastard\w*|bollocks|wank\w*|piss\w*|motherf\w*|cock\w*|prick\w*|pussy|ass|dumbass|wtf|ffs)\b");
re!(FR_RUDE, r"(?i)\b(encul\w*|connard\w*|connasse\w*|salope\w*|salaud\w*|nique\w*|niqu[ée]\w*|pute\w*|ta gueule|fils de pute|batard\w*|bâtard\w*)\b");
re!(FR_MILD, r"(?i)\b(putain|merde\w*|bordel|chiant\w*|chier|fout\w*|conneries?|conne?s?|cul)\b");
re!(RU_SWEAR, r"(?i)\b(\w*ху[йяеёию]\w*|\w*пизд\w*|\w*бля[дт]\w*|бля|\w*[её]ба[нлтшц]\w*|\w*[её]бу\w*|\w*[её]бн\w*|\w*[её]быв\w*|сука|суки|\w*муда[кч]\w*|говн\w*|дерьм\w*)\b");

#[derive(PartialEq, Clone, Copy)] pub enum Heat { Rude, Mild, Clean }
pub fn heat(s: &str) -> Heat {
    if EN_SWEAR.is_match(s) || FR_RUDE.is_match(s) || RU_SWEAR.is_match(s) { Heat::Rude } else if language(s) == "FR" && FR_MILD.is_match(s) { Heat::Mild } else { Heat::Clean }
}

// ---- Russian words that do not exist ----

static ALL: LazyLock<Vec<u64>> = LazyLock::new(|| match std::fs::read(ROOT.join("models/words/ru.bin")) {
    Ok(b) => b.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect(),
    Err(e) => { log(format!("word list: {e}")); vec![] }
});
fn hash(w: &str) -> u64 { let mut x = 14695981039346656037u64; for c in w.encode_utf16() { x = (x ^ (c as u8) as u64).wrapping_mul(1099511628211); x = (x ^ (c >> 8) as u64).wrapping_mul(1099511628211); } x }
pub fn known(w: &str) -> bool { ALL.is_empty() || ALL.binary_search(&hash(&w.to_lowercase().replace('ё', "е"))).is_ok() }
re!(PART, r"[\p{L}\d-]+");
re!(PLAIN_RU, r"^[а-яё]{7,}$");
re!(GLUED, r"^(меня|тебя|себя|мне|тебе|нас|вас|нам|вам|его|ему|её|ее|их|им|это|что|как|так|уже|ещё|еще|всё|все|очень|просто|только)(.{3,})$");
/// "менядинамил" is two words that lost the space between them.
pub fn unglue(t: &str) -> String {
    PART.replace_all(t, |m: &regex::Captures| { let w = &m[0]; if PLAIN_RU.is_match(w) && !known(w) && let Some(g) = GLUED.captures(w) && known(&g[2]) { format!("{} {}", &g[1], &g[2]) } else { w.to_string() } }).into_owned()
}
pub fn strange(t: &str) -> Vec<String> { PART.find_iter(t).map(|m| m.as_str()).filter(|w| PLAIN_RU.is_match(w) && !known(w) && !crate::topic::is_term(w)).map(String::from).collect() }

re!(HUM, r"(?i)(^|[^\w-])(э+(?:-э+)+|э+м+|э{2,}|э)(?:[,.… ]+|$)");
/// "э-э", "эм" help nobody.
pub fn hum(s: &str) -> String { let t = HUM.replace_all(s, "$1").into_owned(); if t.chars().any(char::is_alphanumeric) { t } else { s.into() } }

// ---- "Yeah.", "Okay, thanks." need neither a model nor an outside AI ----

fn map(s: &'static str) -> HashMap<&'static str, &'static str> { s.split(';').filter_map(|p| p.split_once('=')).collect() }
static QUICK: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| map("yeah=да;yes=да;yep=ага;yup=ага;no=нет;nope=нет;okay=окей;ok=окей;right=точно;sure=конечно;mhm=угу;mmhmm=угу;mm-hmm=угу;mhmm=угу;mm-mm=угу;uhhuh=ага;uh-huh=ага;thanks=спасибо;thank you=спасибо;hello=привет;hi=привет;hey=привет;bye=пока;cool=круто;nice=отлично;great=отлично;oui=да;non=нет;ouais=ага;merci=спасибо;bonjour=привет;salut=привет;voilà=вот;d'accord=хорошо"));
static BACK: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| map("да=yeah;ага=yeah;угу=mm-hmm;нет=no;не=no;окей=okay;ок=okay;ладно=okay;хорошо=okay;привет=hi;пока=bye;спасибо=thanks;круто=cool;понял=got it;понятно=got it;конечно=sure;точно=exactly;алло=hello;извини=sorry;давай=okay"));
re!(QUICK_WORD, r"(?i)thank you|[\p{L}'-]+");
/// The translation, or None if there is anything else in the phrase.
pub fn quick(s: &str) -> Option<String> {
    let mut all = true;
    let r = QUICK_WORD.replace_all(s.trim(), |m: &regex::Captures| match QUICK.get(m[0].to_lowercase().as_str()) {
        Some(ru) => if m[0].starts_with(char::is_uppercase) { first_up(ru) } else { ru.to_string() }, None => { all = false; String::new() } }).into_owned();
    (all && r.chars().any(char::is_alphabetic)).then_some(r)
}
/// The same for one short Russian word.
pub fn quick_english(s: &str) -> Option<String> {
    let t = s.trim(); let w = t.trim_matches(['.', '!', ',', '…']).to_lowercase();
    BACK.get(w.as_str()).map(|en| first_up(en) + if t.ends_with('!') { "!" } else { "." })
}
