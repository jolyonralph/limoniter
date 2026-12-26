use super::super::tests::app_with;
use super::*;
use crate::slack;
use std::sync::Mutex;

/// What the tests' own posting was given.
static POSTED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn keep(address: &str, body: &str) -> Result<(u16, String), String> {
    POSTED.lock().unwrap().push((address.into(), body.into()));
    Ok((200, "ok".into()))
}

/// The text posted to an address, waited for a little.
fn posted_to(address: &str) -> Option<String> {
    for _ in 0..100 {
        if let Some((_, body)) = POSTED.lock().unwrap().iter().find(|(a, _)| a == address) {
            return serde_json::from_str::<serde_json::Value>(body).unwrap()["text"].as_str().map(str::to_string);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

/// One test, as the choices are the whole program's.
#[test]
fn the_box_takes_the_selection_and_notices_go_only_when_asked_for() {
    let (mut app, ctx) = app_with("");
    app.slack.post = keep;
    assert_ne!(crate::settings::section_with("Slack"), 0, "Settings has a Slack part");
    // With no channel the box says so and nothing goes.
    app.open_slack_box();
    let _ = ctx.run_ui(Default::default(), |ui| app.slack_dialog(ui.ctx()));
    assert!(app.slack.open.is_some());

    let address = "https://hooks.slack.com/services/T1/B1/first";
    slack::add_channel("#dev", address).unwrap();
    app.doc().text.insert_exact("let a = 1;");
    app.doc().text.select_all();
    app.open_slack_box();
    let open = app.slack.open.as_ref().unwrap();
    assert_eq!((open.channel.as_str(), open.text.as_str(), open.code), ("#dev", "let a = 1;", true));
    let _ = ctx.run_ui(Default::default(), |ui| app.slack_dialog(ui.ctx()));
    assert!(POSTED.lock().unwrap().is_empty(), "opening the box sends nothing");

    // A command that finished: nothing until it's turned on, nor when it was quick, nor when it was stopped.
    let long_ago = || Instant::now().checked_sub(Duration::from_secs(200));
    let Some(began) = long_ago() else { return };
    let run = |app: &mut Limoniter, began: Instant, well: bool, stopped: bool| {
        app.slack.run = Some((began, slack::short_command("cargo build --token=secret")));
        app.slack_run_finished(well, stopped);
    };
    run(&mut app, began, true, false);
    slack::update(|c| c.builds = true);
    run(&mut app, Instant::now(), true, false);
    run(&mut app, began, false, true);
    std::thread::sleep(Duration::from_millis(100));
    assert!(POSTED.lock().unwrap().is_empty());
    run(&mut app, began, false, false);
    let words = posted_to(address).expect("the notice went");
    assert!(words.starts_with("cargo build failed") && words.contains("3 min") && !words.contains("secret"), "{words}");
    slack::remove_channel("#dev");
    slack::update(|c| *c = slack::Config::default());
}
