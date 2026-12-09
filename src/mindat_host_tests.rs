//! The window's side of mindat.org: links asked about before anything's fetched, the tab a boundary is edited in,
//! Ctrl+S sending it, and the search only while online services are on. A made-up mindat answers (`Pretend`);
//! nothing touches the network.

use super::super::tests::{app_with, command, draw};
use super::*;

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef";

fn link(host: &str) -> String {
    format!("limoniter://mindat-edit?host={host}&token={TOKEN}")
}

/// Draws until something has happened, or gives up.
fn until(app: &mut Limoniter, ctx: &Context, done: impl Fn(&Limoniter) -> bool) {
    for _ in 0..300 {
        draw(app, ctx, Vec::new());
        if done(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never happened");
}

#[test]
fn a_link_for_another_server_is_refused_in_words_and_nothing_is_asked() {
    let (mut app, ctx) = app_with("");
    app.geo.mindat.pretend = true;
    for host in ["www.mindat.org.evil", "evil.example", "www.mindat.org%3A8443"] {
        app.take_mindat_link(&link(host));
        assert!(app.geo.mindat.confirm.is_none(), "{host}: nothing to say yes to");
        let shown = app.geo.mindat.link_box.as_ref().expect("the link box says why");
        assert!(shown.problem.contains("isn't mindat.org"), "{host}: {}", shown.problem);
    }
    app.take_mindat_link("limoniter://mindat-edit?host=www.mindat.org&token=short");
    assert!(app.geo.mindat.link_box.as_ref().unwrap().problem.contains("token"));
    draw(&mut app, &ctx, Vec::new());
}

#[test]
fn file_open_mindat_link_opens_the_box_and_a_link_given_as_a_file_is_taken() {
    let (mut app, ctx) = app_with("");
    command(&mut app, &ctx, Command::OpenMindatLink);
    assert!(app.geo.mindat.link_box.is_some());
    app.geo.mindat.link_box = None;
    app.geo.mindat.pretend = true;
    // As the browser hands it over, through the command line or a second Limoniter.
    assert!(app.open_path(Path::new(&link("www.mindat.org"))));
    let asking = app.geo.mindat.confirm.as_ref().expect("asked first");
    assert_eq!(asking.server, Server::live());
    assert!(asking.fetching.is_none(), "nothing is fetched before the person says so");
    assert_eq!(app.docs.len(), 1, "no tab yet");
}

#[test]
fn cancel_does_nothing_and_open_fetches_the_locality_into_its_own_map() {
    crate::highlight::load_now();
    let (mut app, ctx) = app_with("");
    app.geo.mindat.pretend = true;
    app.take_mindat_link(&link("www.mindat.org"));
    // Cancel: gone, and nothing fetched or opened.
    app.geo.mindat.confirm = None;
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(app.docs.len(), 1);
    // Open.
    app.take_mindat_link(&link("www.mindat.org"));
    app.mindat_open_confirmed();
    until(&mut app, &ctx, |app| app.geo.mindat.confirm.is_none());
    let doc = &app.docs[app.active];
    assert_eq!(doc.name(), "Tsumeb \u{2014} mindat.org");
    assert!(doc.path.is_none() && doc.is_modified(), "kept until sent or saved");
    let edit = app.geo.mindat.edits.get(&doc.id).expect("remembered as a mindat edit");
    assert_eq!((edit.handoff.locality_id, edit.handoff.parent_id), (Some(43981), Some(43980)));
    assert!(edit.reference.as_ref().is_some_and(|r| r.name == "Oshikoto Region"), "the parent's outline for reference");
    // It's shown as a map, with mindat's credit, and the reference isn't one of its features.
    app.doc().preview_view = settings::PreviewView::Full;
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(Limoniter::preview_kind(&app.docs[app.active]), Some(preview::Kind::GeoJson));
    let id = app.docs[app.active].id;
    assert_eq!(app.geo.mindat.credits(id, false).len(), 1);
    let text = Limoniter::geo_source(&app.docs[app.active]).unwrap();
    assert_eq!(crate::geojson::parse(&text).features.len(), 1, "the parent is drawn, not added to the file");
    // The same link again brings that tab to the front rather than opening another.
    app.active = 0;
    app.take_mindat_link(&link("www.mindat.org"));
    assert!(app.geo.mindat.confirm.is_none());
    assert_eq!(app.docs[app.active].id, id);
}

#[test]
fn ctrl_s_sends_the_boundary_and_the_answer_is_shown() {
    let (mut app, ctx) = app_with("");
    app.geo.mindat.pretend = true;
    app.mindat_screenshot_step("mindat-handoff");
    let id = app.docs[app.active].id;
    assert!(app.sends_to_mindat(app.active));
    command(&mut app, &ctx, Command::Save);
    assert!(app.geo.mindat.edits[&id].sending.is_some(), "Save sends, rather than asking for a file");
    until(&mut app, &ctx, |app| app.geo.mindat.answer.is_some());
    let answer = app.geo.mindat.answer.as_ref().unwrap();
    assert!(matches!(answer.result, Ok(Sent::Taken { version: 2, .. })));
    assert!(app.geo.mindat.edits[&id].last.as_ref().is_some_and(|(said, ok)| *ok && said.contains("version 2")));
    // A tab that's been saved as a file of its own saves to it again.
    app.docs[app.active].path = Some(PathBuf::from("/nowhere/tsumeb.geojson"));
    assert!(!app.sends_to_mindat(app.active));
    assert!(app.is_mindat_edit(app.active), "Send to mindat is still on its bar");
}

#[test]
fn a_map_with_a_line_is_not_sent() {
    let (mut app, ctx) = app_with("");
    app.geo.mindat.pretend = true;
    app.mindat_screenshot_step("mindat-handoff");
    let id = app.docs[app.active].id;
    app.doc().text.set_content(vec![r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0,0],[1,1]]}}]}"#.to_string()]);
    app.mindat_send(app.active);
    until(&mut app, &ctx, |app| app.geo.mindat.answer.is_some());
    let answer = app.geo.mindat.answer.as_ref().unwrap();
    assert!(matches!(&answer.result, Err(why) if why.contains("a line")));
    assert!(app.geo.mindat.edits[&id].last.as_ref().is_some_and(|(_, ok)| !ok));
}

#[test]
fn the_locality_search_is_only_there_with_online_services_on() {
    let (mut app, ctx) = app_with("");
    app.geo.mindat.pretend = true;
    let doc = app.doc();
    doc.text.set_content(vec![r#"{"type":"FeatureCollection","features":[]}"#.to_string()]);
    doc.path = Some(PathBuf::from("empty.geojson"));
    doc.preview_view = settings::PreviewView::Full;
    draw(&mut app, &ctx, Vec::new());
    let id = app.docs[app.active].id;
    assert!(app.geo.mindat.finder(id).is_none(), "off by default: nothing made");
    app.prefs.geo_osm = true;
    app.geo.pretend_online = true;
    draw(&mut app, &ctx, Vec::new());
    let finder = app.geo.mindat.finder(id).expect("made with online services on");
    finder.query = "tsumeb".into();
    finder.search_now();
    until(&mut app, &ctx, |app| matches!(app.geo.mindat.finders.get(&id).map(Finder::status), Some(Status::Found { .. })));
    // Choosing Open as a new map fetches the outline and opens it in a tab of its own.
    let Some(Status::Found { page, .. }) = app.geo.mindat.finders.get(&id).map(|f| f.status().clone()) else { panic!() };
    app.geo.mindat.finder(id).unwrap().fetch(page.results[0].clone(), Purpose::NewMap);
    until(&mut app, &ctx, |app| app.docs.len() == 2);
    assert_eq!(app.docs[app.active].name(), "Tsumeb.geojson");
    let text = Limoniter::geo_source(&app.docs[app.active]).unwrap();
    assert!(text.contains("\"attribution\": \"mindat.org\""), "{text}");
    // Turned off, the searches go.
    app.prefs.geo_osm = false;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.geo.mindat.finders.is_empty());
}

#[test]
fn add_to_this_map_adds_the_outline_as_one_undoable_edit() {
    let (mut app, ctx) = app_with("");
    app.geo.mindat.pretend = true;
    app.prefs.geo_osm = true;
    app.geo.pretend_online = true;
    let doc = app.doc();
    doc.text.set_content(vec![r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"A"},"geometry":{"type":"Point","coordinates":[17.7,-19.2]}}]}"#.to_string()]);
    doc.path = Some(PathBuf::from("mine.geojson"));
    doc.preview_view = settings::PreviewView::Full;
    draw(&mut app, &ctx, Vec::new());
    let id = app.docs[app.active].id;
    app.geo.mindat.finder(id).unwrap().fetch(crate::mindat::Locality { name: "Tsumeb".into(), ..crate::mindat::Locality::numbered(43981) }, Purpose::AddHere);
    until(&mut app, &ctx, |app| Limoniter::geo_source(&app.docs[app.active]).is_some_and(|t| t.contains("Tsumeb")));
    assert_eq!(app.docs.len(), 1, "no new tab");
    let geo = crate::geojson::parse(&Limoniter::geo_source(&app.docs[app.active]).unwrap());
    assert_eq!(geo.features.len(), 2);
    assert!(app.geo.mindat.credits(id, crate::mindat::from_mindat(&geo.features[1].props)).len() == 1, "mindat's credit is shown");
    app.doc().text.undo();
    assert_eq!(crate::geojson::parse(&Limoniter::geo_source(&app.docs[app.active]).unwrap()).features.len(), 1, "one Undo takes it out");
}
