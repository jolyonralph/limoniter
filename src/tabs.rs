//! A tab for each open file, drawn as a soft pill with a line under the one in front.

use crate::theme;
use eframe::egui::{self, Align2, CornerRadius, FontId, Sense, Stroke, Ui, pos2, vec2};

/// One open file's tab. Returns (chosen, close asked for, the tab, for its right-click menu). Unsaved changes show
/// as a dot, which becomes the close button when the pointer is over the tab. A file given a colour has a stripe of
/// it along the top.
/// Someone else in the team flagged the file: a small coloured initial after its name (see `team_view`).
pub fn file_tab(ui: &mut Ui, title: &str, file_name: &str, modified: bool, selected: bool, stripe: Option<egui::Color32>, flag: Option<&crate::team_view::Badge>) -> (bool, bool, egui::Response) {
    let font = FontId::proportional(13.0);
    let text_colour = if selected { theme::text() } else { theme::text_dim() };
    let galley = ui.painter().layout_no_wrap(title.to_string(), font, text_colour);
    // The file's badge before its name.
    let icon = crate::file_icons::width(13.0) + 4.0;
    let flag_room = if flag.is_some() { 16.0 } else { 0.0 };
    let size = vec2(galley.size().x + 46.0 + icon + flag_room, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let top_corners = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
    let hovered = response.hovered();
    if selected {
        ui.painter().rect_filled(rect, top_corners, theme::field());
        let line = egui::Rect::from_min_max(pos2(rect.min.x + 10.0, rect.max.y - 2.5), pos2(rect.max.x - 10.0, rect.max.y - 0.5));
        ui.painter().rect_filled(line, 1.0, theme::accent());
    } else if hovered {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 2.0)), 7.0, theme::hover());
    }
    if let Some(colour) = stripe {
        let band = egui::Rect::from_min_max(pos2(rect.min.x + 6.0, rect.min.y + 1.0), pos2(rect.max.x - 6.0, rect.min.y + 4.0));
        ui.painter().rect_filled(band, 1.5, colour);
    }
    crate::file_icons::paint(ui.painter(), egui::Rect::from_min_size(pos2(rect.min.x + 11.0, rect.min.y), vec2(icon, rect.height())), file_name, 13.0);
    let title_width = galley.size().x;
    ui.painter().galley(pos2(rect.min.x + 11.0 + icon, rect.center().y - galley.size().y / 2.0), galley, text_colour);
    if let Some(flag) = flag {
        crate::team_view::paint_badge(ui.painter(), pos2(rect.min.x + 11.0 + icon + title_width + 10.0, rect.center().y), 6.5, flag);
    }

    let close_rect = egui::Rect::from_center_size(pos2(rect.max.x - 17.0, rect.center().y), vec2(18.0, 18.0));
    let close = ui.interact(close_rect, response.id.with("close"), Sense::click());
    let showing_close = close.hovered() || hovered || (selected && !modified);
    if modified && !showing_close {
        ui.painter().circle_filled(close_rect.center(), 3.5, theme::accent());
    } else if showing_close {
        if close.hovered() {
            ui.painter().rect_filled(close_rect, 5.0, theme::border());
        }
        let stroke = Stroke::new(1.4, if close.hovered() { theme::text() } else { theme::text_faint() });
        let c = close_rect.center();
        ui.painter().line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], stroke);
        ui.painter().line_segment([c + vec2(3.5, -3.5), c + vec2(-3.5, 3.5)], stroke);
    }
    crate::access::button(&close, &format!("Close {title}"));
    let closing = close.on_hover_text(if modified { crate::i18n::tr("Close (it has unsaved changes)") } else { crate::i18n::tr("Close") }).clicked();
    let name = if modified { crate::i18n::tf!("{title}, with unsaved changes") } else { title.to_string() };
    crate::access::chosen(&response, egui::Role::Tab, selected, &name);
    let response = match flag {
        Some(flag) if modified => response.on_hover_text(format!("{name}\n{}", flag.tip)),
        Some(flag) => response.on_hover_text(&flag.tip),
        None if modified => response.on_hover_text(name),
        None => response,
    };
    let _ = Align2::CENTER_CENTER;
    (response.clicked() && !closing, closing, response)
}

/// What the scrolling row of tabs knew at its last drawing: how far it's scrolled, how wide the part in view is, and
/// how wide all the tabs are together. The buttons at its end and the tests read it.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct RowState {
    pub offset: f32,
    pub visible: f32,
    pub content: f32,
}

impl RowState {
    /// The furthest the row can scroll.
    pub fn most(self) -> f32 {
        (self.content - self.visible).max(0.0)
    }

    pub fn at_start(self) -> bool {
        self.offset <= 0.5
    }

    pub fn at_end(self) -> bool {
        self.offset >= self.most() - 0.5
    }
}

pub fn row_id() -> egui::Id {
    egui::Id::NULL.with("scrolling-tab-row")
}

/// The room the buttons at the row's end take, with the gap before them.
pub const ROW_BUTTONS_WIDTH: f32 = 3.0 * 24.0 + 6.0;

/// A small button for the end of the scrolling row: a chevron pointing left, right or down. It's drawn dimmed, and
/// does nothing, when `enabled` is false.
#[derive(Clone, Copy, PartialEq)]
pub enum Chevron {
    Left,
    Right,
    Down,
}

pub fn chevron_button(ui: &mut Ui, which: Chevron, enabled: bool, name: &str, tip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(22.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let box_rect = egui::Rect::from_center_size(rect.center(), vec2(22.0, 22.0));
    if enabled && response.hovered() {
        ui.painter().rect_filled(box_rect, 5.0, theme::hover());
    }
    let colour = if !enabled {
        theme::text_faint().gamma_multiply(0.5)
    } else if response.hovered() {
        theme::text()
    } else {
        theme::text_dim()
    };
    let c = rect.center();
    let points = match which {
        Chevron::Left => [vec2(2.0, -4.5), vec2(-2.0, 0.0), vec2(2.0, 4.5)],
        Chevron::Right => [vec2(-2.0, -4.5), vec2(2.0, 0.0), vec2(-2.0, 4.5)],
        Chevron::Down => [vec2(-4.5, -2.0), vec2(0.0, 2.0), vec2(4.5, -2.0)],
    };
    let stroke = Stroke::new(1.6, colour);
    ui.painter().line_segment([c + points[0], c + points[1]], stroke);
    ui.painter().line_segment([c + points[1], c + points[2]], stroke);
    crate::access::button(&response, name);
    response.on_hover_text(tip)
}
