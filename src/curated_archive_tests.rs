use super::*;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-archive-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn drive(root: &str, removable: bool) -> Drive {
    Drive { root: PathBuf::from(root), label: String::new(), removable, device: None }
}

#[test]
fn only_roms_and_images_are_candidates() {
    for yes in ["a.adf", "b.D64", "c.scp", "d.sms", "e.tap", "f.nes"] {
        assert!(might_be_media(Path::new(yes)), "{yes}");
    }
    for no in ["notes.txt", "main.rs", "readme", "page.html"] {
        assert!(!might_be_media(Path::new(no)), "{no}");
    }
    // A .md is a candidate by name only; its contents say whether it's a cartridge.
    assert!(kind_of(Path::new("notes.md"), b"# Heading\n\nText").is_none());
    let mut rom = vec![0u8; 0x200];
    rom[0x100..0x104].copy_from_slice(b"SEGA");
    assert_eq!(kind_of(Path::new("Sonic.md"), &rom), Some(("megadrive".into(), "md".into())));
    assert_eq!(kind_of(Path::new("x.scp"), b"SCP"), Some(("unknown".into(), "flux".into())));
}

#[test]
fn the_folder_checks_follow_where_a_file_is() {
    let places = [PathBuf::from("/home/me/Downloads"), PathBuf::from("/tmp")];
    let drives = [drive("/media/usb", true), drive("/media/fixed", false)];
    let at = |path: &str, readonly, writable| decide(Path::new(path), &Where { places: &places, drives: &drives, file_readonly: readonly, folder_writable: writable }, Path::new("/archive"));
    // From a download or temp folder, both are offered.
    assert_eq!(at("/home/me/Downloads/g.adf", false, true).map(|o| o.can_move), Some(true));
    assert_eq!(at("/tmp/x/g.adf", false, true).map(|o| o.can_move), Some(true));
    // From a USB key, both if it's writable.
    assert_eq!(at("/media/usb/g.adf", false, true).map(|o| o.can_move), Some(true));
    // A read-only file, or a folder that can't be written (a CD-ROM): copy only, and offered anywhere.
    assert_eq!(at("/home/me/Downloads/g.adf", true, true).map(|o| o.can_move), Some(false));
    assert_eq!(at("/cdrom/g.iso", false, false).map(|o| o.can_move), Some(false));
    // Not from a place that's neither, nor already in the archive.
    assert!(at("/home/me/Documents/g.adf", false, true).is_none());
    assert!(at("/media/fixed/g.adf", false, true).is_none());
    assert!(at("/archive/amiga/adf/g.adf", false, true).is_none());
}

#[test]
fn a_read_only_file_is_found_so() {
    let dir = temp("readonly");
    let file = dir.join("g.adf");
    std::fs::write(&file, vec![0u8; 901120]).unwrap();
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    let offer = plan(&file, &dir.join("archive"), std::slice::from_ref(&dir), &[]).unwrap();
    assert!(!offer.can_move);
    assert_eq!((offer.machine.as_str(), offer.kind.as_str()), ("amiga", "adf"));
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    let _ = std::fs::set_permissions(&file, permissions);
    assert!(folder_writable(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn removable_drives_are_told_by_their_root() {
    let drives = [drive("/media/usb", true), drive("/media/fixed", false)];
    assert!(on_removable(Path::new("/media/usb/x/g.adf"), &drives));
    assert!(!on_removable(Path::new("/media/fixed/g.adf"), &drives));
    assert!(!on_removable(Path::new("/home/g.adf"), &drives));
}

#[test]
fn a_move_and_a_copy_keep_side_files_and_never_overwrite() {
    let dir = temp("transfer");
    let archive = dir.join("archive");
    let from = dir.join("Game.adf");
    std::fs::write(&from, b"disk").unwrap();
    std::fs::write(dir.join("Game.adf.missing"), b"list").unwrap();
    std::fs::write(dir.join("Other.txt"), b"x").unwrap();
    let offer = Offer { can_move: true, machine: "amiga".into(), kind: "adf".into() };
    // A copy leaves the original.
    let copy = transfer(&from, &archive, &offer, false).unwrap();
    assert_eq!(copy, archive.join("amiga").join("adf").join("Game.adf"));
    assert!(from.is_file() && copy.is_file());
    assert!(archive.join("amiga/adf/Game.adf.missing").is_file() && dir.join("Game.adf.missing").is_file());
    // A move with the name taken is numbered, and the side file follows it.
    let moved = transfer(&from, &archive, &offer, true).unwrap();
    assert_eq!(moved, archive.join("amiga").join("adf").join("Game (2).adf"));
    assert_eq!(std::fs::read(&copy).unwrap(), b"disk");
    assert!(!from.exists() && !dir.join("Game.adf.missing").exists());
    assert!(archive.join("amiga/adf/Game (2).adf.missing").is_file());
    assert!(dir.join("Other.txt").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}
