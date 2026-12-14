use super::*;
use crate::deploy::{Device, Place};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

fn bytes(data: &[u8]) -> Payload {
    Payload::Bytes(Arc::new(data.to_vec()))
}

/// A FAT boot sector, as `mkfs.vfat` writes at the start of an image with no partition table.
fn fat_sector() -> Vec<u8> {
    let mut sector = vec![0u8; 512];
    sector[..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
    sector[3..11].copy_from_slice(b"mkfs.fat");
    sector[11..13].copy_from_slice(&512u16.to_le_bytes());
    sector[13] = 8;
    sector[510] = 0x55;
    sector[511] = 0xAA;
    sector
}

/// As `od -An -v -tx1` prints bytes.
fn hex_dump(data: &[u8]) -> String {
    data.chunks(16).map(|line| line.iter().map(|b| format!(" {b:02x}")).collect::<String>() + "\n").collect()
}

/// Checks a command's shell grammar, and that of the script inside it when it's run as root, with the shell here.
#[cfg(unix)]
fn grammar(command: &str) -> Result<(), String> {
    let check = |script: &str| {
        let out = crate::platform::command("sh").args(["-n", "-c", script]).output().map_err(|e| e.to_string())?;
        if out.status.success() { Ok(()) } else { Err(format!("{script}\n{}", String::from_utf8_lossy(&out.stderr))) }
    };
    check(command)?;
    if let Some(quoted) = command.strip_prefix("sudo -n sh -c ").or_else(|| command.strip_prefix("sh -c ")) {
        // The shell takes the quotes off, as it would on the Pi.
        let out = crate::platform::command("sh").args(["-c", &format!("printf %s {quoted}")]).output().map_err(|e| e.to_string())?;
        check(&String::from_utf8_lossy(&out.stdout))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn grammar(_: &str) -> Result<(), String> {
    Ok(())
}

/// What a command sent to the Pi does, for following the order they come in.
fn step_of(command: &str) -> &'static str {
    if command.contains("echo uid=") {
        "look"
    } else if command.contains("$HOME") {
        "home"
    } else if command.contains("modprobe -r") || command.contains("echo '' >") || command.contains("echo '\\'''\\'' >") {
        "take away"
    } else if command.contains("head -c 512") {
        "read sector"
    } else if command.contains("mount -o") {
        "open"
    } else if command.contains("|| true") {
        "check"
    } else if command.contains("mv -f") {
        "copy"
    } else if command.contains("sync; umount") {
        "close"
    } else if command.contains("umount") {
        "tidy"
    } else if command == "sync" {
        "sync"
    } else if command.contains("modprobe g_mass_storage") || command.contains("/sys/class/udc") {
        "give back"
    } else if command.starts_with("rm -f") && command.contains(STAGE) {
        "remove staged"
    } else if command.contains("rm -f") {
        "remove temp"
    } else {
        "other"
    }
}

/// A Pi set up as a stick, as far as the commands sent to it go: it answers each as a Pi would, keeps the steps
/// in the order they came, checks each command's grammar, and fails the steps it's told to.
struct FakePi {
    probe: String,
    /// What stat says of the file on the stick before it's replaced: "" for no file.
    there: String,
    fail: Vec<&'static str>,
    steps: Vec<&'static str>,
    commands: Vec<String>,
}

impl FakePi {
    fn new(probe: &str) -> FakePi {
        FakePi { probe: probe.into(), there: String::new(), fail: Vec::new(), steps: Vec::new(), commands: Vec::new() }
    }
}

impl Shell for FakePi {
    fn run(&mut self, command: &str) -> Result<(i32, String), String> {
        grammar(command).map_err(|e| format!("bad grammar: {e}"))?;
        let step = step_of(command);
        self.steps.push(step);
        self.commands.push(command.to_string());
        if self.fail.contains(&step) {
            return Ok((1, format!("{step} went wrong")));
        }
        Ok((
            0,
            match step {
                "look" => self.probe.clone(),
                "home" => "/home/ann".into(),
                "read sector" => hex_dump(&fat_sector()),
                "check" => self.there.clone(),
                "copy" => "6 1765630000\n".into(),
                _ => String::new(),
            },
        ))
    }

    fn put(&mut self, payload: &Payload, remote: &str, done: &AtomicU64, _: &AtomicBool) -> Result<(), String> {
        self.steps.push("put");
        self.commands.push(format!("put {remote}"));
        if self.fail.contains(&"put") {
            return Err("Wi-Fi went away".into());
        }
        done.store(payload.len(), Ordering::Relaxed);
        Ok(())
    }
}

const SET_UP: &str = "uid=1000\nsudo=yes\nmodule=yes\nmodule_file=/piusb.bin\nimage=1073741824\n";

fn send(pi: &mut FakePi, expected: Option<Option<Stamp>>, force: bool) -> (Result<Stamp, Failure>, Vec<String>) {
    let payload = bytes(b"ADFADF");
    let job = StickSend { user: "ann", image: "/piusb.bin", folder: "GAMES/", name: "game.adf", payload: &payload, expected, force };
    let said = Mutex::new(Vec::new());
    let result = send_to_stick(pi, &job, &AtomicU64::new(0), &AtomicBool::new(false), &|step| said.lock().unwrap().push(step));
    (result, said.into_inner().unwrap())
}

#[test]
fn a_file_goes_on_the_pi_stick_only_while_the_machine_hasnt_got_it() {
    let mut pi = FakePi::new(SET_UP);
    let (result, said) = send(&mut pi, None, false);
    assert_eq!(result.unwrap(), Stamp { size: 6, modified: 1_765_630_000 });
    // Copied over first, while the machine still has the stick; then taken away, written, closed, flushed, given back.
    assert_eq!(pi.steps, ["look", "put", "home", "take away", "read sector", "open", "check", "copy", "close", "sync", "give back", "remove staged"]);
    assert_eq!(said.len(), 8, "{said:?}");
    assert!(said[2].contains("Taking the stick away") && said[7].contains("Giving the stick back"), "{said:?}");
    let copy = &pi.commands[7];
    assert!(copy.starts_with("sudo -n sh -c "), "{copy}");
    assert!(copy.contains("/home/ann/.limoniter-send/game.adf") && copy.contains("/mnt/limoniter-stick/GAMES/game.adf.limoniter-tmp") && copy.contains("/mnt/limoniter-stick/GAMES/game.adf"), "{copy}");
    assert_eq!(pi.commands[1], "put .limoniter-send/game.adf");
    // A stick with no partition table is opened as it is; the gadget is given back writable and removable.
    assert!(pi.commands[5].contains("mount -o loop ") && !pi.commands[5].contains("offset"), "{}", pi.commands[5]);
    assert!(pi.commands[10].contains("modprobe g_mass_storage file=") && pi.commands[10].contains("removable=1 ro=0"), "{}", pi.commands[10]);
}

#[test]
fn the_stick_is_given_back_whatever_goes_wrong() {
    for (failing, missing) in [("take away", "open"), ("open", "copy"), ("copy", "nothing"), ("sync", "nothing")] {
        let mut pi = FakePi::new(SET_UP);
        pi.fail = vec![failing];
        let (result, _) = send(&mut pi, None, false);
        let Err(Failure::Failed(text)) = result else { panic!("{failing} should fail the send") };
        assert!(text.contains("went wrong"), "{failing}: {text}");
        assert_eq!(pi.steps.iter().filter(|s| **s == "give back").count(), 1, "{failing}: {:?}", pi.steps);
        assert!(!pi.steps.contains(&missing), "{failing}: {:?}", pi.steps);
        // Opened, it's closed before the stick goes back.
        if pi.steps.contains(&"open") && failing != "open" {
            let close = pi.steps.iter().position(|s| *s == "close").unwrap();
            assert!(close < pi.steps.iter().position(|s| *s == "give back").unwrap());
        }
    }
    // A copy that fails part way leaves no half file on the stick.
    let mut pi = FakePi::new(SET_UP);
    pi.fail = vec!["copy"];
    let _ = send(&mut pi, None, false);
    assert!(pi.steps.contains(&"remove temp"));
    // Nothing reached the Pi: the stick was never taken away.
    let mut pi = FakePi::new(SET_UP);
    pi.fail = vec!["put"];
    let (result, _) = send(&mut pi, None, false);
    assert!(matches!(result, Err(Failure::Failed(text)) if text.contains("Wi-Fi went away")));
    assert_eq!(pi.steps, ["look", "put"]);
}

#[test]
fn an_image_that_wont_close_is_kept_from_the_machine() {
    let mut pi = FakePi::new(SET_UP);
    pi.fail = vec!["close"];
    let (result, _) = send(&mut pi, None, false);
    let Err(Failure::Failed(text)) = result else { panic!("it fails") };
    assert!(text.contains("hasn't been given back"), "{text}");
    assert!(!pi.steps.contains(&"give back"), "{:?}", pi.steps);
}

#[test]
fn a_file_changed_on_the_stick_is_left_alone_and_the_stick_given_back() {
    let sent = Stamp { size: 6, modified: 1_765_630_000 };
    // The machine has written to it since: asked about, not replaced.
    let mut pi = FakePi::new(SET_UP);
    pi.there = "901120 1765639999\n".into();
    let (result, _) = send(&mut pi, Some(Some(sent)), false);
    assert_eq!(result.unwrap_err(), Failure::Changed);
    assert!(!pi.steps.contains(&"copy") && pi.steps.contains(&"close") && pi.steps.contains(&"give back"), "{:?}", pi.steps);
    // As it was left: replaced without asking.
    let mut pi = FakePi::new(SET_UP);
    pi.there = "6 1765630000\n".into();
    assert!(send(&mut pi, Some(Some(sent)), false).0.is_ok());
    // Never sent from here, but there: asked about; unless forced.
    let mut pi = FakePi::new(SET_UP);
    pi.there = "6 1765630000\n".into();
    assert_eq!(send(&mut pi, None, false).0.unwrap_err(), Failure::AlreadyThere);
    let mut pi = FakePi::new(SET_UP);
    pi.there = "6 1765630000\n".into();
    let (result, _) = send(&mut pi, None, true);
    assert!(result.is_ok() && !pi.steps.contains(&"check"), "{:?}", pi.steps);
}

#[test]
fn a_pi_not_ready_is_left_as_it_is() {
    // No password-free sudo: nothing is done at all.
    let mut pi = FakePi::new("uid=1000\nmodule=yes\nimage=100\n");
    let (result, _) = send(&mut pi, None, false);
    assert!(matches!(result, Err(Failure::Failed(text)) if text.contains("sudo")));
    assert_eq!(pi.steps, ["look"]);
    // No image: set the Pi up first.
    let mut pi = FakePi::new("uid=0\n");
    assert!(matches!(send(&mut pi, None, false).0, Err(Failure::Failed(text)) if text.contains("Set the Pi up")));
    // Showing another image (ADF On-The-Go's, say): left as it is.
    let mut pi = FakePi::new("uid=0\nmodule=yes\nmodule_file=/var/lib/adfotg/mount_images/disk.img\nimage=100\n");
    assert!(matches!(send(&mut pi, None, false).0, Err(Failure::Failed(text)) if text.contains("disk.img")));
    assert_eq!(pi.steps, ["look"]);
    // Root needs no sudo; an image left open by an earlier send is closed first.
    let mut pi = FakePi::new("uid=0\nmodule=yes\nimage=100\nmounted=yes\n");
    assert!(send(&mut pi, None, false).0.is_ok());
    assert_eq!(&pi.steps[..5], ["look", "put", "home", "tidy", "take away"]);
    assert!(pi.commands[3].starts_with("sh -c "), "{}", pi.commands[3]);
}

#[test]
fn a_gadget_made_in_configfs_is_unplugged_and_plugged_in_again() {
    let probe = Probe::read("uid=1000\nsudo=yes\ngadget=/sys/kernel/config/usb_gadget/stick /piusb.bin\nimage=5\n");
    assert_eq!(probe.way("/piusb.bin"), Ok(Way::Gadget("/sys/kernel/config/usb_gadget/stick".into())));
    assert!(take_away(&Way::Gadget("/g".into())).contains("echo '' > '/g/UDC'"));
    assert!(give_back(&Way::Gadget("/g".into()), "/piusb.bin").contains("/sys/class/udc"));
    let mut pi = FakePi::new("uid=1000\nsudo=yes\ngadget=/sys/kernel/config/usb_gadget/stick /piusb.bin\nimage=5\n");
    assert!(send(&mut pi, None, false).0.is_ok());
    assert!(pi.commands.iter().all(|c| !c.contains("modprobe")), "{:?}", pi.commands);
    // A gadget of the person's own showing something else has the port.
    let probe = Probe::read("uid=0\ngadget=/sys/kernel/config/usb_gadget/g1 /home/ann/other.img\n");
    assert!(probe.way("/piusb.bin").unwrap_err().contains("other.img"));
    assert_eq!(Probe::read("uid=0\n").way("/piusb.bin"), Ok(Way::Module));
}

#[test]
fn an_images_partition_is_found() {
    assert_eq!(partition_offset(&fat_sector()), Ok(0));
    assert_eq!(partition_offset(&[0u8; 512]), Ok(0));
    assert_eq!(partition_offset(&[]), Ok(0));
    // A partition table, its one FAT32 partition starting at sector 2048.
    let mut mbr = vec![0u8; 512];
    mbr[446 + 4] = 0x0C;
    mbr[446 + 8..446 + 12].copy_from_slice(&2048u32.to_le_bytes());
    mbr[510] = 0x55;
    mbr[511] = 0xAA;
    assert_eq!(partition_offset(&mbr), Ok(2048 * 512));
    mbr[446 + 4] = 0xEE;
    assert!(partition_offset(&mbr).is_err());
    let mut exfat = fat_sector();
    exfat[3..11].copy_from_slice(b"EXFAT   ");
    exfat[0] = 0;
    assert_eq!(partition_offset(&exfat), Ok(0));
    assert_eq!(from_hex_dump(&hex_dump(&mbr)), mbr);
}

#[test]
fn the_commands_are_good_shell() {
    for command in [probe_command("/piusb.bin"), setup_probe_command("/home/ann/my stick.img"), take_away(&Way::Module), give_back(&Way::Module, "/it's.bin")] {
        grammar(&command).unwrap();
    }
    let state = PiState { config_file: "/boot/firmware/config.txt".into(), ..PiState::default() };
    for change in [Change::Overlay, Change::Boot, Change::Image(256), Change::LoadNow, Change::Restart] {
        grammar(&change_command(&change, &state, "/piusb.bin")).unwrap();
    }
    assert_eq!(quote("it's"), "'it'\\''s'");
    assert_eq!(on_stick("", "A.ADF"), "/mnt/limoniter-stick/A.ADF");
    assert_eq!(on_stick("\\GAMES\\NEW\\", "A.ADF"), "/mnt/limoniter-stick/GAMES/NEW/A.ADF");
}

/// The look and the setup's commands, run for real by the shell here in a folder standing in for the Pi's.
#[cfg(unix)]
#[test]
fn making_the_image_and_the_boot_files_works_in_a_real_shell() {
    let dir = std::env::temp_dir().join(format!("limoniter-pistick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let image = dir.join("piusb.bin").display().to_string();
    let config = dir.join("config.txt");
    std::fs::write(&config, "[cm5]\ndtoverlay=dwc2,dr_mode=host\n\n[all]\n").unwrap();
    let state = PiState { config_file: config.display().to_string(), ..PiState::default() };
    let run = |script: &str| crate::platform::command("sh").args(["-c", script]).output().unwrap();
    // The overlay goes in, with the old file kept.
    assert!(run(&change_command(&Change::Overlay, &state, &image)).status.success());
    let after = std::fs::read_to_string(&config).unwrap();
    assert!(PiState::overlay_on(&after) && after.contains("dtoverlay=dwc2,dr_mode=peripheral"), "{after}");
    assert!(dir.join("config.txt.limoniter-old").is_file());
    // The image, if this computer has mkfs.vfat as a Pi does.
    let has_mkfs = run("PATH=$PATH:/sbin:/usr/sbin command -v mkfs.vfat").status.success();
    if has_mkfs {
        let out = run(&change_command(&Change::Image(256), &state, &image));
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::fs::metadata(&image).unwrap().len(), 256 * 1024 * 1024);
        let head = std::fs::read(&image).unwrap()[..512].to_vec();
        assert_eq!(partition_offset(&head), Ok(0));
        assert_eq!(&head[82..90], b"FAT32   ");
        // The look finds it, and its size.
        let looked = run(&setup_probe_command(&image));
        let found = PiState::read(&String::from_utf8_lossy(&looked.stdout), &image);
        assert_eq!(found.image, Some(256 * 1024 * 1024));
        assert!(found.free_kb.is_some_and(|kb| kb > 0));
        let probe = Probe::read(&String::from_utf8_lossy(&run(&probe_command(&image)).stdout));
        assert_eq!(probe.image, Some(256 * 1024 * 1024));
        assert!(!probe.mounted);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- Setting the Pi up ----------

/// Raspberry Pi OS's own config.txt, as Bookworm and Trixie have it: dwc2 is in it, but only for a CM5, as a host.
const STOCK_CONFIG: &str = "dtparam=audio=on\ncamera_auto_detect=1\n\n[cm4]\notg_mode=1\n\n[cm5]\ndtoverlay=dwc2,dr_mode=host\n\n[all]\n";

fn fresh_pi() -> String {
    format!("model=Raspberry Pi Zero 2 W Rev 1.0\nuid=1000\nsudo=yes\nfree=20000000\nmkfs=yes\nconfig_file=/boot/firmware/config.txt\n---config---\n{STOCK_CONFIG}")
}

#[test]
fn a_fresh_pi_would_be_set_up_and_one_set_up_left_alone() {
    let state = PiState::read(&fresh_pi(), "/piusb.bin");
    assert_eq!(state.model, "Raspberry Pi Zero 2 W Rev 1.0");
    assert!(!PiState::overlay_on(&state.config), "the CM5's host-mode overlay doesn't count");
    let (changes, problems) = plan(&state, "/piusb.bin", 1024);
    assert_eq!(changes, [Change::Overlay, Change::Boot, Change::Image(1024), Change::Restart]);
    assert!(problems.is_empty(), "{problems:?}");
    // What would change is said before anything is.
    let words: Vec<String> = changes.iter().map(|c| describe(c, &state, "/piusb.bin")).collect();
    assert!(words[0].contains("/boot/firmware/config.txt") && words[2].contains("1 GB FAT32"), "{words:?}");
    // Set up already: nothing to do.
    let set_up = format!("model=Raspberry Pi Zero W Rev 1.1\nuid=1000\nsudo=yes\nudc=yes\nmodule=yes\nboot=yes\noptions=options g_mass_storage file=/piusb.bin removable=1 ro=0 stall=0\nimage=1073741824\nfree=100\nconfig_file=/boot/firmware/config.txt\n---config---\n{STOCK_CONFIG}dtoverlay=dwc2,dr_mode=peripheral\n");
    let state = PiState::read(&set_up, "/piusb.bin");
    assert_eq!(plan(&state, "/piusb.bin", 1024), (vec![], vec![]));
    // Set up by the MagPi's guide (dwc2 alone, g_mass_storage in rc.local): left as it is too.
    let magpi = "uid=1000\nsudo=yes\nudc=yes\nmodule=yes\nboot=yes\nimage=2147483648\nconfig_file=/boot/config.txt\n---config---\ndtoverlay=dwc2\n";
    assert_eq!(plan(&PiState::read(magpi, "/piusb.bin"), "/piusb.bin", 1024), (vec![], vec![]));
    // The overlay working but nothing loading the gadget: it's loaded at start and now, with no restart.
    let half = "uid=0\nudc=yes\nimage=5\nconfig_file=/boot/firmware/config.txt\n---config---\n[pi02]\ndtoverlay=dwc2\n";
    assert_eq!(plan(&PiState::read(half, "/piusb.bin"), "/piusb.bin", 1024).0, [Change::Boot, Change::LoadNow]);
    // Limoniter's own options naming another image are written again.
    let moved = "uid=0\nudc=yes\nmodule=yes\nboot=yes\noptions=options g_mass_storage file=/old.bin removable=1\nimage=5\nconfig_file=/boot/firmware/config.txt\n---config---\ndtoverlay=dwc2\n";
    assert_eq!(plan(&PiState::read(moved, "/piusb.bin"), "/piusb.bin", 1024).0, [Change::Boot]);
}

#[test]
fn a_pi_that_cant_be_a_stick_says_why() {
    // USB networking has the port: the gadget's left alone, though the image can still be made.
    let state = PiState::read(&(fresh_pi().replace("free=", "other=g_ether\nfree=")), "/piusb.bin");
    let (changes, problems) = plan(&state, "/piusb.bin", 1024);
    assert!(!changes.contains(&Change::Boot) && changes.contains(&Change::Image(1024)), "{changes:?}");
    assert!(problems[0].contains("g_ether"), "{problems:?}");
    // A configfs gadget showing something else counts as another's; one showing this image doesn't.
    let state = PiState::read("uid=0\ngadget=/sys/kernel/config/usb_gadget/pi4usb \n", "/piusb.bin");
    assert_eq!(state.others, ["pi4usb"]);
    assert!(PiState::read("uid=0\ngadget=/sys/kernel/config/usb_gadget/s /piusb.bin\n", "/piusb.bin").others.is_empty());
    // No room for the image.
    let state = PiState::read(&fresh_pi().replace("free=20000000", "free=500000"), "/piusb.bin");
    let (changes, problems) = plan(&state, "/piusb.bin", 1024);
    assert!(!changes.iter().any(|c| matches!(c, Change::Image(_))) && problems.iter().any(|p| p.contains("488 MB free")), "{problems:?}");
    // No sudo: nothing at all.
    let state = PiState::read(&fresh_pi().replace("sudo=yes\n", ""), "/piusb.bin");
    let (changes, problems) = plan(&state, "/piusb.bin", 1024);
    assert!(changes.is_empty() && problems[0].contains("sudo"));
    // A Pi 3 B has no socket that can be a stick.
    let state = PiState::read(&fresh_pi().replace("Zero 2 W Rev 1.0", "3 Model B Plus Rev 1.3"), "/piusb.bin");
    assert!(!state.can_be_a_stick() && plan(&state, "/piusb.bin", 1024).1.iter().any(|p| p.contains("3 Model B")));
    for model in ["Raspberry Pi Zero W Rev 1.1", "Raspberry Pi 4 Model B Rev 1.4", "Raspberry Pi 5 Model B Rev 1.0", "Raspberry Pi 3 Model A Plus Rev 1.0"] {
        assert!(PiState { model: model.into(), ..PiState::default() }.can_be_a_stick(), "{model}");
    }
}

#[test]
fn setting_up_makes_each_change_in_turn_and_stops_at_a_failure() {
    let state = PiState::read(&fresh_pi(), "/piusb.bin");
    let (changes, _) = plan(&state, "/piusb.bin", 256);
    let mut pi = FakePi::new("");
    let said = Mutex::new(Vec::new());
    set_up(&mut pi, &state, "/piusb.bin", &changes, &|step| said.lock().unwrap().push(step)).unwrap();
    assert_eq!(pi.commands.len(), 4);
    assert!(pi.commands.iter().all(|c| c.starts_with("sudo -n sh -c ")), "{:?}", pi.commands);
    assert!(pi.commands[0].contains("dtoverlay=dwc2,dr_mode=peripheral") && pi.commands[1].contains(BOOT_OPTIONS) && pi.commands[2].contains("256M") && pi.commands[3].contains("reboot"));
    assert_eq!(said.lock().unwrap().len(), 4);
    // The overlay failing stops the rest.
    let mut pi = FakePi::new("");
    pi.fail = vec!["other"];
    let problem = set_up(&mut pi, &state, "/piusb.bin", &changes, &|_| {}).unwrap_err();
    assert!(problem.contains("went wrong") && problem.contains("config.txt"), "{problem}");
    assert_eq!(pi.commands.len(), 1);
}

#[test]
fn config_txt_sections_are_followed() {
    assert!(PiState::overlay_on("dtoverlay=dwc2\n"));
    assert!(PiState::overlay_on("[all]\ndtoverlay=dwc2,dr_mode=peripheral\n"));
    assert!(PiState::overlay_on("[pi0]\ndtoverlay=dwc2\n[all]\n"));
    assert!(!PiState::overlay_on("[cm4]\ndtoverlay=dwc2\n"));
    assert!(!PiState::overlay_on("[all]\ndtoverlay=dwc2,dr_mode=host\n"));
    assert!(!PiState::overlay_on("#dtoverlay=dwc2\n"));
    assert!(!PiState::overlay_on("dtoverlay=dwc2-something\n"));
}

// ---------- FlashAir ----------

/// A FlashAir card, played by a little web server: its files (folder, name, bytes, FAT time), every request in
/// the order it came, and what it's been told.
#[derive(Default)]
pub(crate) struct FakeCard {
    pub files: Mutex<Vec<(String, String, Vec<u8>, u32)>>,
    pub heard: Mutex<Vec<String>>,
    pub protected: Mutex<bool>,
    updir: Mutex<String>,
    ftime: Mutex<u32>,
}

fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 3 <= bytes.len() && let Ok(b) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Starts a pretend FlashAir on this computer: its address, and the card. Uploads are on unless `uploads_off`.
pub(crate) fn fake_flashair(uploads_off: bool) -> (String, Arc<FakeCard>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let card = Arc::new(FakeCard { updir: Mutex::new("/".into()), ..FakeCard::default() });
    let shared = card.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut got = Vec::new();
            let mut buffer = [0u8; 65536];
            let (head, body) = loop {
                let n = stream.read(&mut buffer).unwrap_or(0);
                got.extend_from_slice(&buffer[..n]);
                if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&got[..at]).to_string();
                    let length: usize = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).and_then(|v| v.parse().ok()).unwrap_or(0);
                    if got.len() - (at + 4) >= length || n == 0 {
                        break (head, got[at + 4..].to_vec());
                    }
                } else if n == 0 {
                    break (String::from_utf8_lossy(&got).to_string(), Vec::new());
                }
            };
            let line = head.lines().next().unwrap_or_default().to_string();
            let target = line.split(' ').nth(1).unwrap_or_default().to_string();
            shared.heard.lock().unwrap().push(format!("{} {}", line.split(' ').next().unwrap_or_default(), unescape(&target)));
            let answer = if let Some(query) = target.strip_prefix("/command.cgi?op=100&DIR=") {
                let folder = unescape(query);
                let mut list = String::from("WLANSD_FILELIST\r\n");
                for (dir, name, data, time) in shared.files.lock().unwrap().iter().filter(|(dir, ..)| *dir == folder) {
                    let shown = if dir == "/" { "" } else { dir.as_str() };
                    list += &format!("{shown},{name},{},32,{},{}\r\n", data.len(), time >> 16, time & 0xFFFF);
                }
                list
            } else if let Some(query) = target.strip_prefix("/upload.cgi?") {
                let (key, value) = query.split_once('=').unwrap_or((query, ""));
                if uploads_off {
                    "ERROR".to_string()
                } else {
                    match key {
                        "WRITEPROTECT" => *shared.protected.lock().unwrap() = value == "ON",
                        "UPDIR" => *shared.updir.lock().unwrap() = unescape(value),
                        "FTIME" => *shared.ftime.lock().unwrap() = u32::from_str_radix(value.trim_start_matches("0x"), 16).unwrap(),
                        _ => {}
                    }
                    "SUCCESS".to_string()
                }
            } else if target == "/upload.cgi" && line.starts_with("POST") {
                let text = String::from_utf8_lossy(&body).to_string();
                let name = text.split("filename=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_default().to_string();
                let start = body.windows(4).position(|w| w == b"\r\n\r\n").map_or(0, |at| at + 4);
                let end = body.windows(4).rposition(|w| w == b"\r\n--").unwrap_or(body.len());
                let data = body[start..end].to_vec();
                let dir = shared.updir.lock().unwrap().clone();
                let time = *shared.ftime.lock().unwrap();
                let mut files = shared.files.lock().unwrap();
                files.retain(|(d, n, ..)| !(*d == dir && *n == name));
                files.push((dir, name, data, time));
                "<html><body>Upload complete</body></html>".to_string()
            } else {
                String::new()
            };
            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n{answer}").as_bytes());
        }
    });
    (format!("127.0.0.1:{port}"), card)
}

#[test]
fn a_flashair_is_told_to_keep_the_machine_off_then_sent_the_file() {
    let (host, card) = fake_flashair(false);
    let said = Mutex::new(Vec::new());
    let say = |step: String| said.lock().unwrap().push(step);
    let done = AtomicU64::new(0);
    let stamp = flashair_send(&host, "GAMES/", "Game, one.adf", &bytes(b"ADF DATA"), None, false, &done, &say).unwrap();
    assert_eq!(stamp.size, 8);
    let heard = card.heard.lock().unwrap().clone();
    assert_eq!(heard.len(), 6, "{heard:?}");
    assert_eq!(heard[0], "GET /command.cgi?op=100&DIR=/GAMES");
    assert_eq!(heard[1], "GET /upload.cgi?WRITEPROTECT=ON");
    assert_eq!(heard[2], "GET /upload.cgi?UPDIR=/GAMES");
    assert!(heard[3].starts_with("GET /upload.cgi?FTIME=0x") && heard[3].len() == "GET /upload.cgi?FTIME=0x".len() + 8, "{}", heard[3]);
    assert_eq!(heard[4], "POST /upload.cgi");
    assert!(heard[5].starts_with("GET /command.cgi"));
    assert!(*card.protected.lock().unwrap());
    let files = card.files.lock().unwrap().clone();
    assert_eq!((files[0].0.as_str(), files[0].1.as_str(), files[0].2.as_slice()), ("/GAMES", "Game, one.adf", &b"ADF DATA"[..]));
    // The stamp is the card's own: size, and the FAT date and time it was given.
    assert_eq!(stamp.modified, u64::from(files[0].3));
    // Counted as it goes: the file, and the form around it.
    assert!(done.load(Ordering::Relaxed) > 8);
    assert_eq!(said.lock().unwrap().len(), 4);

    // Sent again, as it was left: replaced, with no question.
    let again = flashair_send(&host, "/GAMES", "Game, one.adf", &bytes(b"ADF DATA 2"), Some(Some(stamp)), false, &AtomicU64::new(0), &|_| {}).unwrap();
    assert_eq!(again.size, 10);
    // The machine wrote to it since: left alone, and nothing sent.
    card.files.lock().unwrap()[0].3 += 1;
    let posts = |card: &FakeCard| card.heard.lock().unwrap().iter().filter(|h| h.starts_with("POST")).count();
    let before = posts(&card);
    assert_eq!(flashair_send(&host, "/GAMES", "Game, one.adf", &bytes(b"x"), Some(Some(again)), false, &AtomicU64::new(0), &|_| {}).unwrap_err(), Failure::Changed);
    assert_eq!(posts(&card), before);
    // Never sent from here but there: asked about, unless forced.
    assert_eq!(flashair_send(&host, "/GAMES", "Game, one.adf", &bytes(b"x"), None, false, &AtomicU64::new(0), &|_| {}).unwrap_err(), Failure::AlreadyThere);
    assert!(flashair_send(&host, "/GAMES", "Game, one.adf", &bytes(b"x"), None, true, &AtomicU64::new(0), &|_| {}).is_ok());
    // The top folder.
    assert!(flashair_send(&host, "", "TOP.TAP", &bytes(b"tap"), None, false, &AtomicU64::new(0), &|_| {}).is_ok());
    assert!(card.files.lock().unwrap().iter().any(|(dir, name, ..)| dir == "/" && name == "TOP.TAP"));
}

#[test]
fn a_flashair_with_uploads_off_says_how_to_switch_them_on() {
    let (host, card) = fake_flashair(true);
    let Err(Failure::Failed(text)) = flashair_send(&host, "", "A.TAP", &bytes(b"x"), None, false, &AtomicU64::new(0), &|_| {}) else { panic!("refused") };
    assert!(text.contains("UPLOAD=1"), "{text}");
    assert!(card.files.lock().unwrap().is_empty());
}

#[test]
fn flashair_lists_and_times_are_read() {
    let list = read_list("WLANSD_FILELIST\r\n/DCIM,100__TSB,0,16,9944,129\r\n/DCIM,A,B.ADF,901120,32,23948,34944\r\n,TOP.TAP,10,32,1,2\r\nnonsense\r\n");
    assert_eq!(list.len(), 3);
    assert_eq!(list[0], ("100__TSB".to_string(), Stamp { size: 0, modified: 9944 << 16 | 129 }, true));
    assert_eq!(list[1].0, "A,B.ADF");
    assert_eq!(list[1].1.size, 901_120);
    assert!(!list[1].2);
    assert_eq!(list[2].0, "TOP.TAP");
    // 13 December 2026, 14:30:58.
    assert_eq!(fat_time(2026, 12, 13, 14, 30, 58), (46 << 9 | 12 << 5 | 13) << 16 | (14 << 11 | 30 << 5 | 29));
    assert_eq!(card_folder(""), "/");
    assert_eq!(card_folder("\\GAMES\\"), "/GAMES");
    assert_eq!(url_escape("/My Games/a&b"), "/My%20Games/a%26b");
}

// ---------- Settings ----------

#[test]
fn wifi_sticks_and_cards_are_kept_in_the_settings() {
    let devices = [
        Device { name: "Gotek Pi".into(), place: Place::PiStick { host: "pizero.local:2222".into(), user: "ann".into(), key_file: "/home/ann/.ssh/id_ed25519".into(), image: "/piusb.bin".into(), folder: "GAMES/WIP".into() }, preset: None, eject: false },
        Device { name: "DivMMC card".into(), place: Place::FlashAir { host: "192.168.0.1".into(), folder: "/GAMES".into() }, preset: None, eject: false },
    ];
    for device in &devices {
        let line = device.to_setting();
        let value = line.trim_end().strip_prefix("send_device=").unwrap();
        assert_eq!(Device::from_setting(value).as_ref(), Some(device));
        assert_eq!(Place::blank(device.place.kind()).kind(), device.place.kind());
        assert!(Place::KINDS[device.place.kind()].starts_with("Wi-Fi"));
        assert_eq!(device.problem(), None);
    }
    let site = devices[0].place.ssh_site().unwrap();
    assert_eq!((site.host.as_str(), site.port, site.user.as_str()), ("pizero.local", 2222, "ann"));
    assert!(site.key_file.is_some());
    assert_eq!(Place::PiStick { host: "pi".into(), user: "u".into(), key_file: String::new(), image: "/a".into(), folder: String::new() }.ssh_site().unwrap().port, 22);
    assert!(devices[1].place.ssh_site().is_none());
    // A new one starts with the image the MagPi's guide uses.
    assert!(matches!(Place::blank(9), Place::PiStick { image, .. } if image == DEFAULT_IMAGE));
    // What each still needs.
    let mut device = devices[0].clone();
    device.place = Place::PiStick { host: "pi".into(), user: String::new(), key_file: String::new(), image: "/piusb.bin".into(), folder: String::new() };
    assert!(device.problem().unwrap().contains("sign in"));
    device.place = Place::PiStick { host: "pi".into(), user: "ann".into(), key_file: String::new(), image: "piusb.bin".into(), folder: String::new() };
    assert!(device.problem().unwrap().contains("from /"));
    device.place = Place::FlashAir { host: " ".into(), folder: String::new() };
    assert!(device.problem().is_some());
}
