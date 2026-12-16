//! Tests of the DevTools side, against a small fake browser that speaks the protocol over a WebSocket.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// What the fake browser keeps for the test to look at.
#[derive(Default)]
struct Fake {
    /// Each call made: its method and parameters.
    calls: Vec<(String, Value)>,
    /// Where the window is now, as the person may have moved it.
    bounds: Option<Value>,
    /// Events to send with the next answer.
    events: Vec<Value>,
}

struct Server {
    address: String,
    state: Arc<Mutex<Fake>>,
    drop_connection: Arc<AtomicBool>,
}

fn serve() -> Server {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("ws://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let state = Arc::new(Mutex::new(Fake { bounds: Some(json!({ "left": 10, "top": 20, "width": 800, "height": 600, "windowState": "normal" })), ..Fake::default() }));
    let drop_connection = Arc::new(AtomicBool::new(false));
    let (shared, dropping) = (state.clone(), drop_connection.clone());
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        socket.get_ref().set_read_timeout(Some(Duration::from_millis(20))).unwrap();
        loop {
            if dropping.load(Ordering::Relaxed) {
                return;
            }
            let text = match socket.read() {
                Ok(Message::Text(t)) => t,
                Ok(_) => continue,
                Err(e) if waiting(&e) => continue,
                Err(_) => return,
            };
            let call: Value = serde_json::from_str(text.as_str()).unwrap();
            let method = call["method"].as_str().unwrap().to_string();
            let mut fake = shared.lock().unwrap();
            fake.calls.push((method.clone(), call["params"].clone()));
            let result = match method.as_str() {
                "Target.getTargets" => json!({ "targetInfos": [{ "targetId": "T1", "type": "page" }] }),
                "Target.createTarget" => json!({ "targetId": "T2" }),
                "Target.attachToTarget" => json!({ "sessionId": "S1" }),
                "Browser.getWindowForTarget" => json!({ "windowId": 7, "bounds": fake.bounds.clone().unwrap() }),
                "Browser.getWindowBounds" => json!({ "bounds": fake.bounds.clone().unwrap() }),
                "Browser.setWindowBounds" => {
                    let mut now = fake.bounds.clone().unwrap();
                    for (k, v) in call["params"]["bounds"].as_object().unwrap() {
                        now[k] = v.clone();
                    }
                    fake.bounds = Some(now);
                    json!({})
                }
                _ => json!({}),
            };
            // Events that come before the answer are kept by the caller until it asks for them.
            for event in fake.events.drain(..) {
                socket.send(Message::text(event.to_string())).unwrap();
            }
            socket.send(Message::text(json!({ "id": call["id"], "result": result }).to_string())).unwrap();
        }
    });
    Server { address, state, drop_connection }
}

fn methods(server: &Server) -> Vec<String> {
    server.state.lock().unwrap().calls.iter().map(|(m, _)| m.clone()).collect()
}

fn page(root: &Path, address: &str) -> Open {
    Open { address: address.to_string(), key: "project-a".into(), root: root.to_path_buf(), saved: None }
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}-devbrowser-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_page_opens_navigates_and_comes_to_the_front() {
    let server = serve();
    let root = temp("open");
    let open = page(&root, "http://127.0.0.1:5500/index.html");
    let mut driver = Driver::start(Cdp::connect_to(&server.address).unwrap(), &open, true).unwrap();
    driver.show(&open).unwrap();
    let calls = methods(&server);
    for wanted in ["Target.attachToTarget", "Browser.getWindowForTarget", "Runtime.enable", "Log.enable", "Page.navigate", "Page.bringToFront"] {
        assert!(calls.iter().any(|c| c == wanted), "{wanted} in {calls:?}");
    }
    // A browser just started has its page taken over, not another made.
    assert!(!calls.iter().any(|c| c == "Target.createTarget"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_next_show_reloads_rather_than_opening_again() {
    let server = serve();
    let root = temp("reload");
    let open = page(&root, "http://127.0.0.1:5500/index.html");
    let mut driver = Driver::start(Cdp::connect_to(&server.address).unwrap(), &open, true).unwrap();
    driver.show(&open).unwrap();
    driver.show(&open).unwrap();
    let calls = methods(&server);
    assert_eq!(calls.iter().filter(|c| *c == "Page.reload").count(), 1);
    assert_eq!(calls.iter().filter(|c| *c == "Page.navigate").count(), 1);
    assert_eq!(calls.iter().filter(|c| *c == "Page.bringToFront").count(), 2);
    assert!(server.state.lock().unwrap().calls.iter().any(|(m, p)| m == "Page.reload" && p["ignoreCache"] == true));
    // Another address goes to it in the same window.
    driver.show(&page(&root, "http://127.0.0.1:5500/other.html")).unwrap();
    assert_eq!(methods(&server).iter().filter(|c| *c == "Page.navigate").count(), 2);
    assert!(!methods(&server).iter().any(|c| c == "Target.createTarget"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_closed_window_is_opened_again() {
    let server = serve();
    let root = temp("closed");
    let open = page(&root, "http://127.0.0.1:5500/index.html");
    let mut driver = Driver::start(Cdp::connect_to(&server.address).unwrap(), &open, true).unwrap();
    driver.show(&open).unwrap();
    server.state.lock().unwrap().events.push(json!({ "method": "Target.targetDestroyed", "params": { "targetId": "T1" } }));
    // Any call lets the fake send the event; the pump takes it in.
    driver.cdp.call("Test.nudge", json!({}), None).unwrap();
    driver.pump(&mut Vec::new()).unwrap();
    driver.show(&open).unwrap();
    let calls = methods(&server);
    assert!(calls.iter().any(|c| c == "Target.createTarget"), "{calls:?}");
    assert_eq!(calls.iter().filter(|c| *c == "Page.reload").count(), 0, "a new window is navigated, not reloaded");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_window_is_put_where_it_was_and_moves_are_noticed() {
    let server = serve();
    let root = temp("bounds");
    let mut open = page(&root, "http://127.0.0.1:5500/index.html");
    open.saved = Some(Bounds { left: 100, top: 50, width: 1000, height: 700, state: "normal".into() });
    let mut driver = Driver::start(Cdp::connect_to(&server.address).unwrap(), &open, true).unwrap();
    let set = server.state.lock().unwrap().calls.iter().find(|(m, _)| m == "Browser.setWindowBounds").map(|(_, p)| p.clone()).unwrap();
    assert_eq!(set["windowId"], 7);
    assert_eq!(set["bounds"]["width"], 1000);
    assert_eq!(set["bounds"]["left"], 100);
    // Nothing moved: nothing's said.
    let mut out = Vec::new();
    driver.asked = Instant::now() - Duration::from_secs(2);
    driver.pump(&mut out).unwrap();
    assert!(out.is_empty(), "{out:?}");
    // The person moves it, then maximises it.
    server.state.lock().unwrap().bounds = Some(json!({ "left": 300, "top": 40, "width": 900, "height": 500, "windowState": "normal" }));
    driver.asked = Instant::now() - Duration::from_secs(2);
    driver.pump(&mut out).unwrap();
    assert_eq!(out, vec![Out::Moved("project-a".into(), Bounds { left: 300, top: 40, width: 900, height: 500, state: "normal".into() })]);
    out.clear();
    server.state.lock().unwrap().bounds = Some(json!({ "left": 0, "top": 0, "width": 1920, "height": 1080, "windowState": "maximized" }));
    driver.asked = Instant::now() - Duration::from_secs(2);
    driver.pump(&mut out).unwrap();
    // The size it had when normal is kept for when it's let go; the state is what's new.
    assert_eq!(out, vec![Out::Moved("project-a".into(), Bounds { left: 300, top: 40, width: 900, height: 500, state: "maximized".into() })]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn maximised_and_full_screen_come_back_as_such() {
    let full = Bounds { left: 1, top: 2, width: 3, height: 4, state: "fullscreen".into() };
    assert_eq!(full.to_json(), json!({ "windowState": "fullscreen" }));
    let args = launch_args(Path::new("/p"), 9222, Some(&Bounds { left: 5, top: 6, width: 700, height: 500, state: "normal".into() }));
    assert!(args.contains(&"--window-position=5,6".to_string()) && args.contains(&"--window-size=700,500".to_string()));
    assert!(args.contains(&"--remote-debugging-port=9222".to_string()));
    assert!(!launch_args(Path::new("/p"), 9222, Some(&full)).iter().any(|a| a.starts_with("--window-size")));
}

#[test]
fn console_messages_become_output_lines_with_links() {
    let root = temp("console");
    std::fs::write(root.join("app.js"), "x").unwrap();
    let address = "http://127.0.0.1:5500/index.html";
    let file = root.join("app.js").display().to_string();
    let log = json!({ "method": "Runtime.consoleAPICalled", "params": { "type": "log", "args": [{ "type": "string", "value": "hello" }, { "type": "number", "value": 3, "description": "3" }], "stackTrace": { "callFrames": [{ "url": "http://127.0.0.1:5500/app.js?v=2", "lineNumber": 11, "columnNumber": 4 }] } } });
    assert_eq!(console_line(&log, address, &root), Some(format!("{file}:12:5: console.log: hello 3")));
    let warn = json!({ "method": "Runtime.consoleAPICalled", "params": { "type": "warning", "args": [{ "type": "string", "value": "careful" }] } });
    assert_eq!(console_line(&warn, address, &root), Some("console.warn: careful".into()));
    let thrown = json!({ "method": "Runtime.exceptionThrown", "params": { "exceptionDetails": { "text": "Uncaught", "lineNumber": 2, "columnNumber": 0, "url": "http://127.0.0.1:5500/app.js", "exception": { "description": "ReferenceError: x is not defined\n    at app.js:3:1" } } } });
    assert_eq!(console_line(&thrown, address, &root), Some(format!("{file}:3:1: error: ReferenceError: x is not defined")));
    // A file the folder doesn't have isn't linked, but is named.
    let missing = json!({ "method": "Log.entryAdded", "params": { "entry": { "level": "error", "text": "Failed to load resource: 404", "url": "http://127.0.0.1:5500/nope.css" } } });
    assert_eq!(console_line(&missing, address, &root), Some("error: Failed to load resource: 404 (http://127.0.0.1:5500/nope.css)".into()));
    let entry = json!({ "method": "Log.entryAdded", "params": { "entry": { "level": "warning", "text": "old api", "url": "http://127.0.0.1:5500/app.js", "lineNumber": 0 } } });
    assert_eq!(console_line(&entry, address, &root), Some(format!("{file}:1:1: warning: old api")));
    // Something else the browser says isn't shown, and neither is a console clear.
    assert_eq!(console_line(&json!({ "method": "Page.loadEventFired", "params": {} }), address, &root), None);
    assert_eq!(console_line(&json!({ "method": "Runtime.consoleAPICalled", "params": { "type": "clear" } }), address, &root), None);
    // What the output panel makes of the line is a place to go to.
    assert_eq!(crate::tasks::place_in(&format!("{file}:12:5: console.log: hello 3")).map(|(f, n, _)| (f, n)), Some((file, 12)));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn console_events_reach_the_pump_and_a_lost_browser_is_noticed() {
    let server = serve();
    let root = temp("pump");
    std::fs::write(root.join("app.js"), "x").unwrap();
    let open = page(&root, "http://127.0.0.1:5500/index.html");
    let mut driver = Driver::start(Cdp::connect_to(&server.address).unwrap(), &open, true).unwrap();
    driver.show(&open).unwrap();
    {
        let mut fake = server.state.lock().unwrap();
        fake.events.push(json!({ "method": "Runtime.consoleAPICalled", "sessionId": "S1", "params": { "type": "error", "args": [{ "type": "string", "value": "boom" }], "stackTrace": { "callFrames": [{ "url": "http://127.0.0.1:5500/app.js", "lineNumber": 0, "columnNumber": 0 }] } } }));
        // Another session's messages aren't ours.
        fake.events.push(json!({ "method": "Runtime.consoleAPICalled", "sessionId": "S9", "params": { "type": "log", "args": [{ "type": "string", "value": "not ours" }] } }));
    }
    driver.cdp.call("Test.nudge", json!({}), None).unwrap();
    let mut out = Vec::new();
    driver.pump(&mut out).unwrap();
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(matches!(&out[0], Out::Line(l) if l.ends_with("app.js:1:1: console.error: boom")));
    server.drop_connection.store(true, Ordering::Relaxed);
    let began = Instant::now();
    let lost = loop {
        match driver.pump(&mut out) {
            Err(e) => break e,
            Ok(()) if began.elapsed() > Duration::from_secs(5) => panic!("a lost browser wasn't noticed"),
            Ok(()) => {}
        }
    };
    assert!(matches!(lost, Failure::Lost(_)));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn places_are_kept_for_each_project() {
    let dir = temp("store");
    let store = BoundsStore::new(dir.join("browser-windows.tsv"));
    assert_eq!(store.get("/a"), None);
    let one = Bounds { left: -5, top: 6, width: 700, height: 500, state: "normal".into() };
    let two = Bounds { left: 0, top: 0, width: 1920, height: 1080, state: "maximized".into() };
    store.set("/a", &one);
    store.set("/b", &two);
    assert_eq!(store.get("/a"), Some(one));
    store.set("/a", &two);
    // A fresh reader of the file sees the latest of each.
    let again = BoundsStore::new(dir.join("browser-windows.tsv"));
    assert_eq!(again.get("/a"), Some(two.clone()));
    assert_eq!(again.get("/b"), Some(two));
    assert_eq!(std::fs::read_to_string(dir.join("browser-windows.tsv")).unwrap().lines().count(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_debug_address_is_read_from_what_the_browser_says() {
    assert_eq!(socket_address(r#"{"Browser":"Chrome/1","webSocketDebuggerUrl":"ws://127.0.0.1:9222/devtools/browser/abc"}"#), Some("ws://127.0.0.1:9222/devtools/browser/abc".into()));
    assert_eq!(socket_address("nonsense"), None);
}

#[cfg(unix)]
#[test]
fn a_browser_is_found_on_the_path() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp("find");
    let fake = dir.join("chromium");
    std::fs::write(&fake, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(crate::program_search::find_in("chromium", std::slice::from_ref(&dir)), Some(fake));
    let _ = std::fs::remove_dir_all(dir);
}

/// Tried by hand against a real Chrome, headless:
/// `LIMONITER_BROWSER_HEADLESS=1 cargo test --release --offline real_chrome -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_chrome_headless() {
    assert!(std::env::var_os("LIMONITER_BROWSER_HEADLESS").is_some(), "this must never open a window");
    let Some(program) = find_browser() else { return };
    let profile = temp("real-profile");
    let root = temp("real-root");
    // A page of its own in the address: the Chrome tried this on couldn't reach a local web server (its network was
    // shut off), but could show this, which is enough for the console and reload.
    let address = "data:text/html,<script>console.log('hi from the page');console.warn('careful');noSuchThing();</script>".to_string();
    let mut open = Open { address, key: "real".into(), root: root.clone(), saved: Some(Bounds { left: 30, top: 40, width: 640, height: 480, state: "normal".into() }) };
    let browser = Browser::start(program, profile.clone(), open.clone(), || {});
    let mut lines = Vec::new();
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(25) && lines.len() < 3 {
        match browser.events.recv_timeout(Duration::from_millis(200)) {
            Ok(Event::Out(Out::Line(l))) => lines.push(l),
            Ok(Event::Failed(why, _)) => panic!("failed: {why}"),
            Ok(Event::Gone) => panic!("the browser went"),
            _ => {}
        }
    }
    eprintln!("{lines:#?}");
    assert!(lines.iter().any(|l| l.contains("console.log: hi from the page")));
    assert!(lines.iter().any(|l| l.contains("console.warn: careful")));
    assert!(lines.iter().any(|l| l.contains("error") && l.contains("noSuchThing")));
    // The next show reloads, and the console speaks again.
    open.saved = None;
    assert!(browser.show(open));
    let again = Instant::now();
    let mut more = 0;
    while again.elapsed() < Duration::from_secs(10) && more < 3 {
        if let Ok(Event::Out(Out::Line(_))) = browser.events.recv_timeout(Duration::from_millis(200)) {
            more += 1;
        }
    }
    assert!(more >= 3, "the page's console after a reload");
    browser.quit();
    std::thread::sleep(Duration::from_millis(800));
    drop(browser);
    let _ = std::fs::remove_dir_all(profile);
    let _ = std::fs::remove_dir_all(root);
}
