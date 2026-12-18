//! Making an Archimedes program from ARM source or BBC BASIC V, and starting it in an emulator.
//!
//! RISC OS starts a program from its desktop as an application: a directory whose name starts with `!`, holding a
//! `!Run` file of commands that finds it some memory and runs the program itself, `!RunImage`. That's what's made, on
//! an 800K disc (ADFS E), which every Archimedes from RISC OS 2 on reads: a double click on it, or `*Run`, starts it,
//! and so does starting the machine from the disc.
//!
//! None of the emulators can be told to run a program as it starts, so each gets it as near as it can be put, and the
//! Output panel says what's left to do by hand:
//!
//! - Arculator (wx-main.cc and hostfs.c, version 2.2) takes one argument, the name of a configuration made in it,
//!   and no disc. The `hostfs` folder beside the program is a disc on RISC OS's desktop, HostFS.
//! - RPCEmu (rpc-qt5.cpp and hostfs.c, version 0.9) takes no arguments, and has a `hostfs` folder too. It's a Risc PC,
//!   with RISC OS 3.5 or later.
//! - In both, a file's type is on the end of its name there (`!Run,feb`). What's run goes in a folder of its own,
//!   `Limoniter`, where the emulator has a hostfs folder; nothing else in it is touched.
//! - MAME (`aa310 -flop disc.adf`) has the disc in drive 0. It needs the machine's RISC OS ROMs (aa310.zip).

use crate::i18n::{tf, tr};
use crate::media::riscos::{Filed, Suffix, file_type, split_name};
use crate::media::write::{self, Addition, Blank, ImageWriter};
use crate::media::{Entry, Volume};
use crate::running::{Format, Machine, Runnable, file_stem};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The type of a machine-code program that loads and runs at &8000.
pub const ABSOLUTE: u32 = 0xFF8;
/// The type of a BBC BASIC program.
pub const BASIC: u32 = 0xFFB;
const OBEY: u32 = 0xFEB;

/// The folder an emulator's hostfs folder is given, for what Limoniter runs in it.
const SHARED: &str = "Limoniter";

/// Whether an image is a floppy RISC OS reads that the BBC Micro doesn't: ADFS D, E or F.
pub fn is_disc(bytes: &[u8]) -> bool {
    bytes.len() <= 1_700_000 && crate::media::is_riscos_disc(bytes)
}

/// The name an application has for a program: `!` and up to nine letters and digits, as a disc's names have ten.
fn application_name(stem: &str) -> String {
    let kept: String = stem.chars().filter(char::is_ascii_alphanumeric).take(9).collect();
    format!("!{}", if kept.is_empty() { "Program" } else { &kept })
}

/// The commands that start an application: where it is, the memory it needs and the program itself.
fn run_file(application: &str, size: usize) -> String {
    let name = &application[1..];
    // Its own size and 32K to work in, in the 32K pages of an Archimedes with 4MB, the largest there are.
    let slot = (size.div_ceil(32 * 1024) + 1) * 32;
    format!("| Made by Limoniter\nSet {name}$Dir <Obey$Dir>\nWimpSlot -min {slot}K -max {slot}K\nRun <{name}$Dir>.!RunImage\n")
}

/// A disc holding an application that runs a program of this type.
pub fn disc(stem: &str, kind: u32, program: &[u8]) -> Result<Vec<u8>, String> {
    let mut disc = write::riscos::Disc::open(Blank::AdfsE.make(stem))?;
    let application = application_name(stem);
    disc.make_folder(None, &application)?;
    let made = crate::media::open(Arc::new(disc.bytes().to_vec()), "new.adf")?;
    let folder = made.list(None)?.into_iter().find(|e| e.name == application).ok_or_else(|| tr("The disc couldn't be made.").to_string())?;
    for (name, kind, bytes) in [("!Run", OBEY, run_file(&application, program.len()).into_bytes()), ("!RunImage", kind, program.to_vec())] {
        let acorn = Some(Filed::typed(kind, std::time::SystemTime::now()));
        disc.add(Some(&folder), &Addition { name: name.into(), bytes, kind: file_type(kind).0, acorn, ..Default::default() })?;
    }
    // A machine that starts from the disc runs it too: the disc's own !Boot, which its boot option says to run.
    let acorn = Some(Filed::typed(OBEY, std::time::SystemTime::now()));
    disc.add(None, &Addition { name: "!Boot".into(), bytes: format!("Run <Obey$Dir>.{application}\n").into_bytes(), kind: file_type(OBEY).0, acorn, ..Default::default() })?;
    disc.set_boot_option(2);
    Ok(disc.bytes().to_vec())
}

/// A program ready to run on an Archimedes: the disc with its application on.
pub fn runnable(stem: &str, kind: u32, program: &[u8]) -> Result<Runnable, String> {
    let stem = file_stem(stem);
    Ok(Runnable { machine: Machine::Archimedes, format: Format::Adf, name: format!("{stem}.adf"), bytes: Arc::new(disc(&stem, kind, program)?) })
}

/// The program on a disc made here, as the file it is beside its source: its name, with its type, and its bytes.
pub fn program_of(run: &Runnable) -> Option<(String, Vec<u8>)> {
    if run.machine != Machine::Archimedes || run.format != Format::Adf {
        return None;
    }
    let volume = crate::media::open(run.bytes.clone(), &run.name).ok()?;
    let folder = applications(&*volume).into_iter().next()?;
    let image = volume.list(Some(&folder)).ok()?.into_iter().find(|e| e.name == "!RunImage")?;
    let stem = run.name.strip_suffix(".adf").unwrap_or(&run.name);
    Some((format!("{stem}{}", image.acorn?.suffix()), volume.read(&image).ok()?))
}

fn applications(volume: &dyn Volume) -> Vec<Entry> {
    volume.list(None).unwrap_or_default().into_iter().filter(|e| e.is_dir && e.name.starts_with('!')).collect()
}

/// Gets a program ready for an emulator: the disc it's given, in the run's folder, and what the person has to do,
/// if there's anything. `home` is the folder the emulator is in.
pub fn prepare(emulator: &str, folder: &Path, home: Option<&Path>, run: &Runnable) -> Result<(PathBuf, Option<String>), String> {
    let failed = |e: std::io::Error| tf!("Couldn't make the copy to run.\n\n{e}");
    let image = match run.format {
        Format::Adf => run.bytes.clone(),
        format => {
            let stem = split_name(&run.name).map_or(run.name.as_str(), |(stem, _)| stem);
            Arc::new(disc(stem, if format == Format::RiscBasic { BASIC } else { ABSOLUTE }, &run.bytes)?)
        }
    };
    let file = folder.join(format!("{}.adf", file_stem(split_name(&run.name).map_or(run.name.as_str(), |(stem, _)| stem))));
    std::fs::write(&file, image.as_slice()).map_err(failed)?;
    let volume = crate::media::open(image, "run.adf")?;
    let what = applications(&*volume).first().map_or_else(|| tr("what you want").to_string(), |e| e.name.clone());
    let disc = file.display();
    let words = if emulator == "mame" {
        tf!("The disc is in drive 0. On the RISC OS desktop, click the floppy drive's icon and double-click {what}.")
    } else if let Some(shared) = home.map(|home| home.join("hostfs")).filter(|shared| shared.is_dir()) {
        let apps = applications(&*volume);
        apps.iter().try_for_each(|app| copy_out(&*volume, Some(app), &shared.join(SHARED).join(&app.name), 0)).map_err(failed)?;
        tf!("On the RISC OS desktop, open HostFS, then the {SHARED} folder in it, and double-click {what}. It's on a disc too, to put in with the emulator's Disc menu: {disc}")
    } else {
        tf!("This emulator can't be given a disc as it starts. Put this one in drive 0 with its Disc menu, then double-click {what} on it: {disc}")
    };
    Ok((file, Some(words)))
}

/// Copies a disc's files to a folder RISC OS sees through HostFS, each with its type on the end of its name. One
/// copied there before with another type is replaced.
fn copy_out(volume: &dyn Volume, dir: Option<&Entry>, to: &Path, depth: usize) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in volume.list(dir).map_err(std::io::Error::other)? {
        if entry.is_dir {
            if depth < 20 {
                copy_out(volume, Some(&entry), &to.join(&entry.name), depth + 1)?;
            }
            continue;
        }
        for old in std::fs::read_dir(to)?.flatten() {
            if split_name(&old.file_name().to_string_lossy()).is_some_and(|(stem, kind)| stem == entry.name && matches!(kind, Suffix::Type(_) | Suffix::Addresses(_))) {
                std::fs::remove_file(old.path())?;
            }
        }
        let suffix = entry.acorn.map(Filed::suffix).unwrap_or_default();
        std::fs::write(to.join(format!("{}{suffix}", entry.name)), volume.read(&entry).map_err(std::io::Error::other)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-archimedes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_program_becomes_an_application_on_a_disc() {
        let run = runnable("my demo-2", ABSOLUTE, &[0xEF; 40_000]).unwrap();
        assert_eq!((run.machine, run.format, run.name.as_str()), (Machine::Archimedes, Format::Adf, "my demo-2.adf"));
        assert!(is_disc(&run.bytes));
        // It's known again from the disc alone, and the program comes off as it went on.
        assert_eq!(Runnable::from_file("x.adf", run.bytes.to_vec()).map(|r| r.machine), Some(Machine::Archimedes));
        assert_eq!(program_of(&run), Some(("my demo-2,ff8".into(), vec![0xEF; 40_000])));
        let volume = crate::media::open(run.bytes.clone(), "x.adf").unwrap();
        let app = &applications(&*volume)[0];
        assert_eq!((app.name.as_str(), app.kind.as_str()), ("!mydemo2", "Application"));
        let start = volume.list(Some(app)).unwrap().into_iter().find(|e| e.name == "!Run").unwrap();
        assert_eq!(start.kind, "Obey");
        let text = String::from_utf8(volume.read(&start).unwrap()).unwrap();
        assert!(text.contains("WimpSlot -min 96K") && text.ends_with("Run <mydemo2$Dir>.!RunImage\n"), "{text}");
    }

    /// Starts an A310 (or with `a5000`, an A5000, which has a 1.6M drive) from a copy of a disc in MAME, in a folder of its own, for `seconds` of the machine's time. Its
    /// settings are made to start from a floppy; it has no keyboard. The picture it leaves is `aa310/0000.png` there,
    /// for looking at. What's on the copy afterwards, as RISC OS left it, comes back.
    fn start(out: &Path, name: &str, version: &str, disc: &[u8], seconds: &str) -> Vec<u8> {
        let a5000 = version == "a5000";
        let roms = std::env::var_os(if a5000 { "LIMONITER_A5000_ROMS" } else { "LIMONITER_MAME_ROMS" }).expect("MAME's ROMs");
        let dir = out.join(format!("{name}-{version}"));
        let _ = std::fs::remove_dir_all(&dir);
        let (machine, bios, settings) = match version {
            "200" => ("aa310", "200", "aa310_2"),
            "310" => ("aa310", "310", "aa310_5"),
            _ => ("aa5000", "310", "aa5000_1"),
        };
        let settings = dir.join(settings);
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::create_dir_all(dir.join("diff")).unwrap();
        // The settings' first 192 bytes are from &40 in the chip and the last from &10: ADFS, start from the disc, one
        // floppy drive, and the check sum.
        let mut chip = [0u8; 256];
        (chip[0x45], chip[0x50], chip[0xC7], chip[0x3F]) = (8, 0x10, 1, 0x1A);
        std::fs::write(settings.join("i2cmem"), chip).unwrap();
        let file = dir.join("disc.adf");
        std::fs::write(&file, disc).unwrap();
        let mut mame = crate::platform::command("mame");
        mame.env("SDL_VIDEODRIVER", "dummy").env("SDL_AUDIODRIVER", "dummy").current_dir(&dir);
        mame.args([machine, "-bios", bios, "-video", "none", "-sound", "none", "-nothrottle", "-seconds_to_run", seconds, "-skip_gameinfo"]);
        mame.arg("-rompath").arg(&roms).arg("-flop").arg(&file);
        for kind in ["-cfg_directory", "-nvram_directory", "-snapshot_directory"] {
            mame.arg(kind).arg(&dir);
        }
        mame.arg("-diff_directory").arg(dir.join("diff"));
        mame.output().unwrap();
        assert!(dir.join(machine).join("0000.png").is_file(), "{}", dir.display());
        std::fs::read(file).unwrap()
    }

    fn obey(name: &str, lines: &str) -> Addition {
        Addition { name: name.into(), bytes: lines.as_bytes().to_vec(), kind: "Obey".into(), ..Default::default() }
    }

    /// What RISC OS 2 and 3 themselves make of the discs written here, in MAME with the person's own ROMs.
    /// `LIMONITER_MAME_ROMS` is the folder of MAME's sets, and `LIMONITER_RISCOS_OUT` one for the results;
    /// `LIMONITER_A5000_ROMS`, if there is one, has the A5000's set.
    #[test]
    #[ignore = "needs MAME and RISC OS ROMs"]
    fn risc_os_runs_the_starters_and_changes_the_discs() {
        let out = PathBuf::from(std::env::var_os("LIMONITER_RISCOS_OUT").expect("a folder"));
        let assembled = crate::assemblers::assemble_own(crate::assemblers::Cpu::Arm, Path::new("rings.s"), crate::basic_starters::ARCHIMEDES_ARM);
        let Ok(crate::app::asm_host::Made::Run(arm)) = crate::app::asm_host::made_from(crate::assemblers::Cpu::Arm, &assembled, "rings", Default::default()) else {
            panic!("{:?}", assembled.assembly.problems);
        };
        let basic = Runnable::from_listing(&crate::basic_starters::ARCHIMEDES.lines().collect::<Vec<_>>(), crate::basic::Machine::Archimedes, "pattern").unwrap();
        use write::riscos::Shape;
        for version in ["200", "310", "a5000"] {
            if version == "a5000" && std::env::var_os("LIMONITER_A5000_ROMS").is_none() {
                continue;
            }
            start(&out, "arm", version, &arm.bytes, "40");
            start(&out, "basic", version, &basic.bytes, "60");
            let shapes: &[_] = if version == "a5000" { &[("new-e", Shape::E), ("new-f", Shape::F)] } else { &[("new-d", Shape::D), ("new-e", Shape::E)] };
            for &(name, shape) in shapes {
                // RISC OS makes, copies, renames and deletes files on it itself, then checks its map (last, as *CheckMap
                // ends the file of commands it's in). The picture should end with Map good, or Old map for D.
                let mut disc = write::riscos::Disc::open(write::riscos::blank(shape, "Checked")).unwrap();
                for (name, size) in [("One", 5000), ("Two", 1), ("Three", 70_000), ("Four", 0)] {
                    disc.add(None, &Addition { name: name.into(), bytes: vec![1; size], kind: "Data".into(), ..Default::default() }).unwrap();
                }
                disc.add(None, &obey("!Boot", "CDir Made\nCopy Three Made.Copy ~C~V\nCreate Made.Empty 0\nRename Two Made.Second\nDelete One\nDelete Four\nEx\nEx Made\nFree\nCheckMap\n")).unwrap();
                disc.set_boot_option(2);
                let after = start(&out, name, version, disc.bytes(), "90");
                let volume = crate::media::open(Arc::new(after.clone()), "t.adf").unwrap();
                let top = volume.list(None).unwrap();
                assert!(top.iter().all(|e| !["One", "Two", "Four"].contains(&e.name.as_str())), "{name} {version}: {:?}", top.iter().map(|e| &e.name).collect::<Vec<_>>());
                let made = volume.list(top.iter().find(|e| e.name == "Made")).unwrap();
                assert_eq!(made.iter().map(|e| (e.name.as_str(), volume.read(e).unwrap())).collect::<Vec<_>>(), [("Copy", vec![1; 70_000]), ("Empty", vec![]), ("Second", vec![1])]);
                // And it can be written again here.
                write::riscos::Disc::open(after).unwrap().add(None, &obey("Again", "Cat\n")).unwrap();
            }
        }
    }

    /// The same for a disc of the person's own with an application on it (`LIMONITER_RISCOS_DISC`), which is made to
    /// start it, and for a zip of one (`LIMONITER_RISCOS_ZIP`), put on a new disc as Save a copy and Add would.
    #[test]
    #[ignore = "needs MAME, RISC OS ROMs and a disc"]
    fn risc_os_runs_applications_from_changed_discs_and_zips() {
        let out = PathBuf::from(std::env::var_os("LIMONITER_RISCOS_OUT").expect("a folder"));
        let mut discs = Vec::new();
        if let Some(path) = std::env::var_os("LIMONITER_RISCOS_DISC") {
            discs.push(("disc", write::riscos::Disc::open(std::fs::read(path).unwrap()).unwrap()));
        }
        if let Some(path) = std::env::var_os("LIMONITER_RISCOS_ZIP") {
            let zip = crate::media::open(Arc::new(std::fs::read(path).unwrap()), "t.zip").unwrap();
            let mut disc = write::riscos::Disc::open(Blank::AdfsE.make("Zipped")).unwrap();
            let app = applications(&*zip).remove(0);
            disc.make_folder(None, &app.name).unwrap();
            let folder = crate::media::open(Arc::new(disc.bytes().to_vec()), "t.adf").unwrap().list(None).unwrap().remove(0);
            for file in zip.list(Some(&app)).unwrap() {
                let acorn = file.acorn.expect("the Acorn field");
                let added = disc.guess(&format!("{}{}", file.name, acorn.suffix()), &zip.read(&file).unwrap());
                disc.add(Some(&folder), &added).unwrap();
            }
            let copy = crate::media::open(Arc::new(disc.bytes().to_vec()), "t.adf").unwrap();
            for (was, now) in zip.list(Some(&app)).unwrap().iter().zip(copy.list(Some(&folder)).unwrap()) {
                println!("{} {:?} {:?}", was.name, was.acorn, now.acorn);
            }
            discs.push(("zip", disc));
        }
        for (name, mut disc) in discs {
            let volume = crate::media::open(Arc::new(disc.bytes().to_vec()), "t.adf").unwrap();
            if let Some(old) = volume.list(None).unwrap().iter().find(|e| e.name == "!Boot") {
                disc.delete(None, old).unwrap();
            }
            let app = applications(&*volume).remove(0).name;
            disc.add(None, &obey("!Boot", &format!("Run <Obey$Dir>.{app}\n"))).unwrap();
            disc.set_boot_option(2);
            for version in ["200", "310"] {
                start(&out, name, version, disc.bytes(), "60");
            }
        }
    }

    #[test]
    fn files_with_their_type_on_their_name_run() {
        let basic = crate::basic_more::tokenise_basic_v(&["PRINT 1"]).unwrap();
        let run = Runnable::from_file("Hello,ffb", basic.clone()).unwrap();
        assert_eq!((run.machine, run.format), (Machine::Archimedes, Format::RiscBasic));
        assert_eq!(Runnable::from_file("Hello,ff8", vec![1]).map(|r| r.format), Some(Format::Absolute));
        assert!(Runnable::from_file("Hello,ffb", b"text".to_vec()).is_none() && Runnable::from_file("Hello,fff", basic.clone()).is_none());
        // MAME is given the disc; Arculator and RPCEmu find it in their hostfs folder, if they've one.
        let dir = scratch("prepare");
        let (file, words) = prepare("mame", &dir, None, &run).unwrap();
        assert!(words.unwrap().contains("!Hello"));
        assert_eq!(program_of(&Runnable { format: Format::Adf, name: "Hello.adf".into(), bytes: Arc::new(std::fs::read(&file).unwrap()), ..run.clone() }), Some(("Hello,ffb".into(), basic.clone())));
        let (_, words) = prepare("arculator", &dir, Some(&dir), &run).unwrap();
        assert!(words.unwrap().contains("Hello.adf"), "it says where the disc is");
        let shared = dir.join("hostfs/Limoniter/!Hello");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("!RunImage,ff8"), b"old").unwrap();
        let (_, words) = prepare("rpcemu", &dir, Some(&dir), &run).unwrap();
        assert!(words.unwrap().contains("HostFS"));
        assert_eq!(std::fs::read(shared.join("!RunImage,ffb")).unwrap(), basic);
        assert!(shared.join("!Run,feb").is_file() && !shared.join("!RunImage,ff8").exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
