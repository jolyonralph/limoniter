//! The designer and Play as they look in a tab: the rooms down the left, the room drawn in the middle (in the plain
//! look or a release's pictures), and the moves, rules, tiles, actors and releases down the right.

use super::game::*;
use super::play::read_keys;
use super::rules::*;
use super::sim::{Phase, State};
use super::tab::*;
use crate::i18n::{tf, tr};
use eframe::egui;
use eframe::egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};

/// A release's tile pictures as textures, one for each tile kind that has one.
pub struct LookCache {
    key: String,
    pub tiles: Vec<Option<TextureHandle>>,
}

fn col(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn contrast(c: [u8; 3]) -> Color32 {
    if u32::from(c[0]) * 3 + u32::from(c[1]) * 6 + u32::from(c[2]) > 1400 { Color32::from_rgb(20, 20, 30) } else { Color32::from_rgb(240, 240, 250) }
}

/// The pictures of a release's tile map file, kept while the file stays as it is.
fn look_for(tab: &mut GameTab, ctx: &egui::Context) {
    let Some(index) = tab.look else {
        tab.look_cache = None;
        return;
    };
    let Some(file) = tab.game.releases.get(index).and_then(|r| r.tiles.clone()).filter(|f| !f.is_empty()) else {
        tab.look_cache = None;
        return;
    };
    let path = tab.folder.clone().unwrap_or_default().join(&file);
    let stamp = std::fs::metadata(&path).map(|m| format!("{:?}{}", m.modified().ok(), m.len())).unwrap_or_default();
    let key = format!("{index}|{file}|{stamp}|{}", tab.game.kinds.len());
    if tab.look_cache.as_ref().is_some_and(|c| c.key == key) {
        return;
    }
    let mut tiles = Vec::new();
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(project) = crate::tile_map::Project::from_text(&text)
    {
        let (w, h) = (project.tile_size.0 * crate::tile_map::CHAR, project.tile_size.1 * crate::tile_map::CHAR);
        for k in 0..tab.game.kinds.len() {
            if k < project.tiles.len() {
                let image = egui::ColorImage::new([w, h], project.tile_rgba(k));
                tiles.push(Some(ctx.load_texture(format!("gamekit-tile-{k}"), image, TextureOptions::NEAREST)));
            } else {
                tiles.push(None);
            }
        }
    }
    tab.look_cache = Some(LookCache { key, tiles });
}

// ---------- The room as drawn ----------

pub struct SceneView<'a> {
    pub game: &'a Game,
    pub cells: &'a [u8],
    pub look: Option<&'a LookCache>,
    pub origin: Pos2,
    pub scale: f32,
}

impl SceneView<'_> {
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::from_min_size(self.origin + vec2(x as f32, y as f32) * self.scale, vec2(w as f32, h as f32) * self.scale)
    }

    pub fn paint_cells(&self, p: &egui::Painter, grid: bool) {
        p.rect_filled(self.rect(0, 0, PIX_W, PIX_H), 0.0, Color32::from_rgb(10, 10, 20));
        for row in 0..ROOM_H {
            for column in 0..ROOM_W {
                let k = usize::from(self.cells[row * ROOM_W + column]);
                if k == 0 {
                    continue;
                }
                let r = self.rect(column as i32 * 8, row as i32 * 8, 8, 8);
                self.paint_kind(p, r, k);
            }
        }
        if grid {
            let line = Stroke::new(1.0, Color32::from_white_alpha(14));
            for c in 0..=ROOM_W {
                let x = self.origin.x + c as f32 * 8.0 * self.scale;
                p.line_segment([pos2(x, self.origin.y), pos2(x, self.origin.y + PIX_H as f32 * self.scale)], line);
            }
            for r in 0..=ROOM_H {
                let y = self.origin.y + r as f32 * 8.0 * self.scale;
                p.line_segment([pos2(self.origin.x, y), pos2(self.origin.x + PIX_W as f32 * self.scale, y)], line);
            }
        }
    }

    /// One tile kind in a rectangle: its picture in a release's look, or its colour and symbol.
    pub fn paint_kind(&self, p: &egui::Painter, r: Rect, k: usize) {
        if let Some(Some(t)) = self.look.and_then(|l| l.tiles.get(k)) {
            p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            return;
        }
        let Some(kind) = self.game.kinds.get(k) else { return };
        let body = match kind.block {
            Block::Platform => Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + r.height() * 0.4)),
            Block::Solid => r,
            Block::None => r.shrink(r.width() * 0.12),
        };
        p.rect_filled(body, 0.0, col(kind.colour));
        if kind.block != Block::Platform {
            p.text(r.center(), Align2::CENTER_CENTER, &kind.symbol, FontId::monospace((r.height() * 0.85).max(6.0)), contrast(kind.colour));
        }
    }

    pub fn paint_player(&self, p: &egui::Painter, x: i32, y: i32, facing: i8) {
        let r = self.rect(x - 4, y, 16, 16);
        p.rect_filled(r.shrink(r.width() * 0.1), r.width() * 0.25, Color32::from_rgb(240, 240, 240));
        let eye = r.center() + vec2(f32::from(facing) * r.width() * 0.2, -r.height() * 0.15);
        p.circle_filled(eye, r.width() * 0.07, Color32::from_rgb(20, 20, 30));
    }

    pub fn paint_actor(&self, p: &egui::Painter, kind: u8, x: i32, y: i32) {
        let Some(k) = self.game.actor_kinds.get(usize::from(kind)) else { return };
        let r = self.rect(x + i32::from(k.w) / 2 - 8, y + i32::from(k.h) - 16, 16, 16);
        p.rect_filled(r.shrink(r.width() * 0.08), r.width() * 0.2, col(k.colour));
        p.text(r.center(), Align2::CENTER_CENTER, &k.symbol, FontId::monospace(r.height() * 0.8), contrast(k.colour));
    }
}

/// The largest whole scale a room fits at, and where it goes in the space.
fn fit_room(space: Rect, zoom: u32) -> (f32, Pos2) {
    let fit = ((space.width() / PIX_W as f32).min(space.height() / PIX_H as f32)).floor().max(1.0);
    let scale = if zoom > 0 { (zoom as f32).min(fit.max(1.0)) } else { fit };
    let size = vec2(PIX_W as f32, PIX_H as f32) * scale;
    (scale, space.center() - size / 2.0)
}

// ---------- The tab ----------

pub fn draw(tab: &mut GameTab, ui: &mut Ui, input_on: bool) {
    look_for(tab, ui.ctx());
    top_bar(tab, ui);
    ui.separator();
    if tab.asking_release {
        ask_release(tab, ui.ctx());
    }
    if tab.play.is_some() {
        play_view(tab, ui, input_on);
    } else {
        design_view(tab, ui, input_on);
    }
}

/// F9 on a game with a release for more than one machine: which one to run now, and whether to keep the answer.
fn ask_release(tab: &mut GameTab, ctx: &egui::Context) {
    let mut chosen = None;
    let mut open = true;
    let mut remember = tab.remember_release;
    crate::fit::Dialog::new(tr("Run which release?")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(ctx, |ui| {
        ui.label(tr("This game has a release for each of these machines. F9 runs one of them."));
        for r in &tab.game.releases {
            if ui.button(&r.machine).clicked() {
                chosen = Some(r.machine.clone());
            }
        }
        ui.checkbox(&mut remember, tr("Remember my choice (the Releases panel changes it)"));
    });
    tab.remember_release = remember;
    if let Some(machine) = chosen {
        tab.asking_release = false;
        tab.acts.push(GameAct::RunRelease { machine, remember });
    } else if !open {
        tab.asking_release = false;
    }
}

fn top_bar(tab: &mut GameTab, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let mut name = tab.game.name.clone();
        ui.label(tr("Game"));
        if ui.add(egui::TextEdit::singleline(&mut name).desired_width(160.0)).changed() {
            tab.snapshot();
            tab.game.name = name;
        }
        if let Some(note) = &tab.title_note {
            ui.label(egui::RichText::new(note.as_str()).small().color(crate::theme::text_faint())).on_hover_text(tr("From a software catalogue. It doesn't stop you using the name."));
        }
        if tab.play.is_some() {
            if ui.button(tr("Stop playing")).on_hover_text(tr("Back to the designer (Shift+F5)")).clicked() {
                tab.stop_play();
            }
        } else if ui.button(format!("\u{25B6} {}", tr("Play"))).on_hover_text(tr("Play the game here, with the reference rules (F5)")).clicked() {
            tab.start_play();
        }
        if ui.button(tr("Save")).clicked() {
            tab.acts.push(GameAct::Save);
        }
        if tab.play.is_none() {
            if ui.add_enabled(tab.can_undo(), egui::Button::new(tr("Undo"))).clicked() {
                tab.undo();
            }
            if ui.add_enabled(tab.can_redo(), egui::Button::new(tr("Redo"))).clicked() {
                tab.redo();
            }
        }
        ui.label(tr("Look"));
        let shown = tab.look.and_then(|i| tab.game.releases.get(i)).map_or_else(|| tr("Plain").to_string(), |r| r.machine.clone());
        egui::ComboBox::from_id_salt("gamekit-look").selected_text(shown).show_ui(ui, |ui| {
            if ui.selectable_label(tab.look.is_none(), tr("Plain")).clicked() {
                tab.look = None;
            }
            for (i, r) in tab.game.releases.iter().enumerate() {
                if ui.selectable_label(tab.look == Some(i), &r.machine).clicked() {
                    tab.look = Some(i);
                }
            }
        });
        if !tab.said.is_empty() {
            ui.label(egui::RichText::new(tab.said.clone()).color(crate::theme::text_faint()));
        }
    });
}

// ---------- Designing ----------

fn design_view(tab: &mut GameTab, ui: &mut Ui, input_on: bool) {
    let gen_before = tab.game.clone();
    egui::Panel::left("gamekit-rooms").default_size(190.0).size_range(150.0..=300.0).resizable(true).show(ui, |ui| rooms_panel(tab, ui));
    egui::Panel::right(if tab.panel == Panel::Rules { "gamekit-side-rules" } else { "gamekit-side" }).default_size(if tab.panel == Panel::Rules { 480.0 } else { 330.0 }).size_range(240.0..=900.0).resizable(true).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for p in Panel::ALL {
                if ui.selectable_label(tab.panel == p, p.label()).clicked() {
                    tab.panel = p;
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match tab.panel {
            Panel::Moves => moves_panel(tab, ui),
            Panel::Rules => super::rules_ui::rules_panel(tab, ui),
            Panel::Kinds => kinds_panel(tab, ui),
            Panel::Actors => actors_panel(tab, ui),
            Panel::Releases => releases_panel(tab, ui),
        });
    });
    if tab.game != gen_before {
        tab.note_change(gen_before);
    }
    if !ui.input(|i| i.pointer.any_down()) {
        tab.gesture_pushed = false;
    }
    tools_row(tab, ui);
    canvas(tab, ui, input_on);
}

fn tools_row(tab: &mut GameTab, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for t in Tool::ALL {
            if ui.selectable_label(tab.tool == t, t.label()).clicked() {
                tab.tool = t;
            }
        }
        ui.checkbox(&mut tab.filled, tr("Filled"));
        ui.checkbox(&mut tab.grid, tr("Grid"));
    });
    ui.horizontal_wrapped(|ui| {
        if tab.tool == Tool::Actor {
            for (i, k) in tab.game.actor_kinds.iter().enumerate() {
                let label = egui::RichText::new(format!("{} {}", k.symbol, k.name)).color(col(k.colour));
                if ui.selectable_label(usize::from(tab.actor_kind) == i, label).clicked() {
                    tab.actor_kind = i as u8;
                }
            }
        } else {
            for (i, k) in tab.game.kinds.iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                let mut scene_look = None;
                if let Some(c) = &tab.look_cache {
                    scene_look = Some(c);
                }
                let view = SceneView { game: &tab.game, cells: &[], look: scene_look, origin: rect.min, scale: 1.0 };
                let painter = ui.painter();
                painter.rect_filled(rect, 3.0, Color32::from_rgb(10, 10, 20));
                if i != 0 {
                    view.paint_kind(painter, rect.shrink(3.0), i);
                }
                let selected = usize::from(tab.kind) == i;
                painter.rect_stroke(rect, 3.0, Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { crate::theme::accent() } else { Color32::from_white_alpha(40) }), egui::StrokeKind::Inside);
                if response.on_hover_text(&k.name).clicked() {
                    tab.kind = i as u8;
                }
            }
        }
    });
}

fn canvas(tab: &mut GameTab, ui: &mut Ui, input_on: bool) {
    let space = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(space, Sense::click_and_drag());
    let (scale, origin) = fit_room(space, tab.zoom);
    let cell_px = 8.0 * scale;
    let to_cell = |p: Pos2| -> (usize, usize) { (((p.x - origin.x) / cell_px).floor().clamp(0.0, ROOM_W as f32 - 1.0) as usize, ((p.y - origin.y) / cell_px).floor().clamp(0.0, ROOM_H as f32 - 1.0) as usize) };
    let inside = |p: Pos2| Rect::from_min_size(origin, vec2(PIX_W as f32, PIX_H as f32) * scale).contains(p);
    let (pointer, pressed, down, released, secondary) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.secondary_pressed()));
    let hover = pointer.filter(|p| response.hovered() && inside(*p));
    if input_on {
        if let (Some(p), true) = (hover, secondary) {
            tab.kind = tab.game.rooms[tab.room].get(to_cell(p).0, to_cell(p).1);
        }
        if let (Some(p), true) = (hover, pressed) {
            let c = to_cell(p);
            match tab.tool {
                Tool::Pencil | Tool::Line | Tool::Rect => {
                    tab.snapshot();
                    tab.drag = Some(c);
                    if tab.tool == Tool::Pencil {
                        let k = tab.kind;
                        tab.paint_cell(c.0, c.1, k);
                    }
                }
                Tool::Fill => {
                    tab.snapshot();
                    let k = tab.kind;
                    tab.flood_fill(c.0, c.1, k);
                }
                Tool::Pick => tab.kind = tab.game.rooms[tab.room].get(c.0, c.1),
                Tool::Start => {
                    tab.snapshot();
                    tab.place_start(c.0, c.1);
                }
                Tool::Actor => {
                    if let Some(a) = tab.actor_at(c.0, c.1) {
                        tab.actor = Some(a);
                        tab.panel = Panel::Actors;
                    } else {
                        tab.drag = Some(c);
                    }
                }
            }
        }
        if let (Some(start), true) = (tab.drag, down) {
            let here = pointer.map_or(start, to_cell);
            if tab.tool == Tool::Pencil && here != start {
                let k = tab.kind;
                for (c, r) in GameTab::line_cells(start, here) {
                    tab.paint_cell(c, r, k);
                }
                tab.drag = Some(here);
            }
        }
        if released && let Some(start) = tab.drag.take() {
            let here = pointer.map_or(start, to_cell);
            let k = tab.kind;
            match tab.tool {
                Tool::Line => {
                    for (c, r) in GameTab::line_cells(start, here) {
                        tab.paint_cell(c, r, k);
                    }
                }
                Tool::Rect => {
                    let filled = tab.filled;
                    for (c, r) in GameTab::rect_cells(start, here, filled) {
                        tab.paint_cell(c, r, k);
                    }
                }
                Tool::Actor => {
                    tab.snapshot();
                    let i = tab.place_actor(start.0, start.1, here);
                    tab.actor = Some(i);
                }
                _ => {}
            }
        }
    }
    let painter = ui.painter_at(space);
    let room = &tab.game.rooms[tab.room];
    let view = SceneView { game: &tab.game, cells: &room.cells, look: tab.look_cache.as_ref(), origin, scale };
    view.paint_cells(&painter, tab.grid);
    // Actors, their patrol lines, and the player's start.
    for (i, a) in room.actors.iter().enumerate() {
        if (a.x, a.y) != (a.x2, a.y2) {
            let k = &tab.game.actor_kinds[usize::from(a.kind)];
            let mid = |x: i16, y: i16| origin + vec2(f32::from(x) + f32::from(k.w) / 2.0, f32::from(y) + f32::from(k.h) / 2.0) * scale;
            painter.line_segment([mid(a.x, a.y), mid(a.x2, a.y2)], Stroke::new(2.0, col(k.colour).gamma_multiply(0.7)));
            view.paint_actor(&painter, a.kind, i32::from(a.x2), i32::from(a.y2));
        }
        view.paint_actor(&painter, a.kind, i32::from(a.x), i32::from(a.y));
        if tab.actor == Some(i) {
            let k = &tab.game.actor_kinds[usize::from(a.kind)];
            painter.rect_stroke(view.rect(i32::from(a.x), i32::from(a.y), i32::from(k.w), i32::from(k.h)), 0.0, Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Outside);
        }
    }
    view.paint_player(&painter, i32::from(room.start.0), i32::from(room.start.1), 1);
    painter.rect_stroke(view.rect(0, 0, PIX_W, PIX_H), 0.0, Stroke::new(1.0, Color32::from_white_alpha(60)), egui::StrokeKind::Outside);
    // What's being drawn, before it's let go.
    if let (Some(start), true) = (tab.drag, down) {
        let here = pointer.map_or(start, to_cell);
        let cells = match tab.tool {
            Tool::Line => GameTab::line_cells(start, here),
            Tool::Rect => GameTab::rect_cells(start, here, tab.filled),
            Tool::Actor => vec![start, here],
            _ => Vec::new(),
        };
        for (c, r) in cells {
            painter.rect_stroke(view.rect(c as i32 * 8, r as i32 * 8, 8, 8), 0.0, Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Inside);
        }
    }
    if let Some(p) = hover {
        let (c, r) = to_cell(p);
        painter.rect_stroke(view.rect(c as i32 * 8, r as i32 * 8, 8, 8), 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Inside);
        ui.ctx().request_repaint();
    }
}

fn rooms_panel(tab: &mut GameTab, ui: &mut Ui) {
    ui.strong(tr("Rooms"));
    egui::ScrollArea::vertical().max_height(180.0).id_salt("gamekit-room-list").show(ui, |ui| {
        for i in 0..tab.game.rooms.len() {
            let label = format!("{}. {}", i + 1, tab.game.rooms[i].name);
            if ui.selectable_label(tab.room == i, label).clicked() {
                tab.room = i;
                tab.actor = None;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Add")).clicked() {
            tab.snapshot();
            tab.add_room();
        }
        if ui.button(tr("Copy")).clicked() {
            tab.snapshot();
            tab.copy_room();
        }
        if ui.button(tr("Delete")).clicked() {
            tab.snapshot();
            if !tab.delete_room() {
                tab.said = tr("A game needs a room.").to_string();
            }
        }
        if ui.button("\u{25B2}").clicked() {
            tab.snapshot();
            tab.move_room(true);
        }
        if ui.button("\u{25BC}").clicked() {
            tab.snapshot();
            tab.move_room(false);
        }
    });
    ui.separator();
    let mut name = tab.game.rooms[tab.room].name.clone();
    ui.label(tr("Name"));
    if ui.text_edit_singleline(&mut name).changed() {
        tab.game.rooms[tab.room].name = name;
    }
    ui.separator();
    ui.strong(tr("Joined at the edges"));
    let names: Vec<String> = tab.game.rooms.iter().map(|r| r.name.clone()).collect();
    for (edge, label) in [tr("Left"), tr("Right"), tr("Top"), tr("Bottom")].into_iter().enumerate() {
        let now = tab.game.rooms[tab.room].exits[edge].map(usize::from);
        let mut pick = now;
        ui.horizontal(|ui| {
            ui.label(label);
            egui::ComboBox::from_id_salt(("gamekit-edge", edge)).selected_text(now.map_or_else(|| tr("nothing").to_string(), |r| names[r].clone())).show_ui(ui, |ui| {
                ui.selectable_value(&mut pick, None, tr("nothing"));
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut pick, Some(i), n);
                }
            });
        });
        if pick != now {
            tab.snapshot();
            tab.join(edge, pick);
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(tr("The exit leads to"));
        let now = tab.game.rooms[tab.room].next.map(usize::from);
        let mut pick = now;
        egui::ComboBox::from_id_salt("gamekit-next").selected_text(now.map_or_else(|| tr("winning").to_string(), |r| names[r].clone())).show_ui(ui, |ui| {
            ui.selectable_value(&mut pick, None, tr("winning"));
            for (i, n) in names.iter().enumerate() {
                ui.selectable_value(&mut pick, Some(i), n);
            }
        });
        if pick != now {
            tab.snapshot();
            tab.game.rooms[tab.room].next = pick.map(|p| p as u16);
        }
    });
}

// ---------- The panels on the right ----------

fn num<T: egui::emath::Numeric>(ui: &mut Ui, label: &str, v: &mut T, range: std::ops::RangeInclusive<T>) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(v).range(range));
    });
}

fn moves_panel(tab: &mut GameTab, ui: &mut Ui) {
    ui.strong(tr("How the player moves"));
    let m = &mut tab.game.moves;
    ui.horizontal_wrapped(|ui| {
        for p in Preset::ALL {
            if ui.selectable_label(m.preset == p, p.label()).clicked() && m.preset != p {
                *m = Moves::preset(p);
            }
        }
    });
    num(ui, tr("Walking speed (pixels a tick)"), &mut m.walk_speed, 0..=8);
    num(ui, tr("Falling speed (pixels a tick)"), &mut m.fall_speed, 1..=8);
    num(ui, tr("Furthest fall survived (pixels)"), &mut m.max_fall, 0..=160);
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("A jump's fall is measured from"));
        ui.radio_value(&mut m.fall_from_top, false, tr("where it took off"))
            .on_hover_text(tr("Jumping off a ledge is the same fall as walking off it."));
        ui.radio_value(&mut m.fall_from_top, true, tr("the top of the jump"))
            .on_hover_text(tr("Jumping off a ledge is a longer fall than walking off it, by the jump's height."));
    });
    ui.checkbox(&mut m.steer, tr("The keys steer in the air"));
    ui.checkbox(&mut m.climb, tr("Ladders can be climbed"));
    num(ui, tr("Climbing speed"), &mut m.climb_speed, 1..=4);
    ui.label(tr("Jump: pixels moved each tick (negative is up)"));
    let mut text = m.jump.iter().map(i8::to_string).collect::<Vec<_>>().join(", ");
    if ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY)).changed() {
        let parsed: Result<Vec<i8>, _> = text.split(',').map(|s| s.trim().parse::<i8>()).collect();
        if let Ok(v) = parsed
            && !v.is_empty()
            && v.len() <= 64
        {
            m.jump = v;
        }
    }
    let (mut y, mut top) = (0i32, 0i32);
    for d in &m.jump {
        y += i32::from(*d);
        top = top.min(y);
    }
    ui.label(tf!("The jump rises {} pixels and takes {} ticks.", -top, m.jump.len()));
    jump_plot(ui, &m.jump);
    ui.separator();
    ui.strong(tr("Player states"));
    let mut remove = None;
    for (i, s) in tab.game.states.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut s.name);
            if ui.small_button(tr("Delete")).clicked() {
                remove = Some(i);
            }
        });
        let mut drop_ability = None;
        for (j, (a, v)) in s.abilities.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("gamekit-ability", i, j)).selected_text(a.label()).show_ui(ui, |ui| {
                    for x in ABILITIES {
                        ui.selectable_value(a, x, x.label());
                    }
                });
                ui.add(egui::DragValue::new(v).range(0..=255));
                if ui.small_button("\u{2715}").clicked() {
                    drop_ability = Some(j);
                }
            });
        }
        if let Some(j) = drop_ability {
            s.abilities.remove(j);
        }
        if ui.small_button(tr("Add an ability")).clicked() {
            s.abilities.push((Ability::Fly, 1));
        }
    }
    if let Some(i) = remove {
        tab.game.states.remove(i);
    }
    if ui.button(tr("Add a state")).clicked() {
        let n = tab.game.states.len() + 1;
        tab.game.states.push(PlayerState { name: tf!("State {n}"), abilities: Vec::new() });
    }
}

/// The jump as a picture: the height reached at each tick.
fn jump_plot(ui: &mut Ui, jump: &[i8]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(300.0), 70.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 3.0, Color32::from_rgb(10, 10, 20));
    let mut ys = Vec::new();
    let mut y = 0i32;
    for d in jump {
        y += i32::from(*d);
        ys.push(y);
    }
    let (lo, hi) = (ys.iter().copied().min().unwrap_or(0).min(0), ys.iter().copied().max().unwrap_or(0).max(0));
    let span = (hi - lo).max(1) as f32;
    let step = rect.width() / jump.len().max(1) as f32;
    let pts: Vec<Pos2> = ys.iter().enumerate().map(|(i, v)| pos2(rect.min.x + (i as f32 + 0.5) * step, rect.min.y + 4.0 + (*v - lo) as f32 / span * (rect.height() - 8.0))).collect();
    for w in pts.windows(2) {
        p.line_segment([w[0], w[1]], Stroke::new(2.0, crate::theme::accent()));
    }
}

fn kinds_panel(tab: &mut GameTab, ui: &mut Ui) {
    ui.strong(tr("Tile kinds"));
    ui.label(tr("What the rules see. Add your own: ice, sand, a vine. Give it rules in the Rules text."));
    ui.horizontal_wrapped(|ui| {
        for (i, k) in tab.game.kinds.iter().enumerate() {
            if ui.selectable_label(usize::from(tab.kind) == i, &k.name).clicked() {
                tab.kind = i as u8;
            }
        }
        if ui.button("+").clicked() && !tab.add_tile_kind() {
            tab.said = tr("A game has up to 62 tile kinds.").to_string();
        }
    });
    ui.separator();
    let k = &mut tab.game.kinds[usize::from(tab.kind)];
    ui.horizontal(|ui| {
        ui.label(tr("Name"));
        ui.text_edit_singleline(&mut k.name);
    });
    ui.horizontal(|ui| {
        ui.label(tr("Symbol and colour"));
        ui.add(egui::TextEdit::singleline(&mut k.symbol).desired_width(30.0).char_limit(1));
        crate::colour_edit::colour_button_rgb(ui, &mut k.colour);
    });
    ui.horizontal(|ui| {
        ui.label(tr("Stops the player"));
        for (b, n) in [(Block::None, tr("never")), (Block::Solid, tr("from every side")), (Block::Platform, tr("from above only"))] {
            ui.selectable_value(&mut k.block, b, n);
        }
    });
    ui.checkbox(&mut k.climb, tr("Can be climbed (a ladder or rope)"));
    ui.checkbox(&mut k.slippery, tr("Slippery: whoever stands on it keeps sliding"));
    ui.checkbox(&mut k.pickup, tr("Counts as a pickup: collect all to open the exit"));
    ui.checkbox(&mut k.door, tr("A door: opens with a key when pushed against"));
    num(ui, tr("Pushes sideways (pixels a tick)"), &mut k.conveyor, -4..=4);
    num(ui, tr("Gives way after standing (ticks, 0: never)"), &mut k.crumble, 0..=250);
    ui.label(tf!("{} rules (see the Rules text, under this tile kind).", k.rules.len()));
}

fn actors_panel(tab: &mut GameTab, ui: &mut Ui) {
    ui.strong(tr("Actor kinds"));
    ui.horizontal_wrapped(|ui| {
        for (i, k) in tab.game.actor_kinds.iter().enumerate() {
            if ui.selectable_label(usize::from(tab.actor_kind) == i, &k.name).clicked() {
                tab.actor_kind = i as u8;
            }
        }
        if ui.button("+").clicked() {
            tab.add_actor_kind();
        }
    });
    if let Some(k) = tab.game.actor_kinds.get_mut(usize::from(tab.actor_kind)) {
        ui.horizontal(|ui| {
            ui.label(tr("Name"));
            ui.text_edit_singleline(&mut k.name);
        });
        ui.horizontal(|ui| {
            ui.label(tr("Symbol and colour"));
            ui.add(egui::TextEdit::singleline(&mut k.symbol).desired_width(30.0).char_limit(1));
            crate::colour_edit::colour_button_rgb(ui, &mut k.colour);
        });
        num(ui, tr("Box width"), &mut k.w, 4..=16);
        num(ui, tr("Box height"), &mut k.h, 4..=16);
        ui.checkbox(&mut k.lift, tr("A lift")).on_hover_text(tr("The player can stand on its top and is carried by it; if it moves into the player there is no room for, the player is crushed. Give it rules that move it, like: every tick: move 1 between its patrol points"));
        let how = if k.moves() { tr("It moves by its rules.") } else { tr("It stays where it is put: it has no rule that moves it.") };
        ui.label(how);
        ui.label(tf!("{} rules (see the Rules text, under this actor kind). The ready-made ways to move are in Add a rule.", k.rules.len()));
    }
    ui.separator();
    ui.strong(tr("Placed in this room"));
    let kinds: Vec<String> = tab.game.actor_kinds.iter().map(|k| k.name.clone()).collect();
    let count = tab.game.rooms[tab.room].actors.len();
    for i in 0..count {
        let a = tab.game.rooms[tab.room].actors[i];
        if ui.selectable_label(tab.actor == Some(i), format!("{}. {} ({}, {})", i + 1, kinds[usize::from(a.kind)], a.x, a.y)).clicked() {
            tab.actor = Some(i);
        }
    }
    if let Some(i) = tab.actor.filter(|i| *i < count) {
        let kind_count = kinds.len();
        let a = &mut tab.game.rooms[tab.room].actors[i];
        ui.horizontal(|ui| {
            ui.label(tr("Kind"));
            egui::ComboBox::from_id_salt("gamekit-actor-kind").selected_text(&kinds[usize::from(a.kind)]).show_ui(ui, |ui| {
                for (j, n) in kinds.iter().enumerate().take(kind_count) {
                    ui.selectable_value(&mut a.kind, j as u8, n);
                }
            });
        });
        num(ui, tr("Starts at x"), &mut a.x, 0..=255);
        num(ui, tr("Starts at y"), &mut a.y, 0..=159);
        num(ui, tr("Other end x"), &mut a.x2, 0..=255);
        num(ui, tr("Other end y"), &mut a.y2, 0..=159);
        if ui.button(tr("Delete this actor")).clicked() {
            tab.game.rooms[tab.room].actors.remove(i);
            tab.actor = None;
        }
    } else {
        ui.label(tr("With the Actor tool, click to place one; drag to give a patrol its other end."));
    }
}

fn releases_panel(tab: &mut GameTab, ui: &mut Ui) {
    ui.strong(tr("Releases"));
    ui.label(tr("The same game for each machine: its own pictures, sounds and screen. A tile map's tile number n is tile kind n."));
    let folder = tab.folder.clone();
    let mut act = None;
    // Which release F9 runs, if it was told to keep the choice (when the game has more than one).
    let tab_runs = (tab.game.releases.len() > 1).then(|| tab.run_release.clone().unwrap_or_default());
    let mut run_choice: Option<Option<String>> = None;
    for (i, r) in tab.game.releases.iter_mut().enumerate() {
        ui.group(|ui| {
            ui.strong(&r.machine);
            let mut tiles = r.tiles.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(tr("Tile pictures"));
                if ui.add(egui::TextEdit::singleline(&mut tiles).desired_width(150.0)).changed() {
                    r.tiles = (!tiles.is_empty()).then(|| tiles.clone());
                }
            });
            ui.horizontal(|ui| {
                let there = folder.as_ref().is_some_and(|f| !tiles.is_empty() && f.join(&tiles).is_file());
                if there {
                    if ui.button(tr("Edit in Paint")).on_hover_text(tr("Opens the tile map in Limonite Paint's tile map mode")).clicked()
                        && let Some(f) = &folder
                    {
                        act = Some(GameAct::EditInPaint(f.join(&tiles)));
                    }
                } else if ui.button(tr("Make a tile map")).on_hover_text(tr("Creates a starting tile map beside the game (save the game first), one tile for each tile kind")).clicked() {
                    act = Some(GameAct::MakeTileMap(i));
                }
            });
            if r.machine == "ZX Spectrum 48K" {
                if ui.button(tr("Build release")).on_hover_text(tr("Makes the tape (.tap) and the source it is made from beside the game (save the game first). F9 builds it and runs it on the built-in Spectrum.")).clicked() {
                    act = Some(GameAct::BuildRelease(i));
                }
            } else if r.machine == "ZX Spectrum Next" {
                if ui.button(tr("Build release")).on_hover_text(tr("Makes the Next program (.nex) and the source it is made from beside the game (save the game first). F9 sends it to a Next that is set up, or says where the .nex is: CSpect or a real Next runs it.")).clicked() {
                    act = Some(GameAct::BuildRelease(i));
                }
            } else {
                ui.add_enabled(false, egui::Button::new(tr("Build release"))).on_disabled_hover_text(tr("This machine's release isn't built yet."));
            }
            if tab_runs.is_some() {
                let mut now = tab_runs.as_deref() == Some(r.machine.as_str());
                if ui.checkbox(&mut now, tr("F9 runs this one")).changed() {
                    run_choice = Some(if now { Some(r.machine.clone()) } else { None });
                }
            }
            ui.horizontal(|ui| {
                ui.label(tr("Status bar"));
                ui.selectable_value(&mut r.status, "top".into(), tr("top"));
                ui.selectable_value(&mut r.status, "bottom".into(), tr("bottom"));
            });
            let mut music = r.music.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(tr("Music file"));
                if ui.add(egui::TextEdit::singleline(&mut music).desired_width(150.0)).changed() {
                    r.music = (!music.is_empty()).then_some(music);
                }
            });
            ui.label(tr("More songs, by the name the rules play them with"));
            let mut drop_song = None;
            for (j, (name, file)) in r.songs.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(name).desired_width(90.0));
                    ui.add(egui::TextEdit::singleline(file).desired_width(110.0));
                    if ui.small_button("\u{2715}").clicked() {
                        drop_song = Some(j);
                    }
                });
            }
            if let Some(j) = drop_song {
                r.songs.remove(j);
            }
            if ui.small_button(tr("Add a song")).clicked() {
                r.songs.push((tr("second").to_string(), String::new()));
            }
            let mut title = r.title.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(tr("Title picture"));
                if ui.add(egui::TextEdit::singleline(&mut title).desired_width(150.0)).changed() {
                    r.title = (!title.is_empty()).then_some(title);
                }
            });
            ui.label(tr("Sound effects by event"));
            let mut drop = None;
            for (j, (event, file)) in r.sounds.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(event).desired_width(90.0));
                    ui.add(egui::TextEdit::singleline(file).desired_width(110.0));
                    if ui.small_button("\u{2715}").clicked() {
                        drop = Some(j);
                    }
                });
            }
            if let Some(j) = drop {
                r.sounds.remove(j);
            }
            if ui.small_button(tr("Add a sound")).clicked() {
                r.sounds.push((tr("jump").to_string(), String::new()));
            }
        });
    }
    if let Some(choice) = run_choice {
        tab.run_release = choice;
    }
    if let Some(a) = act {
        tab.acts.push(a);
    }
}

// ---------- Playing ----------

fn play_view(tab: &mut GameTab, ui: &mut Ui, input_on: bool) {
    let Some(mut play) = tab.play.take() else { return };
    let now = ui.input(|i| i.time);
    let keys = if input_on { read_keys(ui) } else { 0 };
    play.advance(&tab.game, now, keys);
    play.audio.feed(play.paused);
    ui.horizontal_wrapped(|ui| {
        if ui.button(if play.paused { tr("Resume") } else { tr("Pause") }).on_hover_text(tr("Resume is F5, step is F10")).clicked() {
            if play.paused {
                play.carry_on();
            } else {
                play.paused = true;
            }
        }
        if ui.button(tr("Step")).on_hover_text(tr("Run one tick and stop (F10)")).clicked() {
            play.step_once(&tab.game, keys);
        }
        if ui.button(tr("Restart the room")).clicked() {
            play.restart_room(&tab.game);
        }
        if ui.button(tr("Restart the game")).clicked() {
            play.restart(&tab.game);
        }
        ui.checkbox(&mut play.record, tr("Record"));
        if ui.add_enabled(!play.recording.is_empty(), egui::Button::new(tr("Save the recording"))).clicked() {
            tab.acts.push(GameAct::SaveRecording);
        }
        if ui.button(tr("Replay a recording")).clicked() {
            tab.acts.push(GameAct::OpenRecording);
        }
        ui.label(tf!("{} ticks recorded", play.recording.len()));
        super::play_ui::sound_controls(&tab.game, &mut play, ui);
    });
    egui::Panel::right("gamekit-play-side").default_size(340.0).size_range(220.0..=720.0).resizable(true).show(ui, |ui| super::play_ui::side_panel(&tab.game, &mut play, ui));
    let space = ui.available_rect_before_wrap();
    let status_h = 26.0;
    let area = Rect::from_min_max(space.min, pos2(space.max.x, space.max.y - status_h));
    let (scale, origin) = fit_room(area, tab.zoom);
    let painter = ui.painter_at(space);
    let border = play.border.map_or(Color32::from_rgb(20, 20, 40), |(c, _)| Color32::from_rgb(if c & 2 != 0 { 220 } else { 30 }, if c & 4 != 0 { 220 } else { 30 }, if c & 1 != 0 { 220 } else { 30 }));
    painter.rect_filled(space, 0.0, border);
    let s: &State = &play.state;
    let view = SceneView { game: &tab.game, cells: &s.cells, look: tab.look_cache.as_ref(), origin, scale };
    view.paint_cells(&painter, false);
    for a in s.actors.iter().filter(|a| a.alive) {
        view.paint_actor(&painter, a.kind, a.x, a.y);
    }
    if !matches!(s.phase, Phase::Dying(n) if n % 6 < 3) {
        view.paint_player(&painter, s.x, s.y, s.facing);
    }
    if s.exit_open {
        painter.rect_stroke(Rect::from_min_size(origin, vec2(PIX_W as f32, PIX_H as f32) * scale), 0.0, Stroke::new(2.0, Color32::from_rgb(80, 220, 120)), egui::StrokeKind::Outside);
    }
    let screen = Rect::from_min_size(origin, vec2(PIX_W as f32, PIX_H as f32) * scale);
    let status: Vec<String> = tab.game.counters.iter().enumerate().filter(|(_, c)| c.show).map(|(i, c)| format!("{} {}", c.name.to_uppercase(), s.vars[i])).collect();
    painter.text(pos2(screen.min.x, screen.max.y + 4.0), Align2::LEFT_TOP, format!("{}   {}", tab.game.rooms[s.room].name, status.join("   ")), FontId::monospace(14.0), Color32::from_rgb(240, 240, 120));
    let headline = match s.phase {
        Phase::GameOver => Some(tr("GAME OVER  (Restart the game)")),
        Phase::Won => Some(tr("YOU WIN  (Restart the game)")),
        _ if play.paused => Some(tr("PAUSED")),
        _ => None,
    };
    if let Some(h) = headline {
        painter.text(screen.center(), Align2::CENTER_CENTER, h, FontId::monospace(20.0 * (scale / 3.0).max(0.8)), Color32::WHITE);
    }
    if let Some((m, _)) = &play.message {
        painter.text(pos2(screen.center().x, screen.min.y + 12.0), Align2::CENTER_TOP, m, FontId::monospace(14.0), Color32::from_rgb(255, 255, 255));
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
    tab.play = Some(play);
}

/// The status line the tab shows in the window's bar.
pub fn status_words(tab: &GameTab) -> String {
    match &tab.play {
        Some(p) => tf!("{} \u{B7} playing \u{B7} room {} \u{B7} tick {}", tab.game.name, p.state.room + 1, p.state.tick),
        None => tf!("{} \u{B7} room {} of {} \u{B7} {} tile kinds", tab.game.name, tab.room + 1, tab.game.rooms.len(), tab.game.kinds.len()),
    }
}
