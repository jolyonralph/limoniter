//! The window's side of sending to devices: File, Send to device; the box that sends; the box where devices are
//! set up; and following each send until it's done.

use super::script_host::After;
use super::*;
use crate::addons::Event;
use crate::deploy::{self, Device, Failure, Job, Outcome, Payload, Place, Sending, Stamp};
use std::collections::HashMap;
use std::time::Instant;

/// How long a word in the status bar about a finished send stays.
const NOTE_FOR: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct DriveScan {
    found: Option<Vec<deploy::Drive>>,
    when: Option<Instant>,
    looking: bool,
}

/// A send waiting for the add-ons' on_send functions to run first.
pub(super) struct PendingSend {
    pub doc_id: u64,
    pub device: Device,
    pub name: String,
    /// "Send and run" was asked for: the Next gets a launcher too.
    pub run: bool,
}

/// Everything about sending, kept by the window.
pub(super) struct Sends {
    pub devices: Vec<Device>,
    pub jobs: Vec<Job>,
    /// Serving files to a Spectrum Next, once something has been sent to one.
    pub nextsync: Option<deploy::NextSync>,
    /// The port to listen on for the Next; 0 in a test, for any free one.
    pub next_port: u16,
    pub number: u64,
    /// For each file: the device it was last sent to, and the name it was sent as; latest first.
    pub last: Vec<(String, String, String)>,
    /// Each file on a card, folder or server as it was left when last sent there.
    pub stamps: Vec<(String, Stamp)>,
    /// Passwords typed this session, for FTP and the Ultimate.
    pub passwords: HashMap<String, String>,
    /// The drives plugged in, looked for in the background no more than every couple of seconds, as a drive
    /// can be slow to answer. None until the first look has finished.
    drives: Arc<Mutex<DriveScan>>,
    /// What the status bar says about the last send, and since when.
    pub note: Option<(String, String, Instant)>,
    told_next: bool,
    /// Files put straight onto a listening Next, by where, waiting to be checked.
    pub next_puts: Vec<(String, Arc<crate::next_listen::Slot>)>,
    /// Whether the server for a Next has been tried at start, for a device that has one.
    next_tried: bool,
    /// The next send is "Send and run".
    pub force_run: bool,
}

impl Sends {
    pub(super) fn from_settings(settings: &str) -> Self {
        let scan = Arc::new(Mutex::new(DriveScan::default()));
        let devices = list_setting(settings, "send_device").iter().filter_map(|value| Device::from_setting(value)).collect();
        let last = list_setting(settings, "send_last")
            .iter()
            .filter_map(|value| {
                let mut parts = value.split('\u{1}');
                Some((parts.next()?.to_string(), parts.next()?.to_string(), parts.next()?.to_string()))
            })
            .collect();
        let stamps = list_setting(settings, "send_stamp")
            .iter()
            .filter_map(|value| {
                let mut parts = value.split('\u{1}');
                let key = parts.next()?.to_string();
                Some((key, Stamp { size: parts.next()?.parse().ok()?, modified: parts.next()?.parse().ok()? }))
            })
            .collect();
        let sends = Sends { devices, jobs: Vec::new(), nextsync: None, next_port: deploy::NEXTSYNC_PORT, number: 0, last, stamps, passwords: HashMap::new(), drives: scan, note: None, told_next: false, next_puts: Vec::new(), next_tried: false, force_run: false };
        // A first look, so the menu knows which cards are in by the time it's opened.
        if sends.devices.iter().any(|device| matches!(device.place, Place::Card { .. })) {
            let _ = sends.drives();
        }
        sends
    }

    pub(super) fn to_settings(&self) -> String {
        let mut out: String = self.devices.iter().map(Device::to_setting).collect();
        // Untitled files are remembered only while they're open.
        out += &self.last.iter().filter(|(key, ..)| !key.starts_with("untitled:")).take(100).map(|(key, device, name)| format!("send_last={key}\u{1}{device}\u{1}{name}\n")).collect::<String>();
        out += &self.stamps.iter().take(200).map(|(key, stamp)| format!("send_stamp={key}\u{1}{}\u{1}{}\n", stamp.size, stamp.modified)).collect::<String>();
        out
    }

    /// The drives plugged in, as last found; a fresh look is started if that was a while ago. None before the
    /// first look has finished.
    pub(super) fn drives(&self) -> Option<Vec<deploy::Drive>> {
        let mut scan = self.drives.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let stale = scan.when.is_none_or(|when| when.elapsed() > Duration::from_secs(2));
        if stale && !scan.looking {
            scan.looking = true;
            let shared = self.drives.clone();
            std::thread::spawn(move || {
                let found = deploy::drives();
                let mut scan = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                scan.found = Some(found);
                scan.when = Some(Instant::now());
                scan.looking = false;
            });
        }
        scan.found.clone()
    }

    /// Forgets the last look at the drives, so the next one is made at once.
    pub(super) fn look_again(&self) {
        self.drives.lock().unwrap_or_else(std::sync::PoisonError::into_inner).when = None;
    }

    /// Whether a card is plugged in: None if that isn't known yet.
    pub(super) fn card_present(&self, label: &str) -> Option<bool> {
        Some(self.drives()?.iter().any(|drive| drive.label.eq_ignore_ascii_case(label.trim())))
    }

    fn remember(&mut self, file: &str, device: &str, name: &str) {
        self.last.retain(|(key, ..)| key != file);
        self.last.insert(0, (file.to_string(), device.to_string(), name.to_string()));
        self.last.truncate(150);
    }

    fn stamp_key(device: &Device, name: &str) -> String {
        format!("{}\u{2}{}", device.place.describe(), name).replace('\u{1}', " ")
    }

    fn set_stamp(&mut self, key: String, stamp: Stamp) {
        self.stamps.retain(|(known, _)| *known != key);
        self.stamps.insert(0, (key, stamp));
        self.stamps.truncate(250);
    }

    fn password(&self, device: &Device) -> Option<String> {
        let key = device.place.secret_key()?;
        self.passwords.get(&key).cloned().or_else(|| deploy::stored_password(&key))
    }
}

/// The box that sends a file: its name there, and a password if one is needed.
pub(super) struct SendBox {
    pub doc_id: u64,
    pub device: usize,
    pub name: String,
    pub password: String,
    pub remember: bool,
    /// Ask for a password, as the device refused without one.
    pub ask_password: bool,
    pub problem: String,
    pub focus: bool,
    /// Sent from this box to a place that says its steps (a Wi-Fi stick, a FlashAir): the box stays to show them.
    pub watching: bool,
    pub steps: Option<Arc<Mutex<Vec<String>>>>,
    /// How it ended: what was done, or why not.
    pub finished: Option<Result<String, String>>,
}

/// Whether sends to a place say their steps, for the Send box to show as they go.
fn says_steps(place: &Place) -> bool {
    matches!(place, Place::PiStick { .. } | Place::FlashAir { .. })
}

/// The box where devices are set up.
pub(super) struct DevicesBox {
    pub devices: Vec<Device>,
    pub selected: usize,
    /// A password typed for the device selected, and whether to keep it.
    pub password: String,
    pub keep: bool,
    /// How many emulators Find emulators added, once it's been used.
    pub found: Option<usize>,
    /// Something to say about the device selected, such as an emulator that wasn't found.
    pub told: String,
    /// The list of emulators to get, while it's open: each one and where it's installed, if it is.
    pub getting: Option<Vec<(&'static crate::emulators::Emulator, Option<PathBuf>)>>,
    /// An emulator being downloaded, and what's said about the last one.
    pub download: Option<(&'static crate::emulators::Emulator, std::sync::mpsc::Receiver<Result<PathBuf, String>>)>,
    pub get_note: String,
    /// The libretro cores and their helper, for machines in Limoniter's window.
    pub retro: super::retro_host::Getting,
    /// Setting a Raspberry Pi up as a Wi-Fi USB stick.
    pub pi: super::wifi_stick_host::PiSetup,
}

/// The key a file is remembered by: its path, or for one never saved, its tab.
fn file_key(doc: &Document) -> String {
    doc.path.as_ref().map_or_else(|| format!("untitled:{}", doc.id), |path| path.display().to_string())
}

/// Whether a device needs a password typed before sending, as none is kept.
fn wants_password(sends: &Sends, device: &Device) -> bool {
    matches!(&device.place, Place::Ftp { user, .. } if !user.is_empty() && !user.eq_ignore_ascii_case("anonymous")) && sends.password(device).is_none()
}

impl Limoniter {
    /// Opens the box to send the file in front to a device.
    pub(super) fn open_send_box(&mut self, device: usize) {
        let Some(chosen) = self.sends.devices.get(device) else {
            return;
        };
        let doc = &self.docs[self.active];
        let key = file_key(doc);
        // A listing goes as its program, under the program's name.
        let default_name = || match &doc.listing_of {
            Some((machine, stem)) => format!("{stem}.{}", machine.ending()),
            None => doc.name(),
        };
        let name = self.sends.last.iter().find(|(file, known, _)| *file == key && *known == chosen.name).map_or_else(default_name, |(_, _, name)| name.clone());
        let ask_password = wants_password(&self.sends, chosen);
        self.dialog = Dialog::Send(Box::new(SendBox { doc_id: doc.id, device, name, password: String::new(), remember: true, ask_password, problem: String::new(), focus: true, watching: false, steps: None, finished: None }));
    }

    /// Send and run on the Next: sends the file in front to a NextSync device, with a launcher that starts it. The
    /// device it was last sent to if that's a Next, else the first Next there is.
    pub(super) fn send_and_run_command(&mut self) {
        let doc = &self.docs[self.active];
        let key = file_key(doc);
        let last = self.sends.last.iter().find(|(file, ..)| *file == key).map(|(_, device, name)| (device.clone(), name.clone()));
        let is_next = |d: &Device| matches!(d.place, Place::NextSync { .. });
        let found = last.as_ref().and_then(|(device, name)| self.sends.devices.iter().position(|d| d.name == *device && is_next(d)).map(|n| (n, Some(name.clone())))).or_else(|| self.sends.devices.iter().position(is_next).map(|n| (n, None)));
        let Some((n, name)) = found else {
            return self.message("Send and run", crate::i18n::tr("Send and run is for a Spectrum Next that fetches with NextSync. Add one under Retro, Send to device, Manage devices, as the kind ZX Spectrum Next (NextSync).").into());
        };
        let device = self.sends.devices[n].clone();
        let name = name.unwrap_or_else(|| match &self.docs[self.active].listing_of {
            Some((machine, stem)) => format!("{stem}.{}", machine.ending()),
            None => self.docs[self.active].name(),
        });
        self.sends.force_run = true;
        self.begin_send(self.active, device, name);
    }

    /// Sends the file in front where it was last sent, under the same name; or asks where, the first time.
    pub(super) fn send_again(&mut self) {
        let doc = &self.docs[self.active];
        let key = file_key(doc);
        let last = self.sends.last.iter().find(|(file, ..)| *file == key).cloned();
        let found = last.as_ref().and_then(|(_, device, name)| self.sends.devices.iter().position(|d| d.name == *device).map(|n| (n, name.clone())));
        match found {
            Some((n, name)) if !wants_password(&self.sends, &self.sends.devices[n]) => {
                let device = self.sends.devices[n].clone();
                self.begin_send(self.active, device, name);
            }
            Some((n, _)) => self.open_send_box(n),
            None if self.sends.devices.len() == 1 => self.open_send_box(0),
            None if self.sends.devices.is_empty() => self.open_devices_box(),
            None => self.message("Send again", crate::i18n::tr("This file hasn't been sent anywhere yet. Choose a device under Retro, Send to device, and after that Send again (Ctrl+Alt+S) sends it there in one go.").into()),
        }
    }

    /// Starts a send, running the add-ons' on_send functions first if any are on.
    pub(super) fn begin_send(&mut self, index: usize, device: Device, name: String) {
        let doc = &self.docs[index];
        let id = doc.id;
        let key = file_key(doc);
        let text_view = !doc.hex_mode && doc.browser.is_none();
        self.sends.remember(&key, &device.name, &name);
        self.save_settings_if_changed();
        let run = std::mem::take(&mut self.sends.force_run);
        self.send_pending = Some(PendingSend { doc_id: id, device, name, run });
        if self.script.is_none() && text_view && self.queue_hooks(Event::Send, id) {
            if let Some(last) = self.addon_queue.back_mut() {
                last.after = Some(After::Send(id));
            }
            return;
        }
        self.finish_send(id);
    }

    /// Works out what's sent and sends it, once any add-ons have had their turn.
    pub(super) fn finish_send(&mut self, doc_id: u64) {
        let Some(pending) = self.send_pending.take_if(|pending| pending.doc_id == doc_id) else {
            return;
        };
        let Some(index) = self.docs.iter().position(|doc| doc.id == doc_id) else {
            return;
        };
        // An add-on may have renamed it; it's remembered under the name it went as.
        let key = file_key(&self.docs[index]);
        self.sends.remember(&key, &pending.device.name, &pending.name);
        let payload = match self.payload_for(index, &pending.device) {
            Ok(payload) => payload,
            Err(Some(problem)) => {
                self.message("Send to device", problem);
                return;
            }
            Err(None) => return,
        };
        if let Place::NextSync { folder, run, .. } = &pending.device.place {
            if *run || pending.run {
                self.send_and_run(index, folder, &pending.name, payload);
            } else {
                self.offer_to_next(folder, &pending.name, payload);
            }
            return;
        }
        self.start_send(doc_id, pending.device, pending.name, payload, false);
    }

    pub(super) fn start_send(&mut self, doc_id: u64, device: Device, name: String, payload: Payload, force: bool) {
        let stamp_key = Sends::stamp_key(&device, &name);
        let checked = matches!(device.place, Place::Card { .. } | Place::Folder { .. } | Place::Sftp { .. } | Place::PiStick { .. } | Place::FlashAir { .. });
        let expected = checked.then(|| self.sends.stamps.iter().find(|(key, _)| *key == stamp_key).map(|(_, stamp)| Some(*stamp))).flatten();
        let sftp_secret = device.place.ssh_site().map(|site| self.secret_for(&site));
        let scratch = std::env::temp_dir().join(format!("limoniter-send-{}", std::process::id())).join(format!("{}", self.sends.number));
        self.sends.number += 1;
        let password = self.sends.password(&device).unwrap_or_default();
        let sending = Sending { device, name, payload, expected, force: force || !checked, password, sftp_secret, known_hosts: self.known_hosts.clone(), scratch };
        self.sends.jobs.retain(|job| !(job.doc_id == doc_id && job.sending.device.name == sending.device.name));
        let job = Job::start(doc_id, sending);
        // The Send box it came from follows its steps.
        if let Some(state) = self.watching_box(&job) {
            state.steps = Some(job.steps.clone());
            state.finished = None;
        }
        self.sends.jobs.push(job);
    }

    /// The Send box, if it's following this job's steps.
    fn watching_box(&mut self, job: &Job) -> Option<&mut SendBox> {
        let device = self.sends.devices.iter().position(|d| d.name == job.sending.device.name)?;
        match &mut self.dialog {
            Dialog::Send(state) if state.watching && state.doc_id == job.doc_id && state.device == device => Some(state),
            _ => None,
        }
    }

    /// The bytes to send: as the file is saved, or written in the device's own encoding. A file too large to hold
    /// is sent from disk as it's saved. Err(None) means a box has been opened about it.
    fn payload_for(&mut self, index: usize, device: &Device) -> Result<Payload, Option<String>> {
        let doc = &self.docs[index];
        if doc.browser.is_some() {
            return Err(Some(crate::i18n::tr("An image or archive is only read here. Take a file out of it with Save a copy, open that, and send it.").into()));
        }
        let huge = if doc.hex_mode { doc.hex.is_on_disk() } else { doc.text.is_disk_backed() };
        if huge {
            if device.preset.is_some() {
                return Err(Some(crate::i18n::tf!("{} writes text in another encoding on the way, and this file is too large to convert in memory. Send it to a device that takes it as it is.", device.name)));
            }
            return match &doc.path {
                Some(path) if !doc.is_modified() => Ok(Payload::File(path.clone())),
                _ => Err(Some(crate::i18n::tr("This file is too large to send from memory. Save it first, and it's sent from disk as it's saved.").into())),
            };
        }
        // A BASIC listing goes as the program it lists, tokenised as Save as program would.
        if let Some((machine, stem)) = doc.listing_of.clone().filter(|_| !doc.hex_mode) {
            return super::file_tools::tokenised(&doc.text.all_lines(), machine, &stem, None)
                .map(|(bytes, ..)| Payload::Bytes(Arc::new(if machine == basic::Machine::Amos { crate::amos::with_banks(bytes, &doc.amos_banks) } else { bytes })))
                .map_err(|problem| Some(crate::i18n::tf!("This listing couldn't be tokenised, so nothing was sent.\n\n{problem}")));
        }
        let Some(preset) = device.preset.as_deref().and_then(codec::preset_by_id) else {
            return self.bytes_for(index).map(|bytes| Payload::Bytes(Arc::new(bytes))).ok_or(None);
        };
        if doc.hex_mode {
            return Err(Some(crate::i18n::tf!("{} writes text as {}, and hex view holds bytes rather than text. Switch to text to send it.", device.name, preset.name)));
        }
        let target = preset.format();
        let lines = doc.text.all_lines();
        match codec::export(&lines, &|_| preset.eol, &doc.text.format, &target, Lossy::Refuse) {
            Ok(bytes) => Ok(Payload::Bytes(Arc::new(bytes))),
            Err(problems) => {
                let first: Vec<String> = problems.listed.iter().take(5).map(|problem| format!("Line {}", problem.line + 1)).collect();
                Err(Some(crate::i18n::tf!("{} writes text as {}, which has no way to write {} character(s) here.\n\n{}\n\nChange them, or send to a device that takes the file as it is.", device.name, preset.name, problems.total, first.join(", "))))
            }
        }
    }

    /// The bytes of a payload, or why they can't be had.
    fn payload_bytes(payload: &Payload) -> Option<Arc<Vec<u8>>> {
        match payload {
            Payload::Bytes(bytes) => Some(bytes.clone()),
            Payload::File(path) => match std::fs::read(path) {
                Ok(bytes) => Some(Arc::new(bytes)),
                Err(e) => {
                    warn(&crate::i18n::tf!("Couldn't read {}.\n\n{e}", path.display()));
                    None
                }
            },
        }
    }

    /// Puts a file in line for a Spectrum Next to fetch with `.sync`, listening for it if that hasn't started.
    pub(super) fn offer_to_next(&mut self, folder: &str, name: &str, payload: Payload) {
        let Some(data) = Self::payload_bytes(&payload) else {
            return;
        };
        if data.len() > u32::MAX as usize / 2 {
            self.message("Send to device", crate::i18n::tr("That's far too large for a Spectrum Next.").into());
            return;
        }
        self.offer_files(vec![(deploy::next_path(folder, name), data)], false);
    }

    /// Send and run: the program, and after it a launcher that starts it, in line for `.sync`; or put straight on
    /// the card when the Next is listening. A kind of file Limoniter can't start is sent as a plain copy, with a word.
    pub(super) fn send_and_run(&mut self, index: usize, folder: &str, name: &str, payload: Payload) {
        let doc = &self.docs[index];
        let text_basic = !doc.hex_mode && doc.browser.is_none() && (matches!(doc.listing_of, Some((basic::Machine::Spectrum | basic::Machine::Next, _))) || doc.language_name() == highlight::BASIC_SINCLAIR);
        let lines = text_basic.then(|| doc.text.all_lines());
        let name = if text_basic && crate::next_run::kind_of(name) != Some(crate::next_run::Kind::Basic) { format!("{}.bas", name.rsplit_once('.').map_or(name, |(stem, _)| stem)) } else { name.to_string() };
        let source = match &lines {
            Some(lines) => crate::next_run::Source::Text(lines),
            None => match Self::payload_bytes(&payload) {
                Some(bytes) => crate::next_run::Source::Bytes(bytes.to_vec()),
                None => return,
            },
        };
        match crate::next_run::plan(folder, &name, source) {
            Ok(Some(files)) => self.offer_files(files.into_iter().map(|(path, data)| (path, Arc::new(data))).collect(), true),
            Ok(None) => {
                self.message("Send and run", crate::i18n::tf!("Limoniter doesn't know how to start {name} on the Next, so it was sent as a plain copy. It can start a .bas, .nex, .tap, .sna, .snx or .z80."));
                self.offer_to_next(folder, &name, payload);
            }
            Err(problem) => self.message("Send and run", crate::i18n::tf!("Nothing was sent.\n\n{problem}")),
        }
    }

    /// Puts files in line for the Next, or straight onto its card when it's listening. `run` says they're a program
    /// and its launcher, so the person is told what to type.
    fn offer_files(&mut self, files: Vec<(String, Arc<Vec<u8>>)>, run: bool) {
        // A Next that's listening takes it straight away, and it's read back to check.
        if let Some(server) = &self.sends.nextsync
            && server.hub().is_listening()
        {
            let mut all = true;
            for (path, data) in &files {
                match server.hub().submit(crate::next_listen::Command::Put { path: path.clone(), data: data.clone() }) {
                    Ok(slot) => self.sends.next_puts.push((path.clone(), slot)),
                    Err(_) => all = false,
                }
            }
            if all {
                if run && self.screenshot.is_none() {
                    self.message("Send and run", crate::i18n::tf!("Sent; on the Next, BREAK, then LOAD \"{}\"", crate::next_run::LAUNCHER));
                }
                return;
            }
        }
        if self.sends.nextsync.is_none() {
            match deploy::NextSync::start(self.sends.next_port) {
                Ok(server) => self.sends.nextsync = Some(server),
                Err(problem) => {
                    warn(&problem);
                    return;
                }
            }
        }
        let paths: Vec<String> = files.iter().map(|(path, _)| path.clone()).collect();
        if let Some(server) = &self.sends.nextsync {
            for (path, data) in files {
                self.sends.number += 1;
                server.offer(deploy::Waiting { path, data, number: self.sends.number });
            }
        }
        let address = deploy::local_address().unwrap_or_else(|| crate::i18n::tr("this computer's address").into());
        if !self.sends.told_next && self.screenshot.is_none() && !cfg!(test) {
            self.sends.told_next = true;
            let url = deploy::NEXTSYNC_URL;
            let path = paths.first().cloned().unwrap_or_default();
            if run {
                self.message("Waiting for the Next", crate::i18n::tf!("{path} and a launcher are ready for the Next to fetch.\n\nOn the Next, type\n\n    .sync {address}\n\nthe first time, and after that just .sync, then LOAD \"{}\" to start it. Or run LOAD \"/limoniter/syncrun\" instead of .sync: it fetches and starts what was sent (Install NextSync on the Next's SD card puts it there).\n\nThe Next needs NextSync's .sync command (1.1 or later, from {url}), and its Wi-Fi set up.", crate::next_run::LAUNCHER));
            } else {
                self.message("Waiting for the Next", crate::i18n::tf!("{path} is ready for the Next to fetch.\n\nOn the Next, type\n\n    .sync {address}\n\nthe first time, and after that just .sync. Limoniter keeps the file ready until it's fetched, and anything else sent meanwhile goes too.\n\nThe Next needs NextSync's .sync command (1.1 or later, from {url}), and its Wi-Fi set up."));
            }
        }
    }

    /// Starts the server for the Next once, when there's a device for one, so a Next running `.sync5` can find it.
    pub(super) fn listen_for_the_next(&mut self) {
        if self.sends.next_tried || self.sends.nextsync.is_some() {
            return;
        }
        // A test that doesn't choose a port of its own doesn't take the real one.
        if cfg!(test) && self.sends.next_port == deploy::NEXTSYNC_PORT {
            return;
        }
        let inbox = self.sends.devices.iter().find_map(|device| match &device.place {
            Place::NextSync { inbox, .. } => Some(inbox.clone()),
            _ => None,
        });
        let Some(inbox) = inbox else {
            return;
        };
        self.sends.next_tried = true;
        // Said nothing of if the port is taken: sending says so.
        if let Ok(server) = deploy::NextSync::start(self.sends.next_port) {
            server.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).inbox = PathBuf::from(inbox);
            self.sends.nextsync = Some(server);
        }
    }

    /// What a listening Next has done since last looked: come, gone, files put, files sent here. True while it listens.
    fn check_next_listening(&mut self) -> bool {
        let Some(server) = &self.sends.nextsync else {
            return false;
        };
        // The folder for what the Next sends follows its device.
        if let Some(Place::NextSync { inbox, .. }) = self.sends.devices.iter().map(|d| &d.place).find(|p| matches!(p, Place::NextSync { .. })) {
            let mut shared = server.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if shared.inbox.as_os_str() != inbox.as_str() {
                shared.inbox = PathBuf::from(inbox);
            }
        }
        let hub = server.hub();
        let received = std::mem::take(&mut server.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).received);
        let mut say: Option<(String, String)> = None;
        for event in hub.take_events() {
            say = Some(match event {
                crate::next_listen::Event::Joined(address) => {
                    let version = hub.version().map(|v| v.describe()).unwrap_or_default();
                    (crate::i18n::tf!("The Next is listening ({address})"), version)
                }
                crate::next_listen::Event::Left(why) => (crate::i18n::tr("The Next went away").to_string(), why),
            });
        }
        let mut index = 0;
        while index < self.sends.next_puts.len() {
            let Some(result) = self.sends.next_puts[index].1.take() else {
                index += 1;
                continue;
            };
            let (path, _) = self.sends.next_puts.remove(index);
            use crate::next_listen::{Check, Reply};
            say = Some(match result {
                Ok(Reply::Put(Check::Matches(crc))) => (crate::i18n::tf!("Sent {path} to the Next"), crate::i18n::tf!("Read back from the Next and checked: CRC-32 {crc:08X}.")),
                Ok(Reply::Put(Check::Differs(theirs, ours))) => {
                    self.message("Send to device", crate::i18n::tf!("{path} reached the Next, but the copy there isn't what was sent: its CRC-32 is {theirs:08X}, and what was sent has {ours:08X}. Send it again."));
                    (crate::i18n::tf!("{path} on the Next differs from what was sent"), String::new())
                }
                Ok(Reply::Put(Check::Unchecked(why))) => (crate::i18n::tf!("Sent {path} to the Next"), crate::i18n::tf!("Not checked: {why}.")),
                Ok(_) => (crate::i18n::tf!("Sent {path} to the Next"), String::new()),
                Err(e) => {
                    self.message("Send to device", crate::i18n::tf!("{path} wasn't sent to the Next.\n\n{}", e.describe()));
                    (crate::i18n::tf!("{path} wasn't sent to the Next"), e.describe())
                }
            });
        }
        if !received.is_empty() && self.screenshot.is_none() {
            let names: Vec<String> = received.iter().map(|p| p.display().to_string()).collect();
            for path in received.iter().take(5) {
                self.open_path(path);
            }
            say = Some((crate::i18n::tf!("Received {} file(s) from the Next", received.len()), names.join("\n")));
        }
        if let Some((words, more)) = say {
            self.sends.note = Some((words, more, Instant::now()));
        }
        hub.is_listening()
    }

    /// Follows sends under way, and the Next fetching. True while anything is going on.
    pub(super) fn check_sends(&mut self) -> bool {
        self.listen_for_the_next();
        let mut index = 0;
        while index < self.sends.jobs.len() {
            let Some(outcome) = self.sends.jobs[index].take() else {
                index += 1;
                continue;
            };
            let job = self.sends.jobs.remove(index);
            self.send_finished(job, outcome);
        }
        let mut waiting = self.check_next_listening();
        if let Some(server) = &self.sends.nextsync {
            let mut shared = server.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            waiting = !shared.waiting.is_empty() || shared.connected;
            let fetched = std::mem::take(&mut shared.fetched);
            let problem = shared.problem.take();
            drop(shared);
            if !fetched.is_empty() {
                self.sends.note = Some((crate::i18n::tf!("The Next fetched {}", fetched.join(", ")), String::new(), Instant::now()));
            }
            if let Some(problem) = problem {
                self.sends.note = Some((crate::i18n::tr("The Next's fetch stopped part way; run .sync again").into(), problem, Instant::now()));
            }
        }
        let noting = self.sends.note.as_ref().is_some_and(|(_, _, when)| when.elapsed() < NOTE_FOR);
        !self.sends.jobs.is_empty() || waiting || noting
    }

    fn send_finished(&mut self, job: Job, outcome: Outcome) {
        let Sending { device, name, payload, .. } = job.sending.clone();
        match outcome {
            Outcome::Sent { stamp, note, place } => {
                if let Some(stamp) = stamp {
                    self.sends.set_stamp(Sends::stamp_key(&device, &name), stamp);
                    self.save_settings_if_changed();
                }
                let words = if note.is_empty() || note.contains('\n') { crate::i18n::tf!("Sent {name} to {}", device.name) } else { crate::i18n::tf!("Sent {name} to {}. {note}", device.name) };
                let more = if note.is_empty() { place } else { format!("{place}\n\n{note}") };
                if let Some(state) = self.watching_box(&job) {
                    state.finished = Some(Ok(format!("{words}\n{more}")));
                }
                self.sends.note = Some((words, more, Instant::now()));
            }
            Outcome::Failed(Failure::Changed) => {
                if ask_yes_no("Send to device", &crate::i18n::tf!("{name} on {} has been changed since it was last sent from here.\n\nReplace it with this version?", device.name)) {
                    self.start_send(job.doc_id, device, name, payload, true);
                } else if let Some(state) = self.watching_box(&job) {
                    state.finished = Some(Err(crate::i18n::tf!("Not sent: {name} there has been changed since it was last sent from here, and was left as it is.")));
                }
            }
            Outcome::Failed(Failure::AlreadyThere) => {
                if ask_yes_no("Send to device", &crate::i18n::tf!("There's already a {name} on {}, not one sent from here.\n\nReplace it?", device.name)) {
                    self.start_send(job.doc_id, device, name, payload, true);
                } else if let Some(state) = self.watching_box(&job) {
                    state.finished = Some(Err(crate::i18n::tf!("Not sent: there's already a {name} there, not one sent from here, and it was left as it is.")));
                }
            }
            Outcome::Failed(Failure::Refused(refused)) => {
                let Some(site) = device.place.ssh_site() else {
                    return;
                };
                let text = refused.describe(&site);
                if let Some(state) = self.watching_box(&job) {
                    state.finished = Some(Err(text.clone()));
                }
                match refused {
                    crate::remote::Refused::UnknownHost(print) => {
                        if ask_yes_no("A server not met before", &crate::i18n::tf!("{text}\n\nTrust it, and send?")) {
                            self.known_hosts.trust(&site, &print);
                            self.save_settings_if_changed();
                            self.start_send(job.doc_id, device, name, payload, false);
                        }
                    }
                    crate::remote::Refused::SignIn(_) => {
                        self.remote_secrets.remove(&site.key());
                        if let Some(n) = self.sends.devices.iter().position(|d| d.name == device.name)
                            && let Some(index) = self.docs.iter().position(|doc| doc.id == job.doc_id)
                        {
                            self.active = index;
                            self.open_send_box(n);
                            if let Dialog::Send(state) = &mut self.dialog {
                                state.name = name;
                                state.ask_password = true;
                                state.problem = text;
                            }
                        } else {
                            warn(&text);
                        }
                    }
                    _ => warn(&text),
                }
            }
            Outcome::Failed(Failure::Failed(_)) if job.stopped() => {
                if let Some(state) = self.watching_box(&job) {
                    state.finished = Some(Err(crate::i18n::tf!("Stopped sending {name}")));
                }
                self.sends.note = Some((crate::i18n::tf!("Stopped sending {name}"), String::new(), Instant::now()));
            }
            Outcome::Failed(Failure::Failed(problem)) => {
                // A wrong FTP password is forgotten, so the next send asks again.
                if let Some(key) = device.place.secret_key()
                    && problem.contains("sign-in")
                {
                    self.sends.passwords.remove(&key);
                }
                // The Send box showing its steps says why, where the steps stopped.
                if let Some(state) = self.watching_box(&job) {
                    state.finished = Some(Err(problem));
                    return;
                }
                warn(&crate::i18n::tf!("{name} wasn't sent to {}.\n\n{problem}", device.name));
            }
        }
    }

    /// Words for the status bar about sending, and more to show on hover.
    pub(super) fn send_status(&self) -> Option<(String, String)> {
        if let Some(job) = self.sends.jobs.first() {
            if let Some(step) = job.step() {
                return Some((crate::i18n::tf!("Sending {} to {}: {step}", job.sending.name, job.sending.device.name), job.sending.device.place.describe()));
            }
            return Some((crate::i18n::tf!("Sending {} to {}: {:.0}%", job.sending.name, job.sending.device.name, (job.share() * 100.0).min(100.0)), job.sending.device.place.describe()));
        }
        if let Some(server) = &self.sends.nextsync {
            let listening = server.hub().is_listening();
            let shared = server.shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if shared.connected {
                // A Next that's listening is there all the time; what's just happened to it is worth more.
                if listening && let Some((words, more, when)) = &self.sends.note && when.elapsed() < NOTE_FOR {
                    return Some((words.clone(), more.clone()));
                }
                return Some((shared.status.clone(), String::new()));
            }
            if !shared.waiting.is_empty() {
                let names: Vec<&str> = shared.waiting.iter().map(|w| w.path.as_str()).collect();
                let address = deploy::local_address().unwrap_or_default();
                return Some((crate::i18n::tf!("{} file(s) waiting for .sync on the Next", names.len()), crate::i18n::tf!("{}\n\nOn the Next: .sync {address}", names.join("\n"))));
            }
        }
        self.sends.note.as_ref().filter(|(_, _, when)| when.elapsed() < NOTE_FOR).map(|(words, more, _)| (words.clone(), more.clone()))
    }

    pub(super) fn open_devices_box(&mut self) {
        self.dialog = Dialog::Devices(Box::new(DevicesBox { devices: self.sends.devices.clone(), selected: 0, password: String::new(), keep: true, found: None, told: String::new(), getting: None, download: None, get_note: String::new(), retro: Default::default(), pi: Default::default() }));
    }

    /// The box that sends.
    pub(super) fn send_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::Send(state) = &mut self.dialog else {
            return false;
        };
        let Some(device) = self.sends.devices.get(state.device).cloned() else {
            self.close_dialog();
            return true;
        };
        let listing_kind = self.docs.iter().find(|doc| doc.id == state.doc_id).and_then(|doc| doc.listing_of.as_ref().filter(|_| !doc.hex_mode)).map(|(machine, _)| machine.kind());
        let card_missing = match &device.place {
            Place::Card { label, .. } => self.sends.card_present(label) == Some(false),
            _ => false,
        };
        let Dialog::Send(state) = &mut self.dialog else {
            return false;
        };
        if state.watching {
            return self.send_steps_dialog(ctx, &device);
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut send = false;
        let name_problem = deploy::name_problem(&state.name);
        crate::fit::Dialog::new(crate::i18n::tf!("Send to {}", device.name)).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.label(RichText::new(device.place.describe()).color(theme::text_faint()));
                if let Some(kind) = listing_kind {
                    ui.label(RichText::new(crate::i18n::tf!("Sent as a {kind}, tokenised from this listing")).color(theme::text_faint()));
                } else if let Some(preset) = device.preset.as_deref().and_then(codec::preset_by_id) {
                    ui.label(RichText::new(crate::i18n::tf!("Written as {}", preset.name)).color(theme::text_faint()));
                }
                if card_missing {
                    ui.colored_label(theme::rainbow_mistake(), crate::i18n::tr("That card isn't plugged in."));
                }
                ui.add_space(4.0);
                egui::Grid::new("send-box").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("File name:"));
                    let field = ui.add(egui::TextEdit::singleline(&mut state.name).desired_width(300.0));
                    if std::mem::take(&mut state.focus) {
                        field.request_focus();
                    }
                    send |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.end_row();
                    let sftp_key = device.place.ssh_site().is_some_and(|site| site.key_file.is_some());
                    if state.ask_password {
                        ui.label(if sftp_key { crate::i18n::tr("Passphrase:") } else { crate::i18n::tr("Password:") });
                        ui.horizontal(|ui| {
                            let field = ui.add(egui::TextEdit::singleline(&mut state.password).password(true).desired_width(200.0));
                            send |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            if !sftp_key {
                                ui.checkbox(&mut state.remember, crate::i18n::tr("Remember it")).on_hover_text(crate::i18n::tf!("Kept in {}, not in Limoniter's settings", crate::platform::CREDENTIAL_STORE));
                            }
                        });
                        ui.end_row();
                    }
                });
            }
            crate::fit::Part::Buttons => {
                if let Some(problem) = &name_problem {
                    ui.colored_label(theme::rainbow_mistake(), problem);
                }
                if !state.problem.is_empty() {
                    ui.colored_label(theme::rainbow_mistake(), &state.problem);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(name_problem.is_none() && !card_missing, egui::Button::new(crate::i18n::tr("Send"))).clicked() {
                        send = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        close = true;
                    }
                });
            }
        });
        if send && name_problem.is_none() && !card_missing {
            let (doc_id, name, password, remember, ask) = (state.doc_id, state.name.trim().to_string(), std::mem::take(&mut state.password), state.remember, state.ask_password);
            if ask && !password.is_empty() {
                self.keep_send_password(&device, &password, remember);
            }
            // A send of several steps is followed in the box; any other closes it.
            if says_steps(&device.place) {
                if let Dialog::Send(state) = &mut self.dialog {
                    state.watching = true;
                    state.name.clone_from(&name);
                    state.problem.clear();
                }
            } else {
                self.close_dialog();
            }
            if let Some(index) = self.docs.iter().position(|doc| doc.id == doc_id) {
                self.begin_send(index, device, name);
            }
            return true;
        }
        if close {
            self.close_dialog();
        }
        true
    }

    /// The Send box once a send of several steps has begun from it: each step as it's reached, and how it ended.
    fn send_steps_dialog(&mut self, ctx: &Context, device: &Device) -> bool {
        let Dialog::Send(state) = &mut self.dialog else {
            return false;
        };
        let steps: Vec<String> = state.steps.as_ref().map(|steps| steps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()).unwrap_or_default();
        let running = state.finished.is_none();
        if running {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        crate::fit::Dialog::new(crate::i18n::tf!("Send to {}", device.name)).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.label(RichText::new(device.place.describe()).color(theme::text_faint()));
                ui.label(RichText::new(crate::i18n::tf!("Sending {}", state.name)).strong());
                ui.add_space(4.0);
                if steps.is_empty() && running {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::i18n::tr("Starting\u{2026}"));
                    });
                }
                let failed = matches!(state.finished, Some(Err(_)));
                for (n, step) in steps.iter().enumerate() {
                    let last = n + 1 == steps.len();
                    ui.horizontal(|ui| {
                        if last && running {
                            ui.add(egui::Spinner::new().size(12.0));
                        } else if last && failed {
                            ui.colored_label(theme::rainbow_mistake(), "\u{2717}");
                        } else {
                            ui.label(RichText::new("\u{2713}").color(theme::text_dim()));
                        }
                        ui.label(step.as_str());
                    });
                }
                match &state.finished {
                    Some(Ok(words)) => {
                        ui.add_space(4.0);
                        note(ui, RichText::new(words.as_str()));
                    }
                    Some(Err(problem)) => {
                        ui.add_space(4.0);
                        note(ui, RichText::new(problem.as_str()).color(theme::rainbow_mistake()));
                    }
                    None => {}
                }
            }
            crate::fit::Part::Buttons => {
                ui.add_space(4.0);
                let words = if running { crate::i18n::tr("Hide") } else { crate::i18n::tr("Close") };
                let button = ui.button(words);
                let button = if running { button.on_hover_text(crate::i18n::tr("The send carries on, and the status bar follows it")) } else { button };
                if button.clicked() {
                    close = true;
                }
            }
        });
        if close {
            self.close_dialog();
        }
        true
    }

    fn keep_send_password(&mut self, device: &Device, password: &str, remember: bool) {
        match &device.place {
            place @ (Place::Sftp { .. } | Place::PiStick { .. }) => {
                if let Some(site) = place.ssh_site() {
                    let secret = if site.key_file.is_some() { crate::remote::Secret::KeyPassphrase(Some(password.to_string())) } else { crate::remote::Secret::Password(password.to_string()) };
                    if remember && site.key_file.is_none() {
                        let _ = crate::remote::store_password(&site, password);
                    }
                    self.remote_secrets.insert(site.key(), secret);
                }
            }
            place => {
                if let Some(key) = place.secret_key() {
                    if remember {
                        let _ = deploy::store_password(&key, password);
                    }
                    self.sends.passwords.insert(key, password.to_string());
                }
            }
        }
    }

    /// The box where devices are added, changed and removed.
    pub(super) fn devices_dialog(&mut self, ctx: &Context) -> bool {
        if !matches!(self.dialog, Dialog::Devices(_)) {
            return false;
        }
        self.pi_setup_poll(ctx);
        let drives: Vec<deploy::Drive> = self.sends.drives().unwrap_or_default();
        let remembered = self.default_rows();
        let mut f9_change: Option<(String, String)> = None;
        let mut f9_forget: Option<String> = None;
        let Dialog::Devices(state) = &mut self.dialog else {
            return false;
        };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut done = false;
        let mut forget = None;
        let mut get_wanted: Option<(&'static crate::emulators::Emulator, crate::emulator_get::Way)> = None;
        let mut choose_helper = false;
        let mut set_up_amiga = false;
        let mut get_bios = false;
        let mut install_next = false;
        let mut pi_ask = None;
        // A download that's finished: the emulator goes in the list, as Find emulators would add it.
        if let Some((emulator, result)) = state.download.as_ref().and_then(|(e, r)| r.try_recv().ok().map(|result| (*e, result))) {
            state.download = None;
            match result {
                Ok(program) => {
                    state.get_note = crate::i18n::tf!("{} is installed, and added to the list.", emulator.name);
                    if let Some(list) = &mut state.getting
                        && let Some(row) = list.iter_mut().find(|(e, _)| e.id == emulator.id)
                    {
                        row.1 = Some(program.clone());
                    }
                    if !state.devices.iter().any(|d| matches!(&d.place, Place::Emulator { emulator: id, .. } if id == emulator.id)) {
                        state.devices.push(Device { name: emulator.name.to_string(), place: Place::Emulator { emulator: emulator.id.into(), program, options: String::new() }, preset: None, eject: false });
                        state.selected = state.devices.len() - 1;
                    }
                }
                Err(problem) => state.get_note = problem,
            }
        }
        if state.download.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let names_clash = state.devices.iter().enumerate().any(|(i, a)| state.devices.iter().skip(i + 1).any(|b| b.name.trim().eq_ignore_ascii_case(a.name.trim())));
        let first_problem = state.devices.iter().find_map(|device| device.problem().map(|p| format!("{}: {p}", if device.name.trim().is_empty() { "A device" } else { device.name.as_str() })));
        crate::fit::Dialog::new(crate::i18n::tr("Devices")).collapsible(false).resizable(false).default_width(640.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.label(crate::i18n::tr("Places Retro, Send to device sends a copy of a file to, and the emulators and machines Run on machine (F9) runs programs on. The file goes on saving where it always does."));
                ui.separator();
                ui.label(RichText::new(crate::i18n::tr("Where F9 runs programs")).strong());
                if remembered.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("F9 asks the first time, and remembers if you tick Always run programs there.")).color(theme::text_faint()));
                }
                for row in &remembered {
                    ui.horizontal(|ui| {
                        ui.label(row.machine_name.as_str());
                        if row.exists {
                            ui.label(RichText::new(row.target.as_str()).color(theme::text_dim()));
                        } else {
                            ui.label(RichText::new(crate::i18n::tf!("{} (no longer set up)", row.target)).color(theme::rainbow_mistake()));
                        }
                        crate::fit::menu_button(ui, crate::i18n::tr("Change"), |ui| {
                            if row.options.is_empty() {
                                ui.label(crate::i18n::tr("Nothing set up runs these programs."));
                            }
                            for option in &row.options {
                                if ui.selectable_label(*option == row.target, option.as_str()).clicked() {
                                    f9_change = Some((row.id.clone(), option.clone()));
                                    ui.close();
                                }
                            }
                        });
                        if ui.button(crate::i18n::tr("Forget")).on_hover_text(crate::i18n::tr("F9 asks where to run these programs next time")).clicked() {
                            f9_forget = Some(row.id.clone());
                        }
                    });
                }
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(190.0);
                        egui::ScrollArea::vertical().id_salt("device-list").max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
                            for (n, device) in state.devices.iter().enumerate() {
                                let label = if device.name.trim().is_empty() { crate::i18n::tr("(no name)").to_string() } else { device.name.clone() };
                                if ui.selectable_label(n == state.selected, crate::i18n::tr(&label)).on_hover_text(device.place.describe()).clicked() && n != state.selected {
                                    state.selected = n;
                                    state.password.clear();
                                    state.told.clear();
                                }
                            }
                        });
                        if ui.button(crate::i18n::tr("Find emulators")).on_hover_text(crate::i18n::tr("Adds the emulators installed on this computer that aren't listed yet")).clicked() {
                            let mut added = 0;
                            for (emulator, program) in crate::emulators::find_installed() {
                                let listed = state.devices.iter().any(|d| matches!(&d.place, Place::Emulator { emulator: id, .. } if id == emulator.id));
                                if !listed {
                                    let mut name = emulator.name.to_string();
                                    while state.devices.iter().any(|d| d.name.eq_ignore_ascii_case(&name)) {
                                        name.push_str(" (2)");
                                    }
                                    state.devices.push(Device { name, place: Place::Emulator { emulator: emulator.id.into(), program, options: String::new() }, preset: None, eject: false });
                                    added += 1;
                                }
                            }
                            state.found = Some(added);
                            if added > 0 {
                                state.selected = state.devices.len() - 1;
                            }
                        }
                        if ui.button(crate::i18n::tr("Get an emulator\u{2026}")).on_hover_text(crate::i18n::tr("Installs one that isn't here: downloaded, or with this computer's own installer, or from its page")).clicked() {
                            state.getting = if state.getting.is_some() {
                                None
                            } else {
                                let installed = crate::emulators::find_installed();
                                Some(crate::emulators::KNOWN.iter().filter(|e| !e.programs.is_empty()).map(|e| (e, installed.iter().find(|(f, _)| f.id == e.id).map(|(_, p)| p.clone()))).collect())
                            };
                        }
                        if let Some(added) = state.found {
                            ui.label(RichText::new(match added {
                                0 => crate::i18n::tr("No more were found.").to_string(),
                                1 => "1 added.".to_string(),
                                n => format!("{n} added."),
                            }).color(theme::text_faint()));
                        }
                        ui.horizontal(|ui| {
                            if ui.button(crate::i18n::tr("Add")).clicked() {
                                let n = state.devices.len() + 1;
                                state.devices.push(Device { name: format!("Device {n}"), place: Place::blank(0), preset: None, eject: false });
                                state.selected = state.devices.len() - 1;
                                state.password.clear();
                            }
                            if ui.add_enabled(!state.devices.is_empty(), egui::Button::new(crate::i18n::tr("Remove"))).clicked() {
                                state.devices.remove(state.selected);
                                state.selected = state.selected.min(state.devices.len().saturating_sub(1));
                                state.password.clear();
                            }
                        });
                    });
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        let Some(device) = state.devices.get_mut(state.selected) else {
                            ui.label(crate::i18n::tr("Add a device to send to: a card, a folder, a server, a Spectrum Next or an Ultimate 64."));
                            return;
                        };
                        device_editor(ui, device, &drives, &mut state.password, &mut state.keep, &mut forget, &mut state.told);
                        if matches!(device.place, Place::PiStick { .. }) {
                            pi_ask = super::wifi_stick_host::setup_section(ui, &mut state.pi, device);
                        }
                        if matches!(device.place, Place::NextSync { .. }) && ui.button(crate::i18n::tr("Install NextSync on the Next's SD card\u{2026}")).on_hover_text(crate::i18n::tr("Downloads .sync and .sync5 and puts them on the Next's SD card, which is in this computer")).clicked() {
                            install_next = true;
                        }
                    });
                });
                if let Some(list) = &state.getting {
                    ui.separator();
                    ui.label(RichText::new(crate::i18n::tr("Each one is got the simplest way there is on this computer. Anything run in the Terminal panel can be seen there first.")).color(theme::text_faint()).size(12.0));
                    egui::Grid::new("get-emulators").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
                        for (emulator, installed) in list {
                            let machines: Vec<&str> = emulator.machines.iter().map(|m| m.name()).collect();
                            ui.label(emulator.name).on_hover_text(machines.join(", "));
                            match installed {
                                Some(path) => {
                                    ui.label(RichText::new(crate::i18n::tr("Installed")).color(theme::text_dim())).on_hover_text(path.display().to_string());
                                    ui.label(crate::i18n::tr(""));
                                }
                                None => {
                                    let way = crate::emulator_get::way(emulator);
                                    ui.label(RichText::new(crate::i18n::tr("Not installed")).color(theme::text_faint()));
                                    let busy = state.download.is_some();
                                    if ui.add_enabled(!busy || way != crate::emulator_get::Way::Download, egui::Button::new(crate::emulator_get::button(&way))).on_hover_text(match &way {
                                        crate::emulator_get::Way::Download => crate::i18n::tf!("Its latest release, from {}, unpacked beside Limoniter's settings", emulator.website),
                                        crate::emulator_get::Way::Command(command) => crate::i18n::tf!("Runs {command} in the Terminal panel"),
                                        crate::emulator_get::Way::Page => emulator.website.to_string(),
                                    }).clicked() {
                                        get_wanted = Some((*emulator, way));
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
                    if let Some((emulator, _)) = &state.download {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(crate::i18n::tf!("Downloading {}\u{2026}", emulator.name));
                        });
                    }
                    if !state.get_note.is_empty() {
                        ui.label(RichText::new(&state.get_note).color(theme::text_dim()));
                    }
                    match super::retro_host::getting_section(ui, &mut state.retro) {
                        Some(super::retro_host::GetAsk::ChooseHelper) => choose_helper = true,
                        Some(super::retro_host::GetAsk::SetUpAmiga) => set_up_amiga = true,
                        Some(super::retro_host::GetAsk::GetBios) => get_bios = true,
                        None => {}
                    }
                }
            }
            crate::fit::Part::Buttons => {
                ui.separator();
                if names_clash {
                    ui.colored_label(theme::rainbow_mistake(), crate::i18n::tr("Two devices have the same name."));
                } else if let Some(problem) = &first_problem {
                    ui.colored_label(theme::rainbow_mistake(), problem);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!names_clash && first_problem.is_none(), egui::Button::new(crate::i18n::tr("Done"))).clicked() {
                        done = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        close = true;
                    }
                });
            }
        });
        if let Some((machine, target)) = f9_change {
            self.change_default(&machine, &target);
        }
        if let Some(machine) = f9_forget {
            self.forget_default(&machine);
        }
        if get_bios {
            self.open_bios_get(None);
        }
        if set_up_amiga {
            self.open_amiga_setup();
        }
        if install_next {
            self.open_next_install();
        }
        if let Some(ask) = pi_ask {
            self.pi_setup_start(ask);
        }
        if choose_helper
            && let Some(said) = self.choose_retro_helper()
            && let Dialog::Devices(state) = &mut self.dialog
        {
            state.retro.note = said;
        }
        if let Some((emulator, way)) = get_wanted {
            match way {
                crate::emulator_get::Way::Download => {
                    let (send, receive) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = send.send(crate::emulator_get::download(emulator));
                    });
                    if let Dialog::Devices(state) = &mut self.dialog {
                        state.download = Some((emulator, receive));
                        state.get_note.clear();
                    }
                }
                crate::emulator_get::Way::Command(command) => {
                    if self.terminal.is_none() {
                        self.toggle_terminal();
                    }
                    self.terminal_hidden = false;
                    if let Some(terminal) = self.terminal.as_mut() {
                        terminal.send(format!("{command}\r").as_bytes());
                    }
                    if let Dialog::Devices(state) = &mut self.dialog {
                        state.get_note = crate::i18n::tf!("{command} is running in the Terminal panel. When it's done, Find emulators adds {}.", emulator.name);
                    }
                }
                crate::emulator_get::Way::Page => {
                    if let Err(problem) = crate::platform::open_web_page(emulator.website) {
                        warn(&problem);
                    }
                    if let Dialog::Devices(state) = &mut self.dialog {
                        state.get_note = crate::i18n::tf!("Once {} is installed, Find emulators adds it.", emulator.name);
                    }
                }
            }
        }
        if let Some(key) = forget {
            deploy::forget_password(&key);
            self.sends.passwords.remove(&key);
        }
        if done && let Dialog::Devices(state) = &mut self.dialog {
            let devices = std::mem::take(&mut state.devices);
            let typed = std::mem::take(&mut state.password);
            let keep = state.keep;
            if !typed.is_empty()
                && let Some(device) = devices.get(state.selected).cloned()
            {
                self.keep_send_password(&device, &typed, keep);
            }
            // Renamed devices keep what was last sent to them.
            for (_, device_name, _) in &mut self.sends.last {
                if !devices.iter().any(|d| d.name == *device_name)
                    && let Some(old) = self.sends.devices.iter().find(|d| d.name == *device_name)
                    && let Some(renamed) = devices.iter().find(|d| d.place == old.place && !self.sends.devices.iter().any(|o| o.name == d.name))
                {
                    device_name.clone_from(&renamed.name);
                }
            }
            self.sends.devices = devices;
            self.close_dialog();
            self.save_settings_if_changed();
            return true;
        }
        if close {
            self.close_dialog();
        }
        true
    }
}

/// The fields for one device.
#[allow(clippy::too_many_arguments, reason = "each is a different part of the box's state")]
fn device_editor(ui: &mut Ui, device: &mut Device, drives: &[deploy::Drive], password: &mut String, keep: &mut bool, forget: &mut Option<String>, told: &mut String) {
    egui::Grid::new("device-fields").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Name:"));
        ui.add(egui::TextEdit::singleline(&mut device.name).desired_width(320.0));
        ui.end_row();
        ui.label(crate::i18n::tr("Kind:"));
        let mut kind = device.place.kind();
        egui::ComboBox::from_id_salt("device-kind").width(320.0).selected_text(crate::i18n::tr(Place::KINDS[kind])).show_ui(ui, |ui| {
            for (n, title) in Place::KINDS.iter().enumerate() {
                ui.selectable_value(&mut kind, n, crate::i18n::tr(title));
            }
        });
        if kind != device.place.kind() {
            device.place = Place::blank(kind);
            password.clear();
        }
        ui.end_row();
        let hint = |text: &str| RichText::new(text.to_string()).color(theme::text_faint());
        match &mut device.place {
            Place::Card { label, folder } => {
                ui.label(crate::i18n::tr("Volume label:"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(label).hint_text(crate::i18n::tr("GOTEK")).desired_width(160.0));
                    egui::ComboBox::from_id_salt("device-drives").selected_text(crate::i18n::tr("Plugged in now")).width(150.0).show_ui(ui, |ui| {
                        if drives.is_empty() {
                            ui.label(crate::i18n::tr("Nothing found"));
                        }
                        for drive in drives {
                            let shown = if drive.label.is_empty() { format!("{} (no label)", drive.root.display()) } else { format!("{}  {}", drive.label, drive.root.display()) };
                            if ui.add_enabled(!drive.label.is_empty(), egui::Button::selectable(false, shown)).clicked() {
                                label.clone_from(&drive.label);
                            }
                        }
                    });
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Folder on it:"));
                ui.add(egui::TextEdit::singleline(folder).hint_text(crate::i18n::tr("Blank for the top, or GAMES/NEW")).desired_width(320.0));
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                ui.checkbox(&mut device.eject, crate::i18n::tr("Eject the card once the file is on it"));
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                note(ui, hint("Found by its label, whichever drive letter or mount point it has today."));
                ui.end_row();
            }
            Place::Folder { path } => {
                ui.label(crate::i18n::tr("Folder:"));
                ui.horizontal(|ui| {
                    let mut text = path.display().to_string();
                    if ui.add(egui::TextEdit::singleline(&mut text).desired_width(250.0)).changed() {
                        *path = PathBuf::from(text);
                    }
                    if ui.button(crate::i18n::tr("Browse\u{2026}")).clicked()
                        && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("Send to this folder")).pick_folder()
                    {
                        *path = folder;
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                note(ui, hint("A shared network folder, an emulator's folder, or a TNFS server's folder for FujiNet."));
                ui.end_row();
            }
            Place::Sftp { address, key_file } => {
                ui.label(crate::i18n::tr("Address:"));
                ui.add(egui::TextEdit::singleline(address).hint_text(crate::i18n::tr("sftp://root@mister/media/fat/games")).desired_width(320.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Key file:"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(key_file).hint_text(crate::i18n::tr("None: sign in with a password")).desired_width(250.0));
                    if ui.button(crate::i18n::tr("Browse\u{2026}")).clicked()
                        && let Some(file) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Private key")).pick_file()
                    {
                        *key_file = file.display().to_string();
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                note(ui, hint("A password is asked for when sending, the first time. The server's key is checked as for remote files."));
                ui.end_row();
            }
            Place::Ftp { host, port, user, folder } => {
                ui.label(crate::i18n::tr("Address:"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(host).hint_text(crate::i18n::tr("192.168.1.64")).desired_width(200.0));
                    ui.label(crate::i18n::tr("Port:"));
                    ui.add(egui::DragValue::new(port).range(1..=65535));
                });
                ui.end_row();
                ui.label(crate::i18n::tr("User:"));
                ui.add(egui::TextEdit::singleline(user).hint_text(crate::i18n::tr("Blank for anonymous")).desired_width(200.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Folder:"));
                ui.add(egui::TextEdit::singleline(folder).hint_text(crate::i18n::tr("/Usb0/games")).desired_width(320.0));
                ui.end_row();
                password_row(ui, &device.place, password, keep, forget);
                ui.label(crate::i18n::tr(""));
                note(ui, hint("Plain FTP sends the password unprotected, so use it only on your own network."));
                ui.end_row();
            }
            Place::NextSync { folder, inbox, run } => {
                ui.label(crate::i18n::tr("Folder on the Next:"));
                ui.add(egui::TextEdit::singleline(folder).hint_text(crate::i18n::tr("/dot, or /games/mine")).desired_width(320.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Files from the Next go to:"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(inbox).hint_text(crate::i18n::tr("A folder here, for .sync -send")).desired_width(240.0));
                    if ui.button(crate::i18n::tr("Browse\u{2026}")).clicked()
                        && let Some(found) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("Folder for files from the Next")).pick_folder()
                    {
                        *inbox = found.display().to_string();
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                note(ui, hint(&crate::i18n::tf!("Sending makes the file ready, and the Next fetches it over Wi-Fi when .sync is run on it: .sync {} the first time, and then just .sync. With .sync5 (from ZX-Next-Unite) listening, the Next's card is a remote folder here (Open remote file, next://next/) and sending goes straight to it. Limoniter listens on port {} while this device exists, and it has to be reachable.",
                    deploy::local_address().unwrap_or_else(|| crate::i18n::tr("this computer's address").into()),
                    deploy::NEXTSYNC_PORT
                )));
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                ui.checkbox(run, crate::i18n::tr("Send and run")).on_hover_text(crate::i18n::tr("Every send to this device also sends a launcher that starts the program"));
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                note(ui, hint(&crate::i18n::tf!("Nothing on the Next starts what .sync fetches, so Send and run sends two files: the program, and a small BASIC launcher, {launcher}, that loads and starts it (a BASIC program, a .nex, a .tap, or a .sna, .snx or .z80 snapshot; anything else is sent as a plain copy). On the Next, type LOAD \"/limoniter/syncrun\" instead of .sync: it fetches what's waiting and then starts it. Install NextSync on the Next's SD card puts syncrun there. Once per change. .sync5 in its live mode can't start programs: press BREAK first and LOAD \"{launcher}\", or use the classic .sync for this. A Next on the debug cable (DeZog's dezogif) runs and debugs programs directly, with Run on machine (F9) instead.", launcher = crate::next_run::LAUNCHER)));
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                ui.hyperlink_to(crate::i18n::tr("Get NextSync's .sync (NextSync 1.1 or later), from Jari Komppa's page"), deploy::NEXTSYNC_URL)
                    .on_hover_text(crate::i18n::tr("Copy the .sync file from its download into C:/dot on the Next's card"));
                ui.end_row();
            }
            Place::Ultimate { host } => {
                ui.label(crate::i18n::tr("Address:"));
                ui.add(egui::TextEdit::singleline(host).hint_text(crate::i18n::tr("192.168.1.64")).desired_width(200.0));
                ui.end_row();
                password_row(ui, &device.place, password, keep, forget);
                ui.label(crate::i18n::tr(""));
                note(ui, hint("Runs .prg and .crt files, plays .sid and .mod tunes, and puts .d64, .g64, .d71, .g71 and .d81 disks in drive A, straight away. Needs firmware 3.11 or later, with the web remote control service on. A password is only needed if the Ultimate has a network password."));
                ui.end_row();
            }
            Place::NextCable { port } => {
                ui.label(crate::i18n::tr("Serial port:"));
                ui.add(egui::TextEdit::singleline(port).hint_text(if cfg!(windows) { "COM8" } else { "/dev/ttyUSB0" }).desired_width(200.0));
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                note(ui, hint("Runs and debugs Z80 source on a real Next, as DeZog does: the Next needs dezogif as its NMI ROM (machines/next/enNextMf.rom, from DeZog's dezogif releases) and a USB serial cable that can do 921600 baud, on the Joy 2 port (GND 8, the cable's RX to 7, its TX to 9) or the UART pins. Press the Next's NMI button once before running. Or host:port for dezogif over Wi-Fi."));
                ui.end_row();
            }
            Place::Emulator { emulator, program, options } => {
                ui.label(crate::i18n::tr("Emulator:"));
                let known = crate::emulators::by_id(emulator);
                egui::ComboBox::from_id_salt("device-emulator").width(320.0).selected_text(known.map_or("Choose one", |e| e.name)).show_ui(ui, |ui| {
                    for each in crate::emulators::KNOWN {
                        if ui.selectable_label(emulator == each.id, each.name).clicked() && emulator != each.id {
                            *emulator = each.id.to_string();
                            program.clear();
                        }
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Program:"));
                ui.horizontal(|ui| {
                    let mut text = program.display().to_string();
                    if ui.add(egui::TextEdit::singleline(&mut text).desired_width(200.0)).changed() {
                        *program = PathBuf::from(text);
                    }
                    if ui.button(crate::i18n::tr("Choose\u{2026}")).clicked()
                        && let Some(chosen) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("The emulator's program")).pick_file()
                    {
                        *program = chosen;
                    }
                    if let Some(known) = known
                        && ui.button(crate::i18n::tr("Find")).on_hover_text(crate::i18n::tr("Looks where it's usually installed")).clicked()
                    {
                        match crate::emulators::find_installed().into_iter().find(|(e, _)| e.id == known.id) {
                            Some((_, found)) => *program = found,
                            None => *told = crate::i18n::tf!("{} wasn't found. It's at {}", known.name, known.website),
                        }
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Extra options:"));
                ui.add(egui::TextEdit::singleline(options).hint_text(crate::i18n::tr("Added to its command line")).desired_width(320.0));
                ui.end_row();
                if known.is_some_and(|k| k.id == "vamos") {
                    crate::amiga_vamos::settings_rows(ui, &hint);
                } else if let Some(known) = known.filter(|k| k.machines.contains(&crate::running::Machine::Amiga)) {
                    crate::amiga_run::settings_rows(ui, &hint, known.id);
                }
                if known.is_some_and(|k| k.id == "hatari") {
                    crate::st_run::settings_rows(ui, &hint, program);
                }
                if known.is_some_and(|k| k.id == "xroar") {
                    crate::dragon_run::settings_rows(ui, &hint);
                }
                if let Some(known) = known {
                    ui.label(crate::i18n::tr(""));
                    let machines: Vec<&str> = known.machines.iter().map(|m| m.name()).collect();
                    let formats: Vec<&str> = known.formats.iter().map(|f| f.ending()).collect();
                    let reached = match known.link {
                        crate::emulators::Link::None => "",
                        _ => " While it runs, Limoniter can read and change its memory and screen.",
                    };
                    note(ui, hint(&crate::i18n::tf!("Runs programs for the {}, from .{} files.{reached}", machines.join(", "), formats.join(", ."))));
                    ui.end_row();
                    if !told.is_empty() {
                        ui.label(crate::i18n::tr(""));
                        note(ui, RichText::new(told.clone()).color(theme::rainbow_mistake()));
                        ui.end_row();
                    }
                }
                return;
            }
            Place::PiStick { host, user, key_file, image, folder } => super::wifi_stick_host::stick_rows(ui, host, user, key_file, image, folder, &hint),
            Place::FlashAir { host, folder } => super::wifi_stick_host::flashair_rows(ui, host, folder, &hint),
            Place::Command { line } => {
                ui.label(crate::i18n::tr("Command line:"));
                ui.add(egui::TextEdit::multiline(line).hint_text(crate::i18n::tr("x64sc -autostart {file}")).desired_rows(2).desired_width(320.0));
                ui.end_row();
                ui.label(crate::i18n::tr(""));
                note(ui, hint(&crate::i18n::tf!("Run by {} with a copy of the file. {{file}} is the copy's full path, {{name}} its name and {{folder}} its folder. A program still running after five seconds, such as an emulator, is left to run.", crate::platform::SHELL_NAME)));
                ui.end_row();
            }
        }
        ui.label(crate::i18n::tr("Write text as:"));
        let chosen = device.preset.as_deref().and_then(codec::preset_by_id).map_or("The file as it's saved", |preset| preset.name);
        egui::ComboBox::from_id_salt("device-preset").width(320.0).selected_text(chosen).show_ui(ui, |ui| {
            ui.selectable_value(&mut device.preset, None, crate::i18n::tr("The file as it's saved"));
            for preset in &codec::PRESETS {
                ui.selectable_value(&mut device.preset, Some(preset.id.to_string()), preset.name);
            }
        });
        ui.end_row();
        ui.label(crate::i18n::tr(""));
        note(ui, hint("Changes the character set and line endings of the copy sent, never the file itself."));
        ui.end_row();
    });
}

/// A line of help in the device's fields, wrapped to the width of the fields.
pub(super) fn note(ui: &mut Ui, text: RichText) {
    ui.scope(|ui| {
        ui.set_max_width(330.0);
        ui.add(egui::Label::new(text).wrap());
    });
}

fn password_row(ui: &mut Ui, place: &Place, password: &mut String, keep: &mut bool, forget: &mut Option<String>) {
    let Some(key) = place.secret_key() else {
        return;
    };
    ui.label(crate::i18n::tr("Password:"));
    ui.horizontal(|ui| {
        let kept = deploy::stored_password(&key).is_some();
        ui.add(egui::TextEdit::singleline(password).password(true).hint_text(if kept { "Kept; type to change it" } else { "If one is needed" }).desired_width(160.0));
        ui.checkbox(keep, crate::i18n::tr("Remember it")).on_hover_text(crate::i18n::tf!("Kept in {}, not in Limoniter's settings", crate::platform::CREDENTIAL_STORE));
        if kept && ui.small_button(crate::i18n::tr("Forget it")).clicked() {
            *forget = Some(key);
        }
    });
    ui.end_row();
}

#[cfg(test)]
#[path = "deploy_host_tests.rs"]
mod tests;

