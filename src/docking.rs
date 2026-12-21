//! Tool windows that carry on while you work (Greaseweazle, the serial monitor, the EPROM programmer, reading a
//! tape recording): each floats, or is docked as a panel at the left or right when it's dragged against that side
//! by its title bar. Docked, it has a button to float again. Where each is docked is kept with the settings.
//!
//! A docked one is drawn with the side panels, before the documents; a floating one with the other windows,
//! after them. So each window's own code is run from both places, with the panel's `Ui` or without one, and
//! `show` draws it as the one or the other.

use eframe::egui::{self, Context, Pos2, Rect, Ui};

/// Draws a tool window as a panel, when it's given the panel's `Ui` (`dock` is "left" or "right"), or floating as
/// `dialog`. `dock` is changed when it's dragged against a side, or Float as a window is pressed. Gives what `add`
/// gave, if it was drawn.
#[allow(clippy::too_many_arguments)]
pub fn show<R>(ctx: &Context, panel: Option<&mut Ui>, dialog: crate::fit::Dialog, id: &'static str, title: &str, width: f32, dock: &mut String, open: &mut bool, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let mut out = None;
    let mut moved = None;
    match panel {
        Some(ui) => {
            crate::panels::dock(ui, dock == "right", id, title, width, open, |ui| {
                if ui.small_button(crate::i18n::tr("Float as a window")).on_hover_text(crate::i18n::tr("Or drag it to a side of the window to dock it as a panel")).clicked() {
                    moved = Some(String::new());
                }
                out = Some(add(ui));
            });
        }
        None => {
            if let Some(shown) = dialog.open(open).show(ctx, add) {
                let (pressed, released, origin, at) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.any_released(), i.pointer.press_origin(), i.pointer.latest_pos()));
                // Where it was pressed, and whether that was on its title bar, are kept from the press: by the time
                // it's let go of, the window has moved with the pointer, and egui has already forgotten the press.
                let grabbed = egui::Id::unique(("docking-grabbed", id));
                if pressed && let Some(origin) = origin {
                    ctx.data_mut(|d| d.insert_temp(grabbed, (title_bar(shown.response.rect).contains(origin), origin)));
                }
                let (by_title, origin) = ctx.data(|d| d.get_temp::<(bool, Pos2)>(grabbed)).map_or((false, None), |(t, o)| (t, Some(o)));
                moved = pushed_to_side(shown.response.rect, ctx.content_rect(), released, by_title, origin, at).map(str::to_string);
                if released {
                    ctx.data_mut(|d| d.remove::<(bool, Pos2)>(grabbed));
                }
                out = shown.inner;
            }
        }
    }
    if let Some(side) = moved {
        *dock = side;
        ctx.request_repaint();
    }
    out
}

/// The side a floating window has just been dragged against by its title bar, and let go of there, to be docked at:
/// it's at the edge of the room it has, or the pointer is, and the pointer moved far enough to be a drag.
pub fn pushed_to_side(window: Rect, area: Rect, released: bool, by_title: bool, origin: Option<Pos2>, at: Option<Pos2>) -> Option<&'static str> {
    let (Some(origin), Some(at)) = (origin, at) else { return None };
    if !released || !by_title || origin.distance(at) < 12.0 {
        return None;
    }
    if window.left() <= area.left() + 2.0 || at.x <= area.left() + 8.0 {
        Some("left")
    } else if window.right() >= area.right() - 2.0 || at.x >= area.right() - 8.0 {
        Some("right")
    } else {
        None
    }
}

/// A window's title bar, where it's dragged by.
fn title_bar(window: Rect) -> Rect {
    Rect::from_min_max(window.min, egui::pos2(window.max.x, window.min.y + 28.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_dragged_against_a_side_by_its_title_docks_there() {
        let area = Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0));
        let at = |x: f32, width: f32| Rect::from_min_size(egui::pos2(x, 100.0), egui::vec2(width, 500.0));
        let title = Some(egui::pos2(300.0, 110.0));
        assert_eq!(pushed_to_side(at(0.0, 640.0), area, true, true, title, Some(egui::pos2(20.0, 110.0))), Some("left"));
        assert_eq!(pushed_to_side(at(960.0, 640.0), area, true, true, Some(egui::pos2(1300.0, 110.0)), Some(egui::pos2(1596.0, 110.0))), Some("right"));
        // Let go of in the middle, still being dragged, or a click on its title (its close button) at the edge: nothing.
        assert_eq!(pushed_to_side(at(400.0, 640.0), area, true, true, Some(egui::pos2(700.0, 110.0)), Some(egui::pos2(500.0, 110.0))), None);
        assert_eq!(pushed_to_side(at(0.0, 640.0), area, false, true, title, Some(egui::pos2(20.0, 110.0))), None);
        assert_eq!(pushed_to_side(at(0.0, 640.0), area, true, true, Some(egui::pos2(630.0, 110.0)), Some(egui::pos2(631.0, 110.0))), None);
        // Dragged by something inside it, not its title: nothing.
        assert_eq!(pushed_to_side(at(0.0, 640.0), area, true, false, Some(egui::pos2(300.0, 400.0)), Some(egui::pos2(10.0, 400.0))), None);
        // Grabbed by its title far down the screen and dragged up and across to the left: the press is nowhere near
        // where its title is now, and it docks all the same.
        assert_eq!(pushed_to_side(at(0.0, 640.0), area, true, true, Some(egui::pos2(900.0, 700.0)), Some(egui::pos2(5.0, 110.0))), Some("left"));
        assert_eq!(title_bar(at(0.0, 640.0)).height(), 28.0);
    }
}
