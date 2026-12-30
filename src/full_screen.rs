//! A machine's screen filling a monitor: the monitors there are, the one that's remembered, and where a machine's
//! picture is drawn. The window itself is in `full_screen_host.rs`.
//!
//! A machine's panel draws its picture through [`Screen::show`]. In the panel that changes nothing; in the full screen
//! window the same picture, with the same clicks and keys, is drawn over everything else, as large as fits.

use eframe::egui::{self, Color32, Context, Id, Rect, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};

/// A monitor, in dots of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub position: [i32; 2],
    pub size: [u32; 2],
}

impl Monitor {
    pub fn to_json(&self) -> Value {
        json!({ "name": self.name, "position": self.position, "size": self.size })
    }

    pub fn from_json(value: &Value) -> Option<Monitor> {
        let pair = |key: &str| {
            let list = value.get(key)?.as_array()?;
            Some([list.first()?.as_i64()?, list.get(1)?.as_i64()?])
        };
        let (position, size) = (pair("position")?, pair("size")?);
        Some(Monitor { name: value.get("name")?.as_str()?.to_string(), position: position.map(|n| n as i32), size: [u32::try_from(size[0]).ok()?, u32::try_from(size[1]).ok()?] })
    }
}

/// Which of the monitors there are now is the one meant: the very same, or the same one after the desktop was
/// rearranged, or one in the same place after they were given other names.
pub fn find(list: &[Monitor], wanted: &Monitor) -> Option<usize> {
    let tests: [fn(&Monitor, &Monitor) -> bool; 3] = [|a, b| a == b, |a, b| !a.name.is_empty() && a.name == b.name && a.size == b.size, |a, b| a.position == b.position && a.size == b.size];
    tests.iter().find_map(|same| list.iter().position(|m| same(m, wanted)))
}

/// The monitors as they stand on the desk, drawn in `room`. Side by side if the desktop doesn't say where they are.
pub fn plan(list: &[Monitor], room: Vec2) -> Vec<Rect> {
    let mut places: Vec<Rect> = list.iter().map(|m| Rect::from_min_size(pos2(m.position[0] as f32, m.position[1] as f32), vec2(m.size[0].max(1) as f32, m.size[1].max(1) as f32))).collect();
    let overlap = |a: &Rect, b: &Rect| a.intersect(*b).is_positive();
    if places.iter().enumerate().any(|(n, a)| places[..n].iter().any(|b| overlap(a, b))) {
        let mut x = 0.0;
        for place in &mut places {
            *place = Rect::from_min_size(pos2(x, 0.0), place.size());
            x += place.width();
        }
    }
    let all = places.iter().fold(Rect::NOTHING, |all, r| all.union(*r));
    if !all.is_positive() {
        return places;
    }
    let scale = (room.x / all.width()).min(room.y / all.height());
    let left = ((room - all.size() * scale) / 2.0).max(Vec2::ZERO);
    places.iter().map(|r| Rect::from_min_size(((r.min - all.min) * scale + left).to_pos2(), r.size() * scale)).collect()
}

/// The largest picture of that shape in the middle of `whole`.
pub fn fitted(whole: Rect, shape: Vec2) -> Rect {
    let scale = (whole.width() / shape.x.max(1.0)).min(whole.height() / shape.y.max(1.0));
    Rect::from_center_size(whole.center(), shape * scale)
}

fn drawing_key() -> Id {
    Id::unique("machine-full-screen-drawing")
}

fn asked_key() -> Id {
    Id::unique("machine-full-screen-asked")
}

fn focus_key(window: egui::ViewportId) -> Id {
    Id::unique("machine-full-screen-focus").with(window)
}

fn last_key(ctx: &Context) -> Id {
    Id::unique("machine-full-screen-last").with(ctx.viewport_id())
}

/// Set while the full screen window is drawn.
pub fn set_drawing(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(drawing_key(), on));
}

fn drawing(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(drawing_key())).unwrap_or(false)
}

/// Asks for full screen, for the machine whose panel is being drawn, or to leave it.
pub fn ask(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(asked_key(), true));
}

pub fn take_asked(ctx: &Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(asked_key())).unwrap_or(false)
}

/// The machine whose screen is in this window has the keyboard no longer.
pub fn take_keys(ctx: &Context) {
    let last = last_key(ctx);
    if let Some((id, _)) = ctx.data(|d| d.get_temp::<(Id, bool)>(last)) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
}

/// The next machine's screen drawn in a window takes the keyboard (and the mouse, if it's one that holds it).
pub fn give_keys(ctx: &Context, window: egui::ViewportId) {
    ctx.data_mut(|d| d.insert_temp(focus_key(window), true));
}

/// All the room there is, in the full screen window.
pub fn room(ui: &Ui) -> Option<Vec2> {
    drawing(ui.ctx()).then(|| ui.ctx().content_rect().size())
}

/// The button in a machine's panel.
pub fn button(ui: &mut Ui) {
    if ui.small_button(crate::i18n::tr("Full screen")).on_hover_text(crate::i18n::tr("Its picture alone, filling a monitor. F11 does it too while the machine has the keyboard, and comes back; it's Ctrl+F11 on the machines with an F11 of their own.")).clicked() {
        ask(ui.ctx());
    }
}

/// The frame round the screen that has the keyboard, which full screen needn't have.
pub fn ring(ui: &Ui, rect: Rect) {
    if !drawing(ui.ctx()) {
        ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Outside);
    }
}

/// Whether F11 was pressed for a machine: the one that has the keyboard, or in a window of its own whichever is there.
pub fn key(ctx: &Context, alone: bool) -> bool {
    let last = last_key(ctx);
    let Some((id, own_f11)) = ctx.data(|d| d.get_temp::<(Id, bool)>(last)) else { return false };
    if !alone && !ctx.memory(|m| m.has_focus(id)) {
        return false;
    }
    ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F11) || !own_f11 && !i.modifiers.ctrl && i.consume_key(egui::Modifiers::NONE, egui::Key::F11))
}

/// A machine's screen, about to be drawn.
pub struct Screen {
    id: Id,
    own_f11: bool,
    size: Option<Vec2>,
}

impl Screen {
    /// `id` is what has the keyboard when the screen does.
    pub fn new(id: Id) -> Self {
        Self { id, own_f11: false, size: None }
    }

    /// The machine has an F11 of its own, so only Ctrl+F11 is full screen's.
    pub fn own_f11(self) -> Self {
        Self { own_f11: true, ..self }
    }

    /// The size in full screen, for a picture that isn't just made as large as fits.
    pub fn sized(self, size: Option<Vec2>) -> Self {
        Self { size, ..self }
    }

    /// Draws it with `draw`, which is told where, and whether it's just been given the keyboard.
    pub fn show<R>(self, ui: &mut Ui, rect: Rect, draw: impl FnOnce(&mut Ui, Rect, bool) -> R) -> R {
        let ctx = ui.ctx().clone();
        // Made before the data is locked, as they look at the window too.
        let (last, focus) = (last_key(&ctx), focus_key(ctx.viewport_id()));
        ctx.data_mut(|d| d.insert_temp(last, (self.id, self.own_f11)));
        // Waits for the window to be the one in front, as a mouse can't be held in one that isn't.
        let fresh = ctx.input(|i| i.focused) && ctx.data_mut(|d| d.remove_temp::<bool>(focus)).unwrap_or(false);
        let full = drawing(&ctx);
        if fresh || full && ctx.memory(|m| m.focused().is_none()) {
            ctx.memory_mut(|m| m.request_focus(self.id));
        }
        if !full {
            return draw(ui, rect, false);
        }
        let whole = ctx.content_rect();
        let place = self.size.map_or_else(|| fitted(whole, rect.size()), |size| Rect::from_center_size(whole.center(), size));
        egui::Area::new(Id::unique("machine-full-screen-picture"))
            .order(egui::Order::Middle)
            .fixed_pos(whole.min)
            .constrain(false)
            .show(&ctx, |ui| {
                ui.set_clip_rect(whole);
                ui.allocate_rect(whole, egui::Sense::hover());
                ui.painter().rect_filled(whole, 0.0, Color32::BLACK);
                draw(ui, place, fresh)
            })
            .inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, x: i32, y: i32, w: u32, h: u32) -> Monitor {
        Monitor { name: name.into(), position: [x, y], size: [w, h] }
    }

    #[test]
    fn a_remembered_monitor_is_found_again() {
        let (left, right) = (monitor("A", 0, 0, 2560, 1440), monitor("B", 2560, 0, 1920, 1080));
        let list = [left.clone(), right.clone()];
        assert_eq!(find(&list, &right), Some(1));
        assert_eq!(find(&[right.clone(), left], &right), Some(0), "in another order");
        assert_eq!(find(&list, &monitor("B", -1920, 0, 1920, 1080)), Some(1), "after the desktop was rearranged");
        assert_eq!(find(&list, &monitor("C", 2560, 0, 1920, 1080)), Some(1), "renamed, in its place");
        assert_eq!(find(&list, &monitor("C", 0, 1440, 800, 600)), None, "unplugged");
        // Two alike, the names swapped round by the system, are told apart by both together first.
        let twins = [monitor("A", 0, 0, 1920, 1080), monitor("B", 1920, 0, 1920, 1080)];
        assert_eq!(find(&twins, &twins[1]), Some(1));
        assert_eq!(Monitor::from_json(&right.to_json()), Some(right));
        assert_eq!(Monitor::from_json(&json!({ "name": "x" })), None);
    }

    #[test]
    fn the_plan_is_as_they_stand() {
        let places = plan(&[monitor("A", 0, 0, 2000, 1000), monitor("B", -1000, 0, 1000, 1000)], vec2(300.0, 200.0));
        assert_eq!(places, [Rect::from_min_size(pos2(100.0, 50.0), vec2(200.0, 100.0)), Rect::from_min_size(pos2(0.0, 50.0), vec2(100.0, 100.0))]);
        let unplaced = plan(&[monitor("A", 0, 0, 1000, 1000), monitor("B", 0, 0, 1000, 1000)], vec2(200.0, 100.0));
        assert_eq!(unplaced[1].min, pos2(100.0, 0.0), "side by side");
        assert!(plan(&[], vec2(10.0, 10.0)).is_empty());
    }

    #[test]
    fn a_picture_keeps_its_shape() {
        let whole = Rect::from_min_size(egui::Pos2::ZERO, vec2(1920.0, 1080.0));
        assert_eq!(fitted(whole, vec2(400.0, 300.0)), Rect::from_min_size(pos2(240.0, 0.0), vec2(1440.0, 1080.0)));
        assert_eq!(fitted(whole, vec2(400.0, 100.0)).width(), 1920.0);
    }
}
