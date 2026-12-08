//! The Spectrum Next as a remote drive: the `.sync5` dot command's listen mode, and files the Next sends here.
//!
//! The protocol is Julien Clauzel's, from his ZX-Next-Unite (MIT, github.com/jclauzel/ZX-Next-Unite, its
//! nextsync5.py), which extends Jari Komppa's NextSync (Unlicense, github.com/Threetwosevensixseven/specnext). It's
//! written out again here in Rust from reading how they describe and use it.
//!
//! In listen mode the Next connects to this computer, sends `Listen`, and is answered `Listening`. It then sends
//! `Poll` over and over, and each poll is answered with one command, or `I` (idle) when there's none. A command's
//! answer comes back as framed blocks (a big-endian length of payload plus 5, the payload, two checksums and a
//! packet number), each acknowledged with `Ok`. Putting a file is the other way round: the Next pulls the bytes
//! with `Get`, a packet at a time.
//!
//! Nothing here knows about the window. The window (or a background job) hands the `Hub` a `Command` and gets a
//! `Slot` to look at, or waits on it from a thread of its own; the session, running on the server's thread, answers
//! polls from the hub's queue.

use crate::deploy::next_packet;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const MAX_PAYLOAD: usize = 1024;
/// How long the Next may go without polling or sending, before it's taken to have gone.
const IDLE_LIMIT: Duration = Duration::from_secs(20);
/// How long a command's answer may be silent. Most answer at once.
const ANSWER_LIMIT: Duration = Duration::from_secs(20);
/// For those that make the Next read a whole file or folder before it says anything.
const LONG_ANSWER_LIMIT: Duration = Duration::from_secs(180);
const TICK: Duration = Duration::from_millis(250);
/// A put's path has to leave room for the NUL and eight digits of size in the Next's 254 bytes.
const PUT_SIZE_MAX_PATH: usize = 254 - 9;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---------- What can be asked, and what comes back ----------

/// A file or folder in a listing from the Next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub folder: bool,
    pub size: u32,
    pub name: String,
}

// Copy, Size, Free and Crc are answered and tested; the window has no button for them yet.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// What's in a folder.
    List(String),
    /// A file's bytes (a folder's, file by file).
    Fetch(String),
    /// Writes a file; the Next pulls the bytes. It is read back by CRC-32 where the Next can.
    Put { path: String, data: Arc<Vec<u8>> },
    MakeFolder(String),
    RemoveFolder(String),
    Remove(String),
    Rename { from: String, to: String },
    /// Copies a file or folder on the Next itself.
    Copy { from: String, to: String },
    /// The size of a file or folder tree.
    Size(String),
    /// Which drives are there.
    Drives,
    /// Free space on a drive (a letter), or the current one when empty.
    Free(String),
    Crc(String),
    /// Ends the session, and leaves `.sync5`.
    Quit,
}

/// What a put's read-back said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// The Next's copy has the CRC-32 of what was sent.
    Matches(u32),
    /// It differs: the Next's, then ours.
    Differs(u32, u32),
    /// The Next couldn't be asked, with why.
    Unchecked(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Items(Vec<Item>),
    Files(Vec<(String, Vec<u8>)>),
    Done,
    Put(Check),
    Drives { current: char, letters: String },
    Free(u64),
    Size { files: u32, folders: u32, bytes: u64 },
    Crc(u32),
    Copied(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextError {
    /// The Next's OS protection refused it.
    Protected,
    /// The Next said no, or the thing isn't there.
    Failed(String),
    /// The Next's `.sync5` is too old to know this.
    Unsupported(String),
    /// The Next went away, or isn't listening.
    Lost(String),
}

impl NextError {
    /// In plain words.
    pub fn describe(&self) -> String {
        match self {
            NextError::Protected => crate::i18n::tr("The Next's OS protection refused that. Its .sync5 settings can allow writing here, or leave the protection off.").into(),
            NextError::Failed(what) => what.clone(),
            NextError::Unsupported(what) => crate::i18n::tf!("The Next's .sync5 is too old to {what}. Update it on the Next."),
            NextError::Lost(why) => why.clone(),
        }
    }
}

impl std::fmt::Display for NextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

/// What the Next says it runs, from asking it (`Y`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Version {
    Known { kind: String, number: String },
    /// An old dot that doesn't answer.
    Unknown,
}

impl Version {
    fn parts(&self) -> Option<(String, [u32; 3])> {
        let Version::Known { kind, number } = self else {
            return None;
        };
        let numbers: Option<Vec<u32>> = number.trim().split('.').map(|part| part.parse().ok()).collect();
        Some((kind.trim().to_lowercase(), numbers?.try_into().ok()?))
    }

    /// Whether put's size (NUL and eight hex digits) may be sent: the dot from 5.9.17, or the ZX Next Remote
    /// programs from 1.13.0. Older ones would take it as part of the name.
    pub fn reads_put_size(&self) -> bool {
        match self.parts() {
            Some((kind, number)) if kind == "sync" => number >= [5, 9, 17],
            Some((kind, number)) if ["httpbridge", "n2n", "zxnt"].contains(&kind.as_str()) => number >= [1, 13, 0],
            _ => false,
        }
    }

    /// Whether `K` (CRC-32 of a file) is answered: the dot from 5.9.2, and the other listeners from theirs.
    pub fn answers_crc(&self) -> bool {
        let Some((kind, number)) = self.parts() else {
            return false;
        };
        let floor: [u32; 3] = match kind.as_str() {
            "sync" => [5, 9, 2],
            "httpbridge" | "n2n" => [1, 0, 8],
            "zxnt" => [1, 6, 0],
            "qlnextremote" | "qlnt" => [0, 1, 0],
            _ => return false,
        };
        number >= floor
    }

    pub fn describe(&self) -> String {
        match self {
            Version::Known { kind, number } => format!(".{kind} {number}"),
            Version::Unknown => crate::i18n::tr("an older .sync5").into(),
        }
    }
}

// ---------- The hub the window talks to ----------

#[derive(Default)]
struct SlotState {
    value: Option<Result<Reply, NextError>>,
    done: bool,
}

/// Where a command's answer turns up.
#[derive(Default)]
pub struct Slot {
    state: Mutex<SlotState>,
    ready: Condvar,
}

impl Slot {
    fn fill(&self, value: Result<Reply, NextError>) {
        let mut state = lock(&self.state);
        if !state.done {
            state.done = true;
            state.value = Some(value);
            self.ready.notify_all();
        }
    }

    /// The answer, once it's there; only once.
    pub fn take(&self) -> Option<Result<Reply, NextError>> {
        lock(&self.state).value.take()
    }

    /// Waits for the answer on a thread that can wait.
    pub fn wait(&self, limit: Duration) -> Result<Reply, NextError> {
        let mut state = lock(&self.state);
        let deadline = std::time::Instant::now() + limit;
        while state.value.is_none() {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Err(NextError::Lost(crate::i18n::tr("The Next took too long to answer.").into()));
            }
            state = self.ready.wait_timeout(state, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
        state.value.take().unwrap_or_else(|| Err(NextError::Lost(String::new())))
    }
}

struct Job {
    command: Command,
    slot: Arc<Slot>,
}

/// What the window is told about the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A Next is listening, at this address.
    Joined(String),
    /// It's gone, and why.
    Left(String),
}

#[derive(Default)]
struct HubState {
    listening: bool,
    address: String,
    version: Option<Version>,
    queue: VecDeque<Job>,
    events: Vec<Event>,
}

/// The queue of commands for a Next that's listening. There is one Next at a time.
#[derive(Default)]
pub struct Hub {
    state: Mutex<HubState>,
}

impl Hub {
    pub fn is_listening(&self) -> bool {
        lock(&self.state).listening
    }

    /// What the Next runs, once it's been asked.
    pub fn version(&self) -> Option<Version> {
        lock(&self.state).version.clone()
    }

    /// Puts a command in line for the next poll.
    pub fn submit(&self, command: Command) -> Result<Arc<Slot>, NextError> {
        let mut state = lock(&self.state);
        if !state.listening {
            return Err(NextError::Lost(crate::i18n::tr("The Next isn't listening. Run .sync5 on it.").into()));
        }
        let slot = Arc::new(Slot::default());
        state.queue.push_back(Job { command, slot: slot.clone() });
        Ok(slot)
    }

    /// Asks and waits, from a thread that may.
    pub fn call(&self, command: Command, limit: Duration) -> Result<Reply, NextError> {
        self.submit(command)?.wait(limit)
    }

    /// What's happened since last asked.
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut lock(&self.state).events)
    }

    fn begin(&self, address: String) {
        let mut state = lock(&self.state);
        state.listening = true;
        state.version = None;
        state.address = address.clone();
        state.events.push(Event::Joined(address));
    }

    fn end(&self, why: &str) {
        let mut state = lock(&self.state);
        state.listening = false;
        for job in state.queue.drain(..) {
            job.slot.fill(Err(NextError::Lost(why.to_string())));
        }
        state.events.push(Event::Left(why.to_string()));
    }

    fn pop(&self) -> Option<Job> {
        lock(&self.state).queue.pop_front()
    }

    fn set_version(&self, version: Version) {
        lock(&self.state).version = Some(version);
    }
}

/// The hub of the server that's running, for the remote file code, which has no window to ask.
static CURRENT: Mutex<Option<std::sync::Weak<Hub>>> = Mutex::new(None);

pub fn set_current(hub: &Arc<Hub>) {
    *lock(&CURRENT) = Some(Arc::downgrade(hub));
}

pub fn current() -> Option<Arc<Hub>> {
    lock(&CURRENT).as_ref()?.upgrade()
}

// ---------- The wire ----------

enum Block {
    Frame(Vec<u8>, u8),
    BadSum,
    /// A bare `Poll` where a block was due: an old dot that doesn't know the command.
    Poll,
}

/// Reading and writing packets, with the clock and the window's wish to stop watched.
struct Wire<'a> {
    stream: &'a mut TcpStream,
    stop: &'a AtomicBool,
    /// A poll that came instead of an answer, still to be answered.
    pending_poll: bool,
}

impl Wire<'_> {
    fn send(&mut self, payload: &[u8], number: u8) -> Result<(), String> {
        let packet = next_packet(payload, number);
        crate::deploy::wire_log("-> Next (listen)", &packet);
        self.stream.write_all(&packet).map_err(lost)
    }

    fn read_some(&mut self, buffer: &mut [u8], limit: Duration) -> Result<usize, String> {
        let mut waited = Duration::ZERO;
        loop {
            match self.stream.read(buffer) {
                Ok(0) => {
                    crate::deploy::wire_log("Next closed (listen)", &[]);
                    return Err(crate::i18n::tr("The Next closed the connection.").into());
                }
                Ok(n) => {
                    crate::deploy::wire_log("Next -> (listen)", &buffer[..n]);
                    return Ok(n);
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    waited += TICK;
                    if self.stop.load(Ordering::Relaxed) {
                        return Err(crate::i18n::tr("Limoniter stopped listening.").into());
                    }
                    if waited >= limit {
                        return Err(crate::i18n::tr("The Next stopped answering.").into());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(lost(e)),
            }
        }
    }

    fn read_exact_for(&mut self, n: usize, limit: Duration) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; n];
        let mut at = 0;
        while at < n {
            at += self.read_some(&mut out[at..], limit)?;
        }
        Ok(out)
    }

    /// One block the Next sends, checked.
    fn read_block(&mut self, limit: Duration) -> Result<Block, String> {
        let head = self.read_exact_for(2, limit)?;
        if head == b"Po" {
            self.read_exact_for(2, limit)?;
            return Ok(Block::Poll);
        }
        let total = usize::from(u16::from_be_bytes([head[0], head[1]]));
        if !(5..=4096).contains(&total) {
            return Err(crate::i18n::tr("The Next sent something Limoniter couldn't make sense of.").into());
        }
        let rest = self.read_exact_for(total - 2, limit)?;
        let (payload, tail) = rest.split_at(rest.len() - 3);
        let (mut sum0, mut sum1) = (0u8, 0u8);
        for &b in payload {
            sum0 ^= b;
            sum1 = sum1.wrapping_add(sum0);
        }
        if (sum0, sum1) != (tail[0], tail[1]) {
            return Ok(Block::BadSum);
        }
        Ok(Block::Frame(payload.to_vec(), tail[2]))
    }

    /// Takes the blocks that answer a command, acknowledging each, until `handle` says it's the last. Bad
    /// checksums are asked for again, and a repeat of the last block (our acknowledgement was lost) is
    /// acknowledged and skipped. `Ok(false)` means a bare poll came instead: the Next doesn't know the command.
    fn collect(&mut self, limit: Duration, handle: &mut dyn FnMut(&[u8]) -> bool) -> Result<bool, String> {
        let mut expected = 0u8;
        loop {
            match self.read_block(limit)? {
                Block::Poll => {
                    self.pending_poll = true;
                    return Ok(false);
                }
                Block::BadSum => self.send(b"Resend", expected)?,
                Block::Frame(_, number) if number == expected.wrapping_sub(1) => self.send(b"Ok", number)?,
                Block::Frame(_, number) if number != expected => {
                    let _ = self.send(b"Err seq", number);
                    return Err(crate::i18n::tr("The Next's packets came out of order.").into());
                }
                Block::Frame(payload, number) => {
                    let last = handle(&payload);
                    self.send(b"Ok", number)?;
                    expected = expected.wrapping_add(1);
                    if last {
                        return Ok(true);
                    }
                }
            }
        }
    }
}

fn lost(e: impl std::fmt::Display) -> String {
    crate::i18n::tf!("The connection to the Next was lost.\n\n{e}")
}

/// A refusal by the Next's OS protection: `F` and the marker.
fn protected(payload: &[u8]) -> bool {
    payload.first() == Some(&b'F') && payload.get(1..4) == Some(b"OSP")
}

/// The `F` block a Next pushes when a put fails, framed whole, or None.
fn failure_block(data: &[u8]) -> Option<bool> {
    if data.len() < 6 || data[0] != 0 {
        return None;
    }
    let total = usize::from(u16::from_be_bytes([data[0], data[1]]));
    if total < 6 || data.len() < total || data[2] != b'F' {
        return None;
    }
    Some(protected(&data[2..total - 3]))
}

// ---------- The session ----------

struct Put {
    path: String,
    data: Arc<Vec<u8>>,
    offset: usize,
    number: u8,
    served: bool,
    slot: Arc<Slot>,
}

struct Verify {
    path: String,
    ours: u32,
    slot: Arc<Slot>,
}

struct Session<'a> {
    wire: Wire<'a>,
    hub: &'a Hub,
    version: Option<Version>,
    put: Option<Put>,
    verify: Option<Verify>,
    last: Vec<u8>,
    last_number: u8,
}

enum Message {
    Poll,
    Get,
    Retry,
    Restart,
    Bye,
    /// A put failed on the Next; true if its OS protection refused it.
    Failed(bool),
    Other,
}

/// Runs a listen session on a connection that has just sent `Listen`, until the Next goes or the window stops it.
/// The reason it ended is said to the hub; commands still waiting are answered as lost.
pub fn serve(stream: &mut TcpStream, hub: &Hub, stop: &AtomicBool) {
    let address = stream.peer_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    stream.set_read_timeout(Some(TICK)).ok();
    stream.set_nodelay(true).ok();
    let mut session = Session { wire: Wire { stream, stop, pending_poll: false }, hub, version: None, put: None, verify: None, last: Vec::new(), last_number: 0 };
    let reason = match session.wire.send(b"Listening", 0) {
        Ok(()) => {
            hub.begin(address);
            session.run().err().unwrap_or_default()
        }
        Err(problem) => problem,
    };
    let why = if reason.is_empty() { crate::i18n::tr("The Next left.").to_string() } else { reason };
    crate::deploy::wire_log(&format!("session ended: {why}"), &[]);
    session.abandon(&why);
    hub.end(&why);
}

impl Session<'_> {
    fn run(&mut self) -> Result<(), String> {
        loop {
            match self.next_message()? {
                Message::Poll => {
                    if self.on_poll()? {
                        return Ok(());
                    }
                }
                Message::Get => self.on_get()?,
                Message::Retry => {
                    // As the Next's own server does for a retry, twice: the Next may have lost the first.
                    let (last, number) = (self.last.clone(), self.last_number);
                    self.wire.send(&last, number)?;
                    self.wire.send(&last, number)?;
                }
                Message::Restart => {
                    if let Some(put) = &mut self.put {
                        put.offset = 0;
                        put.number = 0;
                    }
                    self.wire.send(b"Back", 0)?;
                }
                Message::Bye => {
                    let _ = self.wire.send(b"Later", 0);
                    return Err(crate::i18n::tr("The Next said goodbye.").into());
                }
                Message::Failed(protected) => self.on_put_failed(protected)?,
                Message::Other => self.wire.send(b"I", 0)?,
            }
        }
    }

    fn next_message(&mut self) -> Result<Message, String> {
        if std::mem::take(&mut self.wire.pending_poll) {
            return Ok(Message::Poll);
        }
        let mut buffer = [0u8; 1024];
        let limit = if self.put.is_some() { LONG_ANSWER_LIMIT } else { IDLE_LIMIT };
        let n = self.wire.read_some(&mut buffer, limit)?;
        let data = &buffer[..n];
        if let Some(protected) = failure_block(data) {
            return Ok(Message::Failed(protected));
        }
        Ok(match data {
            b"Poll" => Message::Poll,
            b"Get" | b"Gee" => Message::Get,
            b"Retry" => Message::Retry,
            b"Restart" => Message::Restart,
            b"Bye" => Message::Bye,
            _ => Message::Other,
        })
    }

    /// Answers a poll. True when the session is to end.
    fn on_poll(&mut self) -> Result<bool, String> {
        // A put still going when the Next polls again was given up by the Next: an old dot that couldn't open the file.
        if let Some(put) = self.put.take() {
            if put.data.is_empty() && !put.served {
                self.put_served(put)?;
            } else {
                put.slot.fill(Err(NextError::Failed(crate::i18n::tf!("The Next didn't take {}. Its card may be full or write-protected, or the name isn't allowed.", put.path))));
            }
        }
        if self.version.is_none() {
            self.ask_version()?;
            return Ok(false);
        }
        if let Some(verify) = self.verify.take() {
            self.check_put(verify)?;
            return Ok(false);
        }
        let Some(job) = self.hub.pop() else {
            self.wire.send(b"I", 0)?;
            return Ok(false);
        };
        let quit = job.command == Command::Quit;
        match self.run_command(&job) {
            Ok(()) => {}
            Err(problem) => {
                job.slot.fill(Err(NextError::Lost(problem.clone())));
                return Err(problem);
            }
        }
        Ok(quit)
    }

    fn ask_version(&mut self) -> Result<(), String> {
        self.wire.send(b"Y", 0)?;
        let mut found: Option<(String, String)> = None;
        let answered = self.wire.collect(ANSWER_LIMIT, &mut |payload| {
            if payload.first() == Some(&b'O') && payload.len() >= 2 {
                let text = String::from_utf8_lossy(&payload[1..]).to_string();
                let (kind, number) = text.split_once('\0').unwrap_or((&text, ""));
                found = Some((kind.to_string(), number.to_string()));
            }
            true
        })?;
        let version = match found {
            Some((kind, number)) if answered => Version::Known { kind, number },
            _ => Version::Unknown,
        };
        self.hub.set_version(version.clone());
        self.version = Some(version);
        Ok(())
    }

    fn version(&self) -> Version {
        self.version.clone().unwrap_or(Version::Unknown)
    }

    fn unsupported(&self, what: &str) -> NextError {
        NextError::Unsupported(what.to_string())
    }

    fn run_command(&mut self, job: &Job) -> Result<(), String> {
        let limit = ANSWER_LIMIT;
        let result: Result<Reply, NextError> = match &job.command {
            Command::Quit => {
                self.wire.send(b"Q", 0)?;
                self.linger();
                Ok(Reply::Done)
            }
            Command::List(path) => {
                self.wire.send(&[b"L".as_slice(), if path.is_empty() { b".".as_slice() } else { path.as_bytes() }].concat(), 0)?;
                let (mut items, mut failed, mut osp) = (Vec::new(), false, false);
                let answered = self.wire.collect(limit, &mut |payload| match payload.first() {
                    Some(b'E') => true,
                    Some(b'F') => {
                        failed = true;
                        osp = protected(payload);
                        true
                    }
                    Some(b'D') => {
                        let mut at = 1;
                        while at + 6 <= payload.len() {
                            let flags = payload[at];
                            let size = u32::from_le_bytes([payload[at + 1], payload[at + 2], payload[at + 3], payload[at + 4]]);
                            let name_len = usize::from(payload[at + 5]);
                            let name = String::from_utf8_lossy(payload.get(at + 6..at + 6 + name_len).unwrap_or_default()).to_string();
                            at += 6 + name_len;
                            items.push(Item { folder: flags & 1 != 0, size, name });
                        }
                        false
                    }
                    _ => false,
                })?;
                if !answered {
                    Err(NextError::Failed(crate::i18n::tr("The Next didn't answer the listing.").into()))
                } else if osp {
                    Err(NextError::Protected)
                } else if failed {
                    Err(NextError::Failed(crate::i18n::tf!("{path} isn't a folder on the Next.")))
                } else {
                    Ok(Reply::Items(items))
                }
            }
            Command::Fetch(path) => self.fetch(path)?,
            Command::Put { path, data } => {
                let mut command = [b"P".as_slice(), path.as_bytes()].concat();
                if self.version().reads_put_size() && path.len() <= PUT_SIZE_MAX_PATH && u32::try_from(data.len()).is_ok() {
                    command.push(0);
                    command.extend_from_slice(format!("{:08X}", data.len()).as_bytes());
                }
                self.wire.send(&command, 0)?;
                self.put = Some(Put { path: path.clone(), data: data.clone(), offset: 0, number: 0, served: false, slot: job.slot.clone() });
                // Answered when the bytes have been taken, and read back.
                return Ok(());
            }
            Command::MakeFolder(path) => self.status(b'M', path.as_bytes(), "make a folder")?,
            Command::RemoveFolder(path) => self.status(b'R', path.as_bytes(), "take a folder away")?,
            Command::Remove(path) => self.status(b'X', path.as_bytes(), "delete a file")?,
            Command::Rename { from, to } => self.status(b'V', &[from.as_bytes(), b"\0", to.as_bytes()].concat(), "rename")?,
            Command::Copy { from, to } => {
                let mut files = 0u32;
                let (mut ok, mut osp) = (None, false);
                self.wire.send(&[b"C".as_slice(), from.as_bytes(), b"\0", to.as_bytes()].concat(), 0)?;
                let answered = self.wire.collect(LONG_ANSWER_LIMIT, &mut |payload| {
                    if payload.first() == Some(&b'D') {
                        files += u32::from(payload.len() > 1);
                        return false;
                    }
                    ok = Some(payload.first() == Some(&b'O'));
                    osp = protected(payload);
                    true
                })?;
                if !answered {
                    Err(self.unsupported("copy on the Next"))
                } else if osp {
                    Err(NextError::Protected)
                } else if ok == Some(true) {
                    Ok(Reply::Copied(files))
                } else {
                    Err(NextError::Failed(crate::i18n::tf!("The Next couldn't finish copying {from}. What was copied stays.")))
                }
            }
            Command::Size(path) => {
                self.wire.send(&[b"S".as_slice(), path.as_bytes()].concat(), 0)?;
                let mut found = None;
                let answered = self.wire.collect(LONG_ANSWER_LIMIT, &mut |payload| {
                    match payload.first() {
                        Some(b'D') => return false,
                        Some(b'O') if payload.len() >= 15 => {
                            let word = |at: usize| u32::from_le_bytes([payload[at], payload[at + 1], payload[at + 2], payload[at + 3]]);
                            found = Some((word(1), word(5), (u64::from(u16::from_le_bytes([payload[13], payload[14]])) << 32) | u64::from(word(9))));
                        }
                        _ => {}
                    }
                    true
                })?;
                match found {
                    Some((files, folders, bytes)) => Ok(Reply::Size { files, folders, bytes }),
                    None if answered => Err(NextError::Failed(crate::i18n::tf!("The Next couldn't measure {path}."))),
                    None => Err(self.unsupported("measure a folder")),
                }
            }
            Command::Drives => {
                self.wire.send(b"W", 0)?;
                let mut found = None;
                let answered = self.wire.collect(limit, &mut |payload| {
                    if payload.first() == Some(&b'O') && payload.len() >= 2 {
                        found = Some((char::from(payload[1]), String::from_utf8_lossy(&payload[2..]).to_string()));
                    }
                    true
                })?;
                match found {
                    Some((current, letters)) => Ok(Reply::Drives { current, letters }),
                    None if answered => Err(NextError::Failed(crate::i18n::tr("The Next didn't say which drives it has.").into())),
                    None => Err(self.unsupported("list its drives")),
                }
            }
            Command::Free(drive) => {
                let drive = drive.trim().trim_end_matches(':').to_uppercase();
                if !drive.is_empty() && !(drive.len() == 1 && ('C'..='P').contains(&drive.chars().next().unwrap_or(' '))) {
                    self.wire.send(b"I", 0)?;
                    Err(NextError::Failed(crate::i18n::tf!("{drive} isn't a drive letter from C to P.")))
                } else {
                    self.wire.send(&[b"Z".as_slice(), drive.as_bytes()].concat(), 0)?;
                    let (mut blocks, mut failed) = (None, false);
                    let answered = self.wire.collect(limit, &mut |payload| {
                        match payload.first() {
                            Some(b'F') => failed = true,
                            Some(b'O') if payload.len() >= 5 => blocks = Some(u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]])),
                            _ => {}
                        }
                        true
                    })?;
                    match blocks {
                        Some(blocks) => Ok(Reply::Free(u64::from(blocks) * 512)),
                        None if answered || failed => Err(NextError::Failed(crate::i18n::tr("The Next couldn't measure that drive.").into())),
                        None => Err(self.unsupported("tell how much room is left")),
                    }
                }
            }
            Command::Crc(path) => {
                if !self.version().answers_crc() {
                    // Every poll is answered, or the Next waits for ever.
                    self.wire.send(b"I", 0)?;
                    Err(self.unsupported("check a file by CRC-32"))
                } else {
                    self.crc_of(path)?.map(Reply::Crc)
                }
            }
        };
        job.slot.fill(result);
        Ok(())
    }

    /// A command with one status block back: `O`, or `F`.
    fn status(&mut self, op: u8, argument: &[u8], what: &str) -> Result<Result<Reply, NextError>, String> {
        self.wire.send(&[&[op], argument].concat(), 0)?;
        let (mut ok, mut osp) = (None, false);
        let answered = self.wire.collect(ANSWER_LIMIT, &mut |payload| {
            ok = Some(payload.first() == Some(&b'O'));
            osp = protected(payload);
            true
        })?;
        Ok(if !answered {
            Err(self.unsupported(what))
        } else if osp {
            Err(NextError::Protected)
        } else if ok == Some(true) {
            Ok(Reply::Done)
        } else {
            Err(NextError::Failed(crate::i18n::tf!("The Next wouldn't {what}.")))
        })
    }

    /// `K`: the CRC-32 of a file on the Next. The inner Err is why not.
    fn crc_of(&mut self, path: &str) -> Result<Result<u32, NextError>, String> {
        self.wire.send(&[b"K".as_slice(), path.as_bytes()].concat(), 0)?;
        let (mut digest, mut osp, mut failed) = (None, false, false);
        let answered = self.wire.collect(LONG_ANSWER_LIMIT, &mut |payload| {
            match payload.first() {
                Some(b'O') if payload.len() >= 9 => digest = u32::from_str_radix(&String::from_utf8_lossy(&payload[1..9]), 16).ok(),
                Some(b'F') => {
                    failed = true;
                    osp = protected(payload);
                }
                _ => {}
            }
            true
        })?;
        Ok(match digest {
            Some(digest) => Ok(digest),
            None if osp => Err(NextError::Protected),
            None if failed => Err(NextError::Failed(crate::i18n::tf!("The Next couldn't open {path} to check it."))),
            None if answered => Err(NextError::Failed(crate::i18n::tr("The Next's check of the file made no sense.").into())),
            None => Err(self.unsupported("check a file by CRC-32")),
        })
    }

    fn fetch(&mut self, path: &str) -> Result<Result<Reply, NextError>, String> {
        self.wire.send(&[b"G".as_slice(), path.as_bytes()].concat(), 0)?;
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let (mut open, mut osp, mut cut) = (false, false, false);
        let answered = self.wire.collect(LONG_ANSWER_LIMIT, &mut |payload| {
            match payload.first() {
                Some(b'F') if protected(payload) => osp = true,
                Some(b'N') => {
                    let name_len = usize::from(payload.get(5).copied().unwrap_or(0));
                    let name = String::from_utf8_lossy(payload.get(6..6 + name_len).unwrap_or_default()).to_string();
                    files.push((name, Vec::new()));
                    open = true;
                }
                Some(b'D') => {
                    if let (true, Some(file)) = (open, files.last_mut()) {
                        file.1.extend_from_slice(&payload[1..]);
                    }
                }
                Some(b'E') => open = false,
                Some(b'B') => {
                    // The stream ended with a file open, or the person pressed BREAK on the Next.
                    cut = open || payload.get(1..4) == Some(b"BRK");
                    return true;
                }
                _ => {}
            }
            false
        })?;
        Ok(if osp {
            Err(NextError::Protected)
        } else if !answered {
            Err(NextError::Failed(crate::i18n::tr("The Next didn't answer.").into()))
        } else if cut {
            Err(NextError::Failed(crate::i18n::tf!("{path} was cut short on the Next.")))
        } else if files.is_empty() {
            Err(NextError::Failed(crate::i18n::tf!("{path} isn't on the Next.")))
        } else {
            Ok(Reply::Files(files))
        })
    }

    /// After `Q`: drains until the Next closes, answering a goodbye so its close isn't held up.
    fn linger(&mut self) {
        let mut buffer = [0u8; 256];
        for _ in 0..8 {
            match self.wire.read_some(&mut buffer, Duration::from_secs(1)) {
                Ok(n) if buffer[..n].windows(3).any(|w| w == b"Bye") => {
                    let _ = self.wire.send(b"Later", 0);
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }

    /// The Next asks for the next packet of the file being put.
    fn on_get(&mut self) -> Result<(), String> {
        let Some(mut put) = self.put.take() else {
            return self.wire.send(b"I", 0);
        };
        let end = (put.offset + MAX_PAYLOAD).min(put.data.len());
        self.last = put.data[put.offset..end].to_vec();
        self.last_number = put.number;
        put.offset = end;
        put.number = put.number.wrapping_add(1);
        put.served = true;
        let (payload, number) = (self.last.clone(), self.last_number);
        if let Err(problem) = self.wire.send(&payload, number) {
            put.slot.fill(Err(NextError::Lost(problem.clone())));
            return Err(problem);
        }
        if put.offset >= put.data.len() {
            self.put_served(put)
        } else {
            self.put = Some(put);
            Ok(())
        }
    }

    /// Every byte of a put has gone: read it back if the Next can, else done unchecked.
    fn put_served(&mut self, put: Put) -> Result<(), String> {
        if self.version().answers_crc() {
            self.verify = Some(Verify { path: put.path, ours: crate::binary_tools::crc32(&put.data), slot: put.slot });
        } else {
            let why = match self.version() {
                Version::Known { .. } => crate::i18n::tr("this .sync5 is older than 5.9.2, which can check a file").to_string(),
                Version::Unknown => crate::i18n::tr("this .sync5 is too old to be asked").to_string(),
            };
            put.slot.fill(Ok(Reply::Put(Check::Unchecked(why))));
        }
        Ok(())
    }

    fn check_put(&mut self, verify: Verify) -> Result<(), String> {
        match self.crc_of(&verify.path) {
            Ok(Ok(theirs)) => verify.slot.fill(Ok(Reply::Put(if theirs == verify.ours { Check::Matches(theirs) } else { Check::Differs(theirs, verify.ours) }))),
            Ok(Err(NextError::Protected)) => verify.slot.fill(Ok(Reply::Put(Check::Unchecked(crate::i18n::tr("the Next's OS protection wouldn't let it be read back").into())))),
            Ok(Err(e)) => verify.slot.fill(Ok(Reply::Put(Check::Unchecked(e.describe())))),
            Err(problem) => {
                verify.slot.fill(Err(NextError::Lost(problem.clone())));
                return Err(problem);
            }
        }
        Ok(())
    }

    /// The Next said a put failed.
    fn on_put_failed(&mut self, protected: bool) -> Result<(), String> {
        self.wire.send(b"Ok", 0)?;
        if let Some(put) = self.put.take() {
            put.slot.fill(Err(if protected { NextError::Protected } else { NextError::Failed(crate::i18n::tf!("The Next couldn't write {}.", put.path)) }));
        }
        Ok(())
    }

    /// The session's over: whatever's still waiting for an answer gets one.
    fn abandon(&mut self, why: &str) {
        if let Some(put) = self.put.take() {
            put.slot.fill(Err(NextError::Lost(why.to_string())));
        }
        if let Some(verify) = self.verify.take() {
            verify.slot.fill(Err(NextError::Lost(why.to_string())));
        }
    }
}

// ---------- Files the Next sends here (`.sync -send`, `.sync5 -send`) ----------

/// Makes a name the Next gave safe to use under `folder`: its parts only, with no way up or out.
fn safe_path(folder: &Path, name: &str) -> PathBuf {
    let mut path = folder.to_path_buf();
    let mut any = false;
    for part in name.split(['/', '\\']) {
        let part = part.trim();
        // A drive such as C: is no folder to make.
        if part.is_empty() || part == "." || part == ".." || (part.len() == 2 && part.ends_with(':')) {
            continue;
        }
        path.push(part.replace([':', '*', '?', '"', '<', '>', '|'], "_"));
        any = true;
    }
    if !any {
        path.push("from-the-next");
    }
    path
}

/// A name that isn't taken: `file.bas`, then `file (2).bas`.
fn unused(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ending = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}){ending}")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(path)
}

/// Takes the files the Next sends, after it has said `Send`, into `folder`, never over a file that's there. The
/// files made are returned, and also when the Next goes half way (with why).
pub fn receive(stream: &mut TcpStream, folder: &Path, stop: &AtomicBool, made: &mut Vec<PathBuf>) -> Result<(), String> {
    stream.set_read_timeout(Some(TICK)).ok();
    let mut wire = Wire { stream, stop, pending_poll: false };
    wire.send(b"Send", 0)?;
    let mut expected = 0u8;
    let mut current: Option<(std::fs::File, PathBuf)> = None;
    loop {
        match wire.read_block(IDLE_LIMIT)? {
            Block::Poll => return Err(crate::i18n::tr("The Next sent something Limoniter couldn't make sense of.").into()),
            Block::BadSum => wire.send(b"Resend", expected)?,
            Block::Frame(_, number) if number == expected.wrapping_sub(1) => wire.send(b"Ok", number)?,
            Block::Frame(_, number) if number != expected => {
                let _ = wire.send(b"Err seq", number);
                return Err(crate::i18n::tr("The Next's packets came out of order.").into());
            }
            Block::Frame(payload, number) => {
                match payload.first() {
                    Some(b'N') => {
                        let name_len = usize::from(payload.get(5).copied().unwrap_or(0));
                        let name = String::from_utf8_lossy(payload.get(6..6 + name_len).unwrap_or_default()).to_string();
                        let path = unused(safe_path(folder, &name));
                        let opened = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::File::create(&path));
                        match opened {
                            Ok(file) => current = Some((file, path)),
                            Err(e) => {
                                let _ = wire.send(b"Err open", number);
                                return Err(crate::i18n::tf!("Couldn't make {name} here.\n\n{e}"));
                            }
                        }
                    }
                    Some(b'D') => {
                        if let Some((file, _)) = &mut current
                            && let Err(e) = file.write_all(&payload[1..])
                        {
                            let _ = wire.send(b"Err write", number);
                            return Err(crate::i18n::tf!("Couldn't write what the Next sent.\n\n{e}"));
                        }
                    }
                    Some(b'E') => {
                        if let Some((_, path)) = current.take() {
                            made.push(path);
                        }
                    }
                    Some(b'B') => {
                        wire.send(b"Ok", number)?;
                        // The goodbye may be sent again if our answer was lost: answer that too, briefly.
                        while let Ok(Block::Frame(payload, again)) = wire.read_block(Duration::from_secs(1)) {
                            if payload.first() != Some(&b'B') {
                                break;
                            }
                            let _ = wire.send(b"Ok", again);
                        }
                        return Ok(());
                    }
                    _ => {
                        let _ = wire.send(b"Err op", number);
                        return Err(crate::i18n::tr("The Next sent something Limoniter couldn't make sense of.").into());
                    }
                }
                wire.send(b"Ok", number)?;
                expected = expected.wrapping_add(1);
            }
        }
    }
}

// ---------- The Next's card as a remote folder ----------

/// A path as the remote file code writes it (/C:/dot) and the Next reads it (C:/dot). The top is "/", which
/// holds the drives.
pub fn next_form(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let bare = path.trim_start_matches('/');
    if bare.is_empty() {
        return "/".into();
    }
    if bare.len() >= 2 && bare.as_bytes()[1] == b':' {
        return if bare.len() == 2 { format!("{bare}/") } else { bare.to_string() };
    }
    path
}

/// The remote file code's side: the same jobs as an SFTP connection has, answered by the Next.
pub struct Remote {
    pub hub: Arc<Hub>,
}

const CALL_LIMIT: Duration = Duration::from_secs(240);

impl Remote {
    fn call(&self, command: Command) -> Result<Reply, String> {
        self.hub.call(command, CALL_LIMIT).map_err(|e| e.describe())
    }

    pub fn list(&self, folder: &str) -> Result<Vec<crate::remote::Entry>, String> {
        let folder = next_form(folder);
        let mut entries: Vec<crate::remote::Entry> = if folder == "/" {
            match self.call(Command::Drives)? {
                Reply::Drives { letters, .. } => letters.chars().filter(char::is_ascii_alphabetic).map(|letter| crate::remote::Entry { name: format!("{}:", letter.to_ascii_uppercase()), folder: true, size: 0, modified: 0 }).collect(),
                _ => Vec::new(),
            }
        } else {
            match self.call(Command::List(folder))? {
                Reply::Items(items) => items.into_iter().map(|item| crate::remote::Entry { name: item.name, folder: item.folder, size: u64::from(item.size), modified: 0 }).collect(),
                _ => Vec::new(),
            }
        };
        entries.retain(|entry| entry.name != "." && entry.name != "..");
        entries.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(entries)
    }

    /// Whether something is at a path: if so, whether it's a folder, and its size.
    pub fn look(&self, remote: &str) -> Result<Option<(bool, crate::remote::Stamp)>, String> {
        let trimmed = remote.trim_end_matches('/');
        if trimmed.is_empty() || (trimmed.len() == 3 && trimmed.ends_with(':')) {
            return Ok(Some((true, crate::remote::Stamp::default())));
        }
        let (folder, name) = trimmed.rsplit_once('/').unwrap_or(("/", trimmed));
        let entries = match self.list(if folder.is_empty() { "/" } else { folder }) {
            Ok(entries) => entries,
            // A folder that isn't there has nothing in it.
            Err(_) => return Ok(None),
        };
        Ok(entries.iter().find(|entry| entry.name.eq_ignore_ascii_case(name)).map(|entry| (entry.folder, crate::remote::Stamp { size: entry.size, modified: 0 })))
    }

    pub fn home(&self) -> String {
        "/".into()
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        self.call(Command::Rename { from: next_form(from), to: next_form(to) }).map(drop)
    }

    pub fn make_folder(&self, remote: &str) -> Result<(), String> {
        self.call(Command::MakeFolder(next_form(remote))).map(drop)
    }

    pub fn remove_file(&self, remote: &str) -> Result<(), String> {
        self.call(Command::Remove(next_form(remote))).map(drop)
    }

    pub fn remove_folder(&self, remote: &str) -> Result<(), String> {
        self.call(Command::RemoveFolder(next_form(remote))).map(drop)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn copy(&self, from: &str, to: &str) -> Result<u32, String> {
        match self.call(Command::Copy { from: next_form(from), to: next_form(to) })? {
            Reply::Copied(files) => Ok(files),
            _ => Ok(0),
        }
    }

    pub fn download(&self, remote: &str, local: &Path) -> Result<crate::remote::Stamp, String> {
        if let Some((true, _)) = self.look(remote)? {
            return Err(crate::i18n::tf!("{remote} is a folder."));
        }
        let Reply::Files(files) = self.call(Command::Fetch(next_form(remote)))? else {
            return Err(crate::i18n::tf!("{remote} didn't come."));
        };
        let Some((_, data)) = files.into_iter().next() else {
            return Err(crate::i18n::tf!("{remote} didn't come."));
        };
        if let Some(folder) = local.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(local, &data).map_err(|e| e.to_string())?;
        Ok(crate::remote::Stamp { size: data.len() as u64, modified: 0 })
    }

    /// Writes a local file to the Next and has it checked. A different copy on the Next is reported.
    pub fn upload(&self, local: &Path, remote: &str, expected: Option<crate::remote::Stamp>, force: bool) -> Result<crate::remote::Stamp, crate::remote::UploadError> {
        use crate::remote::UploadError;
        let failed = UploadError::Failed;
        if !force
            && let (Some(expected), Ok(Some((false, now)))) = (expected, self.look(remote))
            && now.size != expected.size
        {
            return Err(UploadError::ChangedOnServer);
        }
        let data = Arc::new(std::fs::read(local).map_err(|e| failed(e.to_string()))?);
        let size = data.len() as u64;
        match self.call(Command::Put { path: next_form(remote), data }).map_err(failed)? {
            Reply::Put(Check::Differs(theirs, ours)) => Err(failed(crate::i18n::tf!("The copy on the Next isn't what was sent: its CRC-32 is {theirs:08X}, and what was sent has {ours:08X}. Save again to send it once more."))),
            _ => Ok(crate::remote::Stamp { size, modified: 0 }),
        }
    }
}

#[cfg(test)]
#[path = "next_listen_tests.rs"]
pub(crate) mod tests;
