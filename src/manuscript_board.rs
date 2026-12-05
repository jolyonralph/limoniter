//! The corkboard and the outline: the scenes of a chapter, or of the whole book, as index cards to drag about or as
//! a table with the synopses to edit in place. A floating box in the window, which stays open beside the text. It
//! draws and says what was asked for (`BoardAct`); the app's side changes the files, or the tabs they're open in.

use crate::i18n::{tf, tr};
use crate::manuscript::{self, LABELS, Scene, Status, thousands};
use crate::manuscript_book::Book;
use crate::theme;
use eframe::egui::{self, Color32, Context, RichText, Sense, Ui, pos2, vec2};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Corkboard,
    Outline,
}

/// What the corkboard or outline asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum BoardAct {
    /// Go to a scene: its chapter and its number.
    GoTo(usize, usize),
    SetSynopsis(usize, usize, String),
    SetStatus(usize, usize, Status),
    SetLabel(usize, usize, String),
    /// A scene dropped before another (the slot is the number of the scene it goes before, or the count).
    MoveScene { from: (usize, usize), to: (usize, usize) },
}

/// A card being dragged.
struct Card(usize, usize);

#[derive(Default)]
pub struct BoardState {
    pub open: bool,
    pub mode: Mode,
    /// One chapter's scenes, or the whole book.
    pub scope: Option<usize>,
    edits: HashMap<(usize, usize), String>,
}

impl BoardState {
    pub fn show_mode(&mut self, mode: Mode, chapter: Option<usize>) {
        self.open = true;
        self.mode = mode;
        if chapter.is_some() {
            self.scope = chapter;
        }
    }
}

const CARD: egui::Vec2 = vec2(210.0, 128.0);

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn status_name(status: Status) -> &'static str {
    tr(status.name())
}

/// The box, if it's open.
pub fn show(ctx: &Context, state: &mut BoardState, book: Option<&Book>) -> Vec<BoardAct> {
    let mut acts = Vec::new();
    if !state.open {
        return acts;
    }
    let Some(book) = book else {
        state.open = false;
        return acts;
    };
    if state.scope.is_some_and(|c| c >= book.chapters.len()) {
        state.scope = None;
    }
    let mut open = true;
    let title = tf!("{}: {}", book.ms.title, if state.mode == Mode::Corkboard { tr("Corkboard") } else { tr("Outline") });
    crate::fit::Dialog::new(title).id(egui::Id::unique("manuscript-board")).open(&mut open).default_size([900.0, 560.0]).resizable(true).collapsible(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut state.mode, Mode::Corkboard, tr("Corkboard"));
            ui.selectable_value(&mut state.mode, Mode::Outline, tr("Outline"));
            ui.add_space(12.0);
            let shown = state.scope.and_then(|c| book.chapters.get(c)).map_or_else(|| tr("Whole book").to_string(), |c| c.title());
            egui::ComboBox::from_id_salt("manuscript-scope").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut state.scope, None, tr("Whole book"));
                for (i, chapter) in book.chapters.iter().enumerate() {
                    ui.selectable_value(&mut state.scope, Some(i), format!("{}. {}", i + 1, chapter.title()));
                }
            });
            let scenes: usize = book.chapters.iter().map(|c| c.parsed.scenes.len()).sum();
            ui.label(RichText::new(tf!("{} scenes, {} words", scenes, thousands(book.total as i64))).color(theme::text_faint()).size(12.0));
        });
        ui.separator();
        let range = match state.scope {
            Some(c) => c..c + 1,
            None => 0..book.chapters.len(),
        };
        match state.mode {
            Mode::Corkboard => corkboard(ui, book, range, &mut acts),
            Mode::Outline => outline(ui, state, book, range, &mut acts),
        }
    });
    state.open = open;
    acts
}

fn corkboard(ui: &mut Ui, book: &Book, range: std::ops::Range<usize>, acts: &mut Vec<BoardAct>) {
    for ci in range {
        let chapter = &book.chapters[ci];
        let head = ui.add(egui::Label::new(RichText::new(format!("{}. {}", ci + 1, chapter.title())).strong().size(13.5)).sense(Sense::click_and_drag()));
        // Dropped on the chapter's name, a scene goes to its end.
        if head.dnd_hover_payload::<Card>().is_some()
            && let Some(card) = head.dnd_release_payload::<Card>()
        {
            acts.push(BoardAct::MoveScene { from: (card.0, card.1), to: (ci, chapter.parsed.scenes.len()) });
        }
        ui.horizontal_wrapped(|ui| {
            for (si, scene) in chapter.parsed.scenes.iter().enumerate() {
                card(ui, ci, si, scene, chapter.parsed.scenes.len(), acts);
            }
        });
        ui.add_space(8.0);
    }
    if book.chapters.is_empty() {
        ui.label(RichText::new(tr("No chapters yet.")).color(theme::text_faint()));
    }
}

fn card(ui: &mut Ui, ci: usize, si: usize, scene: &Scene, count: usize, acts: &mut Vec<BoardAct>) {
    let (rect, response) = ui.allocate_exact_size(CARD, Sense::click_and_drag());
    response.dnd_set_drag_payload(Card(ci, si));
    let painter = ui.painter().with_clip_rect(rect);
    let fill = ui.visuals().faint_bg_color.gamma_multiply(1.0);
    let fill = if response.hovered() { ui.visuals().widgets.hovered.weak_bg_fill } else if fill == Color32::TRANSPARENT { ui.visuals().extreme_bg_color } else { fill };
    ui.painter().rect_filled(rect, 4.0, fill);
    ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
    // The status's colour along the top, and the label's down the side.
    ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, vec2(rect.width(), 5.0)), egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, rgb(scene.status.rgb()));
    if let Some(label) = manuscript::label_rgb(&scene.label) {
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min + vec2(0.0, 5.0), vec2(5.0, rect.height() - 5.0)), 0.0, rgb(label));
    }
    let left = rect.left() + 11.0;
    let width = rect.width() - 18.0;
    let title = if scene.title.is_empty() { tf!("Scene {}", si + 1) } else { scene.title.clone() };
    let galley = painter.layout(title, egui::FontId::proportional(13.0), theme::text(), width);
    let used = galley.size().y.min(34.0);
    painter.galley(pos2(left, rect.top() + 10.0), galley, theme::text());
    let synopsis = if scene.synopsis.is_empty() { tr("No synopsis").to_string() } else { scene.synopsis.clone() };
    let colour = if scene.synopsis.is_empty() { theme::text_faint() } else { theme::text_dim() };
    let galley = painter.layout(synopsis, egui::FontId::proportional(11.5), colour, width);
    painter.galley(pos2(left, rect.top() + 12.0 + used), galley, colour);
    let foot = format!("{} \u{00B7} {}", status_name(scene.status), tf!("{} words", thousands(scene.words as i64)));
    painter.text(pos2(left, rect.bottom() - 5.0), egui::Align2::LEFT_BOTTOM, foot, egui::FontId::proportional(10.5), theme::text_faint());
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    // Dragged over: the gap it would drop into, before this card or after it.
    if response.dnd_hover_payload::<Card>().is_some() {
        let after = ui.input(|i| i.pointer.interact_pos()).is_some_and(|at| at.x > rect.center().x);
        let slot = if after { si + 1 } else { si };
        let x = if after { rect.right() + 2.0 } else { rect.left() - 2.0 };
        ui.painter().line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], egui::Stroke::new(3.0, theme::accent()));
        if let Some(from) = response.dnd_release_payload::<Card>() {
            acts.push(BoardAct::MoveScene { from: (from.0, from.1), to: (ci, slot.min(count)) });
        }
    }
    let response = response.on_hover_ui(|ui| {
        ui.set_max_width(320.0);
        if !scene.synopsis.is_empty() {
            ui.label(&scene.synopsis);
        }
        if !scene.note.is_empty() {
            ui.label(RichText::new(&scene.note).color(theme::text_faint()));
        }
        ui.label(RichText::new(tr("Click to go to it; drag to move it; right-click for its status and label")).size(11.0).color(theme::text_faint()));
    });
    if response.clicked() {
        acts.push(BoardAct::GoTo(ci, si));
    }
    crate::fit::context_menu(&response, |ui| status_menu(ui, ci, si, scene, acts));
}

fn status_menu(ui: &mut Ui, ci: usize, si: usize, scene: &Scene, acts: &mut Vec<BoardAct>) {
    for status in Status::ALL {
        if ui.radio(scene.status == status, status_name(status)).clicked() {
            acts.push(BoardAct::SetStatus(ci, si, status));
            ui.close();
        }
    }
    ui.separator();
    if ui.radio(scene.label.is_empty(), tr("No label")).clicked() {
        acts.push(BoardAct::SetLabel(ci, si, String::new()));
        ui.close();
    }
    for (name, _) in LABELS {
        if ui.radio(scene.label == name, tr(name)).clicked() {
            acts.push(BoardAct::SetLabel(ci, si, name.to_string()));
            ui.close();
        }
    }
}

/// A table cell of a width, its contents at the left.
fn left_cell(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> egui::Response) -> egui::Response {
    ui.allocate_ui_with_layout(vec2(width, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_width(width);
        add(ui)
    })
    .inner
}

fn outline(ui: &mut Ui, state: &mut BoardState, book: &Book, range: std::ops::Range<usize>, acts: &mut Vec<BoardAct>) {
    egui::Grid::new("manuscript-outline").num_columns(6).striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
        for head in ["Chapter", "Scene", "Synopsis", "Status", "Label", "Words"] {
            ui.label(RichText::new(tr(head)).strong().size(12.0));
        }
        ui.end_row();
        for ci in range {
            let chapter = &book.chapters[ci];
            for (si, scene) in chapter.parsed.scenes.iter().enumerate() {
                if si == 0 {
                    left_cell(ui, 120.0, |ui| ui.add(egui::Label::new(RichText::new(format!("{}. {}", ci + 1, chapter.title())).strong()).truncate()));
                } else {
                    ui.allocate_space(vec2(120.0, 20.0));
                }
                let name = if scene.title.is_empty() { tf!("Scene {}", si + 1) } else { scene.title.clone() };
                let jump = left_cell(ui, 140.0, |ui| ui.add(egui::Label::new(RichText::new(name).color(theme::accent())).truncate().sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand));
                if jump.clicked() {
                    acts.push(BoardAct::GoTo(ci, si));
                }
                let buffer = state.edits.entry((ci, si)).or_insert_with(|| scene.synopsis.clone());
                let edit = ui.add_sized([280.0, 20.0], egui::TextEdit::singleline(buffer).hint_text(tr("Synopsis")));
                if edit.lost_focus() && *buffer != scene.synopsis {
                    acts.push(BoardAct::SetSynopsis(ci, si, buffer.clone()));
                } else if !edit.has_focus() && *buffer != scene.synopsis {
                    *buffer = scene.synopsis.clone();
                }
                egui::ComboBox::from_id_salt(("outline-status", ci, si)).selected_text(status_name(scene.status)).width(100.0).show_ui(ui, |ui| {
                    for status in Status::ALL {
                        if ui.selectable_label(scene.status == status, status_name(status)).clicked() {
                            acts.push(BoardAct::SetStatus(ci, si, status));
                        }
                    }
                });
                let shown = if scene.label.is_empty() { tr("none").to_string() } else { tr(&scene.label).to_string() };
                egui::ComboBox::from_id_salt(("outline-label", ci, si)).selected_text(shown).width(80.0).show_ui(ui, |ui| {
                    if ui.selectable_label(scene.label.is_empty(), tr("none")).clicked() {
                        acts.push(BoardAct::SetLabel(ci, si, String::new()));
                    }
                    for (name, _) in LABELS {
                        if ui.selectable_label(scene.label == name, tr(name)).clicked() {
                            acts.push(BoardAct::SetLabel(ci, si, name.to_string()));
                        }
                    }
                });
                ui.label(RichText::new(thousands(scene.words as i64)).color(theme::text_faint()));
                ui.end_row();
            }
        }
    });
    if book.chapters.is_empty() {
        ui.label(RichText::new(tr("No chapters yet.")).color(theme::text_faint()));
    }
}
