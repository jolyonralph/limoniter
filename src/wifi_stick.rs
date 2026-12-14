//! Wi-Fi USB sticks and Wi-Fi SD cards, as places Send to device sends to: the file goes straight to the real
//! machine's floppy emulator or SD slot over Wi-Fi, with no swapping of sticks.
//!
//! - A Raspberry Pi Zero W or Zero 2 W, plugged into a Gotek (or a synth, or anything else that reads a USB stick)
//!   by its USB OTG socket, shows a disk image file on its own card as a USB stick, with Linux's mass-storage gadget
//!   (`dwc2` and `g_mass_storage`). Limoniter reaches it over SSH. To put a file on the stick, the file is copied to
//!   the Pi first, then the stick is taken away from the machine (as if pulled out), the image opened on the Pi,
//!   the file copied in, the image closed and flushed, and the stick given back, so the machine finds the new file
//!   as it would on a stick plugged in again. The image is never written while the machine has it.
//! - A Toshiba FlashAir SD card takes files through its own web interface (`upload.cgi`), after it's been told to
//!   keep the machine's side from writing (`WRITEPROTECT=ON`), so the two never write to the card at once.
//!
//! The steps of a send are said as they go, for the Send box and the status bar to show.

use crate::deploy::{Failure, Payload, Stamp};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// Where the Pi stick's image is opened on the Pi while a file is put on it.
pub const MOUNT: &str = "/mnt/limoniter-stick";
/// The folder, in the signing-in user's home on the Pi, that a file waits in before it goes on the stick.
pub const STAGE: &str = ".limoniter-send";
/// The image a new Pi stick uses: the name the MagPi's "smart USB flash drive" gives it, so a Pi set up that way
/// works as it is.
pub const DEFAULT_IMAGE: &str = "/piusb.bin";
/// How the gadget is loaded: the image as a removable, writable stick. `stall=0` is what most guides use, as some
/// hosts don't cope with the gadget stalling its USB pipes.
pub const GADGET_OPTIONS: &str = "removable=1 ro=0 stall=0";
/// The files the Pi's setup writes, so they're found again, and named for what made them.
pub const BOOT_MODULES: &str = "/etc/modules-load.d/limoniter-stick.conf";
pub const BOOT_OPTIONS: &str = "/etc/modprobe.d/limoniter-stick.conf";
/// ADF On-The-Go's warning about the +5V line between the Pi and the machine, which the Pi stick's settings pass on.
pub const ADFOTG_URL: &str = "https://github.com/zalewa/adfotg/blob/master/HARDWARE_DAMAGE_RISK.txt";
/// A slow Pi Zero can take a while over making an image or flushing it; each command is given this long.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(180);

/// Puts text in single quotes for the Pi's shell, so spaces and the like in a path are kept as they are.
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A folder on the stick (as GAMES/NEW, or "" for its top) and a name in it, as a path under where it's opened.
pub fn on_stick(folder: &str, name: &str) -> String {
    let folder = folder.trim().replace('\\', "/");
    let folder = folder.trim_matches('/');
    if folder.is_empty() { format!("{MOUNT}/{name}") } else { format!("{MOUNT}/{folder}/{name}") }
}

/// The folder a path on the Pi is in.
fn folder_of(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some(("", _)) => "/",
        Some((folder, _)) => folder,
        None => ".",
    }
}

// ---------- Talking to the Pi ----------

/// What runs commands on the Pi and copies files to it: SSH for a real Pi, or a stand-in for the tests.
pub trait Shell {
    /// Runs a command on the Pi: its exit status, and what it printed on either stream.
    fn run(&mut self, command: &str) -> Result<(i32, String), String>;
    /// Copies what's sent to a file on the Pi (a path from the signing-in user's home), counting as it goes.
    fn put(&mut self, payload: &Payload, remote: &str, done: &AtomicU64, stop: &AtomicBool) -> Result<(), String>;
}

/// A Pi reached over SSH, signed in as remote files and the SSH terminal do.
pub struct SshShell {
    session: ssh2::Session,
}

impl SshShell {
    pub fn open(site: &crate::remote::Site, secret: &crate::remote::Secret, known: &crate::remote::KnownHosts) -> Result<SshShell, crate::remote::Refused> {
        let session = crate::remote::open_session(site, secret, known)?;
        session.set_timeout(COMMAND_TIMEOUT.as_millis() as u32);
        Ok(SshShell { session })
    }
}

impl Shell for SshShell {
    fn run(&mut self, command: &str) -> Result<(i32, String), String> {
        let mut channel = self.session.channel_session().map_err(|e| e.to_string())?;
        // Both streams together, as a terminal would show them, so a failure's words come back with it.
        channel.handle_extended_data(ssh2::ExtendedData::Merge).map_err(|e| e.to_string())?;
        channel.exec(command).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        channel.read_to_end(&mut out).map_err(|e| e.to_string())?;
        channel.wait_close().map_err(|e| e.to_string())?;
        let status = channel.exit_status().map_err(|e| e.to_string())?;
        Ok((status, String::from_utf8_lossy(&out).into_owned()))
    }

    fn put(&mut self, payload: &Payload, remote: &str, done: &AtomicU64, stop: &AtomicBool) -> Result<(), String> {
        let sftp = self.session.sftp().map_err(|e| crate::i18n::tf!("The Pi doesn't offer SFTP: {e}"))?;
        let folder = folder_of(remote);
        if folder != "." && sftp.stat(std::path::Path::new(folder)).is_err() {
            sftp.mkdir(std::path::Path::new(folder), 0o700).map_err(|e| crate::i18n::tf!("Couldn't make {folder} on the Pi: {e}"))?;
        }
        let mut file = sftp.create(std::path::Path::new(remote)).map_err(|e| crate::i18n::tf!("Couldn't make {remote} on the Pi: {e}"))?;
        crate::deploy::pump(&mut *payload.reader().map_err(|e| e.to_string())?, &mut file, done, stop)?;
        file.flush().map_err(|e| e.to_string())?;
        Ok(())
    }
}

// ---------- What's on the Pi now ----------

/// What a look at the Pi found, before sending: who's signed in, how its stick is shown, and the image.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// Signed in as root, so nothing needs sudo.
    pub root: bool,
    /// sudo works without a password, as it does for a Raspberry Pi OS's first user.
    pub sudo: bool,
    /// The `g_mass_storage` gadget is loaded: the machine has a stick.
    pub module: bool,
    /// The image file the loaded gadget shows, as its parameter says.
    pub module_file: String,
    /// Gadgets made in configfs with a mass-storage part: each gadget's folder, and the file its stick shows.
    pub gadgets: Vec<(String, String)>,
    /// The image's size, if it's there.
    pub image: Option<u64>,
    /// The image is still open where Limoniter opens it, from a send that didn't finish.
    pub mounted: bool,
}

/// How the stick is taken away from the machine and given back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// The gadget module is unloaded and loaded again: to the machine, the stick is pulled out and put back.
    Module,
    /// A gadget made in configfs (its folder) is unbound from the USB port and bound again, which is the same.
    Gadget(String),
}

/// The command that looks at the Pi for a send.
pub fn probe_command(image: &str) -> String {
    let image = quote(image);
    [
        "echo uid=$(id -u)".to_string(),
        "sudo -n true 2>/dev/null && echo sudo=yes".into(),
        "[ -e /sys/module/g_mass_storage ] && echo module=yes".into(),
        "[ -e /sys/module/g_mass_storage/parameters/file ] && echo \"module_file=$(cat /sys/module/g_mass_storage/parameters/file)\"".into(),
        "for f in /sys/kernel/config/usb_gadget/*/functions/mass_storage.*/lun.0/file; do [ -e \"$f\" ] && echo \"gadget=${f%%/functions/*} $(cat \"$f\")\"; done 2>/dev/null".into(),
        format!("[ -f {image} ] && echo image=$(stat -c %s {image})"),
        format!("mountpoint -q {} 2>/dev/null && echo mounted=yes", quote(MOUNT)),
        "true".into(),
    ]
    .join("\n")
}

impl Probe {
    pub fn read(text: &str) -> Probe {
        let mut probe = Probe::default();
        for line in text.lines() {
            let Some((key, value)) = line.trim_end().split_once('=') else { continue };
            match key {
                "uid" => probe.root = value.trim() == "0",
                "sudo" => probe.sudo = value == "yes",
                "module" => probe.module = value == "yes",
                "module_file" => probe.module_file = value.trim().to_string(),
                "gadget" => {
                    if let Some((folder, file)) = value.split_once(' ') {
                        probe.gadgets.push((folder.to_string(), file.to_string()));
                    }
                }
                "image" => probe.image = value.trim().parse().ok(),
                "mounted" => probe.mounted = value == "yes",
                _ => {}
            }
        }
        probe
    }

    /// How a command is run as root: as it is when signed in as root, else through sudo, which mustn't ask for a
    /// password (there's nobody to type it).
    pub fn as_root(&self, user: &str) -> Result<fn(&str) -> String, String> {
        if self.root {
            Ok(|script| format!("sh -c {}", quote(script)))
        } else if self.sudo {
            Ok(|script| format!("sudo -n sh -c {}", quote(script)))
        } else {
            Err(crate::i18n::tf!("{user} can't use sudo on the Pi without typing a password, which Limoniter can't do for it. Sign in as the Pi's first user (Raspberry Pi OS lets that one use sudo freely), or as root."))
        }
    }

    /// How the stick is shown, for an image: a configfs gadget showing it, or the module.
    pub fn way(&self, image: &str) -> Result<Way, String> {
        if let Some((folder, _)) = self.gadgets.iter().find(|(_, file)| file.trim() == image) {
            return Ok(Way::Gadget(folder.clone()));
        }
        // A gadget of the person's own, showing something else, has the port: the module couldn't be loaded.
        if let Some((_, other)) = self.gadgets.iter().find(|(_, file)| !file.trim().is_empty()) {
            return Err(crate::i18n::tf!("The Pi's USB port is showing {other} as its stick, through a gadget set up in configfs, not {image}. Choose that as the image, or take that gadget away first."));
        }
        // The gadget showing another image (from ADF On-The-Go, say) is left as it is rather than swapped for this one.
        if self.module && !self.module_file.is_empty() && self.module_file != image {
            return Err(crate::i18n::tf!("The Pi is showing {} to the machine as its stick, not {image}. Choose that as the stick's image in the device's settings, or take it away on the Pi first (sudo modprobe -r g_mass_storage).", self.module_file));
        }
        Ok(Way::Module)
    }
}

/// The command that takes the stick away from the machine, and checks it's gone.
pub fn take_away(way: &Way) -> String {
    match way {
        Way::Module => "if [ -e /sys/module/g_mass_storage ]; then modprobe -r g_mass_storage; fi; [ ! -e /sys/module/g_mass_storage ]".into(),
        Way::Gadget(folder) => {
            let udc = quote(&format!("{folder}/UDC"));
            format!("[ -z \"$(cat {udc})\" ] || echo '' > {udc}; [ -z \"$(cat {udc})\" ]")
        }
    }
}

/// The command that gives the stick back to the machine.
pub fn give_back(way: &Way, image: &str) -> String {
    match way {
        Way::Module => format!("[ -e /sys/module/g_mass_storage ] || modprobe g_mass_storage file={} {GADGET_OPTIONS}", quote(image)),
        Way::Gadget(folder) => {
            let udc = quote(&format!("{folder}/UDC"));
            format!("[ -n \"$(cat {udc})\" ] || ls /sys/class/udc | head -n 1 > {udc}")
        }
    }
}

/// Where the filing system starts in an image, from its first sector: 0 for an image that's all one filing system
/// (as `mkfs.vfat` makes, and most guides do), or the first partition's start for one with a partition table.
pub fn partition_offset(sector: &[u8]) -> Result<u64, String> {
    if sector.len() < 512 || sector[510..512] != [0x55, 0xAA] {
        return Ok(0);
    }
    // A FAT or exFAT boot sector has the same signature as a partition table: told apart by its jump and its
    // sector size.
    let bytes_per_sector = u16::from_le_bytes([sector[11], sector[12]]);
    if &sector[3..11] == b"EXFAT   " || (matches!(sector[0], 0xEB | 0xE9) && matches!(bytes_per_sector, 512 | 1024 | 2048 | 4096)) {
        return Ok(0);
    }
    for entry in sector[446..510].chunks(16) {
        let kind = entry[4];
        let start = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]);
        if kind == 0xEE {
            return Err(crate::i18n::tr("The stick's image has a GPT partition table, which Limoniter doesn't open. Make it with one FAT partition, or none.").into());
        }
        if kind != 0 && start != 0 {
            return Ok(u64::from(start) * 512);
        }
    }
    Ok(0)
}

/// Reads the bytes `od -An -tx1` prints.
fn from_hex_dump(text: &str) -> Vec<u8> {
    text.split_whitespace().filter_map(|word| u8::from_str_radix(word, 16).ok()).collect()
}

/// Reads `stat -c '%s %Y'`.
fn stamp_from(text: &str) -> Option<Stamp> {
    let mut words = text.split_whitespace();
    Some(Stamp { size: words.next()?.parse().ok()?, modified: words.next()?.parse().ok()? })
}

/// Everything one send to a Pi stick needs to know.
pub struct StickSend<'a> {
    pub user: &'a str,
    pub image: &'a str,
    pub folder: &'a str,
    pub name: &'a str,
    pub payload: &'a Payload,
    /// The file there as last sent from here, if it was; see `deploy::write_into`.
    pub expected: Option<Option<Stamp>>,
    pub force: bool,
}

/// Puts a file on a Pi stick: copied to the Pi first; then the stick taken away from the machine, the image
/// opened, the file put in it, the image closed and flushed, and the stick given back. Each step is said as it's
/// begun. Once the stick is taken away it's given back whatever goes wrong, except if the image couldn't be closed:
/// then it's kept from the machine, as the two writing to it at once would spoil it.
pub fn send_to_stick(shell: &mut dyn Shell, job: &StickSend, done: &AtomicU64, stop: &AtomicBool, say: &dyn Fn(String)) -> Result<Stamp, Failure> {
    let failed = |text: String| Failure::Failed(text);
    let run = |shell: &mut dyn Shell, command: &str| -> Result<String, String> {
        match shell.run(command)? {
            (0, out) => Ok(out),
            (status, out) => Err(if out.trim().is_empty() { crate::i18n::tf!("It stopped with status {status}.") } else { out.trim().to_string() }),
        }
    };
    say(crate::i18n::tr("Looking at the Pi\u{2026}").into());
    let probe = Probe::read(&run(shell, &probe_command(job.image)).map_err(|e| failed(crate::i18n::tf!("Couldn't look at the Pi.\n\n{e}")))?);
    let root = probe.as_root(job.user).map_err(failed)?;
    if probe.image.is_none() {
        return Err(failed(crate::i18n::tf!("There's no {} on the Pi to be the stick. Set the Pi up first: Retro, Send to device, Manage devices, then Set the Pi up.", job.image)));
    }
    let way = probe.way(job.image).map_err(failed)?;
    // Copied over first, while the machine still has its stick, as Wi-Fi is the slow part.
    let staged = format!("{STAGE}/{}", job.name);
    say(crate::i18n::tf!("Copying {} to the Pi\u{2026}", job.name));
    shell.put(job.payload, &staged, done, stop).map_err(|e| failed(crate::i18n::tf!("Couldn't copy {} to the Pi.\n\n{e}", job.name)))?;
    // The staged copy is reached as root, so by its full path.
    let home = run(shell, "printf %s \"$HOME\"").map_err(failed)?;
    let staged_full = format!("{}/{staged}", home.trim_end_matches('/'));
    let target = on_stick(job.folder, job.name);
    let temp = format!("{target}{}", crate::deploy::TEMP_ENDING);
    let mount = quote(MOUNT);

    // From here the stick is away from the machine until it's given back.
    let mut closed = true;
    let result = (|| -> Result<Stamp, Failure> {
        if probe.mounted {
            run(shell, &root(&format!("umount {mount}"))).map_err(|e| failed(crate::i18n::tf!("The stick's image was left open on the Pi by an earlier send, and couldn't be closed.\n\n{e}")))?;
        }
        say(crate::i18n::tr("Taking the stick away from the machine\u{2026}").into());
        run(shell, &root(&take_away(&way))).map_err(|e| failed(crate::i18n::tf!("The Pi couldn't take the stick away from the machine, so nothing was written to it.\n\n{e}")))?;
        say(crate::i18n::tr("Opening the stick's image on the Pi\u{2026}").into());
        let sector = from_hex_dump(&run(shell, &root(&format!("head -c 512 {} | od -An -v -tx1", quote(job.image)))).map_err(failed)?);
        let offset = partition_offset(&sector).map_err(failed)?;
        let options = if offset == 0 { "loop".to_string() } else { format!("loop,offset={offset}") };
        run(shell, &root(&format!("mkdir -p {mount} && mount -o {options} {} {mount}", quote(job.image)))).map_err(|e| failed(crate::i18n::tf!("Couldn't open {} on the Pi.\n\n{e}", job.image)))?;
        let inside = (|| -> Result<Stamp, Failure> {
            if !job.force {
                let there = run(shell, &root(&format!("stat -c '%s %Y' {} 2>/dev/null || true", quote(&target)))).ok().and_then(|out| stamp_from(&out));
                match job.expected {
                    // Sent before: it should still be as it was left. The machine may have written to it since.
                    Some(was) if there.is_some() && there != was => return Err(Failure::Changed),
                    None if there.is_some() => return Err(Failure::AlreadyThere),
                    _ => {}
                }
            }
            say(crate::i18n::tf!("Putting {} on the stick\u{2026}", job.name));
            // Under a temporary name first, then renamed, so the stick never has half a file.
            let copy = format!("mkdir -p {folder} && cp {from} {temp} && mv -f {temp} {target} && stat -c '%s %Y' {target}", folder = quote(folder_of(&target)), from = quote(&staged_full), temp = quote(&temp), target = quote(&target));
            let out = run(shell, &root(&copy)).map_err(|e| {
                let _ = shell.run(&root(&format!("rm -f {}", quote(&temp))));
                failed(crate::i18n::tf!("Couldn't put {} on the stick.\n\n{e}", job.name))
            })?;
            stamp_from(&out).ok_or_else(|| failed(crate::i18n::tf!("{} isn't on the stick after putting it there.", job.name)))
        })();
        say(crate::i18n::tr("Closing the image\u{2026}").into());
        if let Err(e) = run(shell, &root(&format!("sync; umount {mount} || {{ sleep 2; sync; umount {mount}; }}"))) {
            closed = false;
            return Err(failed(crate::i18n::tf!("The stick's image couldn't be closed on the Pi, so the stick hasn't been given back to the machine: the two writing to it at once would spoil it. Close it on the Pi (sudo umount {MOUNT}) and send again.\n\n{e}")));
        }
        say(crate::i18n::tr("Flushing it to the Pi's card\u{2026}").into());
        run(shell, "sync").map_err(failed)?;
        inside
    })();
    let given = if closed {
        say(crate::i18n::tr("Giving the stick back to the machine\u{2026}").into());
        run(shell, &root(&give_back(&way, job.image)))
    } else {
        Ok(String::new())
    };
    let _ = shell.run(&format!("rm -f {}", quote(&staged)));
    match (result, given) {
        (Ok(stamp), Ok(_)) => Ok(stamp),
        (Ok(_), Err(e)) => Err(failed(crate::i18n::tf!("{} is on the stick, but the Pi couldn't give the stick back to the machine. Is the Pi set up as a stick? (Set the Pi up, in the device's settings.)\n\n{e}", job.name))),
        (Err(failure), Ok(_)) => Err(failure),
        (Err(Failure::Failed(text)), Err(e)) => Err(failed(crate::i18n::tf!("{text}\n\nThe Pi couldn't give the stick back to the machine either:\n{e}"))),
        (Err(failure), Err(_)) => Err(failure),
    }
}

// ---------- Setting the Pi up ----------

/// What a look at the Pi found, for setting it up as a stick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PiState {
    /// The Pi's model, as it names itself.
    pub model: String,
    pub root: bool,
    pub sudo: bool,
    /// Its config.txt (in /boot/firmware since Raspberry Pi OS Bookworm, /boot before), and what's in it.
    pub config_file: String,
    pub config: String,
    /// The USB port can be a device now: the overlay is working.
    pub udc: bool,
    pub module: bool,
    /// Something already loads the gadget when the Pi starts (Limoniter's setup, or a guide's).
    pub boot: bool,
    /// What Limoniter's own options file says, if it's there.
    pub options: String,
    /// The image's size, if it's there, and the room left where it goes, in KB.
    pub image: Option<u64>,
    pub free_kb: Option<u64>,
    /// Other gadgets that would have the USB port: modules such as g_ether, or configfs gadgets.
    pub others: Vec<String>,
    pub mkfs: bool,
}

/// The command that looks at the Pi for setting it up.
pub fn setup_probe_command(image: &str) -> String {
    let q = quote(image);
    let folder = quote(folder_of(image));
    [
        "echo \"model=$(tr -d '\\000' 2>/dev/null < /proc/device-tree/model)\"".to_string(),
        "echo uid=$(id -u)".into(),
        "sudo -n true 2>/dev/null && echo sudo=yes".into(),
        "[ -n \"$(ls /sys/class/udc 2>/dev/null)\" ] && echo udc=yes".into(),
        "[ -e /sys/module/g_mass_storage ] && echo module=yes".into(),
        "grep -qs g_mass_storage /etc/modules /etc/modules-load.d/*.conf /etc/rc.local && echo boot=yes".into(),
        format!("[ -f {BOOT_OPTIONS} ] && echo \"options=$(cat {BOOT_OPTIONS} | tr '\\n' ' ')\""),
        format!("[ -f {q} ] && echo image=$(stat -c %s {q})"),
        format!("echo free=$(df -Pk {folder} 2>/dev/null | awk 'NR==2 {{print $4}}')"),
        "for m in /sys/module/g_*; do [ -e \"$m\" ] && [ \"${m##*/}\" != g_mass_storage ] && echo other=${m##*/}; done".into(),
        "for g in /sys/kernel/config/usb_gadget/*; do [ -d \"$g\" ] && echo \"gadget=$g $(cat \"$g\"/functions/mass_storage.*/lun.0/file 2>/dev/null | head -n 1)\"; done".into(),
        "PATH=$PATH:/sbin:/usr/sbin command -v mkfs.vfat >/dev/null && echo mkfs=yes".into(),
        "for c in /boot/firmware/config.txt /boot/config.txt; do if [ -f \"$c\" ]; then echo config_file=$c; echo ---config---; cat \"$c\"; break; fi; done".into(),
        "true".into(),
    ]
    .join("\n")
}

impl PiState {
    pub fn read(text: &str, image: &str) -> PiState {
        let mut state = PiState::default();
        let (head, config) = text.split_once("---config---\n").map_or((text, ""), |(head, config)| (head, config));
        state.config = config.to_string();
        for line in head.lines() {
            let Some((key, value)) = line.trim_end().split_once('=') else { continue };
            match key {
                "model" => state.model = value.trim().to_string(),
                "uid" => state.root = value.trim() == "0",
                "sudo" => state.sudo = value == "yes",
                "udc" => state.udc = value == "yes",
                "module" => state.module = value == "yes",
                "boot" => state.boot = value == "yes",
                "options" => state.options = value.trim().to_string(),
                "image" => state.image = value.trim().parse().ok(),
                "free" => state.free_kb = value.trim().parse().ok(),
                "other" => state.others.push(value.trim().to_string()),
                // A configfs gadget is another's unless it shows this very image.
                "gadget" => {
                    let (folder, file) = value.split_once(' ').unwrap_or((value, ""));
                    if file.trim() != image {
                        state.others.push(folder.rsplit('/').next().unwrap_or(folder).to_string());
                    }
                }
                "mkfs" => state.mkfs = value == "yes",
                "config_file" => state.config_file = value.trim().to_string(),
                _ => {}
            }
        }
        state
    }

    /// Whether config.txt turns the dwc2 overlay on for this Pi: a `dtoverlay=dwc2` line that isn't for host mode,
    /// in no section, in [all], or in a section for a model ([pi0], [pi02], [pi4]…). The default config.txt has
    /// one for host mode under [cm5], which doesn't count.
    pub fn overlay_on(config: &str) -> bool {
        let mut applies = true;
        for line in config.lines() {
            let line = line.trim();
            if let Some(section) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
                let section = section.trim().to_ascii_lowercase();
                applies = section == "all" || section.starts_with("pi");
                continue;
            }
            if applies && let Some(value) = line.strip_prefix("dtoverlay=") {
                let mut parts = value.split(',');
                if parts.next().map(str::trim) == Some("dwc2") && !parts.any(|part| part.replace(' ', "") == "dr_mode=host") {
                    return true;
                }
            }
        }
        false
    }

    /// Whether this model has a USB socket that can be a device (a stick) rather than only a host.
    pub fn can_be_a_stick(&self) -> bool {
        let model = self.model.to_ascii_lowercase();
        model.is_empty() || ["zero", "model a", "pi 4", "pi 5", "compute module", "400", "500"].iter().any(|word| model.contains(word))
    }
}

/// One change setting the Pi up makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The dwc2 overlay added to config.txt, so the USB socket can be a device.
    Overlay,
    /// The gadget loaded when the Pi starts, showing the image.
    Boot,
    /// A new image made: its size in MB.
    Image(u64),
    /// The gadget loaded now, as the overlay is already working.
    LoadNow,
    /// The Pi restarted, for a new overlay to take effect.
    Restart,
}

/// What setting the Pi up would change, and anything standing in the way. Nothing to change means it's set up.
pub fn plan(state: &PiState, image: &str, size_mb: u64) -> (Vec<Change>, Vec<String>) {
    let mut changes = Vec::new();
    let mut problems = Vec::new();
    if !state.root && !state.sudo {
        problems.push(crate::i18n::tr("The user signed in as can't use sudo without typing a password, so Limoniter can't change anything on the Pi. Sign in as the Pi's first user, or as root.").into());
        return (changes, problems);
    }
    if !state.can_be_a_stick() {
        problems.push(crate::i18n::tf!("A {} has USB sockets for plugging things into, not one that can be a stick. A Pi Zero W, Zero 2 W, A+, 4 or 5 can be one.", state.model));
    }
    let others = state.others.join(", ");
    if !others.is_empty() {
        problems.push(crate::i18n::tf!("The Pi's USB socket is already used by {others} (perhaps for networking over USB, as rpi-usb-gadget does). A stick needs it to itself, so the gadget is left alone: switch that off first (sudo rpi-usb-gadget off, for that one)."));
    }
    let overlay = PiState::overlay_on(&state.config);
    if !overlay {
        if state.config_file.is_empty() {
            problems.push(crate::i18n::tr("The Pi's config.txt wasn't found (in /boot/firmware or /boot), so the USB socket can't be set up. Is it a Raspberry Pi running Raspberry Pi OS?").into());
        } else {
            changes.push(Change::Overlay);
        }
    }
    let ours_names_another = !state.options.is_empty() && !state.options.contains(&format!("file={image} ")) && !state.options.ends_with(&format!("file={image}"));
    if others.is_empty() && (!state.boot || ours_names_another) {
        changes.push(Change::Boot);
    }
    if state.image.is_none() {
        let wanted_kb = size_mb * 1024 + 16 * 1024;
        match state.free_kb {
            Some(free) if free < wanted_kb => problems.push(crate::i18n::tf!("There's only {} MB free on the Pi's card, not enough for a {size_mb} MB image. Choose a smaller size.", free / 1024)),
            _ if !state.mkfs => problems.push(crate::i18n::tr("The Pi has no mkfs.vfat to make the image with: install dosfstools on it (sudo apt install dosfstools).").into()),
            _ => changes.push(Change::Image(size_mb)),
        }
    }
    if others.is_empty() && state.udc && !state.module && overlay {
        changes.push(Change::LoadNow);
    }
    if changes.contains(&Change::Overlay) {
        changes.push(Change::Restart);
    }
    (changes, problems)
}

/// What a change does, in words, for the person to agree to.
pub fn describe(change: &Change, state: &PiState, image: &str) -> String {
    match change {
        Change::Overlay => crate::i18n::tf!("Add dtoverlay=dwc2,dr_mode=peripheral to {}, so the Pi's USB socket can be a stick rather than a host.", state.config_file),
        Change::Boot => crate::i18n::tf!("Show {image} as the stick whenever the Pi starts: write {BOOT_MODULES} (load dwc2 and g_mass_storage) and {BOOT_OPTIONS} (which image, writable, removable)."),
        Change::Image(size) => crate::i18n::tf!("Make {image}: a {} FAT32 image, empty, to be the stick.", size_words(*size)),
        Change::LoadNow => crate::i18n::tf!("Show {image} to the machine as a stick now."),
        Change::Restart => crate::i18n::tr("Restart the Pi, for the USB socket's new setting to take effect. It's back on Wi-Fi in a minute or so.").into(),
    }
}

/// A size in MB, as 256 MB or 4 GB.
pub fn size_words(mb: u64) -> String {
    if mb >= 1024 && mb.is_multiple_of(1024) { format!("{} GB", mb / 1024) } else { format!("{mb} MB") }
}

/// The sizes offered for a new image, in MB.
pub const SIZES: [u64; 5] = [256, 1024, 2048, 4096, 8192];

/// The command, run as root, that makes a change.
pub fn change_command(change: &Change, state: &PiState, image: &str) -> String {
    let q = quote(image);
    match change {
        Change::Overlay => format!("cp {config} {config}.limoniter-old && printf '\\n# Added by Limoniter, so the USB socket can be a stick.\\n[all]\\ndtoverlay=dwc2,dr_mode=peripheral\\n' >> {config}", config = quote(&state.config_file)),
        Change::Boot => format!(
            "printf 'dwc2\\ng_mass_storage\\n' > {BOOT_MODULES} && printf '%s\\n' {} > {BOOT_OPTIONS}",
            quote(&format!("options g_mass_storage file={image} {GADGET_OPTIONS}"))
        ),
        Change::Image(size) => format!("mkdir -p {folder} && {{ fallocate -l {size}M {q} || dd if=/dev/zero of={q} bs=1M count=0 seek={size}; }} && PATH=$PATH:/sbin:/usr/sbin mkfs.vfat -F 32 -n LIMONITER {q} || {{ rm -f {q}; false; }}", folder = quote(folder_of(image))),
        Change::LoadNow => format!("modprobe g_mass_storage file={q} {GADGET_OPTIONS}"),
        // Left to happen a moment after, so the command has answered by then.
        Change::Restart => "(sleep 2; systemctl reboot) >/dev/null 2>&1 &".into(),
    }
}

/// Looks at the Pi for setting it up.
pub fn look_for_setup(shell: &mut dyn Shell, image: &str) -> Result<PiState, String> {
    match shell.run(&setup_probe_command(image))? {
        (0, out) => Ok(PiState::read(&out, image)),
        (status, out) => Err(crate::i18n::tf!("Looking at the Pi stopped with status {status}.\n\n{}", out.trim())),
    }
}

/// Makes the changes in turn, saying each, and stops at the first that fails.
pub fn set_up(shell: &mut dyn Shell, state: &PiState, image: &str, changes: &[Change], say: &dyn Fn(String)) -> Result<(), String> {
    let as_root = |script: &str| if state.root { format!("sh -c {}", quote(script)) } else { format!("sudo -n sh -c {}", quote(script)) };
    for change in changes {
        say(describe(change, state, image));
        match shell.run(&as_root(&change_command(change, state, image))) {
            Ok((0, _)) => {}
            // The Pi going away as it restarts is what was asked for.
            Err(_) if *change == Change::Restart => {}
            Ok((status, out)) => return Err(crate::i18n::tf!("{}\n\nThat failed (status {status}): {}", describe(change, state, image), out.trim())),
            Err(e) => return Err(crate::i18n::tf!("{}\n\nThat failed: {e}", describe(change, state, image))),
        }
    }
    Ok(())
}

// ---------- Toshiba FlashAir ----------

/// A FAT date and time (the date in the top 16 bits), as FlashAir's FTIME takes them, for a local time.
pub fn fat_time(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> u32 {
    let date = ((year.clamp(1980, 2107) - 1980) as u32) << 9 | month << 5 | day;
    let time = hour << 11 | minute << 5 | (second / 2);
    date << 16 | time
}

/// Now, as a FAT date and time.
fn fat_now() -> u32 {
    use chrono::{Datelike, Timelike};
    let now = chrono::Local::now();
    fat_time(now.year(), now.month(), now.day(), now.hour(), now.minute(), now.second())
}

/// A folder on the card, as FlashAir names it: from /, with no / at the end.
pub fn card_folder(folder: &str) -> String {
    let folder = folder.trim().replace('\\', "/");
    let folder = folder.trim_matches('/');
    if folder.is_empty() { "/".into() } else { format!("/{folder}") }
}

/// Splits host:port, for a card reached on a port other than 80.
fn host_and_port(host: &str) -> (&str, u16) {
    match host.trim().rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && p.parse::<u16>().is_ok() => (h, p.parse().unwrap_or(80)),
        _ => (host.trim(), 80),
    }
}

/// Escapes a path for a URL's query, as FlashAir reads it.
fn url_escape(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// One HTTP request to the card, and its status and body. FlashAir's little server closes each connection after
/// answering.
fn http(host: &str, method: &str, path: &str, content_type: Option<&str>, body: &[&[u8]], done: Option<&AtomicU64>) -> Result<(u16, String), String> {
    let (host_only, port) = host_and_port(host);
    let length: usize = body.iter().map(|part| part.len()).sum();
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {host_only}\r\nConnection: close\r\n");
    if let Some(kind) = content_type {
        request += &format!("Content-Type: {kind}\r\nContent-Length: {length}\r\n");
    }
    request += "\r\n";
    let mut stream = crate::deploy::connect_tcp(host_only, port)?;
    stream.set_read_timeout(Some(Duration::from_secs(60))).ok();
    let mut send = || -> std::io::Result<()> {
        stream.write_all(request.as_bytes())?;
        for part in body {
            for chunk in part.chunks(64 * 1024) {
                stream.write_all(chunk)?;
                if let Some(done) = done {
                    done.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                }
            }
        }
        stream.flush()
    };
    send().map_err(|e| crate::i18n::tf!("The connection to {host} was lost.\n\n{e}"))?;
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    let answer = String::from_utf8_lossy(&answer).into_owned();
    let status = answer.split(' ').nth(1).and_then(|code| code.parse().ok()).ok_or_else(|| crate::i18n::tf!("{host} didn't answer as a FlashAir does."))?;
    let body = answer.split_once("\r\n\r\n").map_or(String::new(), |(_, body)| body.to_string());
    Ok((status, body))
}

/// Asks upload.cgi to do one thing, which it answers SUCCESS to.
fn upload_cgi(host: &str, query: &str) -> Result<(), String> {
    let (status, body) = http(host, "GET", &format!("/upload.cgi?{query}"), None, &[], None)?;
    if status == 200 && body.trim().eq_ignore_ascii_case("SUCCESS") {
        return Ok(());
    }
    if status == 404 {
        return Err(crate::i18n::tf!("{host} has no upload.cgi. Is it a FlashAir W-03 or W-04?"));
    }
    Err(crate::i18n::tf!("{host} said {} to {query}. Uploads have to be switched on in the card's settings: UPLOAD=1 in SD_WLAN/CONFIG.", body.trim()))
}

/// What's in a folder on the card, from command.cgi's list: each file's name, and its size and FAT date and time as
/// a stamp.
pub fn flashair_list(host: &str, folder: &str) -> Result<Vec<(String, Stamp, bool)>, String> {
    let (status, body) = http(host, "GET", &format!("/command.cgi?op=100&DIR={}", url_escape(folder)), None, &[], None)?;
    if status != 200 {
        return Err(crate::i18n::tf!("{host} wouldn't list {folder} (HTTP {status})."));
    }
    Ok(read_list(&body))
}

/// Reads command.cgi's list: a WLANSD_FILELIST line, then folder,name,size,attributes,date,time a line.
pub fn read_list(body: &str) -> Vec<(String, Stamp, bool)> {
    body.lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with("WLANSD_FILELIST"))
        .filter_map(|line| {
            // A name can have commas in it, so the numbers are taken from the end.
            let mut parts = line.trim_end().rsplitn(5, ',');
            let time: u64 = parts.next()?.trim().parse().ok()?;
            let date: u64 = parts.next()?.trim().parse().ok()?;
            let attributes: u32 = parts.next()?.trim().parse().ok()?;
            let size: u64 = parts.next()?.trim().parse().ok()?;
            let (_, name) = parts.next()?.split_once(',')?;
            Some((name.to_string(), Stamp { size, modified: date << 16 | time }, attributes & 0x10 != 0))
        })
        .collect()
}

/// Sends a file to a FlashAir: the card checked for a file of the same name, told to keep the machine from
/// writing, told where it goes and when it's from, and then sent it. The card's own list is read back after.
#[allow(clippy::too_many_arguments, reason = "each is a different part of the send")]
pub fn flashair_send(host: &str, folder: &str, name: &str, payload: &Payload, expected: Option<Option<Stamp>>, force: bool, done: &AtomicU64, say: &dyn Fn(String)) -> Result<Stamp, Failure> {
    let failed = |text: String| Failure::Failed(text);
    let folder = card_folder(folder);
    say(crate::i18n::tf!("Looking in {folder} on the card\u{2026}"));
    let find = |list: &[(String, Stamp, bool)]| list.iter().find(|(n, _, is_folder)| n.eq_ignore_ascii_case(name) && !is_folder).map(|(_, stamp, _)| *stamp);
    // A folder that isn't there yet lists as nothing.
    let there = flashair_list(host, &folder).map_err(failed).map(|list| find(&list))?;
    if !force {
        match expected {
            Some(was) if there.is_some() && there != was => return Err(Failure::Changed),
            None if there.is_some() => return Err(Failure::AlreadyThere),
            _ => {}
        }
    }
    say(crate::i18n::tr("Keeping the machine from writing to the card\u{2026}").into());
    upload_cgi(host, "WRITEPROTECT=ON").map_err(failed)?;
    upload_cgi(host, &format!("UPDIR={}", url_escape(&folder))).map_err(failed)?;
    upload_cgi(host, &format!("FTIME=0x{:08X}", fat_now())).map_err(failed)?;
    say(crate::i18n::tf!("Sending {name}\u{2026}"));
    let data = payload.all().map_err(|e| failed(e.to_string()))?;
    let boundary = "limoniter-f1a5a1r-7c3e";
    let safe: String = name.chars().filter(|c| *c != '"' && !c.is_control()).collect();
    let head = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe}\"\r\nContent-Type: application/octet-stream\r\n\r\n");
    let tail = format!("\r\n--{boundary}--\r\n");
    let (status, body) = http(host, "POST", "/upload.cgi", Some(&format!("multipart/form-data; boundary={boundary}")), &[head.as_bytes(), &data, tail.as_bytes()], Some(done)).map_err(failed)?;
    // What the card says to an upload isn't documented, so the list read back after is what's believed.
    if status != 200 {
        let said = body.trim().chars().take(300).collect::<String>();
        return Err(failed(crate::i18n::tf!("{host} didn't take {name} (HTTP {status}).\n\n{said}")));
    }
    say(crate::i18n::tr("Checking it arrived\u{2026}").into());
    let list = flashair_list(host, &folder).map_err(failed)?;
    match find(&list) {
        Some(stamp) if stamp.size == data.len() as u64 => Ok(stamp),
        Some(stamp) => Err(failed(crate::i18n::tf!("{name} on the card is {} bytes, not the {} sent. Send it again.", stamp.size, data.len()))),
        None => Err(failed(crate::i18n::tf!("{name} isn't in {folder} on the card after sending it. A FlashAir makes the last folder of a path but not those above it, and one with firmware 1.x keeps names to 8.3 (GAME.ADF)."))),
    }
}

#[cfg(test)]
#[path = "wifi_stick_tests.rs"]
pub(crate) mod tests;
