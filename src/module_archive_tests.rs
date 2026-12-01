use super::*;

const SAMPLE: &str = "259547\tAce Tracker/505/bekiffte maschinen.am\n47416\tProtracker/Jester/anarchy-loader.mod\n195750\tProtracker/Jester/any questions.MOD\n12\tFasttracker 2/Skaven/Strange Plans.xm\n99\tImpulsetracker/Purple Motion/second reality.it\n5\tProtracker/Jester/notes.txt\n7\tScreamtracker 3/x/../evil.s3m\nnotanumber\tProtracker/Jester/bad.mod\n44\tProtracker/Ashley Hogg\u{2f}ash.cosmic spacehead\n31\tSoundtracker/lonely.mod\n";

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-modules-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_index_is_parsed_keeping_only_modules_limoniter_plays() {
    let entries = parse_index(SAMPLE);
    let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, ["Protracker/Jester/anarchy-loader.mod", "Protracker/Jester/any questions.MOD", "Fasttracker 2/Skaven/Strange Plans.xm", "Impulsetracker/Purple Motion/second reality.it", "Soundtracker/lonely.mod"]);
    assert_eq!((entries[0].format(), entries[0].author(), entries[0].title(), entries[0].bytes), ("Protracker", "Jester", "anarchy-loader", 47416));
    assert_eq!(entries[4].author(), "", "a path with no author's folder has no author");
}

#[test]
fn a_search_finds_by_title_author_or_format_in_any_case_and_every_word() {
    let entries = parse_index(SAMPLE);
    assert_eq!(search(&entries, "jester"), [0, 1]);
    assert_eq!(search(&entries, "STRANGE plans"), [2]);
    assert_eq!(search(&entries, "fasttracker skaven"), [2]);
    assert_eq!(search(&entries, "impulse"), [3]);
    assert!(search(&entries, "nothing like it").is_empty());
    assert!(search(&entries, "   ").is_empty());
}

#[test]
fn saved_names_are_safe_and_keep_the_ending() {
    let entry = |path: &str| parse_index(&format!("1\t{path}\n")).remove(0);
    assert_eq!(saved_name(&entry("Protracker/Jester/any questions.MOD")), "Jester - any questions.mod");
    assert_eq!(saved_name(&entry("Protracker/Je:st*er/a?b\"c.mod")), "Je_st_er - a_b_c.mod");
    assert_eq!(saved_name(&entry("Soundtracker/lonely.mod")), "lonely.mod");
    let long = saved_name(&entry(&format!("Protracker/A/{}.xm", "x".repeat(300))));
    assert!(long.len() < 120 && long.ends_with(".xm"));
    for e in parse_index(SAMPLE) {
        let name = saved_name(&e);
        assert!(!name.contains(['/', '\\', ':']) && crate::theme_music::is_module(Path::new(&name)), "{name}");
    }
}

#[test]
fn addresses_are_escaped_and_stay_under_the_modules_folder() {
    let e = parse_index("1\tFasttracker 2/Skaven/Strange Plans #1.xm\n").remove(0);
    assert_eq!(url_of(&e), "https://ftp.modland.com/pub/modules/Fasttracker%202/Skaven/Strange%20Plans%20%231.xm");
}

#[test]
fn a_zip_is_unpacked_stored_or_deflated() {
    let text = b"hello hello hello hello list";
    let mut stored = vec![0u8; 30];
    stored[..4].copy_from_slice(b"PK\x03\x04");
    stored[18..22].copy_from_slice(&(text.len() as u32).to_le_bytes());
    stored[26] = 1;
    stored.push(b'a');
    stored.extend_from_slice(text);
    assert_eq!(unzip_first(&stored).unwrap(), text);
    let packed = miniz_oxide::deflate::compress_to_vec(text, 6);
    let mut zip = zip_header();
    zip.extend_from_slice(&packed);
    zip.extend_from_slice(b"PK\x01\x02 central directory and so on");
    assert_eq!(unzip_first(&zip).unwrap(), text);
    assert!(unzip_first(b"not a zip at all, not at all, no").is_err());
}

/// A zip's first entry's header for a deflated file with no name and no extra.
fn zip_header() -> Vec<u8> {
    let mut header = vec![0u8; 30];
    header[..4].copy_from_slice(b"PK\x03\x04");
    header[8] = 8;
    header
}

fn zip_of(text: &str) -> Vec<u8> {
    let mut zip = zip_header();
    zip.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6));
    zip
}

#[test]
fn the_index_is_fetched_from_a_local_zip_kept_and_used_again_without_it() {
    let dir = temp("index");
    let source = dir.join("allmods.zip");
    std::fs::write(&source, zip_of(SAMPLE)).unwrap();
    let address = format!("file://{}", source.display().to_string().replace('\\', "/"));
    let kept = dir.join("kept");
    let entries = fetch_index(&address, &kept, &AtomicU64::new(0), &AtomicBool::new(false)).unwrap();
    assert_eq!(entries.len(), 5);
    assert_eq!(cached(&kept).unwrap(), entries);
    std::fs::remove_file(&source).unwrap();
    assert_eq!(fetch_index(&address, &kept, &AtomicU64::new(0), &AtomicBool::new(false)).unwrap(), entries, "a fresh copy needs no fetching");
    assert!(fetch_index("file:///nowhere/at/all.zip", &temp("none"), &AtomicU64::new(0), &AtomicBool::new(false)).is_err());
}

#[test]
fn a_module_is_downloaded_under_a_safe_name_and_a_stop_leaves_nothing() {
    let dir = temp("get");
    let entry = parse_index("9\tProtracker/Je:ster/any questions.mod\n").remove(0);
    std::fs::write(dir.join("src.mod"), b"M.K. pretend").unwrap();
    let address = format!("file://{}", dir.join("src.mod").display().to_string().replace('\\', "/"));
    let into = dir.join("modules");
    let done = AtomicU64::new(0);
    assert!(download(&entry, &address, &into, &done, &AtomicBool::new(true)).is_err());
    assert!(!into.join("Je_ster - any questions.mod.part").exists() && !into.join("Je_ster - any questions.mod").exists());
    let path = download(&entry, &address, &into, &done, &AtomicBool::new(false)).unwrap();
    assert_eq!(path, into.join("Je_ster - any questions.mod"));
    assert_eq!(std::fs::read(&path).unwrap(), b"M.K. pretend");
    assert_eq!(done.load(Ordering::Relaxed), 12);
}

#[test]
fn files_that_are_not_modules_or_are_too_big_or_empty_are_refused() {
    let dir = temp("refuse");
    std::fs::write(dir.join("empty.mod"), b"").unwrap();
    std::fs::write(dir.join("a.mp3"), b"x").unwrap();
    let address = |n: &str| format!("file://{}", dir.join(n).display().to_string().replace('\\', "/"));
    let none = AtomicBool::new(false);
    let mut entry = parse_index("9\tProtracker/A/b.mod\n").remove(0);
    assert!(download(&entry, &address("empty.mod"), &dir.join("m"), &AtomicU64::new(0), &none).is_err(), "empty");
    entry.bytes = MOST_MODULE + 1;
    assert!(download(&entry, &address("a.mp3"), &dir.join("m"), &AtomicU64::new(0), &none).is_err(), "too big");
    // A name that isn't a module (never in a parsed list, but checked all the same).
    let odd = Entry { path: "Protracker/A/b.mp3".into(), bytes: 1, lower: String::new() };
    assert!(download(&odd, &address("a.mp3"), &dir.join("m"), &AtomicU64::new(0), &none).is_err(), "not a module");
    assert!(!dir.join("m").join("A - b.mp3").exists());
    assert!(!parse_index("1\tProtracker/A/b.mp3\n1\tProtracker/A/b.txt\n").iter().any(|_| true));
}

/// The real list, checked once by hand: LIMONITER_REAL_MODLAND=1 reaches Modland (off by default).
#[test]
fn the_real_index_is_fetched_when_asked_for() {
    if std::env::var_os("LIMONITER_REAL_MODLAND").is_none() {
        return;
    }
    let dir = temp("real");
    let entries = fetch_index(INDEX_URL, &dir, &AtomicU64::new(0), &AtomicBool::new(false)).unwrap();
    assert!(entries.len() > 100_000);
    assert!(!search(&entries, "jester").is_empty());
}
