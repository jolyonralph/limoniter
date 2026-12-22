use super::*;
use crate::media::flux::made::{self, Shape};
use crate::media::tests::fixture;
use crate::media::write::Blank;

const DD: Shape = Shape { heads: 2, per_track: 9, code: 2, first: 1, cell: 2000.0, fm: false, step: 1 };

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-identify-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn guess(name: &str, copy: Vec<u8>) -> Guess {
    let dir = temp(name);
    let path = dir.join("copy.scp");
    std::fs::write(&path, copy).unwrap();
    let guess = identify(&path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    guess
}

#[test]
fn each_kind_of_disk_is_told_from_a_few_of_its_tracks() {
    let acorn = Shape { heads: 1, per_track: 16, code: 1, first: 0, ..DD };
    let dfs = Shape { heads: 1, per_track: 10, code: 1, first: 0, cell: 4000.0, fm: true, step: 1 };
    let of = |blank: Blank| blank.make("LETTERS");
    let disks = [
        ("pc360", made::ibm(&of(Blank::PcFloppy360), DD), "ibm.360", "PC, 360K"),
        ("pc360in80", made::ibm(&of(Blank::PcFloppy360), Shape { step: 2, ..DD }), "ibm.360", "two tracks at a time"),
        ("pc720", made::ibm(&of(Blank::PcFloppy720), DD), "ibm.720", "PC"),
        ("pc1440", made::ibm(&of(Blank::PcFloppy1440), Shape { per_track: 18, cell: 1000.0, ..DD }), "ibm.1440", "PC, 1440K"),
        ("plus3", made::ibm(&vec![0xE5; 184_320], Shape { heads: 1, ..DD }), "zx.3dos.ss40", "Spectrum +3"),
        ("cpc", made::ibm(&vec![0xE5; 184_320], Shape { heads: 1, first: 0xC1, ..DD }), "amstrad.cpc.data", "Amstrad CPC"),
        ("d81", made::ibm(&of(Blank::D81), Shape { per_track: 10, ..DD }), "commodore.1581", "1581"),
        ("adfss", made::ibm(&of(Blank::AdfsS), acorn), "acorn.adfs.160", "160K"),
        ("adfsm", made::ibm(&of(Blank::AdfsM), acorn), "acorn.adfs.320", "320K"),
        ("adfse", made::ibm(&of(Blank::AdfsE), Shape { per_track: 5, code: 3, first: 0, ..DD }), "acorn.adfs.800", "Archimedes"),
        ("trdos", made::ibm(&of(Blank::TrDos), Shape { per_track: 16, code: 1, ..DD }), "zx.trdos.ds80", "TR-DOS"),
        ("dfs40", made::ibm(&of(Blank::BbcSsd40), dfs), "acorn.dfs.ss", "40 tracks"),
        ("dfs80", made::ibm(&of(Blank::BbcSsd80), dfs), "acorn.dfs.ss80", "80 tracks"),
        ("odd", made::ibm(&vec![1; 400_000], Shape { per_track: 7, ..DD }), "", "7 sectors of 512"),
        ("amiga", made::amiga(&of(Blank::AmigaDd)), "amiga.amigados", "named \u{201C}LETTERS"),
        ("loader", made::amiga(&vec![7; 901_120]), "amiga.amigados", "loads itself"),
        ("d64", made::commodore(&of(Blank::D64), 1), "commodore.1541", "1541"),
        ("d64in80", made::commodore(&of(Blank::D64), 2), "commodore.1541", "two tracks at a time"),
        ("dos", made::apple(&of(Blank::AppleDos), false), "apple2.appledos.140", "DOS 3.3"),
        ("prodos", made::apple(&of(Blank::AppleProdos), true), "apple2.prodos.140", "ProDOS"),
    ];
    for (name, copy, format, said) in disks {
        let guess = guess(name, copy);
        assert!(guess.format == format && guess.said.contains(said), "{name}: {guess:?}");
        assert_eq!(guess.double_step, name.ends_with("in80"), "{name}");
        assert!(format.is_empty() || crate::greaseweazle::all_formats().contains(&format), "{format} is one gw has");
    }
}

#[test]
fn an_hp_150s_disk_is_read_one_side_only() {
    let one_side = Shape { heads: 1, per_track: 16, code: 1, first: 0, ..DD };
    let mut disk = vec![0xE5; 70 * 16 * 256];
    disk[3..11].copy_from_slice(b"HP150   ");
    let told = guess("hp150", made::ibm(&disk, one_side));
    assert_eq!((told.format, told.said.as_str(), told.double_step), ("hp.150", "HP 150, one side, 280K", false));
    assert!(crate::greaseweazle::all_formats().contains(&"hp.150"));
    // Its later disk has two sides, and a PC's files but not a PC's tracks.
    let mut disk = Blank::PcFloppy720.make("WORK");
    disk[3..11].copy_from_slice(b"HP150   ");
    disk[19..21].copy_from_slice(&1386u16.to_le_bytes());
    let told = guess("hp150ds", made::ibm(&disk[..77 * 18 * 512], DD));
    assert_eq!((told.format, told.said.as_str()), ("hp.150ds", "HP 150, 693K"));
    assert!(crate::greaseweazle::all_formats().contains(&"hp.150ds"));
    // The drive's own small sector tells one with some other system's files, and isn't counted with the sixteen.
    let place = (0, 0);
    let sector = |id: u8, size: usize| Found { cylinder: 0, head: 0, id, size, data: Some(vec![0; size]) };
    let mut track: Vec<Found> = (0..16).map(|id| sector(id, 256)).collect();
    let tell = |track: &[Found]| ibm(&track.iter().map(|f| (&place, f)).collect::<Vec<_>>(), 1, false, Some(40));
    assert_eq!(tell(&track).0, "");
    track.push(sector(17, 128));
    assert_eq!(tell(&track), ("hp.150", "HP, one side, 280K".to_string()));
}

#[test]
fn an_st_disk_is_told_from_a_pcs_by_its_boot_sector_or_its_files() {
    let mut disk = Blank::PcFloppy720.make("GAMES");
    let root = 512 * (1 + 2 * usize::from(disk[22]));
    let set = |disk: &mut Vec<u8>, name: &[u8; 11]| {
        disk[root + 32..][..11].copy_from_slice(name);
        disk[root + 43] = 0x20;
    };
    // Neither: nothing in it says.
    disk[510..512].fill(0);
    let told = |disk: &[u8]| guess("st", made::ibm(disk, DD));
    assert!(told(&disk).said.contains("PC or Atari ST"), "{:?}", told(&disk));
    set(&mut disk, b"ELITE   PRG");
    assert_eq!((told(&disk).format, told(&disk).said.as_str()), ("atarist.720", "Atari ST, 720K"));
    set(&mut disk, b"ELITE   EXE");
    assert_eq!(told(&disk).format, "ibm.720");
    // One the ST starts from adds up to 0x1234, whatever else is on it.
    let sum = disk[..510].as_chunks::<2>().0.iter().fold(0u16, |sum, b| sum.wrapping_add(u16::from_be_bytes(*b)));
    disk[510..512].copy_from_slice(&0x1234u16.wrapping_sub(sum).to_be_bytes());
    assert_eq!(told(&disk).format, "atarist.720");
    disk[..3].copy_from_slice(&[0xEB, 0xFE, 0x90]);
    disk[510..512].fill(0);
    assert_eq!(told(&disk).format, "msx.2dd");
    assert_eq!(guess("stblank", made::ibm(&Blank::AtariSt720.make("X"), DD)).format.split('.').next_back(), Some("720"));
}

#[test]
fn a_protected_disk_and_a_blank_one_are_copied_raw() {
    // Its first track's as it should be, and the others are of some other recording.
    let copy = made::ibm(&Blank::PcFloppy720.make("X")[..9 * 1024], DD);
    let guess = guess("protected", copy);
    assert!(guess.format.is_empty() && guess.said.contains("protected"), "{guess:?}");
    let blank = self::guess("blank", made::noise());
    assert!(blank.format.is_empty() && blank.said.contains("may be blank"), "{blank:?}");
    // Nor does a file that isn't one do any harm.
    let dir = temp("broken");
    std::fs::write(dir.join("x.scp"), b"SCP and then nothing").unwrap();
    assert!(identify(&dir.join("x.scp")).is_err() || identify(&dir.join("x.scp")).unwrap().format.is_empty());
    assert!(identify(&dir.join("none.scp")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn names_come_from_the_label_then_from_whats_on_the_disk() {
    let dir = temp("names");
    for (file, names) in [("test.d64", "TEST DISK"), ("test.d81", "BIG DISK"), ("fat12.img", "TESTVOL")] {
        let path = dir.join(file);
        std::fs::write(&path, fixture(file)).unwrap();
        assert_eq!(names_for(&path).first().map(String::as_str), Some(names), "{file}");
    }
    for (blank, ending) in [(Blank::AmigaDd, "adf"), (Blank::PcFloppy720, "img"), (Blank::D64, "d64"), (Blank::BbcSsd80, "ssd"), (Blank::AppleProdos, "po"), (Blank::AdfsE, "adf")] {
        let path = dir.join(format!("blank.{ending}"));
        std::fs::write(&path, blank.make("LETTERS")).unwrap();
        assert_eq!(names_for(&path).first().map(|n| n.to_uppercase()).as_deref(), Some("LETTERS"), "{ending}");
        // A label that says nothing isn't offered.
        std::fs::write(&path, blank.make("EMPTY")).unwrap();
        assert!(names_for(&path).is_empty(), "{ending}: {:?}", names_for(&path));
    }
    for (label, name) in [("Deluxe Paint II", Some("Deluxe Paint II")), ("GAME/1: X?", Some("GAME_1_ X")), ("disk 1", None), ("NO NAME", None), ("- -", None), ("con", Some("con_")), ("\u{1}\u{2}", None), ("...Elite...", Some("Elite"))] {
        assert_eq!(fit(label).as_deref(), name, "{label}");
    }
    // With no label, the one program there is.
    let mut disk = Blank::PcFloppy720.make("NO NAME");
    let root = 512 * (1 + 2 * usize::from(disk[22]));
    disk[root + 32..][..11].copy_from_slice(b"ELITE   PRG");
    disk[root + 43] = 0x20;
    let path = dir.join("st.st");
    std::fs::write(&path, &disk).unwrap();
    assert_eq!(names_for(&path), ["ELITE"]);
    // Or the one file of any kind.
    disk[root + 40..][..3].copy_from_slice(b"WKS");
    std::fs::write(&path, &disk).unwrap();
    assert_eq!(names_for(&path), ["ELITE"]);
    disk[root + 64..][..11].copy_from_slice(b"OTHER   WKS");
    disk[root + 75] = 0x20;
    std::fs::write(&path, &disk).unwrap();
    assert!(names_for(&path).is_empty(), "two, and neither says more than the other");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nothing_is_ever_written_over() {
    let dir = temp("rename");
    let image = dir.join("Floppy.adf");
    std::fs::write(&image, b"new").unwrap();
    std::fs::write(dir.join("Elite.adf"), b"old").unwrap();
    let to = rename(&image, " Elite.adf ").unwrap();
    assert_eq!(to, dir.join("Elite (2).adf"));
    assert_eq!((std::fs::read(&to).unwrap(), std::fs::read(dir.join("Elite.adf")).unwrap()), (b"new".to_vec(), b"old".to_vec()));
    // No name, or the same one, leaves it where it is; a path in a name doesn't take it elsewhere.
    assert_eq!(rename(&to, "  ").unwrap(), to);
    assert_eq!(rename(&to, "Elite (2)").unwrap(), to);
    assert_eq!(rename(&to, "../a/b").unwrap().parent(), Some(dir.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_amiga_disk_with_a_track_of_its_own_is_read_into_an_extended_adf() {
    let found = guess("own-tracks", made::amiga_protected(&Blank::AmigaDd.make("GAME")));
    assert_eq!(found.format, "amiga.amigados");
    assert!(found.extended, "{found:?}");
    assert!(found.said.contains("track 1 side 1") && found.said.contains("extended ADF"), "{}", found.said);
    assert!(!guess("ordinary", made::amiga(&Blank::AmigaDd.make("GAME"))).extended);
}

#[test]
fn an_amiga_disk_says_what_its_boot_block_is_and_names_a_virus_from_the_brainfile() {
    use crate::amiga_bootblock_id::{self as id, Kind, tests::{bbbf, odd_boot_block}};
    let mut disk = Blank::AmigaDd.make("GAME");
    // The blank's own boot block is empty (a formatted disk, not bootable).
    let plain = guess("boot-empty", made::amiga(&disk));
    assert_eq!(plain.boot.as_ref().map(|b| b.kind), Some(Kind::Empty), "{:?}", plain.boot);
    disk[..1024].copy_from_slice(&id::standard_boot_block(1, 880, true));
    let standard = guess("boot-standard", made::amiga(&disk));
    assert_eq!(standard.boot.as_ref().map(|b| b.kind), Some(Kind::Standard), "{:?}", standard.boot);
    // A made-up boot block that a brainfile built here names as a virus.
    let virus = odd_boot_block(6);
    disk[..1024].copy_from_slice(&virus);
    let places = [3u8, 4, 5, 6];
    let total = places.iter().fold(0u32, |s, i| s.wrapping_add(u32::from_be_bytes(virus[usize::from(*i) * 4..usize::from(*i) * 4 + 4].try_into().unwrap())));
    let dir = temp("brainfile");
    let file = dir.join("Bootblock.brainfile");
    std::fs::write(&file, bbbf(&[(places, total, "Test Bug")], "BBBF 1.0")).unwrap();
    id::set_brainfile(Some(&file)).unwrap();
    let found = guess("boot-virus", made::amiga(&disk));
    id::set_brainfile(None).unwrap();
    let boot = found.boot.expect("the boot block was read");
    assert!(boot.is_virus() && boot.line().contains("Test Bug virus"), "{boot:?}");
    assert!(guess("ibm", made::ibm(&Blank::PcFloppy720.make("X"), DD)).boot.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
