//! Tapes on the built-in Spectrum's 48K or 128K (`tape_model`): what the tape or a catalogue says, the choice in the
//! Run on machine box and in the Spectrum's panel, kept while the tape is open, and loading at the real speed.

use super::tests::{app_with, draw};
use super::*;
use crate::access::tests::{find, listing, nodes};
use crate::running::Machine;
use crate::tape_model::Model;
use eframe::egui::accesskit::Role;

/// Runs F9 on both Spectrums in the built-in one, without asking.
const BOTH_BUILT_IN: &str = "run_on=spectrum48\u{1}Built-in Spectrum\nrun_on=spectrum128\u{1}Built-in Spectrum\n";

/// A tape of a short BASIC program, as a TZX whose hardware type block lists these (computer ID, information)
/// pairs, or as a TAP when there are none; in a folder of its own.
fn tape_file(name: &str, machines: &[(u8, u8)]) -> PathBuf {
    let tap = crate::running::Runnable::from_listing(&["10 PAUSE 0"], basic::Machine::Spectrum, "game").unwrap().bytes.to_vec();
    let bytes = if machines.is_empty() {
        tap
    } else {
        let mut tzx = b"ZXTape!\x1A\x01\x14".to_vec();
        tzx.push(0x33);
        tzx.push(machines.len() as u8);
        for (id, info) in machines {
            tzx.extend([0, *id, *info]);
        }
        for block in basic::tape_blocks(&tap).0 {
            tzx.push(0x10);
            tzx.extend(1000u16.to_le_bytes());
            tzx.extend((block.len() as u16).to_le_bytes());
            tzx.extend_from_slice(block);
        }
        tzx
    };
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("limoniter-tape128-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The built-in Spectrum's session: the machine it's on, and how its tape was started.
fn session(app: &Limoniter) -> (Machine, crate::zx_machine::TapeStart) {
    let session = app.running.sessions.iter().find(|s| matches!(s.kind, run_host::SessionKind::BuiltIn { .. })).expect("the built-in Spectrum runs");
    let run_host::SessionKind::BuiltIn { machine, run, .. } = &session.kind else { unreachable!() };
    assert_eq!(session.machine, run.machine, "the session names the machine it runs");
    (run.machine, machine.tape_start())
}

/// Clicks the control with this role and name where it was last drawn, and draws the frames after.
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

/// Chooses a Spectrum from the list in the built-in Spectrum's panel, by its name there ("Spectrum 48K").
fn choose_spectrum(app: &mut Limoniter, ctx: &Context, name: &str) {
    click(app, ctx, Role::ComboBox, "Machine: Spectrum");
    let output = draw(app, ctx, Vec::new());
    let found = nodes(&output);
    let node = found.iter().map(|(_, n)| n).find(|n| n.label().or(n.value()).is_some_and(|l| l == name)).unwrap_or_else(|| panic!("no {name:?} in:\n{}", listing(&found)));
    let b = node.bounds().expect("drawn somewhere");
    let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![press(true)]);
    draw(app, ctx, vec![press(false)]);
    draw(app, ctx, Vec::new());
}

/// Whether the window shows these words, as a label's.
fn shows(app: &mut Limoniter, ctx: &Context, words: &str) -> bool {
    let output = draw(app, ctx, Vec::new());
    find(&nodes(&output), Role::Label, words).is_some()
}

#[test]
fn a_tape_that_says_it_needs_the_128k_runs_there_and_the_spectrum_chosen_is_kept() {
    let (mut app, ctx) = app_with(BOTH_BUILT_IN);
    ctx.enable_accesskit();
    // The 128K uses its memory or sound; the 48K isn't listed.
    assert!(app.open_path(&tape_file("game.tzx", &[(0x03, 0x01)])));
    app.run_on_machine();
    assert_eq!(session(&app).0, Machine::Spectrum128);
    assert!(shows(&mut app, &ctx, "The tape says it's for the 128K."), "the panel says why");
    // Chosen in the Spectrum's panel: it starts again on the 48K.
    choose_spectrum(&mut app, &ctx, "Spectrum 48K");
    assert_eq!(session(&app).0, Machine::Spectrum48);
    assert_eq!(app.docs[app.active].tape_model.chosen, Some(Model::K48));
    assert!(!shows(&mut app, &ctx, "The tape says it's for the 128K."), "the person chose it, so nothing's said");
    // And F9 again keeps to the choice while the tape's open.
    app.run_on_machine();
    assert_eq!(session(&app).0, Machine::Spectrum48);
    choose_spectrum(&mut app, &ctx, "Spectrum 128K, USR 0");
    assert_eq!(session(&app), (Machine::Spectrum128, crate::zx_machine::TapeStart { usr0: true, real_speed: false }));
    assert_eq!(app.docs[app.active].tape_model.chosen, Some(Model::Usr0));
}

#[test]
fn a_tape_whose_48k_runs_it_stays_on_the_48k() {
    let (mut app, _ctx) = app_with(BOTH_BUILT_IN);
    assert!(app.open_path(&tape_file("game.tzx", &[(0x01, 0x00), (0x03, 0x01)])));
    app.run_on_machine();
    assert_eq!(session(&app).0, Machine::Spectrum48);
    assert!(app.open_path(&tape_file("game.tap", &[])));
    app.run_on_machine();
    assert_eq!(session(&app).0, Machine::Spectrum48, "a TAP file says nothing, so the 48K");
}

#[test]
fn the_run_on_machine_box_chooses_the_spectrum_and_says_why() {
    let (mut app, ctx) = app_with("");
    ctx.enable_accesskit();
    assert!(app.open_path(&tape_file("game.tzx", &[(0x01, 0x03), (0x03, 0x01)])));
    app.run_on_machine();
    let machine_asked = |app: &Limoniter| match &app.dialog {
        Dialog::Run(state) => match state.as_ref() {
            run_host::RunBox::Where { runnable, .. } => Some(runnable.machine),
            _ => None,
        },
        _ => None,
    };
    assert_eq!(machine_asked(&app), Some(Machine::Spectrum128), "the box asks about a 128K program");
    assert!(shows(&mut app, &ctx, "The tape says it's for the 128K."));
    click(&mut app, &ctx, Role::Button, "48K");
    assert_eq!(machine_asked(&app), Some(Machine::Spectrum48), "now a 48K program");
    assert_eq!(app.docs[app.active].tape_model.chosen, Some(Model::K48));
    click(&mut app, &ctx, Role::Button, "Built-in Spectrum");
    assert_eq!(session(&app).0, Machine::Spectrum48);
}

#[test]
fn a_tape_run_from_the_catalogue_loads_on_the_spectrum_it_lists() {
    let (mut app, _ctx) = app_with(BOTH_BUILT_IN);
    let path = tape_file("game.tap", &[]);
    let fetched = |model| crate::catalogue_entry::Fetched { then: crate::catalogue_entry::Then::Run, result: Ok(path.clone()), model };
    app.catalogue_fetched(fetched(Some((Model::K128, "ZXDB".to_string()))));
    assert_eq!(session(&app).0, Machine::Spectrum128);
    let run = crate::running::Runnable::from_file("game.tap", std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(app.tape_decision(app.active, &run), Some((Model::K128, crate::tape_model::Why::Catalogue("ZXDB".into()))));
    // Listed for USR 0 mode.
    app.catalogue_fetched(fetched(Some((Model::Usr0, "ZXDB".to_string()))));
    assert_eq!(session(&app), (Machine::Spectrum128, crate::zx_machine::TapeStart { usr0: true, real_speed: false }));
}

#[test]
fn real_speed_is_kept_in_the_settings_and_changed_in_the_spectrums_panel() {
    let (mut app, ctx) = app_with(&(BOTH_BUILT_IN.to_string() + "tape_real_speed=1\n"));
    ctx.enable_accesskit();
    assert!(app.running.real_speed);
    assert!(app.running.to_settings().contains("tape_real_speed=1\n"));
    assert!(app.open_path(&tape_file("game.tap", &[])));
    app.run_on_machine();
    assert!(session(&app).1.real_speed, "the tape goes at the real speed");
    click(&mut app, &ctx, Role::Button, "Real speed");
    assert!(!app.running.real_speed && !session(&app).1.real_speed, "off, in the settings and the tape running");
    assert!(!app.running.to_settings().contains("tape_real_speed"));
    // A listing's tape has the real speed and the choice of Spectrum too, as the built-in BBC's programs have theirs.
    let (mut app, ctx) = app_with(BOTH_BUILT_IN);
    ctx.enable_accesskit();
    app.doc().text.type_text("10 PAUSE 0\n");
    app.doc().listing_of = Some((basic::Machine::Spectrum, "listing".into()));
    app.run_on_machine();
    let output = draw(&mut app, &ctx, Vec::new());
    let found = nodes(&output);
    assert!(find(&found, Role::Button, "Real speed").is_some(), "{}", listing(&found));
    assert!(find(&found, Role::ComboBox, "Machine: Spectrum 48K").is_some(), "{}", listing(&found));
    choose_spectrum(&mut app, &ctx, "Spectrum 128K");
    assert_eq!(session(&app).0, Machine::Spectrum128, "the listing runs again on the 128K");
}
