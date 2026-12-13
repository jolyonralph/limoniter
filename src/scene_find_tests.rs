use super::*;
use crate::catalogue::{Availability, Credit, Download, Entry, LabelRef, Release, Status};

fn entry(source: &'static str, title: &str, machine: &str, genre: Option<&str>, publisher: &str, year: i32) -> Entry {
    Entry {
        source,
        id: 1,
        title: title.to_string(),
        machine: Some(machine.to_string()),
        machines: vec!["amiga"],
        year: Some(year),
        genre: genre.map(str::to_string),
        players: None,
        language: None,
        availability: Availability { status: Status::Unknown, text: String::new() },
        authors: Vec::<Credit>::new(),
        releases: vec![Release { number: 0, year: Some(year), month: None, day: None, publishers: vec![LabelRef { id: 0, name: publisher.to_string() }], price: None }],
        aliases: Vec::new(),
        downloads: Vec::<Download>::new(),
        references: Vec::new(),
        relations: Vec::new(),
        remakes: Vec::new(),
        notes: Vec::new(),
    }
}

fn tosec() -> Entry {
    entry("dats", "BBR Demodisk 29", "Commodore Amiga - Demos - Packs", None, "Pixel Crew - Byte Brigade", 1989)
}

fn hit(id: i64, title: &str, groups: &str, year: i32, machines: Vec<&'static str>) -> Hit {
    Hit {
        source: "scene",
        id,
        title: title.to_string(),
        year: Some(year),
        publisher: Some(groups.to_string()),
        machine: None,
        machines,
        genre: None,
        availability: Availability { status: Status::Available, text: String::new() },
        screen: None,
        why: catalogue::Why::Title,
        score: 0,
    }
}

#[test]
fn only_demo_and_music_lists_and_demo_entries_are_worth_looking_up() {
    let w = wanted(&tosec()).unwrap();
    assert_eq!((w.title.as_str(), w.year), ("BBR Demodisk 29", Some(1989)));
    assert_eq!(w.groups, vec!["Pixel Crew", "Byte Brigade"]);
    assert_eq!(w.machines, vec!["amiga"]);
    assert!(wanted(&entry("dats", "Zool", "Commodore Amiga - Games", None, "Gremlin", 1992)).is_none());
    assert!(wanted(&entry("dats", "Tune", "Commodore 64 - Music - Disks", None, "X", 1990)).is_some());
    assert!(wanted(&entry("dats", "Tune", "Atari ST - Demos", None, "X", 1990)).is_some());
    assert!(wanted(&entry("zxdb", "Demo", "ZX Spectrum", Some("Demo: Multimedia"), "X", 1990)).is_some());
    assert!(wanted(&entry("zxdb", "Manic Miner", "ZX Spectrum", Some("Arcade Game: Platform"), "Bug-Byte", 1983)).is_none());
    assert!(wanted(&entry("elsewhere", "BBR", "Demos", Some("Demo"), "X", 1990)).is_none());
}

#[test]
fn groups_are_split_where_a_name_lists_several() {
    assert_eq!(split_groups("Fairlight & Trilogy"), vec!["Fairlight", "Trilogy"]);
    assert_eq!(split_groups("TRSI / Tristar"), vec!["TRSI", "Tristar"]);
    assert_eq!(split_groups("Byte Brigade"), vec!["Byte Brigade"]);
    assert_eq!(split_groups("Pixel Crew"), vec!["Pixel Crew"]);
    assert!(split_groups("").is_empty());
}

#[test]
fn candidates_say_what_agrees_and_never_that_they_match() {
    let w = wanted(&tosec()).unwrap();
    let found = candidates(
        &w,
        vec![
            hit(1, "BBR Demodisk 19", "Byte Brigade", 1989, vec!["amiga"]),
            hit(2, "BBR Demodisk 29", "Byte Brigade", 1989, vec!["amiga"]),
            hit(3, "BBR Demodisk 29", "Someone Else", 1994, vec!["amiga"]),
            hit(4, "BBR Demodisk 29", "Byte Brigade", 1989, vec!["c64"]),
            hit(5, "Unrelated", "Nobody", 1989, vec!["amiga"]),
        ],
    );
    assert_eq!(found.iter().map(|c| c.hit.id).collect::<Vec<_>>(), vec![2, 1, 3], "the other machine's is left out, and a year alone is too little");
    assert_eq!((found[0].title, found[0].group, found[0].year), (true, true, true));
    assert_eq!(found[0].words(), "title, group, year agree");
    assert_eq!((found[1].title, found[1].group, found[1].year), (false, true, true));
    assert_eq!(found[1].words(), "group, year agree");
    assert_eq!((found[2].title, found[2].group, found[2].year), (true, false, false));
    assert_eq!(found[2].words(), "title agree");
    assert!(candidates(&w, vec![hit(9, "Nothing like it", "Other", 1990, vec!["amiga"])]).is_empty());
}

#[test]
fn the_search_goes_through_the_source_and_lists_candidates() {
    use crate::scene::tests::*;
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}", std::process::id())).join("scene-find");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let web = canned(&dir, &[(&crate::scene::search_url("BBR Demodisk 19"), SEARCH.as_bytes().to_vec())]);
    let sources: Vec<Arc<dyn Source>> = vec![Arc::new(crate::scene::Scene::with_web(dir.join("data"), web))];
    let wanted = Wanted { title: "BBR Demodisk 19".into(), groups: vec!["Byte Brigade".into()], year: Some(1989), machines: vec!["amiga"] };
    let mut finder = Finder::default();
    finder.start(&sources, wanted);
    for _ in 0..400 {
        finder.tick();
        if !finder.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let Finder::Done(found) = &finder else { panic!("the search should have finished") };
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].hit.id, found[0].agreeing()), (101, 3));
    // Without the archive among the sources, it says so.
    let mut lost = Finder::default();
    lost.start(&[], Wanted { title: "x".into(), groups: vec![], year: None, machines: vec![] });
    assert!(matches!(lost, Finder::Failed(_)));
}
