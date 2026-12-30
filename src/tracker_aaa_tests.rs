//! The AAA Amiga's box, and the files it makes.

use super::*;
use crate::tracker::doc::{Module, Slot, Step, Target};

fn opened() -> Limoniter {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    let mut m = Module::new(Target::Aaa);
    m.put_slot(1, Slot { data: (0..4_000).map(|n| (n % 64 * 500 - 16_000) as i16).collect(), wide: true, volume: 64, ..Slot::empty() });
    m.patterns[0].steps[0] = Step { note: 49, sample: 1, ..Step::default() };
    app.open_tracker(Editor::new(m), None, None, None);
    app.open_aaa_box(app.active);
    app
}

#[test]
fn what_the_box_changes_is_a_step_to_undo_and_the_box_follows_it() {
    let mut app = opened();
    let ctx = egui::Context::default();
    let shown = app.tracker_aaa.as_mut().unwrap();
    shown.setup.put_on(0, 7);
    (shown.changed, shown.rate) = (true, Some((1, 22_050)));
    let show = |app: &mut Limoniter| _ = ctx.run_ui(egui::RawInput::default(), |ui| app.aaa_box(ui.ctx()));
    show(&mut app);
    let editor = &mut app.tracker_tab().unwrap().editor;
    assert_eq!((editor.module.aaa.as_ref().unwrap().tracks[7].channel, editor.module.slot(1).unwrap().rate()), (0, 22_050));
    editor.undo();
    editor.undo();
    assert_eq!((editor.module.aaa.clone(), editor.module.slot(1).unwrap().rate()), (Some(Setup::default()), 8_363));
    // Drawing the box again doesn't put back what was undone.
    show(&mut app);
    assert_eq!(app.tracker_tab().unwrap().editor.module.aaa, Some(Setup::default()));
}

#[test]
fn its_files_are_written_and_source_thats_been_changed_is_kept() {
    let folder = std::env::temp_dir().join(format!("limoniter-aaa-export-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = opened();
    let index = app.active;
    app.aaa_export(index, &folder.join("tune.lta"), (Clock::Pal, Writer::Processor), true).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&folder).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["aaa.i", "replay.i", "start.i", "tune.lta", "tune.s", "tune.smp"]);
    assert!(std::fs::read_to_string(folder.join("tune.s")).unwrap().contains("\"tune.smp\""));
    std::fs::write(folder.join("tune.s"), "; mine").unwrap();
    let said = app.aaa_export(index, &folder.join("tune.lta"), (Clock::Pal, Writer::Processor), true).unwrap();
    assert!(said.contains("tune.s"), "{said}");
    assert_eq!(std::fs::read(folder.join("tune.s")).unwrap(), b"; mine");
    _ = std::fs::remove_dir_all(&folder);
}
