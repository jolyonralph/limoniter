//! Retro, Machines, Tests: programs worth trying on the PCs built in, each downloaded from where its makers or an
//! archive give it, checked against the size and SHA-256 it had when it was chosen, and put on the hard disk of a new
//! saved machine that starts it. DOS is FreeDOS's kernel and shell, downloaded the same way. None of it comes with
//! Limoniter. The window's side is `pc_tests_host`.

use crate::hard_disk::{self, PcDisk};
use crate::machine_store::{Saved, Store};
use crate::media::write::{Addition, ImageWriter, writer};
use crate::media::zip::Zip;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Something downloaded: a zip, by its address, size and SHA-256.
#[derive(Clone, Copy, Debug)]
pub struct Download {
    /// The name it's kept under, so it's fetched once.
    pub file: &'static str,
    pub address: &'static str,
    pub size: usize,
    pub sha256: &'static str,
}

const KERNEL: Download = Download {
    file: "ke2043_86f16.zip",
    address: "https://www.ibiblio.org/pub/micro/pc-stuff/freedos/files/dos/kernel/2043/ke2043_86f16.zip",
    size: 156_896,
    sha256: "5af57a43337a2576e9395714af9692f547ea6ed7fd1c6cb71f4e61d7afad9b4b",
};
const SHELL: Download = Download {
    file: "freecom-0.86-english.zip",
    address: "https://www.ibiblio.org/pub/micro/pc-stuff/freedos/files/dos/command/0.86/English.zip",
    size: 242_771,
    sha256: "42093a00286f66bf922eebd8204a3b74b429f4c6973cd960ae1ab52ce80b4bd5",
};

/// Which of a download's files go on the disk, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// Those in this folder of the zip ("" for its top), in the disk's root.
    Top(&'static str),
    /// GEM's, in the folders it looks for itself in, set up for a CGA.
    Gem,
}

#[derive(Clone, Copy, Debug)]
pub struct Test {
    pub id: &'static str,
    pub name: &'static str,
    /// What it is and what it shows about the machine, in English.
    pub about: &'static str,
    /// Whose it is, and on what terms it's given.
    pub terms: &'static str,
    /// What to do once it's running.
    pub keys: &'static str,
    /// The machine's settings, as `pc_host` reads them.
    pub settings: &'static [(&'static str, &'static str)],
    pub program: &'static str,
    pub mouse: bool,
    pub download: Download,
    layout: Layout,
}

pub const TESTS: [Test; 6] = [
    Test {
        id: "8088mph",
        name: "8088 MPH",
        about: "The demo that won the oldskool competition at Revision 2015: over a thousand colours and four-voice music from a 1981 PC and its CGA. It needs an 8088 and a CGA timed exactly, and composite colour.",
        terms: "By Hornet, CRTC and DESiRE, who give it away; it has no written licence.",
        keys: "It waits at its colour test: press Enter and the demo starts.",
        settings: &[("model", "5150"), ("memory", "640"), ("display", "cga"), ("cards", ""), ("composite", "old")],
        program: "8088MPH.EXE",
        mouse: false,
        download: Download { file: "8088mph_final.zip", address: "https://files.scene.org/get/parties/2015/revision15/demo_oldskool/8088mph_final.zip", size: 709_784, sha256: "762f57803a40b4b2682c1a6652826152bb62d7427b18d0cb064926bca8af8755" },
        layout: Layout::Top("8088MPH"),
    },
    Test {
        id: "area5150",
        name: "Area 5150",
        about: "The demo that followed it, first at Evoke 2022: pictures and effects the CGA's makers never meant it to have, on an ordinary colour monitor. The hardest test there is of an emulated 8088 and CGA.",
        terms: "By CRTC and Hornet, who give it away; it has no written licence.",
        keys: "It plays by itself, for about ten minutes.",
        settings: &[("model", "5160"), ("memory", "640"), ("display", "cga"), ("cards", "")],
        program: "AREA5150.COM",
        mouse: false,
        download: Download { file: "area5150.zip", address: "http://archives.oldskool.org/pub/misc/area5150.zip", size: 484_846, sha256: "acc37410944e52a111ebb7028ebd9a3233daa9454e8761c3f4fa99ae613a2be5" },
        layout: Layout::Top(""),
    },
    Test {
        id: "topbench",
        name: "TOPBENCH",
        about: "A benchmark that times the machine and names the real PC it's most like, from a list of a few hundred.",
        terms: "By Jim Leonard (Trixter); free software under the MIT licence.",
        keys: "It reads its list of machines first, which takes the PC a few minutes. Benchmarking is the second thing in its menu.",
        settings: &[("model", "5160"), ("memory", "640"), ("display", "cga"), ("cards", "")],
        program: "TOPBENCH.EXE",
        mouse: false,
        download: Download { file: "TOPBV40C.ZIP", address: "https://github.com/MobyGamer/TOPBENCH/releases/download/0.40c/TOPBV40C.ZIP", size: 110_779, sha256: "de3ebae63f0e7bff5b5b8cb513e96ff90480c1235f188e666a00f69894ad81e6" },
        layout: Layout::Top(""),
    },
    Test {
        id: "gem",
        name: "GEM Desktop",
        about: "The desktop the Amstrad PC1512 was sold with, as it was carried on by FreeGEM, with the Amstrad's own mouse.",
        terms: "By Digital Research and the FreeGEM developers; free software under the GNU GPL.",
        keys: "Press Hold the mouse to use GEM's pointer, and F12 to have yours back.",
        settings: &[("model", "pc1512"), ("memory", "640"), ("cards", "")],
        program: "GEMAPPS\\GEMSYS\\GEMVDI.EXE",
        mouse: true,
        download: Download { file: "freegem-20130515.zip", address: "https://seasip.info/Gem/Software/freegem-20130515.zip", size: 1_032_069, sha256: "6ee36c5d895d1c5339a2a9858c0f73392dd4e97cee451cd53bfc0cea120d6145" },
        layout: Layout::Gem,
    },
    Test {
        id: "keen1",
        name: "Commander Keen 1",
        about: "Marooned on Mars, id Software's first Keen game: smooth scrolling on an EGA or VGA.",
        terms: "Copyright id Software, 1990. Apogee's shareware first episode, version 1.31, which anyone may copy and pass on unchanged.",
        keys: "It takes a minute or two to load on a PC this slow. The arrows walk, Ctrl jumps and Alt uses the pogo stick.",
        settings: &[("model", "5160"), ("memory", "640"), ("display", "card"), ("cards", "")],
        program: "KEEN1.EXE",
        mouse: false,
        download: Download { file: "1KEENV3.ZIP", address: "http://cd.textfiles.com/smsharew/GAMES1/1KEENV3.ZIP", size: 183_750, sha256: "6da80d127634b5d5b3447c3fc94a66096aac141cc2d06fc9de85bfd186aa0c27" },
        layout: Layout::Top(""),
    },
    Test {
        id: "keen4",
        name: "Commander Keen 4 demo",
        about: "The early demo of Secret of the Oracle, on the Amstrad PC1640's own EGA, with an AdLib for its music.",
        terms: "Copyright id Software, 1991: the special demo version, made to be given away before the game was finished.",
        keys: "Press a key when it says it's ready. The arrows walk, Ctrl jumps and Alt uses the pogo stick.",
        settings: &[("model", "pc1640"), ("memory", "640"), ("cards", "adlib")],
        program: "KEEN.EXE",
        mouse: false,
        download: Download { file: "1KEEN4.ZIP", address: "http://cd.textfiles.com/nightowl/pdsi006/002A/1KEEN4.ZIP", size: 538_631, sha256: "4c1b05e6eb98652c8494bfce97dbc661446629cb5a58eb1c5795646bdf07172f" },
        layout: Layout::Top(""),
    },
];

/// GEM's desktop as it starts: a window on its own folder, a floppy, the hard disk, and icons for folders and programs.
const GEM_DESKTOP: &str = "#E3A01\r\n#W000E000641150E C:\\GEMAPPS\\*.*@\r\n#W0000020D4C0A00 @\r\n#M000001FF A FLOPPY DISK@ @\r\n#M000000FF C HARD DISK@ @\r\n#FFF28 @ *.*@\r\n#DFF02 @ *.*@\r\n#G1636 *.APP@ @\r\n#P2242 *.EXE@ @\r\n#P08FF *.COM@ @\r\n#P08FF *.BAT@ @\r\n#G1737 OUTPUT.APP@ *.LIS@\r\n#G1535 SETTINGS.APP@ @\r\n";

type Get<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, String>;

/// The setting that marks a saved machine as one of these.
const MARK: &str = "test";

/// Where downloads are kept.
pub fn cache() -> Option<PathBuf> {
    crate::settings::data_folder().map(|d| d.join("pc-tests"))
}

impl Download {
    fn right(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>() == self.sha256
    }

    /// The zip, from where it's kept or downloaded, checked either way.
    fn zip(&self, get: Get, cache: &Path) -> Result<Zip, String> {
        let kept = cache.join(self.file);
        let bytes = match std::fs::read(&kept).ok().filter(|b| self.right(b)) {
            Some(bytes) => bytes,
            None => {
                let bytes = get(self.address)?;
                if !self.right(&bytes) {
                    return Err(crate::i18n::tf!("{} isn't the file expected (its size or checksum is different), so it wasn't kept.", self.file));
                }
                std::fs::create_dir_all(cache).and_then(|()| std::fs::write(&kept, &bytes)).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", kept.display()))?;
                bytes
            }
        };
        Zip::open(Arc::new(bytes))
    }
}

/// The file in a zip whose name ends with this, whatever its case.
fn member(zip: &Zip, ending: &str) -> Result<Vec<u8>, String> {
    let name = zip.file_names().into_iter().find(|n| n.to_ascii_lowercase().ends_with(ending)).ok_or_else(|| crate::i18n::tf!("{ending} isn't in the download."))?;
    zip.read_path(&name).unwrap_or_else(|| Err(crate::i18n::tf!("{ending} isn't in the download.")))
}

/// The files for the hard disk: the folder each goes in, its name and bytes.
fn files(test: &Test, zip: &Zip) -> Result<Vec<(&'static str, String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    for path in zip.file_names() {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
        let name = name.to_ascii_uppercase();
        // A bulletin board's own notes have names DOS can't have, or that aren't files.
        if crate::pc::dos_floppy::short_name(&name).is_err() || !name.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            continue;
        }
        let into = match test.layout {
            Layout::Top(wanted) if folder.eq_ignore_ascii_case(wanted) => "",
            Layout::Top(_) => continue,
            Layout::Gem => {
                // The fonts and drivers of other displays and printers are left out: GEM uses the first display it finds.
                let ending = name.rsplit_once('.').map_or("", |(_, e)| e);
                if matches!(ending, "VGA" | "EGA" | "EPS" | "ELQ" | "ATM" | "CNF" | "PRE") || name.starts_with("PD") || (name.starts_with("SD") && name != "SDCGA9.CGA") || matches!(name.as_str(), "DESKTOP.INF" | "GEM.CFG") {
                    continue;
                }
                "GEMSYS"
            }
        };
        let bytes = zip.read_path(&path).unwrap_or_else(|| Err(crate::i18n::tf!("{path} isn't in the download.")))?;
        if name == "MONO.CFG" && test.layout == Layout::Gem {
            out.push((into, "GEM.CFG".into(), bytes.clone()));
        }
        out.push((into, name, bytes));
    }
    if test.layout == Layout::Gem {
        out.push(("GEMSYS", "DESKTOP.INF".into(), GEM_DESKTOP.as_bytes().to_vec()));
    }
    let program = test.program.rsplit('\\').next().unwrap_or_default();
    if !out.iter().any(|(_, name, _)| name == program) {
        return Err(crate::i18n::tf!("{program} isn't in the download."));
    }
    Ok(out)
}

/// The folder of this name, made if it isn't there, in another or at the top.
fn folder(disk: &mut dyn ImageWriter, parent: Option<&crate::media::Entry>, name: &str) -> Result<crate::media::Entry, String> {
    disk.make_folder(parent, name)?;
    let there = crate::media::open(Arc::new(disk.bytes().to_vec()), "disk.img")?.list(parent)?;
    there.into_iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(name)).ok_or_else(|| crate::i18n::tf!("The folder {name} couldn't be made."))
}

/// The floppy the machine starts from: DOS, the starter of the test's program, and the mouse's driver if it needs one.
fn start_floppy(test: &Test, kernel: &[u8], shell: &[u8]) -> Result<Vec<u8>, String> {
    let mut config = String::from("FILES=20\r\nBUFFERS=10\r\n");
    if test.mouse {
        config.push_str("INSTALL=A:\\MOUSE.COM\r\n");
    }
    config.push_str("SHELL=A:\\RUN.COM\r\n");
    let run = crate::pc::dos_floppy::starter(test.program, "")?;
    let mouse = crate::pc::mouse_driver::driver()?;
    let mut files: Vec<(&str, &[u8])> = vec![("KERNEL.SYS", kernel), ("COMMAND.COM", shell), ("RUN.COM", &run), ("FDCONFIG.SYS", config.as_bytes()), ("AUTOEXEC.BAT", b"@ECHO OFF\r\nPROMPT $P$G\r\nC:\r\n")];
    if test.mouse {
        files.push(("MOUSE.COM", &mouse));
    }
    crate::pc::dos_floppy::make("FREEDOS", &files)
}

/// The machine a test was put on before, if it's still there.
pub fn made(store: &Store, test: &Test) -> Option<Saved> {
    store.of_kind("pc").into_iter().find(|m| m.setting(MARK) == Some(test.id) && m.folder.join(FLOPPY).is_file())
}

/// The floppy's name in the machine's folder.
pub const FLOPPY: &str = "start.img";

/// Downloads a test and makes its machine.
pub fn make(test: &Test, get: Get, cache: &Path, store: &Store) -> Result<Saved, String> {
    let shell = member(&SHELL.zip(get, cache)?, "plainedt/command.com")?;
    let kernel = member(&KERNEL.zip(get, cache)?, "bin/kernel.sys")?;
    let files = files(test, &test.download.zip(get, cache)?)?;
    let floppy = start_floppy(test, &kernel, &shell)?;
    let name = (1..).map(|n| if n == 1 { test.name.to_string() } else { format!("{} {n}", test.name) }).find(|n| !store.taken(n)).unwrap_or_default();
    let mut settings: Vec<(String, String)> = test.settings.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    settings.push(("roms".into(), "own".into()));
    settings.push((MARK.into(), test.id.into()));
    let mut saved = store.create(&name, "pc", settings)?;
    let filled = fill(&mut saved, test, &files, &floppy);
    if let Err(problem) = filled {
        // Only what was made a moment ago, for this.
        let _ = store.delete(&name);
        return Err(problem);
    }
    Ok(saved)
}

fn fill(saved: &mut Saved, test: &Test, files: &[(&'static str, String, Vec<u8>)], floppy: &[u8]) -> Result<(), String> {
    let write = |path: &Path, bytes: &[u8]| std::fs::write(path, bytes).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()));
    let path = saved.folder.join("c.img");
    hard_disk::make_pc(&path, 10, PcDisk::Dos2, "TEST")?;
    let mut disk = writer("c.img", std::fs::read(&path).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", path.display()))?)?;
    let mut into = None;
    if test.layout == Layout::Gem {
        let apps = folder(&mut *disk, None, "GEMAPPS")?;
        folder(&mut *disk, Some(&apps), "FONTS")?;
        into = Some(folder(&mut *disk, Some(&apps), "GEMSYS")?);
    }
    for (_, name, bytes) in files {
        disk.add(into.as_ref(), &Addition { name: name.clone(), bytes: bytes.clone(), ..Default::default() })?;
    }
    write(&path, disk.bytes())?;
    write(&saved.folder.join(FLOPPY), floppy)?;
    saved.description = crate::i18n::tr(test.about).to_string();
    saved.disks = vec!["c.img".into()];
    saved.floppies = vec![FLOPPY.into()];
    saved.save()
}

/// What's written in the tab beside the machine.
pub fn words(test: &Test) -> String {
    use crate::i18n::tr;
    format!("{}\n\n{}\n\n{}\n\n{}\n", test.name, tr(test.about), tr(test.keys), tr(test.terms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::machine::{Display, Model, Pc};

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-pc-tests-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn each_test_is_said_and_set_up_in_words_the_machine_knows() {
        for test in &TESTS {
            assert_eq!(test.download.sha256.len(), 64);
            assert!(test.download.address.ends_with(".zip") || test.download.address.ends_with(".ZIP"));
            let model = Model::from_id(test.settings.iter().find(|s| s.0 == "model").unwrap().1).unwrap();
            assert_eq!(model.has_own_display(), !test.settings.iter().any(|s| s.0 == "display"), "{}", test.id);
            for (_, id) in test.settings.iter().filter(|s| s.0 == "display") {
                assert!(Display::from_id(id).is_some());
            }
            assert!(crate::pc::dos_floppy::starter(test.program, "").is_ok());
            assert!(words(test).contains(test.keys));
        }
    }

    #[test]
    fn a_wrong_download_is_refused_and_leaves_nothing() {
        let dir = scratch("wrong");
        let store = Store::at(dir.join("machines"));
        let asked = std::cell::RefCell::new(Vec::new());
        let get = |address: &str| {
            asked.borrow_mut().push(address.to_string());
            Ok(b"not it".to_vec())
        };
        let problem = make(&TESTS[0], &get, &dir.join("cache"), &store).unwrap_err();
        assert!(problem.contains("checksum"), "{problem}");
        assert_eq!(asked.borrow().len(), 1);
        assert!(store.list().is_empty() && !dir.join("cache").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every test made from its real download, kept in the folder LIMONITER_PC_TESTS names (fetched into it if it isn't
    /// there), and started: LIMONITER_PC_TESTS_SHOTS is where pictures go, LIMONITER_PC_TESTS_ONLY picks one.
    #[test]
    #[ignore = "downloads, or needs the downloads in LIMONITER_PC_TESTS"]
    fn the_real_tests_start() {
        let cache = PathBuf::from(std::env::var_os("LIMONITER_PC_TESTS").expect("LIMONITER_PC_TESTS"));
        let only = std::env::var("LIMONITER_PC_TESTS_ONLY").ok();
        for test in TESTS.iter().filter(|t| only.as_deref().is_none_or(|o| o == t.id)) {
            let dir = scratch(test.id);
            let store = Store::at(dir.join("machines"));
            let saved = make(test, &|a| crate::emulator_get::get(a), &cache, &store).unwrap();
            assert_eq!(made(&store, test).map(|m| m.name), Some(saved.name.clone()));
            let mut pc: Box<Pc> = crate::app::pc_for_test(&saved);
            let start = pc.clock();
            while (pc.clock() - start) as f64 / 4_772_727.0 < 75.0 {
                pc.frame();
                pc.take_sound();
            }
            let said = pc.screen_text();
            assert!(!said.contains("could not be started") && !said.contains("Bad command"), "{}: {said}", test.id);
            if let Some(shots) = std::env::var_os("LIMONITER_PC_TESTS_SHOTS") {
                let p = pc.picture().clone();
                std::fs::write(Path::new(&shots).join(format!("{}.png", test.id)), crate::agent_prompt::encode_png(p.width, p.height, &p.rgba).unwrap()).unwrap();
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
