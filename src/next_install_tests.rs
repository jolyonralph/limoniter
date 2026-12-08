use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-nextinstall-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A ZIP archive of files stored as they are.
fn stored_zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let at = out.len() as u32;
        let sizes = [(bytes.len() as u32).to_le_bytes(), (bytes.len() as u32).to_le_bytes()].concat();
        out.extend(b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0\0\0\0\0");
        out.extend(&sizes);
        out.extend((name.len() as u16).to_le_bytes());
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(bytes);
        directory.extend(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0\0\0\0\0");
        directory.extend(&sizes);
        directory.extend((name.len() as u16).to_le_bytes());
        directory.extend([0u8; 12]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

fn nextsync_zip() -> Vec<u8> {
    stored_zip(&[("dot/sync", vec![1; 300]), ("dot/syncfast", vec![2; 200]), ("dot/syncslow", vec![3; 100]), ("nextsync.txt", b"about".to_vec()), ("server/readme.txt", b"x".to_vec())])
}

/// Something with the look of a `.sync5`.
fn sync5(size: usize, banner: &str) -> Vec<u8> {
    let mut bytes = banner.as_bytes().to_vec();
    bytes.resize(size, 0);
    bytes
}

const BANNER: &str = "NextSync 5.9.19 Clauzel/Komppa";

fn dots() -> Dots {
    Dots { sync: vec![1; 300], syncfast: vec![2; 200], syncslow: vec![3; 100], sync5: sync5(9000, BANNER), version: "NextSync 5.9.19".into() }
}

#[test]
fn the_zip_is_unpacked_when_its_hash_is_the_pinned_one_and_refused_when_not() {
    let zip = nextsync_zip();
    let [sync, fast, slow] = unpack_checked(&zip, &sha256_hex(&zip)).unwrap();
    assert_eq!((sync, fast, slow), (vec![1; 300], vec![2; 200], vec![3; 100]));
    // A wrong hash: refused, whatever is in it.
    assert!(unpack_checked(&zip, &"0".repeat(64)).unwrap_err().contains("checksum"));
    // The real pin isn't this made-up zip's.
    assert!(dots_from(&zip, sync5(9000, BANNER)).is_err());
    assert_eq!(NEXTSYNC_SHA256.len(), 64);
    // Missing a dot command.
    let short = stored_zip(&[("dot/sync", vec![1; 5])]);
    assert!(unpack_checked(&short, &sha256_hex(&short)).unwrap_err().contains("dot/syncfast"));
}

#[test]
fn sync5_is_checked_for_size_and_banner_and_its_version_read() {
    assert_eq!(check_sync5(&sync5(24_576, BANNER)).unwrap(), "NextSync 5.9.19");
    assert!(check_sync5(&sync5(100, BANNER)).is_err(), "too small");
    assert!(check_sync5(&sync5(70_000, BANNER)).is_err(), "too big");
    assert!(check_sync5(&sync5(9000, "nothing to see here")).is_err(), "no banner");
    assert!(check_sync5(&sync5(9000, "NextSync 5.9.19")).is_err(), "no credit");
    assert_eq!(check_sync5(&sync5(9000, "Clauzel/Komppa NextSync dot")).unwrap(), "NextSync");
}

#[test]
fn the_config_holds_only_the_address() {
    assert_eq!(config_bytes(" 192.168.1.20 ").unwrap(), b"192.168.1.20");
    assert!(config_bytes("").is_err());
    assert!(config_bytes("192.168.1.20:2048").is_err());
    assert!(config_bytes("a b").is_err());
}

#[test]
fn a_card_is_recognised_by_its_folders() {
    let base = scratch("recognise");
    let (a, b, c, d) = (base.join("a"), base.join("b"), base.join("c"), base.join("d"));
    std::fs::create_dir_all(a.join("nextzxos")).unwrap();
    std::fs::create_dir_all(b.join("SYS")).unwrap();
    std::fs::create_dir_all(b.join("Dot")).unwrap();
    std::fs::create_dir_all(c.join("sys")).unwrap();
    std::fs::create_dir_all(&d).unwrap();
    assert!(is_next_card(&a) && is_next_card(&b));
    assert!(!is_next_card(&c) && !is_next_card(&d));
    let drives: Vec<Drive> = [&d, &a, &c, &b].iter().map(|p| folder_drive((*p).clone())).collect();
    let ordered = order_cards(&drives);
    assert_eq!(ordered.iter().map(|(_, next)| *next).collect::<Vec<_>>(), [true, true, false, false]);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn the_files_are_written_with_old_ones_kept_and_the_config_exactly_the_address() {
    let card = scratch("write");
    std::fs::create_dir_all(card.join("dot")).unwrap();
    std::fs::write(card.join("dot/sync"), b"old sync").unwrap();
    std::fs::write(card.join("dot/sync.bak"), b"older").unwrap();
    let done = write_all(&card, &dots(), "192.168.1.20", &[true; 6]).unwrap();
    assert_eq!(done.len(), 6);
    assert_eq!(std::fs::read(card.join("limoniter/syncrun.bas")).unwrap(), crate::next_run::syncrun(), "syncrun is written, with its folder made");
    assert_eq!(std::fs::read(card.join("dot/sync")).unwrap(), vec![1; 300]);
    assert_eq!(std::fs::read(card.join("dot/sync.bak")).unwrap(), b"old sync", "the old one is kept, replacing an older .bak");
    assert_eq!(done[0].kept.as_deref(), Some("sync.bak"));
    assert_eq!(done[1].kept, None);
    assert_eq!(std::fs::read(card.join("dot/syncfast")).unwrap(), vec![2; 200]);
    assert_eq!(std::fs::read(card.join("dot/syncslow")).unwrap(), vec![3; 100]);
    assert_eq!(std::fs::read(card.join("dot/sync5")).unwrap().len(), 9000);
    assert_eq!(std::fs::read(card.join("sys/config/nextsync.cfg")).unwrap(), b"192.168.1.20");
    // No temporary names left behind.
    assert!(std::fs::read_dir(card.join("dot")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains(deploy::TEMP_ENDING)));
    // Only what's ticked is written; a second go keeps the config's old one.
    std::fs::write(card.join("dot/syncfast"), b"mine").unwrap();
    let done = write_all(&card, &dots(), "10.0.0.5", &[false, false, false, false, true, false]).unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(std::fs::read(card.join("dot/syncfast")).unwrap(), b"mine");
    assert_eq!(std::fs::read(card.join("sys/config/nextsync.cfg")).unwrap(), b"10.0.0.5");
    assert_eq!(std::fs::read(card.join("sys/config/nextsync.cfg.bak")).unwrap(), b"192.168.1.20");
    assert!(there(&card, CONFIG).is_some() && there(&card, "dot/nothing").is_none());
    let _ = std::fs::remove_dir_all(card);
}

#[test]
fn dots_from_checks_both_downloads() {
    let zip = nextsync_zip();
    assert!(dots_from(&zip, sync5(9000, BANNER)).is_err(), "the made-up zip isn't the pinned release");
    let dots = dots_checked(&zip, &sha256_hex(&zip), sync5(9000, BANNER)).unwrap();
    assert_eq!(dots.version, "NextSync 5.9.19");
    assert!(dots_checked(&zip, &sha256_hex(&zip), sync5(10, BANNER)).is_err());
}

#[test]
fn dates_are_written_year_first() {
    assert_eq!(date_text(0), "1970-01-01");
    assert_eq!(date_text(1_796_428_800), "2026-12-05");
}

/// The real downloads, checked as Install checks them. Skipped unless asked for, as it fetches from GitHub:
/// `cargo test --release -- --ignored the_real_downloads`.
#[test]
#[ignore = "fetches from GitHub; run by hand"]
fn the_real_downloads_unpack_and_check() {
    let dots = fetch().expect("both downloads");
    assert_eq!(dots.sync.len(), 7604, "NextSync 1.2's dot/sync");
    assert!(dots.version.starts_with("NextSync 5"), "{}", dots.version);
}
