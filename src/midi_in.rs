//! MIDI keyboards: found, opened, listened to and played straight into the sound engine (`engine::live`).
//!
//! The inputs are held open only while something wants them (`hold`): Windows lets one program at a time have most
//! of them, so Limoniter doesn't keep what it isn't using. While they're wanted, a thread of their own looks once a
//! second for keyboards plugged in or pulled out, and does all the opening and closing, which can take a while. What
//! each keyboard sends is dealt with in the system's own MIDI thread (`listener`).

mod decoder;
mod listener;
mod made_up;
mod system;

pub use decoder::Message;
pub use listener::{DRUM_CHANNEL, PadSound, Plan, Routes, Way};
pub use made_up::MadeUp;

use crate::engine::live::{Clock, Lines};
use crate::engine::ring::{Receiver, ring};
use crate::i18n::{tf, tr};
use listener::{Listener, Outlet};
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// How often the keyboards are looked for.
const EVERY: Duration = Duration::from_secs(1);
/// How many times looking may fail outright before it's left until the inputs are next asked for: each time is a
/// page in the crash log.
const GIVE_UP: u32 = 3;
/// Room for what arrives between two looks by the window.
const HEARD: usize = 1024;

/// Takes a keyboard's bytes, in the driver's thread.
pub type Hear = Box<dyn FnMut(&[u8]) + Send>;

/// A keyboard that's plugged in.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The system's own for it, which may be another's the next time.
    pub id: String,
    pub name: String,
}

/// Why one wouldn't open.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// Another program has it.
    InUse,
    /// It's been pulled out.
    Gone,
    Other(String),
}

/// A system's MIDI inputs. It's made and used in one thread.
pub trait Driver {
    fn list(&mut self) -> Result<Vec<Found>, String>;
    /// Opens one, until what's given back is dropped.
    fn open(&mut self, id: &str, hear: Hear) -> Result<Box<dyn Any>, Refused>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not ticked.
    Off,
    Opening,
    Open,
    Trouble(String),
    /// It was pulled out.
    Gone,
}

impl Status {
    pub fn words(&self) -> String {
        match self {
            Status::Off => tr("Not used").to_string(),
            Status::Opening => tr("Opening\u{2026}").to_string(),
            Status::Open => tr("Ready").to_string(),
            Status::Trouble(why) => why.clone(),
            Status::Gone => tr("Pulled out. Plug it in again and it carries on.").to_string(),
        }
    }
}

struct Input {
    id: String,
    /// The system's name for it, with a number if another had it first.
    name: String,
    /// The name without the number.
    given: String,
    status: Status,
    outlet: Option<Arc<Mutex<Outlet>>>,
    heard: Option<Receiver>,
}

/// Where the notes go.
struct Target {
    number: u64,
    lines: Lines,
    clock: Option<Clock>,
    plan: Plan,
}

#[derive(Default)]
struct State {
    /// How many want the inputs open.
    holds: usize,
    running: bool,
    inputs: Vec<Input>,
    /// By name: those not ticked, and what each one's notes and controllers are for.
    off: BTreeSet<String>,
    routes: BTreeMap<String, Arc<Routes>>,
    /// Why none can be listed.
    trouble: Option<String>,
    target: Option<Target>,
    targets: u64,
}

impl State {
    fn routes(&mut self, name: &str) -> Arc<Routes> {
        self.routes.entry(name.to_string()).or_default().clone()
    }

    /// Joins every open input to the engine, or takes them all off it. Taking one off lets go of its notes.
    fn join(&mut self, again: bool) {
        for input in &self.inputs {
            let Some(outlet) = input.outlet.as_ref().filter(|_| input.status == Status::Open) else { continue };
            let mut outlet = lock(outlet);
            match &self.target {
                None => outlet.live = None,
                Some(target) if again || outlet.live.is_none() => {
                    outlet.live = target.lines.take(target.clock);
                    outlet.plan = target.plan;
                }
                Some(_) => {}
            }
        }
    }
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    every: Duration,
    driver: Box<dyn Fn() -> Box<dyn Driver> + Send + Sync>,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One input, as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub name: String,
    pub on: bool,
    pub status: Status,
}

/// The MIDI inputs. Copies of it are the same ones.
#[derive(Clone)]
pub struct Inputs(Arc<Shared>);

/// Keeps the inputs open until it's dropped.
pub struct Hold(Arc<Shared>);

/// Sends the notes to an engine until it's dropped, or someone else asks for them.
pub struct Playing(Arc<Shared>, u64);

impl Inputs {
    /// The system's own. All of Limoniter shares them, as each can be opened only once. A test gets none.
    pub fn system() -> Inputs {
        static ALL: OnceLock<Inputs> = OnceLock::new();
        if cfg!(test) {
            return Inputs::made_up(&MadeUp::default());
        }
        system::from_the_window();
        ALL.get_or_init(|| Inputs::with(EVERY, || Box::new(system::System::default()))).clone()
    }

    pub fn made_up(driver: &MadeUp) -> Inputs {
        let driver = driver.clone();
        Inputs::with(Duration::from_millis(5), move || Box::new(driver.clone()))
    }

    fn with(every: Duration, driver: impl Fn() -> Box<dyn Driver> + Send + Sync + 'static) -> Inputs {
        Inputs(Arc::new(Shared { state: Mutex::default(), wake: Condvar::new(), every, driver: Box::new(driver) }))
    }

    /// Has the ticked inputs opened, and kept open until what's given back is dropped.
    pub fn hold(&self) -> Hold {
        let mut state = lock(&self.0.state);
        state.holds += 1;
        if !state.running {
            let shared = self.0.clone();
            match std::thread::Builder::new().name("midi inputs".into()).spawn(move || look_after(&shared)) {
                Ok(_) => state.running = true,
                Err(e) => state.trouble = Some(e.to_string()),
            }
        }
        drop(state);
        self.0.wake.notify_all();
        Hold(self.0.clone())
    }

    /// Plays every open input, and every one opened later, through this engine. With a clock, each note's delay is
    /// measured.
    pub fn play(&self, lines: Lines, clock: Option<Clock>, plan: Plan) -> Playing {
        let mut state = lock(&self.0.state);
        state.targets += 1;
        let number = state.targets;
        state.target = Some(Target { number, lines, clock, plan });
        state.join(true);
        Playing(self.0.clone(), number)
    }

    /// The inputs there are, and those pulled out since they began to be looked for.
    pub fn shown(&self) -> Vec<Shown> {
        let state = lock(&self.0.state);
        state.inputs.iter().map(|i| Shown { name: i.name.clone(), on: !state.off.contains(&i.name), status: i.status.clone() }).collect()
    }

    /// The keyboards that are used, in a few words, and whether something's wrong with one.
    pub fn in_words(&self) -> (String, bool) {
        if let Some(trouble) = self.trouble() {
            return (tf!("No MIDI keyboards: {}", trouble), true);
        }
        let shown: Vec<Shown> = self.shown().into_iter().filter(|s| s.on).collect();
        if shown.is_empty() {
            return (tr("No MIDI keyboard is plugged in.").to_string(), false);
        }
        let trouble = shown.iter().any(|s| matches!(s.status, Status::Trouble(_)));
        (shown.iter().map(|s| format!("{}: {}", s.name, s.status.words())).collect::<Vec<_>>().join("   "), trouble)
    }

    /// Why no inputs can be listed, if they can't.
    pub fn trouble(&self) -> Option<String> {
        lock(&self.0.state).trouble.clone()
    }

    /// Ticks or unticks one by name, whether or not it's plugged in.
    pub fn set_on(&self, name: &str, on: bool) {
        let mut state = lock(&self.0.state);
        let changed = if on { state.off.remove(name) } else { state.off.insert(name.to_string()) };
        // Its notes stop now, not when the system has got round to closing it.
        if let Some(outlet) = state.inputs.iter().find(|i| !on && i.name == name).and_then(|i| i.outlet.as_ref()) {
            lock(outlet).live = None;
        }
        drop(state);
        if changed {
            self.0.wake.notify_all();
        }
    }

    /// What a keyboard's notes and controllers are for, by its name. It stays the same one when it's plugged in again.
    pub fn routes(&self, name: &str) -> Arc<Routes> {
        lock(&self.0.state).routes(name)
    }

    /// What has arrived since the last look, and from which keyboard.
    pub fn heard(&self) -> Vec<(String, Message)> {
        self.heard_when().into_iter().map(|(name, message, _)| (name, message)).collect()
    }

    /// The same, with when each arrived.
    pub fn heard_when(&self) -> Vec<(String, Message, Instant)> {
        let began = crate::engine::live::began();
        let mut state = lock(&self.0.state);
        let mut heard = Vec::new();
        for input in &mut state.inputs {
            if let Some(receiver) = &mut input.heard {
                while let Some((message, at)) = receiver.pop().and_then(|[word, at, _]| Some((Message::unpack(word)?, at))) {
                    heard.push((input.name.clone(), message, began + Duration::from_nanos(at)));
                }
            }
        }
        // Two keyboards are looked at one after the other.
        heard.sort_by_key(|(_, _, at)| *at);
        heard
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        lock(&self.0.state).holds -= 1;
        self.0.wake.notify_all();
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        let mut state = lock(&self.0.state);
        if state.target.as_ref().is_some_and(|t| t.number == self.1) {
            state.target = None;
            state.join(false);
        }
    }
}

/// A driver that fails outright (midir has a few places where it can) mustn't stop the keyboards that work.
fn careful<T>(what: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(what)).map_err(|_| tr("It failed unexpectedly.").to_string())
}

/// The inputs' own thread, for as long as anybody wants them.
fn look_after(shared: &Shared) {
    let mut driver = match careful(|| (shared.driver)()) {
        Ok(driver) => driver,
        Err(why) => {
            let mut state = lock(&shared.state);
            (state.trouble, state.running) = (Some(why), false);
            return;
        }
    };
    let mut open: Vec<(Found, Box<dyn Any>)> = Vec::new();
    let mut broken: Option<(u32, String)> = None;
    loop {
        let found = match &broken {
            Some((times, why)) if *times >= GIVE_UP => Err(why.clone()),
            _ => careful(|| driver.list()).unwrap_or_else(|why| {
                broken = Some((broken.as_ref().map_or(1, |(times, _)| times + 1), why.clone()));
                Err(why)
            }),
        };
        let (close, wanted) = decide(&mut lock(&shared.state), found);
        // All that takes time is done with nothing locked. Closing first: one that has come back may be open still.
        let (gone, kept) = open.into_iter().partition(|(o, _)| close.contains(o));
        open = kept;
        let gone: Vec<(Found, Box<dyn Any>)> = gone;
        for (_, connection) in gone {
            let _ = careful(|| drop(connection));
        }
        for (found, name) in wanted {
            let routes = lock(&shared.state).routes(&name);
            let outlet = Arc::new(Mutex::new(Outlet { live: None, plan: Plan::Click }));
            let (sender, heard) = ring(HEARD);
            let mut listener = Listener::new(outlet.clone(), routes, sender);
            let opened = careful(|| driver.open(&found.id, Box::new(move |bytes| listener.hear(bytes)))).unwrap_or_else(|why| Err(Refused::Other(why)));
            let mut state = lock(&shared.state);
            let Some(input) = state.inputs.iter_mut().find(|i| i.name == name) else { continue };
            match opened {
                Ok(connection) => {
                    (input.status, input.outlet, input.heard) = (Status::Open, Some(outlet), Some(heard));
                    open.push((found, connection));
                }
                Err(Refused::Gone) => input.status = Status::Gone,
                Err(Refused::InUse) => input.status = Status::Trouble(tr("Another program seems to be using it. When that lets it go, Limoniter takes it up.").to_string()),
                Err(Refused::Other(why)) => input.status = Status::Trouble(crate::i18n::tf!("It wouldn't open ({why}).")),
            }
            state.join(false);
        }
        let state = lock(&shared.state);
        if state.holds == 0 {
            drop(state);
            for (_, connection) in open.drain(..) {
                let _ = careful(|| drop(connection));
            }
            let mut state = lock(&shared.state);
            state.inputs.clear();
            if state.holds == 0 {
                state.running = false;
                return;
            }
            continue;
        }
        let (mut state, _) = shared.wake.wait_timeout(state, shared.every).unwrap_or_else(PoisonError::into_inner);
        // One that couldn't be joined to the engine for want of a free line gets another try.
        state.join(false);
    }
}

/// Puts the list right after a look at what's plugged in: which open ones are to be closed, and which to be opened,
/// with their names.
fn decide(state: &mut State, found: Result<Vec<Found>, String>) -> (Vec<Found>, Vec<(Found, String)>) {
    let found = match found {
        Ok(found) => {
            state.trouble = None;
            found
        }
        Err(why) => {
            state.trouble = Some(why);
            Vec::new()
        }
    };
    let is = |input: &Input, f: &Found| input.id == f.id && input.given == f.name && input.status != Status::Gone;
    let mut close = Vec::new();
    let off = state.off.clone();
    for input in &mut state.inputs {
        let (here, off) = (found.iter().any(|f| is(input, f)), off.contains(&input.name));
        if input.outlet.is_some() && (!here || off) {
            close.push(Found { id: input.id.clone(), name: input.given.clone() });
            if let Some(outlet) = input.outlet.take() {
                // Lets go of what it was holding.
                lock(&outlet).live = None;
            }
            // What it sent before that is still there to be heard.
        }
        input.status = match &input.status {
            _ if !here => Status::Gone,
            _ if off => Status::Off,
            Status::Off => Status::Opening,
            same => same.clone(),
        };
    }
    for f in &found {
        if state.inputs.iter().any(|i| is(i, f)) {
            continue;
        }
        // Two keyboards of one kind have one name: the second gets a number. One that has come back gets its own.
        let name = (1..).map(|n| if n == 1 { f.name.clone() } else { format!("{} ({n})", f.name) }).find(|name| !state.inputs.iter().any(|i| i.name == *name && i.status != Status::Gone)).unwrap_or_default();
        let status = if off.contains(&name) { Status::Off } else { Status::Opening };
        let input = Input { id: f.id.clone(), given: f.name.clone(), status, outlet: None, heard: None, name };
        match state.inputs.iter_mut().find(|i| i.name == input.name) {
            Some(back) => *back = input,
            None => state.inputs.push(input),
        }
    }
    let wanted = state.inputs.iter().filter(|i| matches!(i.status, Status::Opening | Status::Trouble(_))).map(|i| (Found { id: i.id.clone(), name: i.given.clone() }, i.name.clone())).collect();
    (close, wanted)
}

#[cfg(test)]
mod tests;
