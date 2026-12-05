use super::*;
use crate::media::tests::fixture;

fn report_of(name: &str, bytes: Vec<u8>) -> Report {
    let head = bytes[..bytes.len().min(0x8800)].to_vec();
    build(Arc::new(bytes), name, &head)
}

fn row<'a>(r: &'a Report, key: &str) -> Option<&'a str> {
    r.summary.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn contents(r: &Report) -> &Table {
    r.sections.iter().flat_map(|s| &s.tables).find(|t| t.title == "Contents").expect("a contents table")
}

#[test]
fn an_amiga_disk_says_its_boot_block_and_free_blocks() {
    let r = report_of("ofs.adf", fixture("ofs.adf"));
    assert!(row(&r, "Format").unwrap().contains("Amiga"), "{:?}", r.summary);
    assert_eq!(row(&r, "File system"), Some("OFS"));
    assert!(row(&r, "Geometry").unwrap().contains("80 tracks"));
    assert!(row(&r, "Blocks").unwrap().contains("1,760 in all"), "{:?}", r.summary);
    assert!(row(&r, "Free space").is_some());
    assert!(row(&r, "Boot block").is_some());
    assert!(!contents(&r).rows.is_empty());
    for (name, fs) in [("ffs.adf", "FFS"), ("ffs-intl.adf", "FFS, international"), ("ofs-dircache.adf", "OFS, directory cache"), ("ffs-longnames.adf", "FFS, long names")] {
        assert_eq!(row(&report_of(name, fixture(name)), "File system"), Some(fs), "{name}");
    }
}

#[test]
fn an_amiga_boot_block_with_the_standard_code_is_told() {
    let mut bytes = fixture("ffs.adf");
    bytes[12..20].copy_from_slice(&[0x43, 0xFA, 0x00, 0x18, 0x4E, 0xAE, 0xFF, 0xA0]);
    bytes[4..8].copy_from_slice(&[0; 4]);
    let sum = !carry_for_test(&bytes[..1024]);
    bytes[4..8].copy_from_slice(&sum.to_be_bytes());
    let r = report_of("boot.adf", bytes);
    assert_eq!(row(&r, "Bootable"), Some("Yes"), "{:?}", r.summary);
    assert!(row(&r, "Boot block").unwrap().contains("standard"));
}

fn carry_for_test(bytes: &[u8]) -> u32 {
    let mut sum = 0u32;
    for c in bytes.as_chunks::<4>().0 {
        let (n, carried) = sum.overflowing_add(u32::from_be_bytes([c[0], c[1], c[2], c[3]]));
        sum = if carried { n.wrapping_add(1) } else { n };
    }
    sum
}

#[test]
fn a_commodore_disk_and_a_fat_disk_say_their_parameters() {
    let r = report_of("test.d64", fixture("test.d64"));
    assert!(row(&r, "Blocks free").is_some(), "{:?}", r.summary);
    assert!(row(&r, "Disk name").is_some());
    let r = report_of("fat12.img", fixture("fat12.img"));
    assert_eq!(row(&r, "File system"), Some("FAT12"), "{:?}", r.summary);
    assert!(row(&r, "Free space").is_some());
    assert!(row(&r, "Geometry").is_some());
}

#[test]
fn a_zip_gives_packed_sizes_methods_and_crcs() {
    let r = report_of("nested.zip", fixture("nested.zip"));
    assert_eq!(row(&r, "Format"), Some("ZIP archive"));
    assert!(row(&r, "Packed size").is_some() && row(&r, "Unpacked size").is_some());
    let table = contents(&r);
    assert_eq!(table.columns[2], "Packed");
    assert!(table.rows.iter().all(|r| r.len() == table.columns.len()));
    assert!(table.rows.iter().any(|r| r[6].len() == 8), "{:?}", table.rows);
}

#[test]
fn an_iso_lists_its_tree_as_paths() {
    let r = report_of("test.iso", fixture("test.iso"));
    assert!(!contents(&r).rows.is_empty(), "{:?}", r.summary);
    assert!(row(&r, "Files").is_some());
}

#[test]
fn broken_images_say_what_was_read_and_never_panic() {
    let adf = fixture("ofs.adf");
    for cut in [0usize, 100, 1024, 5000, 450_000, 900_000] {
        let r = report_of("cut.adf", adf[..cut.min(adf.len())].to_vec());
        assert!(r.summary.iter().any(|(k, _)| k == "File size"), "cut {cut}");
    }
    // Trash in the root block's place.
    let mut bad = adf.clone();
    bad[880 * 512..881 * 512].fill(0xAA);
    let r = report_of("bad.adf", bad);
    assert!(row(&r, "Root block").is_some() || row(&r, "Problem").is_some() || !r.sections.is_empty(), "{:?}", r.summary);
    let zip = fixture("nested.zip");
    for cut in [0usize, 10, 30, zip.len() - 5] {
        let r = report_of("cut.zip", zip[..cut].to_vec());
        assert!(row(&r, "Format").is_some());
    }
    let r = report_of("junk.zip", vec![b'P', b'K', 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24]);
    assert!(row(&r, "Problem").is_some(), "{:?}", r.summary);
    let fat = fixture("fat12.img");
    let mut cut = fat[..20_000].to_vec();
    cut.truncate(20_000);
    let _ = report_of("cut.img", cut);
}

#[test]
fn a_lha_archive_gives_methods_and_ratio() {
    let data = crate::media::lha::tests::stored("docs/readme.txt", b"hello hello hello");
    let r = report_of("a.lha", data);
    assert_eq!(row(&r, "Format"), Some("LHA archive"), "{:?}", r.summary);
    assert!(contents(&r).rows[0][0].contains("readme.txt"));
}

#[test]
fn the_files_in_real_places_are_reported_or_left_alone() {
    // A text file isn't an image, so File properties has nothing to add.
    let dir = std::env::temp_dir().join(format!("limoniter-kinds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let text = dir.join("a.txt");
    std::fs::write(&text, "hello").unwrap();
    assert!(report(&text, "a.txt").is_none());
    let adf = dir.join("x.adf");
    std::fs::write(&adf, fixture("ffs.adf")).unwrap();
    let r = report(&adf, "x.adf").expect("an ADF is reported");
    assert!(row(&r, "Format").is_some());
    std::fs::remove_dir_all(&dir).ok();
}
