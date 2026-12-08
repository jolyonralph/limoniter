use super::*;

fn listed(bytes: &[u8]) -> (Vec<String>, String) {
    let listing = basic::list_plus3(bytes);
    let info = listing.info.iter().map(|(a, b)| format!("{a} {b}")).collect::<Vec<_>>().join(";");
    (listing.lines.clone(), info)
}

#[test]
fn each_kind_gets_its_launcher_line_read_back_by_the_lister_with_autostart_10() {
    for (kind, path, want) in [
        (Kind::Basic, "/a/b.bas", vec!["LOAD \"/a/b.bas\""]),
        (Kind::Nex, "/a/b.nex", vec![".nexload /a/b.nex"]),
        (Kind::Tap, "/a/b.tap", vec![".tapein /a/b.tap", "LOAD \"t:\"", "LOAD \"\""]),
        (Kind::Snapshot, "/a/b.sna", vec![".snapload /a/b.sna"]),
        (Kind::Nex, "/a b/c.nex", vec![".nexload \"/a b/c.nex\""]),
    ] {
        let bytes = launcher(kind, path).unwrap();
        assert!(bytes.starts_with(b"PLUS3DOS"));
        assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 10);
        let (lines, info) = listed(&bytes);
        assert_eq!(lines.len(), want.len(), "{lines:?}");
        for (line, want) in lines.iter().zip(&want) {
            assert!(line.contains(want), "{line} should hold {want}");
        }
        assert!(info.contains("10"), "{info}");
    }
}

#[test]
fn the_header_checksum_is_right() {
    let bytes = launcher(Kind::Nex, "/x.nex").unwrap();
    assert_eq!(bytes[..127].iter().fold(0u8, |s, b| s.wrapping_add(*b)), bytes[127]);
}

#[test]
fn kinds_come_from_the_ending() {
    assert_eq!(kind_of("A.NEX"), Some(Kind::Nex));
    assert_eq!(kind_of("a.z80"), Some(Kind::Snapshot));
    assert_eq!(kind_of("a.snx"), Some(Kind::Snapshot));
    assert_eq!(kind_of("a.txt"), None);
    assert_eq!(kind_of("a"), None);
}

#[test]
fn text_basic_is_tokenised_with_autostart_at_its_first_line_and_the_launcher_follows() {
    let lines: Vec<String> = vec!["  20 BORDER 1".into(), "  30 PRINT \"hi\"".into()];
    let queue = plan("/home/me", "prog.bas", Source::Text(&lines)).unwrap().unwrap();
    assert_eq!(queue.len(), 2);
    assert_eq!(queue[0].0, "/home/me/prog.bas");
    assert_eq!(queue[1].0, LAUNCHER);
    assert_eq!(u16::from_le_bytes([queue[0].1[18], queue[0].1[19]]), 20);
    assert_eq!(listed(&queue[0].1).0.len(), 2);
    assert!(listed(&queue[1].1).0[0].contains("LOAD \"/home/me/prog.bas\""));
}

#[test]
fn a_tokenised_program_without_autostart_is_given_its_first_line() {
    let program = basic::tokenise_spectrum(&["  5 BORDER 2", "  10 PRINT 1"], ZxDialect::Next).unwrap();
    let plain = basic::plus3dos_file(&program, None);
    let fixed = with_autostart(&plain).unwrap();
    assert_eq!(u16::from_le_bytes([fixed[18], fixed[19]]), 5);
    assert_eq!(fixed[..127].iter().fold(0u8, |s, b| s.wrapping_add(*b)), fixed[127]);
    assert_eq!(&fixed[128..], &plain[128..]);
    // One that has an autostart is left as it is.
    let started = basic::plus3dos_file(&program, Some(10));
    assert_eq!(with_autostart(&started).unwrap(), started);
    // A bare program gets a header.
    let bare = with_autostart(&program).unwrap();
    assert_eq!(u16::from_le_bytes([bare[18], bare[19]]), 5);
    assert!(with_autostart(b"hello there").is_err());
}

#[test]
fn other_kinds_send_the_file_untouched_and_unknown_ones_are_refused() {
    let queue = plan("/", "g.nex", Source::<String>::Bytes(vec![1, 2, 3])).unwrap().unwrap();
    assert_eq!(queue[0], ("/g.nex".to_string(), vec![1, 2, 3]));
    assert_eq!(queue[1].0, LAUNCHER);
    assert!(plan("/", "g.txt", Source::<String>::Bytes(vec![1])).unwrap().is_none());
}

#[test]
fn syncrun_does_sync_then_loads_the_launcher() {
    let bytes = syncrun();
    assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 10);
    let (lines, _) = listed(&bytes);
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains(".sync"));
    assert!(lines[1].contains("LOAD \"/limoniter/run.bas\""));
}
