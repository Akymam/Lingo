//! From the words of a growing phrase to the voice and the screen. One for each direction.
use crate::{chain::Chain, util::*, voice::Voice, words::*};
use crossbeam_channel::{Receiver, Sender, unbounded};
use std::{collections::VecDeque, sync::{Arc, atomic::{AtomicBool, Ordering::SeqCst}}, time::Duration};

/// The phrase as it is known at this moment. `ready`: its translation comes from elsewhere, nothing to think about.
pub struct Job { pub id: i64, pub who: String, pub text: String, pub heard: f64, pub done: bool, pub ready: Option<String>, /** not needed after all */ pub gone: bool }

pub enum Show {
    /// The translation: what has been decided, and how it is probably going on.
    Text { id: i64, said: String, next: String, done: bool, src: String, who: String, /** it came from elsewhere */ ready: bool, /** some of it was said before the phrase was over */ early: bool },
    Trouble(String),
}
enum In { Job(Job), Topic(String), Fix(i64, String), Clear, Stop }

pub struct Flow { tx: Sender<In>, jobs: Sender<Job>, at_work: Arc<AtomicBool> }
impl Flow {
    /// `need`: brings the model back if it has just left.
    pub fn new(chain: Chain, voice: Option<Arc<Voice>>, show: Sender<Show>, need: impl Fn() -> bool + Send + 'static) -> Flow {
        let at_work = Arc::new(AtomicBool::new(false)); let (tx, rx) = unbounded(); let (jobs, r) = unbounded::<Job>(); let t = tx.clone();
        std::thread::spawn(move || for j in r { if t.send(In::Job(j)).is_err() { return } });
        std::thread::Builder::new().name("flow".into()).spawn({ let w = at_work.clone(); move || run(chain, voice, show, rx, &w, need) }).unwrap();
        Flow { tx, jobs, at_work }
    }
    /// A phrase is being translated right now.
    pub fn at_work(&self) -> bool { self.at_work.load(SeqCst) }
    pub fn sender(&self) -> Sender<Job> { self.jobs.clone() }
    pub fn topic(&self, t: &str) { let _ = self.tx.send(In::Topic(t.into())); }
    /// A better translation of a finished phrase: the following ones go on from the right meaning.
    pub fn fix(&self, id: i64, t: &str) { let _ = self.tx.send(In::Fix(id, t.into())); }
    pub fn clear(&self) { let _ = self.tx.send(In::Clear); }
}
impl Drop for Flow { fn drop(&mut self) { let _ = self.tx.send(In::Stop); } }

struct Now { j: Job, fresh: bool, began: f64, russian: bool, early: bool, closed: bool }

fn run(mut chain: Chain, voice: Option<Arc<Voice>>, show: Sender<Show>, rx: Receiver<In>, at_work: &AtomicBool, need: impl Fn() -> bool) {
    let mut q: VecDeque<Now> = VecDeque::new(); let mine = chain.mine();
    let text = |n: &Now, said: String, next: String, done: bool| { let _ = show.send(Show::Text { id: n.j.id, said, next, done, src: n.j.text.clone(), who: n.j.who.clone(), ready: n.j.ready.is_some(), early: n.early }); };
    loop {
        at_work.store(!q.is_empty(), SeqCst);
        let first = if q.is_empty() { rx.recv().ok() } else { rx.recv_timeout(Duration::from_millis(if q[0].fresh && q[0].j.done { 0 } else { 25 })).ok() };
        if first.is_none() && q.is_empty() { return }
        for m in first.into_iter().chain(rx.try_iter()) { match m {
            In::Job(j) if j.gone => if let Some(i) = q.iter().position(|n| n.j.id == j.id) { let n = q.remove(i).unwrap(); if n.early && let Some(v) = &voice { v.push(n.j.id, "", true, n.j.heard) } if chain.text_of(n.j.id) { chain.drop_open() } },
            In::Job(j) => match q.iter_mut().find(|n| n.j.id == j.id) {
                Some(n) => { let (heard, keep) = (n.j.heard, n.j.text.clone()); n.j = j; if n.j.text.is_empty() { n.j.text = keep; n.j.heard = heard } n.fresh = true; n.closed = false }
                None => if !j.text.is_empty() { q.push_back(Now { j, fresh: true, began: now(), russian: false, early: false, closed: false }) }
            },
            In::Topic(t) => chain.topic = t, In::Fix(id, t) => chain.fix(id, &t), In::Clear => { chain.clear(); q.clear() } In::Stop => return,
        } }
        at_work.store(!q.is_empty(), SeqCst); let Some(n) = q.front_mut() else { continue };
        let on = voice.as_ref().filter(|v| v.on()); if let Some(v) = on { v.out.open(!n.j.done); }
        if !mine && !n.russian && language(&n.j.text) == "RU" && chain.text().0.is_empty() { n.russian = true } // nothing to translate
        if let Some(t) = if n.russian { Some(n.j.text.clone()) } else if n.j.done && chain.is_new(n.j.id) { n.j.ready.clone().or_else(|| if mine { quick_english(&n.j.text) } else { quick(&n.j.text) }) } else { None } {
            if n.fresh { text(n, t.clone(), String::new(), n.j.done); n.fresh = false }
            if n.j.done { if let Some(v) = on && !n.russian { v.push(n.j.id, &t, true, n.j.heard) } if !n.russian { chain.suppose(n.j.id, &n.j.who, &n.j.text, &t) } q.pop_front(); }
            continue;
        }
        if n.fresh && n.j.done && let Some(v) = on && chain.passes_on(n.j.id, &n.j.text) { trace(|| format!("goes on in the next phrase: {}", n.j.text)); v.push(n.j.id, "", true, n.j.heard); text(n, chain.last_said(), String::new(), true); q.pop_front(); continue }
        // While there is a lot to listen to, there is no hurry to think: more will be said by then.
        // a finished sentence and nearly nothing left to listen to: say the rest without waiting for the pause to be long enough
        let closed = !n.j.done && !n.closed && n.j.text.ends_with(['.', '?', '!']) && !n.j.text.ends_with("..") && on.is_some_and(|v| v.hungry() > -0.5);
        if closed || n.fresh && (n.j.done || chain.is_new(n.j.id) || on.is_none_or(|v| v.hungry() > -1.7)) {
            n.fresh = false; let t = now(); if n.j.done && on.is_none() { chain.again(n.j.id) } n.closed = closed; let mut r = chain.look_at(n.j.id, &n.j.who, &n.j.text, n.j.done, closed);
            if r.is_err() && n.j.done && need() { r = chain.look_at(n.j.id, &n.j.who, &n.j.text, true, closed) } // no phrase may be lost
            trace(|| format!("look {:.0} ms, heard {:.2} s ago, hungry {:.1}: {} => {}", (now() - t) * 1000.0, now() - n.j.heard, on.map_or(0.0, |v| v.hungry()), n.j.text, chain.plan()));
            if let Err(e) = r {
                log(format!("chain: {e}")); if n.j.done { let _ = show.send(Show::Trouble(e.to_string())); text(n, "(не удалось перевести)".into(), String::new(), true); chain.drop_open(); if let Some(v) = on { v.push(n.j.id, "", true, n.j.heard) } q.pop_front(); } continue;
            }
            let (a, b) = chain.text(); text(n, a, b, false);
        }
        // how long the listener has been waiting: not longer than this phrase exists
        let hungry = match on { Some(v) => v.hungry().min(now() - n.began), None => -0.5 };
        let new = chain.take(hungry); let done = n.j.done;
        if !new.trim().is_empty() || done {
            if !done { n.early = true } if let Some(v) = on { v.push(n.j.id, &new, done, n.j.heard) }
            let (a, b) = if done { (chain.last_said(), String::new()) } else { chain.text() }; text(n, a, b, done);
        }
        if done { q.pop_front(); }
    }
}
