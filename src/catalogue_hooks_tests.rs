use super::*;
use crate::catalogue_panel::tests::{Fake, dir, hit};

fn fake() -> Arc<dyn Source> {
    Fake::new("fake", "hooks", vec![hit("fake", 3012, "Manic Miner", 1983, false), hit("fake", 3013, "Manic Miner", 1984, false)]).shared()
}

#[test]
fn a_file_a_catalogue_knows_is_recognised_off_the_windows_thread() {
    let sources = vec![fake()];
    let folder = dir("recognise");
    let known = folder.join("mm.tap");
    std::fs::write(&known, b"KNOWN tape").unwrap();
    let job = start_recognising(sources.clone(), known.clone());
    let mut found = None;
    for _ in 0..400 {
        if let Some(result) = job.result() {
            found = Some(result.unwrap());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let found = found.expect("an answer").expect("known");
    assert_eq!((found.source, found.id, found.title.as_str(), found.year), ("fake", 3012, "Manic Miner", Some(1983)));
    assert_eq!(found.words("ZXDB"), "Manic Miner (1983), in ZXDB");
    assert_eq!(found.model, None, "a 48K title says nothing of the 128K");
    assert_eq!(Recognised { year: None, ..found }.words("ZXDB"), "Manic Miner, in ZXDB");
    // Not a file it knows, not an ending it looks at, not there.
    let other = folder.join("other.tap");
    std::fs::write(&other, b"something else").unwrap();
    assert!(recognise_path(&sources, &other).is_none());
    let text = folder.join("notes.txt");
    std::fs::write(&text, b"KNOWN").unwrap();
    assert!(recognise_path(&sources, &text).is_none());
    assert!(recognise_path(&sources, &folder.join("missing.tap")).is_none());
    assert!(worth_recognising("A.TZX") && worth_recognising("b.z80") && !worth_recognising("c.rs") && !worth_recognising("tap"));
}

#[test]
fn a_tape_read_from_a_recording_is_named_for_the_entry_it_matches() {
    let sources = vec![fake()];
    assert_eq!(tape_name(&sources, b"KNOWN image", "read.tap").as_deref(), Some("Manic Miner (1983)"));
    assert_eq!(tape_name(&sources, b"unknown", "read.tap"), None);
    assert_eq!(file_name_for("Dr. Who: The \"Hall\"/?", Some(1985)), "Dr. Who- The -Hall--- (1985)");
    assert_eq!(file_name_for("???", None), "---");
    assert_eq!(file_name_for("", Some(1984)), "");
}

#[test]
fn a_taken_title_is_noted_quietly_and_a_free_one_isnt() {
    let sources = vec![fake()];
    assert_eq!(title_note(&sources, "manic miner").as_deref(), Some("Fakedb has 2 titles called manic miner"));
    assert_eq!(title_note(&sources, "Manic").as_deref(), None, "only the same title counts");
    assert_eq!(title_note(&sources, "Zzz Quest"), None);
    assert_eq!(title_note(&sources, "ab"), None, "too short to say anything");
    let one = vec![Fake::new("fake", "one", vec![hit("fake", 1, "Arena", 1984, false)]).shared() as Arc<dyn Source>];
    assert_eq!(title_note(&one, "Arena").as_deref(), Some("Fakedb has a title called Arena"));
    // A catalogue that isn't here isn't asked.
    let absent = Fake::new("fake", "absent", vec![hit("fake", 1, "Arena", 1984, false)]);
    absent.here.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(title_note(&[absent.shared() as Arc<dyn Source>], "Arena"), None);
    let job = start_title_note(one, "Arena".into());
    for _ in 0..400 {
        if let Some(result) = job.result() {
            assert!(result.unwrap().is_some());
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no answer");
}
