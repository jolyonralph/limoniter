//! Sound, pictures and the like opening read-only in hex (`crate::fragile_files`), and the offer to allow editing.

use super::tests::{app_with, draw};
use super::*;
use crate::access::tests::{find, listing, nodes};
use eframe::egui::accesskit::Role;

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-fragile-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// An MP3's start: an ID3 tag's header (with its zero bytes) and a frame header, then silence.
fn mp3_bytes() -> Vec<u8> {
    let mut b = b"ID3\x04\x00\x00\x00\x00\x00\x00".to_vec();
    b.extend([0xFF, 0xFB, 0x90, 0x64]);
    b.extend([0u8; 400]);
    b
}

/// Clicks the control with this role and name, where it was last drawn, and draws the frames after.
fn click(app: &mut Limoniter, ctx: &Context, role: Role, name: &str) {
    draw(app, ctx, Vec::new());
    let output = draw(app, ctx, Vec::new());
    let found = nodes(&output);
    let node = find(&found, role, name).unwrap_or_else(|| panic!("no {role:?} {name:?} in:\n{}", listing(&found)));
    let b = node.bounds().expect("drawn somewhere");
    let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![press(true)]);
    draw(app, ctx, vec![press(false)]);
    draw(app, ctx, Vec::new());
}

#[test]
fn an_mp3_opens_read_only_in_hex_and_a_program_doesnt() {
    let (mut app, _ctx) = app_with("");
    assert!(app.open_path(&temp_file("song.mp3", &mp3_bytes())));
    let doc = &app.docs[app.active];
    assert!(doc.hex_mode && doc.text.read_only && doc.hex.read_only);
    assert_eq!(doc.fragile, Some("a sound file"));
    // A program is changed byte by byte on purpose.
    assert!(app.open_path(&temp_file("game.prg", &[0x01, 0x08, 0, 0, 0x60])));
    let doc = &app.docs[app.active];
    assert!(doc.hex_mode && !doc.text.read_only && doc.fragile.is_none());
}

#[test]
fn with_the_setting_off_an_mp3_opens_editable() {
    let (mut app, _ctx) = app_with("fragile_read_only=false\n");
    assert!(app.open_path(&temp_file("free.mp3", &mp3_bytes())));
    let doc = &app.docs[app.active];
    assert!(doc.hex_mode && !doc.text.read_only && doc.fragile.is_none());
}

#[test]
fn typing_in_one_offers_to_allow_editing_and_then_it_can_be_changed() {
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    assert!(app.open_path(&temp_file("typed.mp3", &mp3_bytes())));
    for _ in 0..3 {
        draw(&mut app, &ctx, Vec::new());
    }
    // A hex digit typed into the locked file changes nothing, and the box asks.
    draw(&mut app, &ctx, vec![egui::Event::Text("a".into())]);
    draw(&mut app, &ctx, Vec::new());
    assert!(!app.docs[app.active].hex.is_modified());
    assert!(matches!(app.dialog, Dialog::FragileReadOnly { kind: "a sound file", .. }), "the offer is shown");
    // Keeping it read-only leaves it locked, and the next try asks again.
    click(&mut app, &ctx, Role::Button, "Keep it read-only");
    assert!(matches!(app.dialog, Dialog::None) && app.docs[app.active].text.read_only);
    draw(&mut app, &ctx, vec![egui::Event::Text("a".into())]);
    draw(&mut app, &ctx, Vec::new());
    assert!(matches!(app.dialog, Dialog::FragileReadOnly { .. }));
    click(&mut app, &ctx, Role::Button, "Allow editing");
    assert!(matches!(app.dialog, Dialog::None));
    let doc = &app.docs[app.active];
    assert!(!doc.text.read_only && !doc.hex.read_only && doc.fragile.is_none());
    draw(&mut app, &ctx, vec![egui::Event::Text("a".into())]);
    draw(&mut app, &ctx, Vec::new());
    assert!(app.docs[app.active].hex.is_modified(), "typed in once allowed");
}

#[test]
fn the_read_only_switch_ends_the_lock_and_a_reload_keeps_it() {
    let (mut app, _ctx) = app_with("reload_quietly=true\n");
    let path = temp_file("kept.mp3", &mp3_bytes());
    assert!(app.open_path(&path));
    // Changed by another program: read again quietly, still locked.
    let mut longer = mp3_bytes();
    longer.extend([0u8; 100]);
    std::fs::write(&path, longer).unwrap();
    app.screenshot = None;
    app.check_for_changed_files();
    let doc = &app.docs[app.active];
    assert_eq!(doc.hex.bytes().len(), mp3_bytes().len() + 100, "read again");
    assert!(doc.text.read_only && doc.fragile.is_some());
    // The switch (File, This file, Read-only, or the status bar) unlocks it for good: no offer after.
    app.switch_read_only();
    let doc = &app.docs[app.active];
    assert!(!doc.text.read_only && doc.fragile.is_none());
    app.switch_read_only();
    assert!(app.docs[app.active].text.read_only && app.docs[app.active].fragile.is_none(), "locked again by hand: an ordinary lock");
}
