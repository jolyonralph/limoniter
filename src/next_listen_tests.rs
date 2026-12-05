use super::*;
use crate::deploy::NextSync;
use std::collections::{BTreeMap, BTreeSet};

// ---------- A fake Next, over a socket on this computer ----------

pub(crate) fn read_frame(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).ok()?;
    let mut rest = vec![0u8; usize::from(u16::from_be_bytes(head)) - 2];
    stream.read_exact(&mut rest).ok()?;
    let payload = rest[..rest.len() - 3].to_vec();
    let (mut sum0, mut sum1) = (0u8, 0u8);
    for &b in &payload {
        sum0 ^= b;
        sum1 = sum1.wrapping_add(sum0);
    }
    assert_eq!(&rest[rest.len() - 3..rest.len() - 1], &[sum0, sum1], "the PC's checksums");
    Some(payload)
}

/// The Next pushes a block and the PC acknowledges it.
fn push_block(stream: &mut TcpStream, payload: &[u8], number: u8) -> Option<()> {
    stream.write_all(&next_packet(payload, number)).ok()?;
    (read_frame(stream)? == b"Ok").then_some(())
}

fn push_blocks(stream: &mut TcpStream, payloads: &[Vec<u8>]) -> Option<()> {
    for (i, payload) in payloads.iter().enumerate() {
        push_block(stream, payload, i as u8)?;
    }
    Some(())
}

/// What the fake card holds: files and folders by path as the Next writes them (C:/dot/hello).
#[derive(Default)]
pub(crate) struct Card {
    pub files: BTreeMap<String, Vec<u8>>,
    pub folders: BTreeSet<String>,
    /// Every command seen, for checking what was sent.
    pub seen: Vec<Vec<u8>>,
}

#[derive(Clone)]
pub(crate) struct Fake {
    /// What `Y` says, or None for a dot too old to answer (and to know the newer commands).
    pub version: Option<(&'static str, &'static str)>,
    /// Refuse every write, as the Next's OS protection does.
    pub protect: bool,
    /// Store puts with a byte wrong.
    pub corrupt: bool,
    /// Drop the connection at this command, without an answer.
    pub vanish_at: Option<u8>,
    pub card: Arc<Mutex<Card>>,
}

impl Fake {
    pub fn new(version: Option<(&'static str, &'static str)>) -> Self {
        let mut card = Card::default();
        card.folders.extend(["C:/".to_string(), "C:/dot".to_string(), "C:/games".to_string()]);
        card.files.insert("C:/dot/hello.bas".into(), b"10 PRINT \"HI\"\n".to_vec());
        card.files.insert("C:/games/big.bin".into(), (0..3000u32).map(|i| (i % 251) as u8).collect());
        Fake { version, protect: false, corrupt: false, vanish_at: None, card: Arc::new(Mutex::new(card)) }
    }

    /// Connects and plays the Next's side of `.sync5` in listen mode until `stop` is set or the PC ends it.
    pub fn connect(self, port: u16, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            stream.write_all(b"Listen").unwrap();
            assert_eq!(read_frame(&mut stream).unwrap(), b"Listening");
            while !stop.load(Ordering::Relaxed) {
                if stream.write_all(b"Poll").is_err() {
                    return;
                }
                let Some(command) = read_frame(&mut stream) else {
                    return;
                };
                if command == b"I" {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                lock(&self.card).seen.push(command.clone());
                if self.vanish_at == Some(command[0]) {
                    return;
                }
                match self.answer(&mut stream, &command) {
                    Some(true) => {}
                    Some(false) => return,
                    None => return,
                }
            }
        })
    }

    /// Answers one command. Some(false) ends the session.
    fn answer(&self, stream: &mut TcpStream, command: &[u8]) -> Option<bool> {
        let (op, argument) = (command[0], &command[1..]);
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).to_string();
        let old = self.version.is_none();
        // What an old dot doesn't know, it ignores: it just polls again.
        if old && b"YWZCSKU".contains(&op) {
            return Some(true);
        }
        let status = |stream: &mut TcpStream, ok: bool, osp: bool| {
            let payload: Vec<u8> = if ok { b"O".to_vec() } else if osp { b"FOSP".to_vec() } else { b"F".to_vec() };
            push_blocks(stream, &[payload])
        };
        let mut card = lock(&self.card);
        match op {
            b'Y' => {
                let (kind, number) = self.version?;
                push_blocks(stream, &[[b"O".as_slice(), kind.as_bytes(), b"\0", number.as_bytes()].concat()])?;
            }
            b'Q' => return Some(false),
            b'W' => push_blocks(stream, &[b"OCCDM".to_vec()])?,
            b'Z' => push_blocks(stream, &[[b"O".as_slice(), &2048u32.to_le_bytes()].concat()])?,
            b'L' => {
                let folder = text(argument);
                let folder = folder.trim_end_matches('/').to_string();
                let folder = if folder.len() == 2 { format!("{folder}/") } else { folder };
                if self.protect && folder.contains("secret") {
                    return push_blocks(stream, &[b"FOSP".to_vec()]).map(|()| true);
                }
                if !card.folders.contains(&folder) {
                    return push_blocks(stream, &[b"F".to_vec()]).map(|()| true);
                }
                let prefix = if folder.ends_with('/') { folder.clone() } else { format!("{folder}/") };
                let mut packed = b"D".to_vec();
                for (path, data) in &card.files {
                    if let Some(name) = path.strip_prefix(&prefix).filter(|n| !n.contains('/')) {
                        packed.extend_from_slice(&[0]);
                        packed.extend_from_slice(&(data.len() as u32).to_le_bytes());
                        packed.extend_from_slice(&[name.len() as u8]);
                        packed.extend_from_slice(name.as_bytes());
                    }
                }
                for path in &card.folders {
                    if let Some(name) = path.strip_prefix(&prefix).filter(|n| !n.is_empty() && !n.contains('/')) {
                        packed.extend_from_slice(&[1, 0, 0, 0, 0, name.len() as u8]);
                        packed.extend_from_slice(name.as_bytes());
                    }
                }
                push_blocks(stream, &[packed, b"E".to_vec()])?;
            }
            b'G' => {
                let path = text(argument);
                let mut blocks = Vec::new();
                if let Some(data) = card.files.get(&path) {
                    let mut header = b"N".to_vec();
                    header.extend_from_slice(&(data.len() as u32).to_be_bytes());
                    header.push(path.len() as u8);
                    header.extend_from_slice(path.as_bytes());
                    blocks.push(header);
                    for chunk in data.chunks(1000) {
                        blocks.push([b"D".as_slice(), chunk].concat());
                    }
                    blocks.push(b"E".to_vec());
                }
                blocks.push(b"B".to_vec());
                push_blocks(stream, &blocks)?;
            }
            b'P' => {
                let (path, size) = match argument.iter().position(|&b| b == 0) {
                    Some(at) => (text(&argument[..at]), usize::from_str_radix(&text(&argument[at + 1..]), 16).ok()),
                    None => (text(argument), None),
                };
                if self.protect {
                    push_block(stream, b"FOSP", 0)?;
                    return Some(true);
                }
                let mut data = Vec::new();
                loop {
                    stream.write_all(b"Get").ok()?;
                    let chunk = read_frame(stream)?;
                    data.extend_from_slice(&chunk);
                    if size.map_or(chunk.len() < MAX_PAYLOAD, |size| data.len() >= size) {
                        break;
                    }
                }
                if self.corrupt && !data.is_empty() {
                    data[0] ^= 1;
                }
                card.files.insert(path, data);
            }
            b'M' => {
                let ok = !self.protect;
                if ok {
                    card.folders.insert(text(argument).trim_end_matches('/').to_string());
                }
                status(stream, ok, self.protect)?;
            }
            b'R' => {
                let ok = !self.protect && card.folders.remove(text(argument).trim_end_matches('/'));
                status(stream, ok, self.protect)?;
            }
            b'X' => {
                let ok = !self.protect && card.files.remove(&text(argument)).is_some();
                status(stream, ok, self.protect)?;
            }
            b'V' => {
                let parts: Vec<String> = argument.split(|&b| b == 0).map(text).collect();
                let ok = !self.protect && card.files.contains_key(&parts[0]) && {
                    let data = card.files.remove(&parts[0]).unwrap_or_default();
                    card.files.insert(parts[1].clone(), data);
                    true
                };
                status(stream, ok, self.protect)?;
            }
            b'C' => {
                let parts: Vec<String> = argument.split(|&b| b == 0).map(text).collect();
                if self.protect {
                    push_blocks(stream, &[b"FOSP".to_vec()])?;
                } else if let Some(data) = card.files.get(&parts[0]).cloned() {
                    card.files.insert(parts[1].clone(), data);
                    push_blocks(stream, &[[b"D".as_slice(), parts[0].as_bytes()].concat(), b"D".to_vec(), b"O".to_vec()])?;
                } else {
                    push_blocks(stream, &[b"F".to_vec()])?;
                }
            }
            b'S' => {
                let prefix = text(argument);
                let sizes: Vec<usize> = card.files.iter().filter(|(path, _)| path.starts_with(&prefix)).map(|(_, data)| data.len()).collect();
                let total = sizes.iter().sum::<usize>() as u64;
                let mut answer = b"O".to_vec();
                answer.extend_from_slice(&(sizes.len() as u32).to_le_bytes());
                answer.extend_from_slice(&1u32.to_le_bytes());
                answer.extend_from_slice(&((total & 0xFFFF_FFFF) as u32).to_le_bytes());
                answer.extend_from_slice(&((total >> 32) as u16).to_le_bytes());
                push_blocks(stream, &[b"D".to_vec(), answer])?;
            }
            b'K' => match card.files.get(&text(argument)) {
                Some(data) => push_blocks(stream, &[format!("O{:08X}", crate::binary_tools::crc32(data)).into_bytes()])?,
                None => push_blocks(stream, &[b"F".to_vec()])?,
            },
            _ => {}
        }
        Some(true)
    }
}

/// A server with a Next of the kind given listening to it.
pub(crate) fn listening(fake: &Fake) -> (NextSync, Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let server = NextSync::start(0).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let handle = fake.clone().connect(server.port, stop.clone());
    let hub = server.hub();
    let began = std::time::Instant::now();
    while !hub.is_listening() {
        assert!(began.elapsed() < Duration::from_secs(10), "the Next never came");
        std::thread::sleep(Duration::from_millis(5));
    }
    (server, stop, handle)
}

const LIMIT: Duration = Duration::from_secs(10);

fn new_dot() -> Fake {
    Fake::new(Some(("sync", "5.9.17")))
}

// ---------- The tests ----------

#[test]
fn crc_32_is_the_one_the_next_means() {
    // IEEE, as zlib's.
    assert_eq!(crate::binary_tools::crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn what_a_dot_can_do_follows_its_version() {
    let sync = |number: &str| Version::Known { kind: "sync".into(), number: number.into() };
    assert!(sync("5.9.17").reads_put_size() && sync("5.10.0").reads_put_size());
    assert!(!sync("5.9.16").reads_put_size() && !sync("5.9").reads_put_size() && !Version::Unknown.reads_put_size());
    assert!(sync("5.9.2").answers_crc() && !sync("5.9.1").answers_crc() && !Version::Unknown.answers_crc());
    let remote = Version::Known { kind: "httpbridge".into(), number: "1.13.0".into() };
    assert!(remote.reads_put_size() && remote.answers_crc());
    assert!(!Version::Known { kind: "other".into(), number: "9.9.9".into() }.answers_crc());
}

#[test]
fn paths_are_written_as_the_next_reads_them() {
    assert_eq!(next_form("/"), "/");
    assert_eq!(next_form("/C:"), "C:/");
    assert_eq!(next_form("/C:/dot/x.bas"), "C:/dot/x.bas");
    assert_eq!(next_form("/dot"), "/dot");
    let folder = Path::new("/inbox");
    assert_eq!(safe_path(folder, "C:/dot/x.bas"), Path::new("/inbox/dot/x.bas"));
    assert_eq!(safe_path(folder, "../../etc/passwd"), Path::new("/inbox/etc/passwd"));
    assert_eq!(safe_path(folder, "..\\..\\x?.bas"), Path::new("/inbox/x_.bas"));
    assert_eq!(safe_path(folder, "/"), Path::new("/inbox/from-the-next"));
}

#[test]
fn the_nexts_card_is_browsed_read_and_changed_like_a_remote_folder() {
    let fake = new_dot();
    let (server, stop, handle) = listening(&fake);
    let remote = Remote { hub: server.hub() };
    // The drives are the top, then folders, with sizes.
    let top = remote.list("/").unwrap();
    assert_eq!(top.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["C:", "D:", "M:"]);
    assert!(top.iter().all(|e| e.folder));
    let root = remote.list("/C:").unwrap();
    assert_eq!(root.iter().map(|e| (e.name.as_str(), e.folder)).collect::<Vec<_>>(), [("dot", true), ("games", true)]);
    let dot = remote.list("/C:/dot").unwrap();
    assert_eq!((dot[0].name.as_str(), dot[0].folder, dot[0].size), ("hello.bas", false, 14));
    assert!(remote.list("/C:/nowhere").unwrap_err().contains("isn't a folder"));
    assert_eq!(remote.look("/C:/dot/hello.bas").unwrap().map(|(folder, stamp)| (folder, stamp.size)), Some((false, 14)));
    assert_eq!(remote.look("/C:/dot").unwrap().map(|(folder, _)| folder), Some(true));
    assert_eq!(remote.look("/C:/dot/none").unwrap(), None);
    // Opened: a file of several packets comes whole.
    let dir = std::env::temp_dir().join(format!("limoniter-nextlisten-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let stamp = remote.download("/C:/games/big.bin", &dir.join("big.bin")).unwrap();
    assert_eq!(stamp.size, 3000);
    assert_eq!(std::fs::read(dir.join("big.bin")).unwrap(), lock(&fake.card).files["C:/games/big.bin"]);
    assert!(remote.download("/C:/games", &dir.join("games")).unwrap_err().contains("is a folder"));
    // Edited and saved back: put, then read back by CRC-32.
    let edited: Vec<u8> = (0..2500u32).map(|i| (i % 7) as u8).collect();
    std::fs::write(dir.join("hello.bas"), &edited).unwrap();
    let sent = remote.upload(&dir.join("hello.bas"), "/C:/dot/hello.bas", Some(crate::remote::Stamp { size: 14, modified: 0 }), false).unwrap();
    assert_eq!(sent.size, 2500);
    assert_eq!(lock(&fake.card).files["C:/dot/hello.bas"], edited);
    assert!(lock(&fake.card).seen.iter().any(|c| c == b"PC:/dot/hello.bas\x00000009C4"), "the size goes to a dot that reads it");
    assert!(lock(&fake.card).seen.iter().any(|c| c == b"KC:/dot/hello.bas"));
    // Saved over by someone else meanwhile (its size is not what it was): refused unless forced.
    assert_eq!(remote.upload(&dir.join("hello.bas"), "/C:/dot/hello.bas", Some(crate::remote::Stamp { size: 14, modified: 0 }), false).unwrap_err(), crate::remote::UploadError::ChangedOnServer);
    remote.upload(&dir.join("hello.bas"), "/C:/dot/hello.bas", Some(crate::remote::Stamp { size: 14, modified: 0 }), true).unwrap();
    // Folders, names, copies, deletes.
    remote.make_folder("/C:/work").unwrap();
    assert!(lock(&fake.card).folders.contains("C:/work"));
    remote.rename("/C:/dot/hello.bas", "/C:/work/hi.bas").unwrap();
    assert_eq!(remote.copy("/C:/work/hi.bas", "/C:/work/copy.bas").unwrap(), 1);
    remote.remove_file("/C:/work/hi.bas").unwrap();
    remote.remove_file("/C:/work/copy.bas").unwrap();
    assert!(remote.remove_file("/C:/work/copy.bas").unwrap_err().contains("wouldn't"));
    remote.remove_folder("/C:/work").unwrap();
    assert!(!lock(&fake.card).folders.contains("C:/work"));
    // The rest of what the hub asks.
    let hub = server.hub();
    assert_eq!(hub.call(Command::Free("C:".into()), LIMIT), Ok(Reply::Free(2048 * 512)));
    assert_eq!(hub.call(Command::Drives, LIMIT), Ok(Reply::Drives { current: 'C', letters: "CDM".into() }));
    assert_eq!(hub.call(Command::Size("C:/games".into()), LIMIT), Ok(Reply::Size { files: 1, folders: 1, bytes: 3000 }));
    assert_eq!(hub.call(Command::Crc("C:/games/big.bin".into()), LIMIT), Ok(Reply::Crc(crate::binary_tools::crc32(&lock(&fake.card).files["C:/games/big.bin"]))));
    assert!(hub.call(Command::Free("Q".into()), LIMIT).is_err());
    assert_eq!(hub.version(), Some(Version::Known { kind: "sync".into(), number: "5.9.17".into() }));
    // Asked first, once, before anything else.
    let seen = lock(&fake.card).seen.clone();
    assert_eq!(seen[0], b"Y");
    assert_eq!(seen.iter().filter(|c| *c == b"Y").count(), 1);
    // Quit ends the session, said to the window.
    assert_eq!(hub.call(Command::Quit, LIMIT), Ok(Reply::Done));
    handle.join().unwrap();
    stop.store(true, Ordering::Relaxed);
    let began = std::time::Instant::now();
    while hub.is_listening() {
        assert!(began.elapsed() < LIMIT);
        std::thread::sleep(Duration::from_millis(5));
    }
    let events = hub.take_events();
    assert!(matches!(events.first(), Some(Event::Joined(_))) && matches!(events.last(), Some(Event::Left(_))));
    assert!(!hub.is_listening());
    assert!(hub.submit(Command::Drives).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_corrupted_copy_on_the_next_is_said() {
    let mut fake = new_dot();
    fake.corrupt = true;
    let (server, stop, _handle) = listening(&fake);
    let hub = server.hub();
    let data = Arc::new(b"some bytes that are sent".to_vec());
    let ours = crate::binary_tools::crc32(&data);
    let reply = hub.call(Command::Put { path: "C:/dot/x".into(), data: data.clone() }, LIMIT).unwrap();
    let Reply::Put(Check::Differs(theirs, sent)) = reply else { panic!("{reply:?}") };
    assert_eq!(sent, ours);
    assert_ne!(theirs, ours);
    let dir = std::env::temp_dir().join(format!("limoniter-nextlisten-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("x"), &*data).unwrap();
    let said = Remote { hub }.upload(&dir.join("x"), "/C:/dot/x", None, true).unwrap_err();
    assert!(matches!(&said, crate::remote::UploadError::Failed(words) if words.contains("isn't what was sent")), "{said:?}");
    stop.store(true, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_old_dot_is_asked_nothing_it_cannot_answer() {
    let fake = Fake::new(None);
    let (server, stop, _handle) = listening(&fake);
    let hub = server.hub();
    // It ignores `Y`: its next poll is the answer, and the session goes on.
    let listing = hub.call(Command::List("C:/dot".into()), LIMIT).unwrap();
    assert_eq!(listing, Reply::Items(vec![Item { folder: false, size: 14, name: "hello.bas".into() }]));
    assert_eq!(hub.version(), Some(Version::Unknown));
    // Put without the size field, and no read-back (it can't answer K): said so.
    let reply = hub.call(Command::Put { path: "C:/dot/old.bas".into(), data: Arc::new(b"10 REM".to_vec()) }, LIMIT).unwrap();
    assert!(matches!(reply, Reply::Put(Check::Unchecked(_))), "{reply:?}");
    assert_eq!(lock(&fake.card).files["C:/dot/old.bas"], b"10 REM");
    assert!(lock(&fake.card).seen.iter().any(|c| c == b"PC:/dot/old.bas"));
    assert!(!lock(&fake.card).seen.iter().any(|c| c[0] == b'K'), "K isn't sent to a dot that predates it");
    // What it can't do is an answer, not a hang, and the session carries on.
    for command in [Command::Drives, Command::Free(String::new()), Command::Size("C:/".into()), Command::Copy { from: "a".into(), to: "b".into() }] {
        assert!(matches!(hub.call(command, LIMIT), Err(NextError::Unsupported(_))));
    }
    assert!(matches!(hub.call(Command::Crc("C:/dot/old.bas".into()), LIMIT), Err(NextError::Unsupported(_))));
    assert!(hub.call(Command::List("C:/games".into()), LIMIT).is_ok());
    stop.store(true, Ordering::Relaxed);
}

#[test]
fn the_os_protection_refusing_is_told_plainly() {
    let mut fake = new_dot();
    fake.protect = true;
    let (server, stop, _handle) = listening(&fake);
    let hub = server.hub();
    for command in [Command::MakeFolder("C:/x".into()), Command::Remove("C:/dot/hello.bas".into()), Command::Rename { from: "a".into(), to: "b".into() }, Command::Copy { from: "a".into(), to: "b".into() }, Command::Put { path: "C:/dot/x".into(), data: Arc::new(vec![1, 2, 3]) }, Command::List("C:/secret".into())] {
        assert_eq!(hub.call(command, LIMIT), Err(NextError::Protected));
    }
    assert!(NextError::Protected.describe().contains("OS protection"));
    // And it's still listening afterwards.
    assert!(hub.call(Command::List("C:/dot".into()), LIMIT).is_ok());
    stop.store(true, Ordering::Relaxed);
}

#[test]
fn a_next_that_goes_away_leaves_nothing_waiting() {
    let mut fake = new_dot();
    fake.vanish_at = Some(b'X');
    let (server, _stop, handle) = listening(&fake);
    let hub = server.hub();
    let first = hub.submit(Command::Remove("C:/dot/hello.bas".into())).unwrap();
    let queued = hub.submit(Command::Drives).unwrap();
    assert!(matches!(first.wait(LIMIT), Err(NextError::Lost(_))));
    assert!(matches!(queued.wait(LIMIT), Err(NextError::Lost(_))));
    handle.join().unwrap();
    let began = std::time::Instant::now();
    while hub.is_listening() {
        assert!(began.elapsed() < LIMIT);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(hub.take_events().iter().any(|e| matches!(e, Event::Left(why) if !why.is_empty())));
    assert!(matches!(hub.submit(Command::Drives), Err(NextError::Lost(_))));
}

/// The Next's side by hand, for what the fake doesn't do: damaged packets.
fn manual_next(server: &NextSync) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    stream.write_all(b"Listen").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Listening");
    stream
}

#[test]
fn bad_checksums_are_asked_for_again_and_an_idle_poll_is_answered() {
    let server = NextSync::start(0).unwrap();
    let hub = server.hub();
    let mut stream = manual_next(&server);
    // Nothing to ask: idle. The version comes first, though.
    stream.write_all(b"Poll").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Y");
    assert_eq!(push_block(&mut stream, b"Osync\x005.9.17", 0), Some(()));
    stream.write_all(b"Poll").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"I");
    let slot = hub.submit(Command::Drives).unwrap();
    stream.write_all(b"Poll").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"W");
    // A block with a wrong checksum: Resend, with the number it wants.
    let mut bad = next_packet(b"OCCD", 0);
    let at = bad.len() - 3;
    bad[at] ^= 0xFF;
    stream.write_all(&bad).unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Resend");
    // The good one.
    stream.write_all(&next_packet(b"OCCD", 0)).unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Ok");
    assert_eq!(slot.wait(LIMIT), Ok(Reply::Drives { current: 'C', letters: "CD".into() }));
    // A garbled "Poll" the PC can't read is told "I" to keep moving.
    stream.write_all(b"Pxll").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"I");
    // The Next leaves politely.
    stream.write_all(b"Bye").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Later");
    let began = std::time::Instant::now();
    while hub.is_listening() {
        assert!(began.elapsed() < LIMIT);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_put_the_next_gives_up_on_is_reported_not_waited_for() {
    let server = NextSync::start(0).unwrap();
    let hub = server.hub();
    let mut stream = manual_next(&server);
    stream.write_all(b"Poll").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Y");
    // An old dot: no answer, just polling again.
    stream.write_all(b"Poll").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"I");
    let slot = hub.submit(Command::Put { path: "C:/x".into(), data: Arc::new(vec![9; 10]) }).unwrap();
    stream.write_all(b"Poll").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"PC:/x");
    // It couldn't open the file: back to polling with no Get.
    stream.write_all(b"Poll").unwrap();
    let Err(NextError::Failed(words)) = slot.wait(LIMIT) else { panic!("not reported") };
    assert!(words.contains("C:/x"));
    // A packet asked for again comes again.
    assert_eq!(read_frame(&mut stream).unwrap(), b"I");
    let slot = hub.submit(Command::Put { path: "C:/y".into(), data: Arc::new((0..10).collect()) }).unwrap();
    stream.write_all(b"Poll").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"PC:/y");
    stream.write_all(b"Get").unwrap();
    let packet = read_frame(&mut stream).unwrap();
    assert_eq!(packet, (0..10).collect::<Vec<u8>>());
    stream.write_all(b"Retry").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), packet);
    assert_eq!(read_frame(&mut stream).unwrap(), packet);
    // Served whole, and no way to read it back from this dot: done, unchecked.
    assert!(matches!(slot.wait(LIMIT), Ok(Reply::Put(Check::Unchecked(_)))));
}

#[test]
fn files_the_next_sends_are_received_into_the_folder_chosen() {
    let server = NextSync::start(0).unwrap();
    let dir = std::env::temp_dir().join(format!("limoniter-nextlisten-inbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("game.bas"), "already here").unwrap();
    lock(&server.shared).inbox = dir.clone();
    let mut stream = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    // `.sync -send` opens as a download does, then says it's sending.
    stream.write_all(b"Sync4").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"NextSync4");
    stream.write_all(b"Send").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Send");
    let file = |name: &str| {
        let mut header = b"N".to_vec();
        header.extend_from_slice(&6u32.to_be_bytes());
        header.push(name.len() as u8);
        header.extend_from_slice(name.as_bytes());
        header
    };
    let blocks = [file("C:/games/game.bas"), [b"D".as_slice(), b"10 REM"].concat(), b"E".to_vec(), file("../../escape.txt"), [b"D".as_slice(), b"nothing"].concat(), b"E".to_vec()];
    // One block sent damaged first, and one repeated: neither shows in the files.
    let mut bad = next_packet(&blocks[0], 0);
    let at = bad.len() - 3;
    bad[at] ^= 1;
    stream.write_all(&bad).unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Resend");
    push_block(&mut stream, &blocks[0], 0).unwrap();
    stream.write_all(&next_packet(&blocks[0], 0)).unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"Ok");
    for (i, block) in blocks.iter().enumerate().skip(1) {
        push_block(&mut stream, block, i as u8).unwrap();
    }
    push_block(&mut stream, b"B", blocks.len() as u8).unwrap();
    drop(stream);
    let began = std::time::Instant::now();
    let received = loop {
        let got = std::mem::take(&mut lock(&server.shared).received);
        if !got.is_empty() {
            break got;
        }
        assert!(began.elapsed() < LIMIT, "nothing received");
        std::thread::sleep(Duration::from_millis(5));
    };
    // What was there stays, and nothing got out of the folder.
    assert_eq!(std::fs::read_to_string(dir.join("game.bas")).unwrap(), "already here");
    assert_eq!(received, [dir.join("games").join("game.bas"), dir.join("escape.txt")]);
    assert_eq!(std::fs::read_to_string(&received[0]).unwrap(), "10 REM");
    assert!(!dir.parent().unwrap().join("escape.txt").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_classic_fetch_still_works_beside_the_listen_mode() {
    let server = NextSync::start(0).unwrap();
    server.offer(crate::deploy::Waiting { path: "/dot/a".into(), data: Arc::new(b"abc".to_vec()), number: 1 });
    let mut stream = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    stream.write_all(b"Sync3").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"NextSync3");
    stream.write_all(b"Next").unwrap();
    let header = read_frame(&mut stream).unwrap();
    assert_eq!(&header[..4], &[0, 0, 0, 3]);
    stream.write_all(b"Get").unwrap();
    assert_eq!(read_frame(&mut stream).unwrap(), b"abc");
}
