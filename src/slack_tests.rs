use super::*;
use std::io::{Read, Write};

const GOOD: &str = "https://hooks.slack.com/services/T000/B000/abcXYZ123";

#[test]
fn only_a_webhooks_address_is_taken() {
    assert!(check_address(GOOD).is_ok());
    assert!(check_address("https://hooks.slack-gov.com/services/T0/B0/x").is_ok());
    for bad in ["", "https://hooks.slack.com/services/", "http://hooks.slack.com/services/T/B/x", "https://hooks.slack.com.example.com/services/T/B/x", "https://hooks.slack.com/services/T/B", "https://hooks.slack.com/services/T/B/x/y", "https://hooks.slack.com/services/T/B/x?y", "https://hooks.slack.com/triggers/T/B/x"] {
        assert!(check_address(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_words_are_shown_as_they_are_and_call_no_one() {
    assert_eq!(compose(" Look <!channel> ", Some("a&b.rs"), "if a < b {}\n", true), "Look &lt;!channel&gt;\n*a&amp;b.rs*\n```\nif a &lt; b {}\n```");
    assert_eq!(compose("", None, "plain", false), "plain");
    assert_eq!(compose("just this", None, "  \n", true), "just this");
    // Backquotes in the text don't end the block.
    assert_eq!(compose("", None, "```x```", true).matches("```").count(), 2);
}

#[test]
fn a_notice_names_a_command_without_its_secrets() {
    assert_eq!(short_command("cargo build --release"), "cargo build");
    assert_eq!(short_command("/home/someone/bin/deploy --token=abc"), "deploy");
    assert_eq!(short_command(r"C:\Tools\make.exe all"), "make.exe all");
    assert_eq!(short_command("curl https://user:pass@example.com"), "curl");
    assert_eq!(short_command("TOKEN=abc deploy"), "A command");
    assert_eq!(took(Duration::from_secs(192)), "3 min 12 s");
    assert_eq!(took(Duration::from_secs(3900)), "1 h 5 min");
}

#[test]
fn the_choices_come_back_and_hold_no_address() {
    let config = Config { channels: vec!["#dev".into(), "me".into()], last: "me".into(), builds: true, agents: false, tell: "gone".into(), minutes: 5 };
    assert_eq!(Config::from_text(&config.to_text()), config);
    assert_eq!((config.first_choice().unwrap().as_str(), config.told().unwrap().as_str()), ("me", "#dev"));
    assert_eq!(Config::from_text("not json"), Config::default());
    let off = Config::default();
    assert!(!off.builds && !off.agents, "nothing is sent by itself until it's turned on");
    add_channel("kept-apart", GOOD).unwrap();
    assert_eq!(address_of("kept-apart").unwrap(), GOOD);
    assert!(!super::config().to_text().contains("hooks.slack.com"));
    remove_channel("kept-apart");
    assert!(address_of("kept-apart").is_err());
    assert!(add_channel(" ", GOOD).is_err() && add_channel("x", "https://example.com").is_err());
}

#[test]
fn slacks_answers_are_put_in_words_without_the_address() {
    assert!(send(GOOD, "hi", |_, body| { assert_eq!(serde_json::from_str::<Value>(body).unwrap()["text"], "hi"); Ok((200, "ok".into())) }).is_ok());
    assert!(send(GOOD, "hi", |_, _| Ok((404, "no_service".into()))).unwrap_err().contains("no longer works"));
    assert!(send(GOOD, "hi", |_, _| Ok((403, "action_prohibited".into()))).unwrap_err().contains("doesn't allow"));
    assert!(send(GOOD, "hi", |_, _| Ok((500, "oops".into()))).unwrap_err().contains("500 oops"));
    let unreached = send(GOOD, "hi", |address, _| Err(format!("bad uri {address}"))).unwrap_err();
    assert!(!unreached.contains("abcXYZ123"), "{unreached}");
    fn never(_: &str, _: &str) -> Result<(u16, String), String> {
        panic!("sent")
    }
    assert!(send(GOOD, " ", never).is_err() && send(GOOD, &"x".repeat(MOST + 1), never).is_err());
}

/// The real posting, to a server of our own on this computer.
#[test]
fn a_message_goes_over_http_as_slack_wants_it() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/services/T/B/x", server.local_addr().unwrap());
    let serving = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut got = Vec::new();
        let mut piece = [0; 4096];
        while !got.ends_with(b"}") {
            let n = stream.read(&mut piece).unwrap();
            assert!(n > 0);
            got.extend_from_slice(&piece[..n]);
        }
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
        String::from_utf8(got).unwrap()
    });
    send(&address, "caf\u{E9}", post).unwrap();
    let got = serving.join().unwrap();
    assert!(got.starts_with("POST /services/T/B/x HTTP/1.1") && got.to_lowercase().contains("content-type: application/json"), "{got}");
    assert!(got.contains("caf\u{E9}"), "{got}");
}
