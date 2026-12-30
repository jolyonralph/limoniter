//! The box for an instrument's program: what it changes is a step to undo, and it follows the instrument that's chosen.

use super::*;
use crate::tracker::doc::{Slot, Target};
use crate::tracker::ops::Editor;

#[test]
fn what_the_box_changes_is_kept_for_its_instrument_and_can_be_undone() {
    let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
    let mut m = Module::new(Target::Aaa);
    for n in 1..3 {
        m.put_slot(n, Slot { data: vec![9_000; 4_000], wide: true, volume: 64, ..Slot::empty() });
    }
    app.open_tracker(Editor::new(m), None, None, None);
    app.open_program_box(app.active);
    let ctx = egui::Context::default();
    let show = |app: &mut Limoniter| _ = ctx.run_ui(egui::RawInput::default(), |ui| app.program_box(ui.ctx()));
    app.tracker_tab().unwrap().editor.sample = 1;
    show(&mut app);
    let shown = app.tracker_program.as_mut().unwrap();
    assert_eq!(shown.instrument, 1);
    // One of every kind of step, to see that they're all drawn.
    shown.steps = kinds(4_000).to_vec();
    shown.changed = true;
    // Another instrument is chosen, and the first keeps its program.
    app.tracker_tab().unwrap().editor.sample = 2;
    show(&mut app);
    let editor = &mut app.tracker_tab().unwrap().editor;
    assert_eq!((editor.module.instruments[0].program.len(), editor.module.instruments[1].program.len()), (17, 0));
    editor.sample = 1;
    show(&mut app);
    assert_eq!(app.tracker_program.as_ref().unwrap().steps.len(), 17);
    app.tracker_tab().unwrap().editor.undo();
    show(&mut app);
    show(&mut app);
    assert!(app.tracker_program.as_ref().unwrap().steps.is_empty());
    assert!(app.tracker_tab().unwrap().editor.module.instruments[0].program.is_empty());
}
