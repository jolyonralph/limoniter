use super::*;

/// A brainfile built here: the header, then each entry as its four places, its total and its name.
pub(crate) fn bbbf(entries: &[([u8; 4], u32, &str)], version: &str) -> Vec<u8> {
    let mut out = b"BBBF".to_vec();
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_be_bytes());
    for (places, total, name) in entries {
        out.extend_from_slice(places);
        out.extend_from_slice(&total.to_be_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(0);
    }
    out.extend_from_slice(format!("$VER: {version}").as_bytes());
    out.push(0);
    out
}

/// A boot block of made-up code that is a right boot block, as a virus's would be.
pub(crate) fn odd_boot_block(seed: u8) -> [u8; BOOT_SIZE] {
    let mut boot = [0u8; BOOT_SIZE];
    boot[..4].copy_from_slice(b"DOS\0");
    boot[8..12].copy_from_slice(&880u32.to_be_bytes());
    for (i, byte) in boot.iter_mut().enumerate().skip(12).take(300) {
        *byte = (i as u8).wrapping_mul(7).wrapping_add(seed);
    }
    let sum = checksum_for(&boot);
    boot[4..8].copy_from_slice(&sum.to_be_bytes());
    boot
}

fn total_at(boot: &[u8], places: [u8; 4]) -> u32 {
    places.iter().fold(0u32, |sum, i| sum.wrapping_add(u32::from_be_bytes(boot[usize::from(*i) * 4..usize::from(*i) * 4 + 4].try_into().unwrap())))
}

#[test]
fn the_standard_boot_blocks_are_known_in_every_dos_type() {
    for dos_type in 0..=7u8 {
        let old = standard_boot_block(dos_type, 880, false);
        let found = identify_with(&old, None);
        assert_eq!(found.kind, Kind::Standard, "{found:?}");
        assert!(found.name.contains("1.x"), "{}", found.name);
        let new = standard_boot_block(dos_type, 880, true);
        let found = identify_with(&new, None);
        assert_eq!(found.kind, Kind::Standard, "{found:?}");
        assert!(found.name.contains("2.0"), "{}", found.name);
        assert_eq!(suggests_new_boot_block(&found), Some(false));
    }
    assert!(identify_with(&standard_boot_block(3, 880, true), None).name.contains("FFS international"));
}

#[test]
fn the_code_the_brief_names_as_limoniters_own_is_the_standard_one() {
    let mut boot = [0u8; BOOT_SIZE];
    boot[..4].copy_from_slice(b"DOS\x01");
    boot[8..12].copy_from_slice(&880u32.to_be_bytes());
    let code = [0x43, 0xFA, 0x00, 0x18, 0x4E, 0xAE, 0xFF, 0xA0, 0x4A, 0x80, 0x67, 0x0A, 0x20, 0x40, 0x20, 0x68, 0x00, 0x16, 0x70, 0x00, 0x4E, 0x75, 0x70, 0xFF, 0x4E, 0x75];
    boot[12..12 + code.len()].copy_from_slice(&code);
    boot[12 + code.len()..12 + code.len() + 12].copy_from_slice(b"dos.library\0");
    let sum = checksum_for(&boot);
    boot[4..8].copy_from_slice(&sum.to_be_bytes());
    assert_eq!(identify_with(&boot, None).kind, Kind::Standard);
    // One more byte of anything after it, and it's some other code.
    boot[600] = 1;
    let sum = checksum_for(&boot);
    boot[4..8].copy_from_slice(&sum.to_be_bytes());
    assert_eq!(identify_with(&boot, None).kind, Kind::Unknown);
}

#[test]
fn bad_checksums_empty_blocks_and_other_things_are_told() {
    let mut boot = standard_boot_block(1, 880, true);
    boot[100] ^= 0xFF;
    let found = identify_with(&boot, None);
    assert_eq!(found.kind, Kind::Damaged);
    assert_eq!(suggests_new_boot_block(&found), Some(true));
    assert!(found.line().contains("Repair a copy"));
    assert_eq!(identify_with(&[0u8; BOOT_SIZE], None).kind, Kind::Empty);
    assert_eq!(identify_with(&[], None).kind, Kind::Empty);
    assert_eq!(identify_with(&[1, 2, 3], None).kind, Kind::Damaged);
    let mut formatted = [0u8; BOOT_SIZE];
    formatted[..4].copy_from_slice(b"DOS\0");
    formatted[8..12].copy_from_slice(&880u32.to_be_bytes());
    let sum = checksum_for(&formatted);
    formatted[4..8].copy_from_slice(&sum.to_be_bytes());
    let found = identify_with(&formatted, None);
    assert_eq!(found.kind, Kind::Empty);
    assert_eq!(suggests_new_boot_block(&found), None);
    let mut kick = [0u8; BOOT_SIZE];
    kick[..4].copy_from_slice(b"KICK");
    kick[20] = 9;
    assert_eq!(identify_with(&kick, None).kind, Kind::NotDos);
    assert_eq!(identify_with(&odd_boot_block(5), None).kind, Kind::Unknown);
    assert_eq!(suggests_new_boot_block(&identify_with(&odd_boot_block(5), None)), None);
}

#[test]
fn a_hand_built_bbbf_brainfile_names_viruses_by_their_four_longwords() {
    let virus = odd_boot_block(9);
    let other = odd_boot_block(77);
    let places = [3, 4, 5, 6];
    let file = bbbf(&[(places, total_at(&virus, places), "Test Bug"), ([3, 4, 12, 24], 0xDEAD_BEEF, "Never Seen"), ([5, 6, 7, 8], total_at(&other, [5, 6, 7, 8]), "Helper anti")], "BBBF 9.99 (1.1.99)");
    let brain = Brain::parse(&file).unwrap();
    assert_eq!(brain.len(), 3);
    assert!(brain.description.contains("BBBF 9.99"), "{}", brain.description);
    let found = identify_with(&virus, Some(&brain));
    assert_eq!((found.kind, found.name.as_str()), (Kind::Virus, "Test Bug virus"));
    assert!(found.is_virus() && found.line().contains("a known virus") && found.line().contains("Repair a copy"));
    assert_eq!(suggests_new_boot_block(&found), Some(true));
    assert!(found.source.contains("BBBF 9.99"));
    let anti = identify_with(&other, Some(&brain));
    assert_eq!(anti.kind, Kind::Utility, "{anti:?}");
    assert_eq!(suggests_new_boot_block(&anti), Some(false));
    // Without the brainfile the same block is only unknown, and a standard block is never a virus.
    assert_eq!(identify_with(&virus, None).kind, Kind::Unknown);
    assert_eq!(identify_with(&standard_boot_block(1, 880, true), Some(&brain)).kind, Kind::Standard);
    // A virus whose checksum is spoilt is still named.
    let mut spoilt = virus;
    spoilt[4] ^= 1;
    assert!(identify_with(&spoilt, Some(&brain)).is_virus());
}

#[test]
fn a_bbbf_brainfile_with_bad_entries_keeps_the_good_ones() {
    let virus = odd_boot_block(1);
    let good = ([3, 4, 5, 6], total_at(&virus, [3, 4, 5, 6]), "Good One");
    let file = bbbf(&[([3, 4, 5, 44], 1, "Fine"), good], "x");
    assert_eq!(Brain::parse(&file).unwrap().len(), 2);
    // A place of 256 or more can't be written in a byte, but 0xFF is the last longword: it works.
    let file = bbbf(&[([255, 255, 255, 255], 5, "Last")], "x");
    assert!(Brain::parse(&file).is_ok());
    // Cut short in the middle of an entry: what came before is kept.
    let mut cut = bbbf(&[good, ([1, 2, 3, 4], 9, "Second")], "x");
    cut.truncate(10 + 9 + "Good One".len() + 4 + 5);
    assert_eq!(Brain::parse(&cut).unwrap().len(), 1);
    assert!(Brain::parse(b"BBBF").is_err());
    assert!(Brain::parse(&bbbf(&[], "x")).is_err());
}

#[test]
fn limoniters_own_list_names_boot_blocks_by_their_code() {
    let intro = odd_boot_block(33);
    let mut other = odd_boot_block(33);
    // The DOS type and the root block don't matter, only the code from the 13th byte.
    other[3] = 1;
    other[8..12].copy_from_slice(&1u32.to_be_bytes());
    let sum = checksum_for(&other);
    other[4..8].copy_from_slice(&sum.to_be_bytes());
    let text = format!("# a list\n\n{:016x} intro Test Intro by Nobody\n{:016x}\tloader  A Loader\nnonsense line\n{:016x} virus Bad One\n12 flowers Not a kind\n", code_hash(&intro), code_hash(&odd_boot_block(40)), code_hash(&odd_boot_block(41)));
    let brain = Brain::parse(text.as_bytes()).unwrap();
    assert_eq!(brain.len(), 3);
    for boot in [intro, other] {
        let found = identify_with(&boot, Some(&brain));
        assert_eq!((found.kind, found.name.as_str()), (Kind::Intro, "Test Intro by Nobody"));
        assert_eq!(suggests_new_boot_block(&found), Some(false));
    }
    assert_eq!(identify_with(&odd_boot_block(40), Some(&brain)).kind, Kind::Loader);
    assert_eq!(identify_with(&odd_boot_block(41), Some(&brain)).kind, Kind::Virus);
    assert!(Brain::parse(b"nothing useful\n").is_err());
    assert!(Brain::parse(&[0xFF, 0x00, 0x13, 0x00]).is_err());
    assert!(Brain::parse(b"").is_err());
}

/// A small generator, so the fuzzing is the same every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn damaged_brainfiles_and_boot_blocks_never_panic() {
    let virus = odd_boot_block(9);
    let good = bbbf(&[([3, 4, 5, 6], total_at(&virus, [3, 4, 5, 6]), "Test Bug"), ([5, 6, 7, 8], 77, "Another one anti")], "BBBF 1.0");
    let list = format!("{:016x} virus Name\n", code_hash(&virus)).into_bytes();
    let mut random = Random(0x1234_5678_9ABC_DEF1);
    for round in 0..3000 {
        let mut bytes = if round % 2 == 0 { good.clone() } else { list.clone() };
        for _ in 0..1 + random.next() % 6 {
            let at = (random.next() as usize) % bytes.len();
            match random.next() % 4 {
                0 => bytes[at] = random.next() as u8,
                1 => bytes.truncate(at),
                2 => bytes.insert(at, random.next() as u8),
                _ => {
                    let end = (at + 1 + (random.next() as usize) % 8).min(bytes.len());
                    bytes.drain(at..end);
                }
            }
            if bytes.is_empty() {
                break;
            }
        }
        if let Ok(brain) = Brain::parse(&bytes) {
            identify_with(&virus, Some(&brain));
        }
        let mut junk: Vec<u8> = (0..(random.next() % 1100)).map(|_| random.next() as u8).collect();
        if round % 3 == 0 && junk.len() >= 4 {
            junk[..4].copy_from_slice(b"DOS\0");
        }
        let brain = Brain::parse(&good).unwrap();
        let found = identify_with(&junk, Some(&brain));
        suggests_new_boot_block(&found);
        found.line();
        // Pure junk as a brainfile too.
        let _ = Brain::parse(&junk);
    }
}

#[test]
fn the_brainfile_chosen_is_read_and_a_bad_one_is_refused() {
    let folder = std::env::temp_dir().join(format!("limoniter-bootid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let virus = odd_boot_block(21);
    let path = folder.join("Bootblock.brainfile");
    std::fs::write(&path, bbbf(&[([3, 4, 5, 6], total_at(&virus, [3, 4, 5, 6]), "Chosen"), ([1, 2, 3, 4], 0, "Other")], "BBBF 1.0")).unwrap();
    assert_eq!(identify(&virus).kind, Kind::Unknown);
    set_brainfile(Some(&path)).unwrap();
    assert_eq!(brainfile_path().as_deref(), Some(path.as_path()));
    assert_eq!(identify(&virus).name, "Chosen virus");
    assert!(brainfile_summary().contains("2 boot blocks"), "{}", brainfile_summary());
    let bad = folder.join("bad");
    std::fs::write(&bad, [0u8, 1, 2, 3, 0xFE]).unwrap();
    assert!(set_brainfile(Some(&bad)).is_err());
    assert_eq!(brainfile_path().as_deref(), Some(path.as_path()), "the choice stays");
    set_brainfile(None).unwrap();
    assert_eq!(identify(&virus).kind, Kind::Unknown);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Reads a real brainfile if one is named (LIMONITER_TEST_BBBF=/path/to/Bootblock.brainfile); none is in the tree.
#[test]
fn a_real_brainfile_reads_when_one_is_given() {
    let Some(path) = std::env::var_os("LIMONITER_TEST_BBBF") else { return };
    let brain = read_brainfile(Path::new(&path)).unwrap();
    assert!(brain.len() > 100, "{}", brain.len());
    println!("{} boot blocks, {}", brain.len(), brain.description);
}
