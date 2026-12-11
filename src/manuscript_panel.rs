//! The Manuscript panel: the chapters in order, each opening to its scenes, with their words; the goals and
//! today's progress; the characters and places beside them. It draws and says what was asked for (`Act`); the app's
//! side (`manuscript_host.rs`) does it.

use crate::i18n::{tf, tr};
use crate::manuscript::{self, Goals, NoteKind, Status, thousands};
use crate::manuscript_book::Book;
use crate::theme;
use eframe::egui::{self, Color32, RichText, Sense, Ui, pos2, vec2};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// What the panel asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    OpenChapter(usize),
    /// A chapter and a scene of it.
    GoToScene(usize, usize),
    AddChapter(String),
    RenameChapter(usize, String),
    RemoveChapter(usize),
    /// A chapter dragged to a place in the order: its number, and the slot (the number of the one it goes before).
    MoveChapter(usize, usize),
    Adopt(String),
    AdoptAll,
    OpenNote(PathBuf),
    NewNote(NoteKind, String),
    SetGoals(Goals),
    Board(crate::manuscript_board::Mode),
    /// Open the Compile box.
    Compile,
    /// The panel has no manuscript: make one.
    NewManuscript,
}

/// A chapter being dragged, by its number.
struct Dragged(usize);

#[derive(Default)]
pub struct PanelState {
    expanded: HashSet<String>,
    rename: Option<(usize, String)>,
    adding: Option<String>,
    new_note: Option<(NoteKind, String)>,
    goals_open: bool,
    draft: String,
    deadline: String,
    daily: String,
    /// The manuscript the goal boxes were filled from.
    goals_for: Option<PathBuf>,
    asked_focus: bool,
}

fn bar(ui: &mut Ui, done: usize, goal: usize, text: String) {
    let fraction = if goal == 0 { 0.0 } else { (done as f32 / goal as f32).min(1.0) };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    let back = ui.visuals().extreme_bg_color;
    ui.painter().rect_filled(rect, 3.0, back);
    let mut filled = rect;
    filled.set_width(rect.width() * fraction);
    let colour = if done >= goal && goal > 0 { Status::Done.rgb() } else { [0, 0, 0] };
    let fill = if colour == [0, 0, 0] { theme::accent().gamma_multiply(0.55) } else { Color32::from_rgb(colour[0], colour[1], colour[2]).gamma_multiply(0.7) };
    ui.painter().rect_filled(filled, 3.0, fill);
    ui.painter().text(pos2(rect.left() + 5.0, rect.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(11.5), theme::text());
}

/// The panel's contents.
pub fn show(ui: &mut Ui, state: &mut PanelState, book: Option<&Book>, active: Option<&Path>, today: &str) -> Vec<Act> {
    let mut acts = Vec::new();
    let Some(book) = book else {
        ui.label(RichText::new(tr("No manuscript open. A manuscript is a folder of Markdown chapters with a manuscript.json: open one with File, Open a folder as a project, or make one.")).color(theme::text_faint()).size(12.5));
        ui.add_space(4.0);
        if ui.button(tr("New manuscript\u{2026}")).clicked() {
            acts.push(Act::NewManuscript);
        }
        return acts;
    };
    if state.goals_for.as_deref() != Some(book.root()) {
        state.goals_for = Some(book.root().to_path_buf());
        fill_goals(state, &book.ms.goals);
        state.expanded.clear();
    }
    ui.label(RichText::new(&book.ms.title).strong().size(14.0));
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Corkboard")).on_hover_text(tr("The scenes as index cards: drag one to move its text")).clicked() {
            acts.push(Act::Board(crate::manuscript_board::Mode::Corkboard));
        }
        if ui.button(tr("Outline")).on_hover_text(tr("The scenes as a table, with their synopses to edit")).clicked() {
            acts.push(Act::Board(crate::manuscript_board::Mode::Outline));
        }
        if ui.button(tr("Compile\u{2026}")).on_hover_text(tr("Put the chapters together as a DOCX, EPUB or PDF, in standard manuscript format or as a book")).clicked() {
            acts.push(Act::Compile);
        }
    });
    ui.add_space(4.0);
    progress(ui, state, book, today, &mut acts);
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("manuscript-scroll").auto_shrink([false, false]).show(ui, |ui| {
        chapters(ui, state, book, active, &mut acts);
        unlisted(ui, book, &mut acts);
        notes(ui, state, book, NoteKind::Character, &mut acts);
        notes(ui, state, book, NoteKind::Place, &mut acts);
    });
    acts
}

fn fill_goals(state: &mut PanelState, goals: &Goals) {
    state.draft = goals.draft.map(|n| n.to_string()).unwrap_or_default();
    state.deadline = goals.deadline.clone().unwrap_or_default();
    state.daily = goals.daily.map(|n| n.to_string()).unwrap_or_default();
}

fn progress(ui: &mut Ui, state: &mut PanelState, book: &Book, today: &str, acts: &mut Vec<Act>) {
    let goals = &book.ms.goals;
    match goals.daily {
        Some(goal) => bar(ui, book.written, goal, tf!("{} of {} today", thousands(book.written as i64), thousands(goal as i64))),
        None => {
            ui.label(RichText::new(tf!("{} words written today", thousands(book.written as i64))).size(12.5));
        }
    }
    match goals.draft {
        Some(goal) => bar(ui, book.total, goal, tf!("{} of {} words", thousands(book.total as i64), thousands(goal as i64))),
        None => {
            ui.label(RichText::new(tf!("{} words", thousands(book.total as i64))).size(12.5));
        }
    }
    if let Some(need) = book.ms.needed_per_day(book.total, today) {
        ui.label(RichText::new(tf!("{} words a day to finish by {}", thousands(need as i64), goals.deadline.clone().unwrap_or_default())).size(11.5).color(theme::text_faint()));
    }
    ui.horizontal(|ui| {
        if ui.small_button(if state.goals_open { tr("Hide goals") } else { tr("Goals\u{2026}") }).clicked() {
            state.goals_open = !state.goals_open;
            if state.goals_open {
                fill_goals(state, goals);
            }
        }
    });
    if !state.goals_open {
        return;
    }
    egui::Grid::new("manuscript-goals").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label(tr("Draft, in words"));
        ui.add(egui::TextEdit::singleline(&mut state.draft).desired_width(90.0));
        ui.end_row();
        ui.label(tr("Due on"));
        ui.add(egui::TextEdit::singleline(&mut state.deadline).hint_text("2027-03-01").desired_width(90.0));
        ui.end_row();
        ui.label(tr("Words a day"));
        ui.add(egui::TextEdit::singleline(&mut state.daily).desired_width(90.0));
        ui.end_row();
    });
    let date_ok = state.deadline.trim().is_empty() || manuscript::parse_date(&state.deadline).is_some();
    if !date_ok {
        ui.colored_label(theme::change_unsaved(), tr("Write the date as year-month-day, 2027-03-01."));
    }
    let number = |text: &str| text.trim().replace([',', ' '], "").parse::<usize>().ok().filter(|n| *n > 0);
    if ui.add_enabled(date_ok, egui::Button::new(tr("Set goals"))).clicked() {
        let deadline = Some(state.deadline.trim().to_string()).filter(|d| !d.is_empty());
        acts.push(Act::SetGoals(Goals { draft: number(&state.draft), deadline, daily: number(&state.daily) }));
        state.goals_open = false;
    }
    history(ui, book);
}

/// The last days, newest first, each with a bar of its words against the best of them.
fn history(ui: &mut Ui, book: &Book) {
    let days: Vec<&manuscript::Day> = book.ms.days.iter().rev().collect();
    if days.is_empty() {
        return;
    }
    let most = days.iter().map(|d| d.written.max(0)).max().unwrap_or(1).max(1);
    ui.add_space(4.0);
    ui.label(RichText::new(tr("Days")).strong().size(12.0));
    egui::Grid::new("manuscript-days").num_columns(2).spacing([8.0, 2.0]).show(ui, |ui| {
        for day in days {
            ui.label(RichText::new(&day.date).size(11.5).color(theme::text_faint()));
            let written = day.written.max(0);
            let goal_met = book.ms.goals.daily.is_some_and(|g| written as usize >= g);
            let (rect, response) = ui.allocate_exact_size(vec2(120.0, 13.0), Sense::hover());
            let mut filled = rect;
            filled.set_width(rect.width() * written as f32 / most as f32);
            let colour = if goal_met { let c = Status::Done.rgb(); Color32::from_rgb(c[0], c[1], c[2]) } else { theme::accent() };
            ui.painter().rect_filled(filled, 2.0, colour.gamma_multiply(0.6));
            ui.painter().text(pos2(rect.left() + 3.0, rect.center().y), egui::Align2::LEFT_CENTER, thousands(written), egui::FontId::proportional(10.5), theme::text());
            response.on_hover_text(tf!("{} words written, from {}", thousands(written), thousands(day.start)));
            ui.end_row();
        }
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).strong().size(12.5).color(theme::text_dim()));
}

fn chapters(ui: &mut Ui, state: &mut PanelState, book: &Book, active: Option<&Path>, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Chapters")).strong().size(12.5).color(theme::text_dim()));
        if ui.small_button("+").on_hover_text(tr("A new chapter at the end")).clicked() {
            state.adding = Some(String::new());
            state.asked_focus = false;
        }
    });
    if let Some(title) = &mut state.adding {
        let edit = ui.add(egui::TextEdit::singleline(title).hint_text(tr("Chapter title")).desired_width(f32::INFINITY));
        if !state.asked_focus {
            edit.request_focus();
            state.asked_focus = true;
        }
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            acts.push(Act::AddChapter(std::mem::take(title)));
            state.adding = None;
        } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.adding = None;
        }
    }
    let active_chapter = active.and_then(|p| book.ms.chapter_index(p));
    let count = book.chapters.len();
    for (index, chapter) in book.chapters.iter().enumerate() {
        if let Some((at, text)) = &mut state.rename
            && *at == index
        {
            let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
            if !state.asked_focus {
                edit.request_focus();
                state.asked_focus = true;
            }
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !text.trim().is_empty() {
                acts.push(Act::RenameChapter(index, std::mem::take(text)));
                state.rename = None;
            } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                state.rename = None;
            }
            continue;
        }
        let open = state.expanded.contains(&chapter.rel) || (active_chapter == Some(index) && !state.expanded.contains(&format!("-{}", chapter.rel)));
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::click_and_drag());
        // Dragged over another chapter: the gap it would drop into.
        response.dnd_set_drag_payload(Dragged(index));
        if let Some(from) = response.dnd_hover_payload::<Dragged>().map(|d| d.0) {
            let below = ui.input(|i| i.pointer.interact_pos()).is_some_and(|at| at.y > rect.center().y);
            let slot = if below { index + 1 } else { index };
            let y = if below { rect.max.y } else { rect.min.y };
            ui.painter().line_segment([pos2(rect.min.x + 2.0, y), pos2(rect.max.x - 2.0, y)], egui::Stroke::new(2.0, theme::accent()));
            if response.dnd_release_payload::<Dragged>().is_some() {
                acts.push(Act::MoveChapter(from, slot));
            }
        }
        if active_chapter == Some(index) {
            ui.painter().rect_filled(rect, 2.0, ui.visuals().selection.bg_fill.gamma_multiply(0.6));
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let arrow = if open { "\u{25BE}" } else { "\u{25B8}" };
        let font = egui::FontId::proportional(12.5);
        let colour = if chapter.missing { theme::change_unsaved() } else { theme::text() };
        ui.painter().text(pos2(rect.left() + 3.0, rect.center().y), egui::Align2::LEFT_CENTER, arrow, font.clone(), theme::text_faint());
        let words = if chapter.missing { tr("missing").to_string() } else { thousands(chapter.parsed.words as i64) };
        let words_galley = ui.painter().layout_no_wrap(words, egui::FontId::proportional(11.5), theme::text_faint());
        let words_width = words_galley.size().x;
        ui.painter().galley(pos2(rect.right() - words_width - 4.0, rect.center().y - words_galley.size().y / 2.0), words_galley, theme::text_faint());
        let title_rect = egui::Rect::from_min_max(pos2(rect.left() + 16.0, rect.top()), pos2(rect.right() - words_width - 10.0, rect.bottom()));
        let title = format!("{}. {}", index + 1, chapter.title());
        ui.painter().with_clip_rect(title_rect).text(pos2(title_rect.left(), rect.center().y), egui::Align2::LEFT_CENTER, title, font, colour);
        // The arrow folds; the rest opens the chapter.
        let on_arrow = response.interact_pointer_pos().is_some_and(|at| at.x < rect.left() + 16.0);
        if response.clicked() {
            if on_arrow {
                if open {
                    state.expanded.remove(&chapter.rel);
                    state.expanded.insert(format!("-{}", chapter.rel));
                } else {
                    state.expanded.remove(&format!("-{}", chapter.rel));
                    state.expanded.insert(chapter.rel.clone());
                }
            } else {
                acts.push(Act::OpenChapter(index));
                state.expanded.remove(&format!("-{}", chapter.rel));
                state.expanded.insert(chapter.rel.clone());
            }
        }
        let response = response.on_hover_text(chapter.rel.clone());
        crate::fit::context_menu(&response, |ui| {
            if ui.button(tr("Open")).clicked() {
                acts.push(Act::OpenChapter(index));
                ui.close();
            }
            if ui.button(tr("Rename\u{2026}")).clicked() {
                state.rename = Some((index, chapter.title()));
                state.asked_focus = false;
                ui.close();
            }
            if ui.add_enabled(index > 0, egui::Button::new(tr("Move up"))).clicked() {
                acts.push(Act::MoveChapter(index, index - 1));
                ui.close();
            }
            if ui.add_enabled(index + 1 < count, egui::Button::new(tr("Move down"))).clicked() {
                acts.push(Act::MoveChapter(index, index + 2));
                ui.close();
            }
            ui.separator();
            if ui.button(crate::trash::MOVE_TO_BIN).clicked() {
                acts.push(Act::RemoveChapter(index));
                ui.close();
            }
        });
        if open {
            for (s, scene) in chapter.parsed.scenes.iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_height - 2.0), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                let [r, g, b] = scene.status.rgb();
                ui.painter().circle_filled(pos2(rect.left() + 20.0, rect.center().y), 3.5, Color32::from_rgb(r, g, b));
                if let Some([r, g, b]) = manuscript::label_rgb(&scene.label) {
                    ui.painter().rect_filled(egui::Rect::from_min_size(rect.min + vec2(28.0, 3.0), vec2(3.0, rect.height() - 6.0)), 1.0, Color32::from_rgb(r, g, b));
                }
                let words = thousands(scene.words as i64);
                let galley = ui.painter().layout_no_wrap(words, egui::FontId::proportional(11.0), theme::text_faint());
                let words_width = galley.size().x;
                ui.painter().galley(pos2(rect.right() - words_width - 4.0, rect.center().y - galley.size().y / 2.0), galley, theme::text_faint());
                let name = if scene.title.is_empty() { tf!("Scene {}", s + 1) } else { scene.title.clone() };
                let clip = egui::Rect::from_min_max(pos2(rect.left() + 34.0, rect.top()), pos2(rect.right() - words_width - 10.0, rect.bottom()));
                ui.painter().with_clip_rect(clip).text(pos2(clip.left(), rect.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.0), theme::text_dim());
                let response = if scene.synopsis.is_empty() { response } else { response.on_hover_text(scene.synopsis.clone()) };
                if response.clicked() {
                    acts.push(Act::GoToScene(index, s));
                }
            }
        }
    }
    if book.chapters.is_empty() {
        ui.label(RichText::new(tr("No chapters yet. The + makes one.")).color(theme::text_faint()).size(12.0));
    }
}

fn unlisted(ui: &mut Ui, book: &Book, acts: &mut Vec<Act>) {
    if book.unlisted.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Not in the order")).strong().size(12.5).color(theme::text_dim()));
        if ui.small_button(tr("Add all")).clicked() {
            acts.push(Act::AdoptAll);
        }
    });
    for rel in &book.unlisted {
        ui.horizontal(|ui| {
            if ui.small_button("+").on_hover_text(tr("Add to the end of the chapters")).clicked() {
                acts.push(Act::Adopt(rel.clone()));
            }
            let link = ui.add(egui::Label::new(RichText::new(rel).size(12.0).color(theme::text_dim())).truncate().sense(Sense::click()));
            if link.clicked() {
                acts.push(Act::OpenNote(book.ms.chapter_path(rel)));
            }
        });
    }
}

fn notes(ui: &mut Ui, state: &mut PanelState, book: &Book, kind: NoteKind, acts: &mut Vec<Act>) {
    let (title, list, new_label) = match kind {
        NoteKind::Character => (tr("Characters"), &book.characters, tr("New character\u{2026}")),
        NoteKind::Place => (tr("Places"), &book.places, tr("New place\u{2026}")),
    };
    heading(ui, title);
    for note in list {
        let link = ui.add(egui::Label::new(RichText::new(&note.name).size(12.5)).truncate().sense(Sense::click()));
        if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            acts.push(Act::OpenNote(note.path.clone()));
        }
    }
    if let Some((k, name)) = &mut state.new_note
        && *k == kind
    {
        let edit = ui.add(egui::TextEdit::singleline(name).hint_text(tr("Name")).desired_width(f32::INFINITY));
        if !state.asked_focus {
            edit.request_focus();
            state.asked_focus = true;
        }
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.trim().is_empty() {
            acts.push(Act::NewNote(kind, std::mem::take(name)));
            state.new_note = None;
        } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.new_note = None;
        }
    } else if ui.small_button(new_label).clicked() {
        state.new_note = Some((kind, String::new()));
        state.asked_focus = false;
    }
}

/// For a picture: the panel with the first chapter's scenes open.
impl PanelState {
    pub fn expand(&mut self, rel: &str) {
        self.expanded.remove(&format!("-{rel}"));
        self.expanded.insert(rel.to_string());
    }

    pub fn show_goals(&mut self) {
        self.goals_open = true;
    }
}
