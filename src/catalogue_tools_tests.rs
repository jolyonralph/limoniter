use super::*;
use crate::catalogue_entry::tests::{entry, program};
use crate::catalogue_panel::tests::{Fake, hit, screen};
use crate::catalogue::Status;
use serde_json::json;

fn zxdb(tag: &str) -> Vec<Arc<dyn Source>> {
    let (folder, db) = crate::zxdb::tests::sample(tag);
    drop(db);
    vec![Arc::new(crate::zxdb::Zxdb::new(folder))]
}

fn parsed(text: &str) -> Value {
    let (first, rest) = text.split_once('\n').unwrap();
    assert_eq!(first, INFORMATION_ONLY, "every answer says it's information");
    serde_json::from_str(rest).unwrap()
}

#[test]
fn the_tools_are_listed_read_only_and_routed() {
    let listed = tools();
    let names: Vec<&str> = listed.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["catalogue_search", "catalogue_entry", "catalogue_label"]);
    for tool in listed.as_array().unwrap() {
        assert!(is_tool(tool["name"].as_str().unwrap()));
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    }
    assert!(!is_tool("list_tasks"));
    // The agents' server offers them beside the team's, and answers through the same door.
    let offered = crate::agent_team::tools();
    assert!(offered.as_array().unwrap().iter().any(|t| t["name"] == "catalogue_search"));
    assert!(crate::agent_team::is_team_tool("catalogue_entry"));
}

#[test]
fn a_search_answers_with_hits_and_their_source_and_ids() {
    let sources = zxdb("tools-search");
    let (text, failed) = answer(&sources, "catalogue_search", &json!({ "text": "manic miner" }));
    assert!(!failed, "{text}");
    let found = parsed(&text);
    assert_eq!(found["found"], 2);
    assert_eq!((found["hits"][0]["source"].as_str(), found["hits"][0]["id"].as_i64(), found["hits"][0]["title"].as_str()), (Some("zxdb"), Some(3012), Some("Manic Miner")));
    assert_eq!(found["hits"][0]["availability"]["status"], "its owner doesn't allow it to be given away");
    // Filters, a limit, and nothing at all asked.
    let (text, _) = answer(&sources, "catalogue_search", &json!({ "text": "manic miner", "machine": "zx81", "limit": 1 }));
    assert_eq!(parsed(&text)["hits"].as_array().unwrap().len(), 1);
    assert_eq!(parsed(&text)["hits"][0]["id"], 32032);
    let (text, failed) = answer(&sources, "catalogue_search", &json!({}));
    assert!(failed && text.contains("Give some words"));
    let (text, failed) = answer(&sources, "catalogue_search", &json!({ "text": "x", "source": "nowhere" }));
    assert!(failed && text.contains("nowhere"));
}

#[test]
fn an_entry_says_what_may_and_mayntbe_fetched() {
    let sources = zxdb("tools-entry");
    let (text, failed) = answer(&sources, "catalogue_entry", &json!({ "id": 3012 }));
    assert!(!failed, "{text}");
    let manic = parsed(&text);
    assert_eq!(manic["title"], "Manic Miner");
    assert_eq!(manic["authors"][0]["name"], "Matthew Smith");
    assert!(manic["credit"].as_str().unwrap().contains("ZXDB"));
    let tapes: Vec<&Value> = manic["files"].as_array().unwrap().iter().filter(|f| f["kind"].as_str().is_some_and(|k| k.contains("Tape"))).collect();
    assert!(!tapes.is_empty() && tapes.iter().all(|t| t["may_be_fetched"] == false && t["why_not"].is_string()), "no program offered for a denied title");
    let (text, failed) = answer(&sources, "catalogue_entry", &json!({ "id": 987654 }));
    assert!(failed && text.contains("no entry"));
    let (text, failed) = answer(&sources, "catalogue_label", &json!({ "id": 987654 }));
    assert!(failed, "{text}");
    // Someone's works: Matthew Smith's, by the id the entry gave.
    let id = manic["authors"][0]["id"].as_i64().unwrap();
    let (text, failed) = answer(&sources, "catalogue_label", &json!({ "id": id }));
    assert!(!failed, "{text}");
    let works = parsed(&text);
    assert_eq!(works["name"], "Matthew Smith");
    assert!(works["works"].as_array().unwrap().iter().any(|w| w["title"] == "Manic Miner"));
    // Pictures are asked of the web, which tests never reach: said so, not made up.
    let (text, failed) = answer(&sources, "catalogue_entry", &json!({ "id": 3012, "pictures": "screens" }));
    assert!(!failed);
    assert!(parsed(&text)["pictures"][0]["png"].as_str().unwrap().starts_with("not fetched"));
}

#[test]
fn screens_come_back_as_paths_to_pngs_fetched_when_asked() {
    let mut fake = Fake::new("fake", "tools-screens", (1..=15).map(|i| hit("fake", i, &format!("Ultimate {i}"), 1984, true)).collect());
    fake.entries = vec![entry("fake", 1, "Knight Lore", Status::Denied, vec![program(100, "KnightLore.tap", false), screen(200)])];
    let fake = Arc::new(fake);
    let sources: Vec<Arc<dyn Source>> = vec![fake.clone()];
    // Not fetched unless asked.
    let (text, _) = answer(&sources, "catalogue_search", &json!({ "text": "ultimate", "limit": 50 }));
    assert!(parsed(&text)["hits"][0]["screen"].is_null());
    assert!(fake.fetched.lock().unwrap().is_empty());
    let (text, failed) = answer(&sources, "catalogue_search", &json!({ "text": "ultimate", "limit": 50, "with_screens": true }));
    assert!(!failed, "{text}");
    let found = parsed(&text);
    let path = found["hits"][0]["screen"].as_str().unwrap();
    assert!(path.ends_with(".png"), "{path}");
    let png = std::fs::read(path).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    let fetched = fake.fetched.lock().unwrap().len();
    assert_eq!(fetched, MOST_SCREENS, "only the first twelve are fetched");
    assert!(found["hits"][12]["screen"].as_str().unwrap().starts_with("not fetched"));
    // A denied entry's screen is still fetched; its program is never asked for.
    let (text, _) = answer(&sources, "catalogue_entry", &json!({ "id": 1, "pictures": "screens" }));
    assert!(parsed(&text)["pictures"][0]["png"].as_str().unwrap().ends_with(".png"));
    assert!(!fake.fetched.lock().unwrap().contains(&100));
}

#[test]
fn with_no_catalogue_fetched_the_agent_is_told_where_to_get_one() {
    let absent = Fake::new("fake", "tools-absent", Vec::new());
    absent.here.store(false, std::sync::atomic::Ordering::SeqCst);
    let sources: Vec<Arc<dyn Source>> = vec![Arc::new(absent)];
    let (text, failed) = answer(&sources, "catalogue_search", &json!({ "text": "manic" }));
    assert!(failed && text.contains("Software catalogue"));
}
