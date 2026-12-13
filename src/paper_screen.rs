//! What the Paper tab looks like: the pages' thumbnails on the left, the page (or the review of what was read, or
//! the issue's contents) in the middle, and the boxes on the right. The state and the work are `paper_tab`.

use crate::catalogue::FileKind;
use crate::i18n::{tf, tr};
use crate::paper_ai;
use crate::paper_read::{DOUBT, Machine};
use crate::paper_tab::{Act, CORRECTED, Drag, FIXED, PaperTab, READ, Reader, View, best_tape, settled};
use crate::theme;
use eframe::egui::{self, Align, Color32, Context, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

const THUMBS: f32 = 150.0;
const SIDE: f32 = 310.0;
const HANDLE: f32 = 9.0;

fn doubt_tint() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 190, 0, 90)
}

fn settled_tint() -> Color32 {
    Color32::from_rgba_unmultiplied(80, 190, 90, 60)
}

/// A character the check of the machine's BASIC put right.
fn corrected_tint() -> Color32 {
    Color32::from_rgba_unmultiplied(70, 140, 255, 70)
}

fn box_colour(selected: bool) -> Color32 {
    if selected { theme::accent() } else { Color32::from_rgb(230, 140, 40) }
}

/// Draws the tab; says what the window should do.
pub fn show(ui: &mut Ui, tab: &mut PaperTab, input_on: bool) -> Vec<Act> {
    let ctx = ui.ctx().clone();
    tab.poll(&ctx);
    tab.want(tab.page);
    let mut acts = Vec::new();
    if input_on && tab.view == View::Review {
        let (next, back) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::F8), i.consume_key(egui::Modifiers::SHIFT, Key::F8)));
        if next {
            go_to_doubt(tab, true);
        } else if back {
            go_to_doubt(tab, false);
        }
    }
    // Delete (or Backspace) takes the selected box away, when nothing is being typed into.
    if input_on && tab.view == View::Page && tab.selected.is_some() && ctx.memory(|m| m.focused().is_none()) {
        let gone = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Delete) || i.consume_key(egui::Modifiers::NONE, Key::Backspace));
        if let Some(i) = tab.selected.filter(|_| gone) {
            tab.remove_box(i);
        }
    }
    toolbar(ui, tab, &ctx, &mut acts);
    banners(ui, tab, &ctx);
    let rest = ui.available_rect_before_wrap();
    ui.allocate_rect(rest, Sense::hover());
    let left = Rect::from_min_size(rest.min, vec2(THUMBS, rest.height()));
    let right = Rect::from_min_max(pos2((rest.max.x - SIDE).max(left.max.x + 200.0), rest.min.y), rest.max);
    let centre = Rect::from_min_max(pos2(left.max.x + 6.0, rest.min.y), pos2(right.min.x - 6.0, rest.max.y));
    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| thumbnails(ui, tab));
    ui.scope_builder(UiBuilder::new().max_rect(centre), |ui| {
        ui.set_clip_rect(centre.intersect(ui.clip_rect()));
        match tab.view {
            View::Page => page_view(ui, tab, &ctx, centre),
            View::Review => review_view(ui, tab, &ctx),
            View::Contents => contents_view(ui, tab, &ctx),
        }
    });
    ui.scope_builder(UiBuilder::new().max_rect(right), |ui| side(ui, tab, &ctx, &mut acts));
    if let Some(path) = tab.pending_open.take() {
        acts.push(Act::Open(path));
    }
    acts
}

fn machine_label(machine: Machine) -> String {
    match machine {
        Machine::Spectrum => tr("ZX Spectrum").to_string(),
        Machine::C64 => tr("Commodore 64").to_string(),
    }
}

fn toolbar(ui: &mut Ui, tab: &mut PaperTab, ctx: &Context, acts: &mut Vec<Act>) {
    ui.horizontal_wrapped(|ui| {
        for (view, label) in [(View::Page, tr("Pages")), (View::Review, tr("Review")), (View::Contents, tr("Contents"))] {
            ui.selectable_value(&mut tab.view, view, label);
        }
        ui.separator();
        ui.label(tr("Machine:"));
        let mut machine = tab.machine();
        egui::ComboBox::from_id_salt("paper-machine").selected_text(machine_label(machine)).show_ui(ui, |ui| {
            for m in Machine::ALL {
                ui.selectable_value(&mut machine, m, machine_label(m));
            }
        });
        if machine != tab.machine() {
            tab.saved.set_machine(machine);
            tab.changed();
        }
        ui.label(tr("Read with:"));
        let name = |r: Reader| match r {
            Reader::Ours => tr("Limoniter"),
            Reader::Assistant => tr("The assistant"),
            Reader::Both => tr("Both"),
        };
        egui::ComboBox::from_id_salt("paper-reader").selected_text(name(tab.reader)).show_ui(ui, |ui| {
            for r in [Reader::Ours, Reader::Assistant, Reader::Both] {
                ui.selectable_value(&mut tab.reader, r, name(r));
            }
        });
        ui.separator();
        let unread: Vec<usize> = (0..tab.saved.boxes.len()).filter(|&i| !tab.saved.boxes[i].is_read()).collect();
        if ui.add_enabled(!unread.is_empty(), egui::Button::new(tr("Read"))).on_hover_text(tr("Read every box that hasn't been read yet")).clicked() {
            start_reading(tab, unread, ctx);
            tab.view = View::Review;
        }
        let any_read = tab.saved.boxes.iter().any(|b| b.is_read());
        if ui.add_enabled(any_read, egui::Button::new(tr("Make the program"))).on_hover_text(tr("Join the rows into program lines, check them, and open the listing in a tab, ready for F9")).clicked() {
            acts.push(Act::MakeProgram);
        }
        if ui.add_enabled(any_read, egui::Button::new(tr("Save as .tap"))).clicked() {
            acts.push(Act::SaveTape);
        }
    });
    ui.add_space(2.0);
}

/// Starts reading some boxes the way the person chose; the assistant is asked about first.
pub fn start_reading(tab: &mut PaperTab, which: Vec<usize>, ctx: &Context) {
    if which.is_empty() {
        return;
    }
    match tab.reader {
        Reader::Ours => tab.read_boxes(&which, ctx),
        reader => {
            if tab.assistant_ready().is_none() {
                return;
            }
            if tab.saved.assistant_ok {
                read_through_assistant(tab, reader, &which, ctx);
            } else {
                tab.agree_ai = Some((reader, which));
            }
        }
    }
}

fn read_through_assistant(tab: &mut PaperTab, reader: Reader, which: &[usize], ctx: &Context) {
    for &i in which {
        tab.read_with_assistant(i, reader == Reader::Both, ctx);
    }
}

/// The notice, and the question put before the assistant is first used.
fn banners(ui: &mut Ui, tab: &mut PaperTab, ctx: &Context) {
    if !tab.notice.is_empty() {
        let mut clear = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tab.notice.clone()).color(theme::problem_mark()));
            if ui.small_button(tr("OK")).clicked() {
                clear = true;
            }
        });
        if clear {
            tab.notice.clear();
        }
    }
    if let Some((reader, which)) = tab.agree_ai.clone() {
        let tool = tab.ai.tool.unwrap_or(paper_ai::Tool::Claude);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(paper_ai::subscription_note(tool));
            ui.label(paper_ai::estimate(which.len(), which.len() * 45));
            ui.horizontal(|ui| {
                if ui.button(tr("Go ahead")).clicked() {
                    tab.saved.assistant_ok = true;
                    tab.changed();
                    tab.agree_ai = None;
                    read_through_assistant(tab, reader, &which, ctx);
                }
                if ui.button(tr("Cancel")).clicked() {
                    tab.agree_ai = None;
                }
            });
        });
    }
    if tab.view == View::Contents && tab.contents.asking_index {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(paper_ai::subscription_note(tab.ai.tool.unwrap_or(paper_ai::Tool::Claude)));
            ui.label(tab.index_estimate());
            ui.horizontal(|ui| {
                if ui.button(tr("Index with the assistant")).clicked() {
                    tab.saved.assistant_ok = true;
                    tab.index_with_assistant(ctx);
                }
                if ui.button(tr("Index without it")).on_hover_text(tr("List the blocks by page, unnamed")).clicked() {
                    tab.contents.asking_index = false;
                }
                if ui.button(tr("Cancel")).clicked() {
                    tab.contents.asking_index = false;
                }
            });
        });
    }
}

fn texture_of(tab: &mut PaperTab, page: usize, ctx: &Context) -> Option<egui::TextureHandle> {
    if let Some(t) = tab.textures.get(&page) {
        return Some(t.clone());
    }
    let raster = tab.raster(page)?;
    let image = egui::ColorImage::from_rgb([raster.width as usize, raster.height as usize], &raster.rgb);
    let texture = ctx.load_texture(format!("paper-page-{page}"), image, egui::TextureOptions::LINEAR);
    tab.textures.insert(page, texture.clone());
    Some(texture)
}

/// The page alone, to read beside another tab (a tape opened from the contents): fitted to the width, scrolling.
pub fn beside(ui: &mut Ui, tab: &mut PaperTab) {
    let ctx = ui.ctx().clone();
    tab.poll(&ctx);
    let page = tab.page;
    tab.want(page);
    ui.label(RichText::new(tf!("{} · page {}", tab.name, page + 1)).color(theme::text_faint()));
    let Some(texture) = texture_of(tab, page, &ctx) else {
        ui.centered_and_justified(|ui| ui.label(tr("Drawing the page…")));
        return;
    };
    egui::ScrollArea::both().id_salt("paper-beside").auto_shrink(false).show(ui, |ui| {
        let size = texture.size_vec2();
        let width = (ui.available_width() - 8.0).max(100.0);
        ui.image(egui::load::SizedTexture::new(texture.id(), vec2(width, width * size.y / size.x.max(1.0))));
    });
}

fn thumbnails(ui: &mut Ui, tab: &mut PaperTab) {
    egui::ScrollArea::vertical().id_salt("paper-thumbs").auto_shrink(false).show(ui, |ui| {
        let mut chosen = None;
        for page in 0..tab.pages {
            let blocks = tab.saved.prescan.get(page).and_then(|b| b.as_ref()).map_or(0, |b| b.len());
            let (size, id) = match tab.thumbs.get(&page) {
                Some(t) => {
                    let s = t.size_vec2();
                    (vec2(THUMBS - 24.0, (THUMBS - 24.0) * s.y / s.x.max(1.0)), Some(t.id()))
                }
                None => (vec2(THUMBS - 24.0, (THUMBS - 24.0) * 1.4), None),
            };
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            if let Some(id) = id {
                ui.painter().image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            } else {
                ui.painter().rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
            }
            let current = page == tab.page;
            ui.painter().rect_stroke(rect, 0.0, Stroke::new(if current { 2.5 } else { 1.0 }, if current { theme::accent() } else { theme::text_faint() }), egui::StrokeKind::Outside);
            let mut label = format!("{}", page + 1);
            if blocks > 0 {
                label.push_str(&format!("  \u{25A4}{blocks}"));
            }
            ui.painter().text(rect.left_bottom() + vec2(3.0, -3.0), egui::Align2::LEFT_BOTTOM, label, FontId::proportional(12.0), Color32::BLACK);
            if response.clicked() {
                chosen = Some(page);
            }
            ui.add_space(4.0);
        }
        if let Some(page) = chosen {
            tab.goto(page);
            tab.pan = egui::Vec2::ZERO;
        }
    });
}

// ---------- The page ----------

fn page_view(ui: &mut Ui, tab: &mut PaperTab, ctx: &Context, centre: Rect) {
    ui.horizontal_wrapped(|ui| {
        if ui.small_button("\u{25C0}").clicked() && tab.page > 0 {
            tab.goto(tab.page - 1);
        }
        ui.label(tf!("Page {} of {}", tab.page + 1, tab.pages));
        if ui.small_button("\u{25B6}").clicked() && tab.page + 1 < tab.pages {
            tab.goto(tab.page + 1);
        }
        ui.separator();
        if ui.small_button(tr("Fit width")).clicked() {
            tab.zoom = 1.0;
            tab.pan = egui::Vec2::ZERO;
        }
        if ui.small_button("\u{2212}").clicked() {
            tab.zoom = (tab.zoom / 1.25).max(0.2);
        }
        if ui.small_button("+").clicked() {
            tab.zoom = (tab.zoom * 1.25).min(12.0);
        }
        ui.checkbox(&mut tab.show_blocks, tr("Show listing-shaped blocks")).on_hover_text(tr("Double-click one to draw a box round it"));
        ui.label(RichText::new(tr("Drag to draw a box. Ctrl+wheel zooms; the wheel or the middle button moves the page.")).color(theme::text_faint()));
    });
    // What's left of the middle below the toolbar (a row that wouldn't wrap must not widen it).
    let avail = Rect::from_min_max(pos2(centre.left(), ui.cursor().top()), centre.max);
    let response = ui.allocate_rect(avail, Sense::click_and_drag());
    ui.painter().rect_filled(avail, 0.0, ui.visuals().extreme_bg_color);
    let page = tab.page;
    let Some(raster) = tab.raster(page) else {
        ui.painter().text(avail.center(), egui::Align2::CENTER_CENTER, tr("Drawing the page…"), FontId::proportional(16.0), theme::text_faint());
        return;
    };
    let Some(texture) = texture_of(tab, page, ctx) else {
        return;
    };
    if !raster.scanned {
        ui.painter().text(avail.center_top() + vec2(0.0, 30.0), egui::Align2::CENTER_CENTER, tr("This page isn't a scan: there's no picture on it to read."), FontId::proportional(14.0), theme::problem_mark());
    }
    let (w, h) = (raster.width as f32, raster.height as f32);
    let fit = (avail.width() - 8.0).max(50.0) / w;
    let scale = fit * tab.zoom;
    let origin = avail.min + vec2(4.0, 4.0) + tab.pan;
    // Zoom about the pointer, or move the page.
    if response.hovered() {
        let (zoom, scroll, pointer) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
        if (zoom - 1.0).abs() > 1e-4 {
            if let Some(pointer) = pointer {
                let anchor = (pointer - origin) / scale;
                tab.zoom = (tab.zoom * zoom).clamp(0.2, 12.0);
                tab.pan = pointer - anchor * (fit * tab.zoom) - avail.min - vec2(4.0, 4.0);
            }
        } else if scroll != egui::Vec2::ZERO {
            tab.pan += scroll;
        }
    }
    let to_screen = |f: [f32; 2]| pos2(origin.x + f[0] * w * scale, origin.y + f[1] * h * scale);
    let from_screen = |p: Pos2| [((p.x - origin.x) / (w * scale)).clamp(0.0, 1.0), ((p.y - origin.y) / (h * scale)).clamp(0.0, 1.0)];
    let page_rect = Rect::from_min_size(origin, vec2(w * scale, h * scale));
    let painter = ui.painter().with_clip_rect(avail);
    painter.image(texture.id(), page_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    // The prescan's blocks.
    if tab.show_blocks && let Some(Some(blocks)) = tab.saved.prescan.get(page) {
        for block in blocks {
            let r = Rect::from_two_pos(to_screen([block.rect[0], block.rect[1]]), to_screen([block.rect[2], block.rect[3]]));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(60, 140, 220, 120)), egui::StrokeKind::Outside);
        }
    }
    // The boxes.
    let here: Vec<usize> = (0..tab.saved.boxes.len()).filter(|&i| tab.saved.boxes[i].page == page).collect();
    for &i in &here {
        let b = &tab.saved.boxes[i];
        let selected = tab.selected == Some(i);
        let r = Rect::from_two_pos(to_screen([b.rect[0], b.rect[1]]), to_screen([b.rect[2], b.rect[3]]));
        let colour = box_colour(selected);
        painter.rect_filled(r, 0.0, colour.gamma_multiply(0.10));
        painter.rect_stroke(r, 0.0, Stroke::new(if selected { 2.5 } else { 1.5 }, colour), egui::StrokeKind::Inside);
        painter.text(r.left_top() + vec2(3.0, 1.0), egui::Align2::LEFT_TOP, format!("{}", i + 1), FontId::proportional(15.0), colour);
        if selected {
            for corner in corners(r) {
                painter.rect_filled(Rect::from_center_size(corner, vec2(HANDLE, HANDLE)), 1.0, colour);
            }
            for row in &b.rows {
                let y = to_screen([0.0, row.rect[1]]).y;
                painter.line_segment([pos2(r.left(), y), pos2(r.left() + 6.0, y)], Stroke::new(1.0, colour));
            }
        }
    }
    // Dragging.
    let pointer = response.interact_pointer_pos();
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(p) = pointer
    {
        tab.drag = Some(grab(tab, &here, p, &to_screen, &from_screen));
    } else if response.drag_started_by(egui::PointerButton::Middle) || response.drag_started_by(egui::PointerButton::Secondary) {
        tab.drag = Some(Drag::Pan);
    }
    if response.dragged()
        && let (Some(drag), Some(p)) = (tab.drag, pointer.or(ctx.input(|i| i.pointer.hover_pos())))
    {
        match drag {
            Drag::Pan => tab.pan += response.drag_delta(),
            Drag::New { from } => {
                let (a, b) = (from_screen(from), from_screen(p));
                painter.rect_stroke(Rect::from_two_pos(to_screen(a), to_screen(b)), 0.0, Stroke::new(2.0, theme::accent()), egui::StrokeKind::Inside);
            }
            Drag::Move { index, grab } => {
                let f = from_screen(p);
                if let Some(b) = tab.saved.boxes.get_mut(index) {
                    let (bw, bh) = (b.rect[2] - b.rect[0], b.rect[3] - b.rect[1]);
                    let (x, y) = ((f[0] - grab[0]).clamp(0.0, 1.0 - bw), (f[1] - grab[1]).clamp(0.0, 1.0 - bh));
                    b.rect = [x, y, x + bw, y + bh];
                }
                tab.changed();
            }
            Drag::Size { index, corner } => {
                let f = from_screen(p);
                if let Some(b) = tab.saved.boxes.get_mut(index) {
                    b.rect[if corner[0] { 0 } else { 2 }] = f[0];
                    b.rect[if corner[1] { 1 } else { 3 }] = f[1];
                }
                tab.changed();
            }
        }
    }
    if response.drag_stopped()
        && let Some(drag) = tab.drag.take()
    {
        match drag {
            Drag::New { from } => {
                if let Some(p) = pointer.or(ctx.input(|i| i.pointer.hover_pos())) {
                    let (a, b) = (from_screen(from), from_screen(p));
                    if (a[0] - b[0]).abs() * w * scale > 12.0 && (a[1] - b[1]).abs() * h * scale > 12.0 {
                        let index = tab.add_box(page, [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]);
                        tab.selected = Some(index);
                    }
                }
            }
            Drag::Size { index, .. } => {
                // A box dragged inside out is the right way round again.
                if let Some(b) = tab.saved.boxes.get_mut(index) {
                    b.rect = [b.rect[0].min(b.rect[2]), b.rect[1].min(b.rect[3]), b.rect[0].max(b.rect[2]), b.rect[1].max(b.rect[3])];
                }
            }
            _ => {}
        }
    }
    // A double-click in a listing-shaped block draws a box round it.
    if response.double_clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        let f = from_screen(p);
        let found = tab.saved.prescan.get(page).and_then(|b| b.as_ref()).and_then(|blocks| blocks.iter().find(|b| f[0] >= b.rect[0] && f[0] <= b.rect[2] && f[1] >= b.rect[1] && f[1] <= b.rect[3]).map(|b| b.rect));
        if let Some(rect) = found {
            let index = tab.add_box(page, rect);
            tab.selected = Some(index);
        }
    }
}

fn corners(r: Rect) -> [Pos2; 4] {
    [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()]
}

/// What a press at a point grabs: a corner of the selected box, a box, or nothing (a new box starts).
fn grab(tab: &mut PaperTab, here: &[usize], p: Pos2, to_screen: &dyn Fn([f32; 2]) -> Pos2, from_screen: &dyn Fn(Pos2) -> [f32; 2]) -> Drag {
    if let Some(index) = tab.selected.filter(|i| here.contains(i)) {
        let b = &tab.saved.boxes[index];
        let r = Rect::from_two_pos(to_screen([b.rect[0], b.rect[1]]), to_screen([b.rect[2], b.rect[3]]));
        for (k, corner) in corners(r).into_iter().enumerate() {
            if corner.distance(p) <= HANDLE * 1.2 {
                return Drag::Size { index, corner: [k % 2 == 0, k < 2] };
            }
        }
    }
    // The topmost (last drawn) box under the pointer.
    for &i in here.iter().rev() {
        let b = &tab.saved.boxes[i];
        let r = Rect::from_two_pos(to_screen([b.rect[0], b.rect[1]]), to_screen([b.rect[2], b.rect[3]]));
        if r.contains(p) {
            tab.selected = Some(i);
            let f = from_screen(p);
            return Drag::Move { index: i, grab: [f[0] - b.rect[0], f[1] - b.rect[1]] };
        }
    }
    Drag::New { from: p }
}

// ---------- The boxes ----------

fn side(ui: &mut Ui, tab: &mut PaperTab, ctx: &Context, _acts: &mut [Act]) {
    ui.label(RichText::new(tr("Boxes, in the order the program is read")).strong());
    let mut remove = None;
    let mut swap = None;
    let mut chosen = None;
    let count = tab.saved.boxes.len();
    egui::ScrollArea::vertical().id_salt("paper-boxes").max_height((ui.available_height() * 0.5).max(120.0)).show(ui, |ui| {
        for i in 0..count {
            let b = &tab.saved.boxes[i];
            let state = if b.reviewed() {
                tr("checked")
            } else if tab.reading.contains(&i) || tab.ai_runs.iter().any(|r| matches!(r.what, crate::paper_tab::AiWhat::Box { index, .. } if index == i)) {
                tr("reading…")
            } else if b.is_read() {
                tr("read")
            } else {
                tr("not read")
            };
            let title = if b.title.is_empty() { String::new() } else { format!(" · {}", b.title) };
            let label = format!("{} · {}{} · {state}", i + 1, tf!("page {}", b.page + 1), title);
            let id = ui.scope_id().with(("paper-box", i));
            // Only the grip is dragged: a drag source over the whole row took the clicks of its buttons, so × and the
            // arrows did nothing (0.23's first preview).
            let row = ui.horizontal(|ui| {
                ui.dnd_drag_source(id, i, |ui| {
                    ui.label(RichText::new("\u{2630}").color(theme::text_faint()));
                })
                .response
                .on_hover_text(tr("Drag to read this box at another place in the order"));
                if ui.selectable_label(tab.selected == Some(i), label).clicked() {
                    chosen = Some(i);
                }
                if ui.small_button("\u{25B2}").clicked() && i > 0 {
                    swap = Some((i, i - 1));
                }
                if ui.small_button("\u{25BC}").clicked() && i + 1 < count {
                    swap = Some((i, i + 1));
                }
                if ui.small_button("\u{2715}").on_hover_text(tr("Take this box away")).clicked() {
                    remove = Some(i);
                }
            });
            if let Some(dropped) = row.response.dnd_hover_payload::<usize>() {
                let line = row.response.rect;
                ui.painter().hline(line.x_range(), if *dropped < i { line.bottom() } else { line.top() }, Stroke::new(2.0, theme::accent()));
            }
            if let Some(from) = row.response.dnd_release_payload::<usize>() {
                swap = Some((*from, i));
            }
        }
        if count == 0 {
            ui.label(RichText::new(tr("Drag on the page to draw a box round a listing.")).color(theme::text_faint()));
        }
    });
    if let Some(i) = chosen {
        tab.selected = Some(i);
        let page = tab.saved.boxes[i].page;
        if tab.view == View::Page {
            tab.goto(page);
        }
    }
    if let Some((from, to)) = swap {
        tab.move_box(from, to);
    }
    if let Some(i) = remove {
        tab.remove_box(i);
    }
    ui.separator();
    if let Some(i) = tab.selected.filter(|i| *i < tab.saved.boxes.len()) {
        ui.label(RichText::new(tf!("Box {}", i + 1)).strong());
        ui.horizontal(|ui| {
            ui.label(tr("Title:"));
            if ui.add(egui::TextEdit::singleline(&mut tab.saved.boxes[i].title).desired_width(180.0)).changed() {
                tab.changed();
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("Split into columns:"));
            for n in [2usize, 3, 4] {
                if ui.small_button(n.to_string()).clicked() {
                    tab.split_box(i, n);
                }
            }
        });
        let read = tab.saved.boxes[i].is_read();
        ui.horizontal(|ui| {
            let mut button = ui.button(if read { tr("Read again") } else { tr("Read this box") });
            if read {
                button = button.on_hover_text(tr("Reading again replaces what was read, and any corrections"));
            }
            if button.clicked() {
                start_reading(tab, vec![i], ctx);
                tab.view = View::Review;
            }
            if read && ui.button(tr("Review")).clicked() {
                tab.view = View::Review;
                tab.cursor = Some((i, 0));
                tab.focus_row = true;
            }
        });
        let b = &tab.saved.boxes[i];
        if read {
            ui.label(tf!("{} rows, {} characters across, read by {}.", b.rows.len(), b.columns, match b.how.as_str() {
                "ai" => tr("the assistant"),
                "both" => tr("both"),
                _ => tr("Limoniter"),
            }));
        }
    }
    if let Some(said) = &tab.last_learn {
        ui.separator();
        ui.label(RichText::new(said.clone()).color(theme::text_faint()));
    }
    if !tab.saved.learnt.is_empty() {
        let (characters, cells): (usize, u32) = (tab.saved.learnt.iter().filter(|l| l.count >= crate::paper_read::LEARN_AT_LEAST).count(), tab.saved.learnt.iter().map(|l| l.count).sum());
        ui.label(RichText::new(tf!("This PDF's own print: {characters} characters learnt from {cells} cells.")).color(theme::text_faint()));
    }
}

// ---------- The review ----------

/// The rows with something to look at: (box, row), in order, each once.
fn doubtful_rows(tab: &mut PaperTab) -> Vec<(usize, usize)> {
    let mut rows: Vec<(usize, usize)> = tab.doubts().into_iter().map(|d| (d.0, d.1)).collect();
    rows.dedup();
    rows
}

fn go_to_doubt(tab: &mut PaperTab, forward: bool) {
    let rows = doubtful_rows(tab);
    if rows.is_empty() {
        return;
    }
    let here = tab.cursor.unwrap_or((0, 0));
    let next = if forward { rows.iter().find(|r| **r > here).or(rows.first()) } else { rows.iter().rev().find(|r| **r < here).or(rows.last()) };
    tab.cursor = next.copied();
    tab.focus_row = true;
}

fn review_view(ui: &mut Ui, tab: &mut PaperTab, ctx: &Context) {
    let doubts = tab.doubts();
    let rows_with: Vec<(usize, usize)> = {
        let mut r: Vec<(usize, usize)> = doubts.iter().map(|d| (d.0, d.1)).collect();
        r.dedup();
        r
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(tf!("{} doubts in {} rows.", doubts.len(), rows_with.len()));
        if ui.button(tr("Next doubt (F8)")).clicked() {
            go_to_doubt(tab, true);
        }
        if ui.button(tr("Previous (Shift+F8)")).clicked() {
            go_to_doubt(tab, false);
        }
        if ui.button(tr("Accept rows without doubts")).on_hover_text(tr("Mark every row nothing was doubted in as right. Check them first: what you accept is what the reader learns this print from.")).clicked() {
            for (bi, b) in tab.saved.boxes.iter_mut().enumerate() {
                for (ri, row) in b.rows.iter_mut().enumerate() {
                    if !rows_with.contains(&(bi, ri)) {
                        row.accept();
                    }
                }
            }
            tab.changed();
        }
        ui.label(RichText::new(tr("Enter accepts a row as it is; typing over a character marks it right.")).color(theme::text_faint()));
    });
    if tab.saved.boxes.iter().all(|b| !b.is_read()) {
        ui.add_space(20.0);
        ui.label(tr("Nothing has been read yet. Draw boxes round the listing on its pages, then press Read."));
        return;
    }
    let width = ui.available_width();
    let mut learn: Vec<usize> = Vec::new();
    egui::ScrollArea::vertical().id_salt("paper-review").auto_shrink(false).show(ui, |ui| {
        for bi in 0..tab.saved.boxes.len() {
            if !tab.saved.boxes[bi].is_read() {
                continue;
            }
            let page = tab.saved.boxes[bi].page;
            tab.want(page);
            let texture = texture_of(tab, page, ctx);
            let title = tab.saved.boxes[bi].title.clone();
            ui.horizontal(|ui| {
                ui.label(RichText::new(tf!("Box {} · page {}{}", bi + 1, page + 1, if title.is_empty() { String::new() } else { format!(" · {title}") })).strong());
                if tab.saved.boxes[bi].reviewed() && !tab.saved.boxes[bi].learned && tab.saved.boxes[bi].grid.is_some() && ui.small_button(tr("Learn this print from it")).clicked() {
                    learn.push(bi);
                }
            });
            let columns = tab.saved.boxes[bi].columns.max(8);
            let char_w = ((width - 40.0) / columns as f32).clamp(8.0, 14.0);
            for ri in 0..tab.saved.boxes[bi].rows.len() {
                review_row(ui, tab, bi, ri, columns, char_w, texture.as_ref(), &doubts);
            }
            ui.add_space(10.0);
        }
    });
    // A box all settled has its print learnt, and the rest read again with it.
    for (bi, b) in tab.saved.boxes.iter().enumerate() {
        if b.reviewed() && !b.learned && b.grid.is_some() && !learn.contains(&bi) {
            learn.push(bi);
        }
    }
    for bi in learn {
        let _ = tab.relearn(bi, ctx);
        tab.saved.boxes[bi].learned = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn review_row(ui: &mut Ui, tab: &mut PaperTab, bi: usize, ri: usize, columns: usize, char_w: f32, texture: Option<&egui::TextureHandle>, doubts: &[(usize, usize, usize, String)]) {
    let rect = tab.saved.boxes[bi].rows[ri].rect;
    let mine: Vec<&(usize, usize, usize, String)> = doubts.iter().filter(|d| d.0 == bi && d.1 == ri).collect();
    let row_cells = tab.saved.boxes[bi].rows[ri].cells.clone();
    let doubtful = |c: usize| row_cells.get(c).is_some_and(|cell| (cell.3 == READ || cell.3 == CORRECTED) && (cell.1 as f32) / 100.0 < DOUBT);
    // A doubt that isn't an unsure character is about the whole line: it didn't tokenise, or its number is out of order.
    let line_error: Vec<&str> = mine.iter().filter(|d| !doubtful(d.2)).map(|d| d.3.as_str()).collect();
    let all_settled = row_cells.iter().all(|c| settled(c.3));
    let strip_w = char_w * columns as f32;
    if let Some(texture) = texture {
        let (wh, tall) = (rect[2] - rect[0], rect[3] - rect[1]);
        if wh > 0.0 && tall > 0.0 {
            let (page_w, page_h) = tab.saved.boxes[bi].page_px.map_or((1.0, 1.0), |p| (p[0] as f32, p[1] as f32));
            let aspect = (tall * page_h) / (wh * page_w);
            let pad = tall * 0.12;
            let uv = Rect::from_min_max(pos2(rect[0], (rect[1] - pad).max(0.0)), pos2(rect[2], (rect[3] + pad).min(1.0)));
            let height = (strip_w * aspect * (uv.height() / tall)).clamp(10.0, 80.0);
            let (r, _) = ui.allocate_exact_size(vec2(strip_w, height), Sense::hover());
            ui.painter().image(texture.id(), r, uv, Color32::WHITE);
        }
    }
    // The row's text, in a font whose letters are as wide as the scan's, so each stands under its own.
    let probe = FontId::monospace(14.0);
    let glyph = ui.ctx().fonts_mut(|f| f.glyph_width(&probe, 'M')).max(1.0);
    let font = FontId::monospace(14.0 * char_w / glyph);
    let mut text = tab.saved.boxes[bi].rows[ri].text();
    let id = ui.scope_id().with(("paper-row", bi, ri));
    let text_colour = if line_error.is_empty() { ui.visuals().text_color() } else { theme::problem_mark() };
    let layout_font = font.clone();
    let cells = row_cells.clone();
    let mut layouter = move |ui: &Ui, buffer: &dyn egui::TextBuffer, _wrap: f32| {
        let mut job = egui::text::LayoutJob::default();
        for (c, ch) in buffer.as_str().chars().enumerate() {
            let unsure = cells.get(c).is_some_and(|cell| (cell.1 as f32) / 100.0 < DOUBT);
            let tint = match cells.get(c) {
                Some(cell) if cell.3 == CORRECTED => corrected_tint(),
                Some(cell) if cell.3 == READ && unsure => doubt_tint(),
                Some(cell) if cell.3 == FIXED => settled_tint(),
                _ => Color32::TRANSPARENT,
            };
            // A character put right that the reader wasn't sure of is still a doubt: underlined in the doubts' colour.
            let underline = if cells.get(c).is_some_and(|cell| cell.3 == CORRECTED) && unsure { Stroke::new(2.0, Color32::from_rgb(230, 160, 0)) } else { Stroke::NONE };
            let mut s = [0u8; 4];
            job.append(ch.encode_utf8(&mut s), 0.0, egui::TextFormat { font_id: layout_font.clone(), color: text_colour, background: tint, underline, ..Default::default() });
        }
        ui.painter().layout_job(job)
    };
    let out = egui::TextEdit::singleline(&mut text).id(id).font(font.clone()).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).desired_width(strip_w + 2.0 * char_w).layouter(&mut layouter).show(ui);
    let mut response = out.response.response;
    // Over a character the BASIC's check put right: what was read there, and why it was changed.
    if let Some(pointer) = response.hover_pos() {
        let column = ((pointer.x - out.galley_pos.x) / char_w).floor();
        let cell = (column >= 0.0).then(|| row_cells.get(column as usize)).flatten();
        if let Some(cell) = cell.filter(|cell| cell.3 == CORRECTED) {
            let column = column as usize;
            let why = tab.saved.boxes[bi].fixes.iter().find(|f| f.0 == ri && f.1 == column).map(|f| f.2.clone());
            let note = why.unwrap_or_else(|| tf!("Read as '{}', but the BASIC needs '{}' here.", cell.2, cell.0));
            response = response.on_hover_text_at_pointer(note);
        }
    }
    if tab.focus_row && tab.cursor == Some((bi, ri)) {
        response.request_focus();
        ui.scroll_to_rect(response.rect.expand2(vec2(0.0, 40.0)), Some(Align::Center));
        tab.focus_row = false;
    }
    if response.changed() {
        tab.saved.boxes[bi].rows[ri].edit(&text);
        tab.changed();
    }
    if response.has_focus() {
        tab.cursor = Some((bi, ri));
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        tab.saved.boxes[bi].rows[ri].accept();
        tab.changed();
        // On to the next row, to accept that or fix it.
        let next = if ri + 1 < tab.saved.boxes[bi].rows.len() { Some((bi, ri + 1)) } else { (bi + 1..tab.saved.boxes.len()).find(|&b| tab.saved.boxes[b].is_read()).map(|b| (b, 0)) };
        if let Some(next) = next {
            tab.cursor = Some(next);
            tab.focus_row = true;
        }
    }
    let focused = tab.cursor == Some((bi, ri));
    if all_settled && line_error.is_empty() {
        ui.painter().text(response.rect.right_top() + vec2(-2.0, 0.0), egui::Align2::RIGHT_TOP, "\u{2713}", FontId::proportional(12.0), Color32::from_rgb(70, 170, 90));
    }
    for why in &line_error {
        ui.label(RichText::new(*why).color(theme::problem_mark()).small());
    }
    if focused {
        for d in mine.iter().filter(|d| doubtful(d.2)) {
            ui.label(RichText::new(tf!("Column {}: {}", d.2 + 1, d.3)).color(theme::text_faint()).small());
        }
        let notes: Vec<&(usize, usize, String)> = tab.saved.boxes[bi].notes.iter().chain(&tab.saved.boxes[bi].fixes).filter(|n| n.0 == ri).collect();
        for n in notes {
            ui.label(RichText::new(tf!("Column {}: {}", n.1 + 1, n.2)).color(theme::text_faint()).small());
        }
    }
    ui.add_space(3.0);
}

// ---------- The contents ----------

fn contents_view(ui: &mut Ui, tab: &mut PaperTab, ctx: &Context) {
    tab.start_issue(ctx);
    egui::ScrollArea::vertical().id_salt("paper-contents").auto_shrink(false).show(ui, |ui| {
        issue_header(ui, tab, ctx);
        if !tab.contents.message.is_empty() {
            ui.label(RichText::new(tab.contents.message.clone()).color(theme::text_faint()));
        }
        if let Some(issue) = tab.contents.issue.clone() {
            ui.add_space(6.0);
            ui.label(RichText::new(tf!("The programs {} printed to type in", issue.magazine)).strong());
            if tab.contents.type_ins_job.is_some() {
                ui.spinner();
            }
            if tab.contents.type_ins.is_empty() && tab.contents.type_ins_job.is_none() {
                ui.label(RichText::new(tr("ZXDB lists no type-ins for this issue.")).color(theme::text_faint()));
            }
            let mut load = None;
            let mut show = None;
            for (i, t) in tab.contents.type_ins.iter().enumerate() {
                let page = (t.page as i32 + tab.saved.folio - 1).max(0) as usize;
                ui.horizontal(|ui| {
                    match tab.thumbs.get(&page) {
                        Some(thumb) => {
                            let s = thumb.size_vec2();
                            let size = vec2(44.0, 44.0 * s.y / s.x.max(1.0));
                            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                            ui.painter().image(thumb.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            if resp.clicked() {
                                show = Some(page);
                            }
                        }
                        None => {
                            ui.allocate_exact_size(vec2(44.0, 60.0), Sense::hover());
                        }
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&t.entry.title).strong());
                        let machine = t.entry.machine.clone().unwrap_or_default();
                        ui.label(RichText::new(tf!("{machine} · page {}", t.page)).color(theme::text_faint()).small());
                    });
                    let tape = best_tape(&t.entry.downloads).is_some();
                    let text = if tape { tr("LOAD") } else { tr("LOAD (no tape)") };
                    if ui.add_enabled(tab.contents.fetch.is_none(), egui::Button::new(text)).on_hover_text(if tape { tr("Fetch the typed-in tape ZXDB has: nothing is read") } else { tr("ZXDB has no tape of this one; see why") }).clicked() {
                        load = Some(i);
                    }
                });
            }
            if let Some(page) = show {
                tab.goto(page);
                tab.view = View::Page;
            }
            if let Some(i) = load {
                tab.load_type_in(i);
            }
            if let Some((label, job)) = &tab.contents.fetch {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tf!("Fetching {label}: {}", job.progress.describe()));
                });
            }
        }
        ui.add_space(8.0);
        other_listings(ui, tab, ctx);
    });
}

fn issue_header(ui: &mut Ui, tab: &mut PaperTab, ctx: &Context) {
    ui.label(RichText::new(tr("Which issue is this?")).strong());
    if let Some(issue) = tab.saved.issue.clone() {
        ui.horizontal(|ui| {
            ui.label(issue.name);
            if ui.small_button(tr("Not this one")).clicked() {
                tab.forget_issue();
            }
        });
        return;
    }
    if tab.contents.recognise.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr("Looking this PDF up…"));
        });
    }
    if tab.source().is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Magazine:"));
        ui.add(egui::TextEdit::singleline(&mut tab.contents.magazine).desired_width(160.0));
        ui.label(tr("Number:"));
        ui.add(egui::TextEdit::singleline(&mut tab.contents.number).desired_width(50.0));
        ui.label(tr("Year:"));
        ui.add(egui::TextEdit::singleline(&mut tab.contents.year).desired_width(50.0));
        if ui.button(tr("Look it up")).clicked() {
            tab.search_issue(ctx);
        }
        if ui.button(tr("Read the cover with the assistant")).on_hover_text(tr("Sends the cover to your own assistant, which reads the name and number off it")).clicked() {
            if tab.saved.assistant_ok {
                tab.read_cover_with_assistant(ctx);
            } else if tab.assistant_ready().is_some() {
                tab.notice = paper_ai::subscription_note(tab.ai.tool.unwrap_or(paper_ai::Tool::Claude));
                tab.saved.assistant_ok = true;
                tab.changed();
                tab.read_cover_with_assistant(ctx);
            }
        }
    });
    let mut confirm = None;
    for issue in &tab.contents.candidates {
        ui.horizontal(|ui| {
            ui.label(crate::paper_tab::issue_name(issue));
            if ui.button(tr("This is it")).clicked() {
                confirm = Some(issue.clone());
            }
        });
    }
    if let Some(issue) = confirm {
        tab.confirm_issue(issue, ctx);
    }
}

fn other_listings(ui: &mut Ui, tab: &mut PaperTab, ctx: &Context) {
    ui.label(RichText::new(tr("Listings found on the pages")).strong());
    let blocks = tab.listed_blocks();
    let waiting = tab.saved.prescan.iter().filter(|p| p.is_none()).count();
    if waiting > 0 {
        ui.label(RichText::new(tf!("Looking through the pages: {waiting} to go.")).color(theme::text_faint()));
    }
    if blocks.is_empty() {
        if waiting == 0 {
            ui.label(RichText::new(tr("No page looks as if it holds a listing.")).color(theme::text_faint()));
        }
        return;
    }
    let pages = tab.pages_to_index().len();
    let indexing = tab.ai_runs.iter().any(|r| matches!(r.what, crate::paper_tab::AiWhat::Index(_)));
    let has_tool = tab.ai.tool.is_some();
    let busy = !tab.contents.index_queue.is_empty() || indexing;
    let (mut ask, mut stop) = (false, false);
    ui.horizontal_wrapped(|ui| {
        if has_tool && ui.add_enabled(pages > 0 && !indexing, egui::Button::new(tr("Name them with the assistant"))).clicked() {
            ask = true;
        }
        if busy {
            ui.spinner();
            ui.label(tr("The assistant is naming them…"));
            if ui.small_button(tr("Stop")).clicked() {
                stop = true;
            }
        }
    });
    if ask {
        tab.contents.asking_index = true;
    }
    if stop {
        tab.contents.index_queue.clear();
        for run in &tab.ai_runs {
            run.job.progress.stop();
        }
    }
    let typed: Vec<u32> = tab.contents.type_ins.iter().map(|t| t.page).collect();
    let mut load = None;
    let mut show = None;
    for (page, block, entry) in blocks {
        let title = match &entry {
            Some(e) if !e.title.is_empty() => format!("{} · {}", e.title, e.machine),
            _ => tf!("Block {} on page {}", block + 1, page + 1),
        };
        let in_zxdb = typed.contains(&(page as u32 + 1));
        ui.horizontal(|ui| {
            if ui.small_button(tf!("p{}", page + 1)).clicked() {
                show = Some(page);
            }
            ui.label(title);
            if in_zxdb {
                ui.label(RichText::new(tr("(ZXDB has this page)")).color(theme::text_faint()).small());
            }
            if ui.button(tr("LOAD")).on_hover_text(tr("Draw its boxes, read them, and open the review")).clicked() {
                load = Some((page, block));
            }
        });
    }
    if let Some(page) = show {
        tab.goto(page);
        tab.view = View::Page;
    }
    if let Some((page, block)) = load {
        tab.load_listing(page, block, ctx);
    }
    let _ = FileKind::Tape;
}
