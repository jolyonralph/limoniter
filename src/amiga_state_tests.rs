use super::super::super::tests::app_with;
use super::super::{Format, Machine, Own, Runnable, SessionKind};
use super::*;
use crate::amiga_machine::{Amiga, Memory, Model};

/// A folder of a test's own, which goes when this does.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("limoniter-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A ROM that counts at $1000 and shows the count as the background's colour.
fn rom() -> Vec<u8> {
    let mut rom = vec![0u8; 0x8_0000];
    rom[..8].copy_from_slice(&[0, 0, 0x40, 0, 0, 0xF8, 1, 0]);
    let program = [0x13FCu16, 3, 0xBF, 0xE201, 0x13FC, 2, 0xBF, 0xE001, 0x52B8, 0x1000, 0x33F8, 0x1000, 0xDF, 0xF180, 0x60F2];
    for (n, word) in program.iter().enumerate() {
        rom[0x100 + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
    }
    rom
}

/// What's in an A500's own settings, which no other test's choice can change.
fn memory() -> Memory {
    amiga::chosen().memory(Model::A500)
}

#[test]
fn a_state_goes_back_with_its_floppies_and_only_into_the_same_amiga() {
    let folder = Folder::new("amiga-state");
    let file = folder.0.join("mine.adf");
    let blank = crate::media::write::Blank::AmigaDd.make("Mine");
    std::fs::write(&file, &blank).unwrap();
    crate::own_disks::add(&file);
    let (mut app, _ctx) = app_with("");
    let run = Runnable { machine: Machine::Amiga, format: Format::Adf, name: "game.adf".into(), bytes: Arc::new(blank.clone()) };
    app.start_built_in_amiga(run, None, Some(Own { model: Model::A500, disk: String::new() }), None).unwrap();
    let SessionKind::Amiga { machine: on, .. } = &mut app.running.sessions.last_mut().unwrap().kind else { panic!("an Amiga") };
    assert!(on.keep_state(&folder.0.join("off.amigastate")).is_err(), "it isn't on");
    let setup = Model::A500.setup(rom(), Vec::new(), false, memory());
    on.roms = setup.roms();
    on.amiga = Some(Amiga::start(&setup, Some(&blank), 44_100, true).unwrap());
    on.put(0, Floppy::read(file.clone()).unwrap()).unwrap();
    let run = |on: &AmigaRun| {
        let amiga = on.amiga.as_ref().unwrap();
        amiga.run(3);
        amiga.keep().unwrap()
    };
    run(on);
    let state = folder.0.join("one.amigastate");
    on.keep_state(&state).unwrap();
    assert!(std::fs::metadata(&state).unwrap().len() < 1 << 20, "it's packed");
    let then = on.amiga.as_ref().unwrap().keep().unwrap();
    let after = run(on);
    assert!(then != after);
    on.eject(0);
    assert_eq!(on.back_to_state(&state, false), Ok(Went::Back));
    // The floppy's in again, still its file's, and what comes next is what came next.
    let disk = on.drives.all[0].as_ref().unwrap().disk.clone().unwrap();
    assert!(disk.ours && disk.path.as_ref() == Some(&file) && on.trouble.is_none());
    assert!(on.amiga.as_ref().unwrap().keep().unwrap() == then);
    assert!(run(on) == after);
    // Its file's been changed, so the Amiga has the old one and the file's let be.
    let mut changed = blank.clone();
    changed[900_000] ^= 1;
    std::fs::write(&file, &changed).unwrap();
    assert_eq!(on.back_to_state(&state, false), Ok(Went::Back));
    let disk = on.drives.all[0].as_ref().unwrap().disk.clone().unwrap();
    assert!(!disk.ours && disk.path.is_none() && *disk.bytes == blank);
    assert!(on.trouble.take().unwrap().contains("mine.adf"));
    run(on);
    assert_eq!(std::fs::read(&file).unwrap(), changed);
    // Another ROM or another model isn't the same Amiga, and it goes on with what it was doing.
    on.roms ^= 1;
    assert!(on.back_to_state(&state, false).unwrap_err().contains("Kickstart"));
    on.roms ^= 1;
    on.model = Model::A600;
    assert!(on.back_to_state(&state, false).unwrap_err().contains(Model::A500.name()));
    on.model = Model::A500;
    // Nor is half a file, or something else.
    let whole = std::fs::read(&state).unwrap();
    std::fs::write(&state, &whole[..whole.len() / 2]).unwrap();
    assert!(on.back_to_state(&state, false).unwrap_err().contains("damaged"));
    std::fs::write(&state, b"hello").unwrap();
    assert!(on.back_to_state(&state, false).is_err());
    std::fs::write(&state, whole).unwrap();
    assert_eq!(on.back_to_state(&state, false), Ok(Went::Back));
}

#[test]
fn a_state_asks_first_if_the_hard_disks_been_written_to() {
    let folder = Folder::new("amiga-state-disk");
    let file = folder.0.join("work.hdf");
    crate::hard_disk::make_formatted_hdf(&file, 10, "DH0", "Work").unwrap();
    let path = file.display().to_string();
    let (mut app, _ctx) = app_with("");
    let run = Runnable { machine: Machine::Amiga, format: Format::Adf, name: "work.hdf".into(), bytes: Arc::new(Vec::new()) };
    app.start_built_in_amiga(run, None, Some(Own { model: Model::A1200, disk: path.clone() }), None).unwrap();
    let SessionKind::Amiga { machine: on, .. } = &mut app.running.sessions.last_mut().unwrap().kind else { panic!("an Amiga") };
    let setup = Model::A1200.setup(rom(), Vec::new(), false, amiga::chosen().memory(Model::A1200)).with_hard_disk(&path);
    (on.roms, on.has_disk) = (setup.roms(), true);
    on.amiga = Some(Amiga::start(&setup, None, 44_100, true).unwrap());
    let state = on.keep_state_here("My: disk?").unwrap();
    let name = state.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with("My disk, a1200, ") && all().iter().any(|(_, path)| *path == state), "{name}");
    assert_eq!(on.back_to_state(&state, false), Ok(Went::Back));
    let mut written = std::fs::read(&file).unwrap();
    written.extend([1; 512]);
    std::fs::write(&file, written).unwrap();
    assert_eq!(on.back_to_state(&state, false), Ok(Went::DiskWritten(path.clone())));
    assert_eq!(on.back_to_state(&state, true), Ok(Went::Back));
    // Without the disk there's no going back at all.
    on.has_disk = false;
    assert!(on.back_to_state(&state, true).unwrap_err().contains(&path));
    std::fs::remove_file(state).unwrap();
}
