//! The window's side of pop-outs: moving a tab into a window of its own, drawing each such window every frame with
//! the drawing the main window uses, giving it the keys typed in it, putting it back, and keeping where it was put.
//!
//! A pop-out is an egui viewport. What it shows is held by a key (`popout::Held`), so a document stays in its window
//! as other tabs come and go, and is never drawn in two places at once: the tab strip and the main window skip it.

use super::*;
use crate::popout::{Held, Kept, KeptWhat, Place};
use run_host::SessionKind;

/// The file a project-less layout is kept in, beside the settings and never among them, so a version that doesn't
/// know about pop-outs can't wipe it by rewriting the settings.
fn side_file() -> Option<PathBuf> {
    settings::data_folder().map(|dir| dir.join("popouts.json"))
}

/// What a pop-out's own bar asked for in a frame.
#[derive(Default)]
pub(super) struct Asked {
    pub(super) put_back: bool,
    pub(super) full_screen: Option<bool>,
}

impl Limoniter {
    /// Whether the document at `index` is in a window of its own.
    pub(super) fn doc_popped(&self, index: usize) -> bool {
        self.docs.get(index).is_some_and(|doc| self.popouts.holds_doc(doc.id))
    }

    /// Whether the tab at `index` can go to a window of its own: it's a real file, and the main window keeps another
    /// tab, so it never shows nothing while the one in front is somewhere else.
    pub(super) fn can_pop_out(&self, index: usize) -> bool {
        let Some(doc) = self.docs.get(index) else { return false };
        !doc.placeholder && !self.popouts.holds_doc(doc.id) && self.docs.iter().enumerate().any(|(i, d)| i != index && !d.placeholder && !self.popouts.holds_doc(d.id))
    }

    /// Moves the tab at `index` into a window of its own. False if it can't be.
    pub(super) fn pop_out_doc(&mut self, index: usize, place: Place) -> bool {
        if !self.can_pop_out(index) {
            return false;
        }
        let id = self.docs[index].id;
        self.popouts.add(Held::Doc(id), place);
        self.popouts_live = true;
        let _ = self.settle_front_tab();
        true
    }

    /// Puts a document's window back among the tabs, with its tab in front.
    pub(super) fn put_back_doc(&mut self, id: u64) {
        if self.popouts.remove(Held::Doc(id)).is_some()
            && let Some(at) = self.docs.iter().position(|doc| doc.id == id)
        {
            self.active = at;
            self.pending_focus = true;
        }
    }

    /// The tab in front is always one the main window shows: if it has gone to a window of its own, the nearest one
    /// that hasn't comes forward. Returns the number of the document that was in front if that moved it.
    fn settle_front_tab(&mut self) -> Option<u64> {
        if !self.doc_popped(self.active) {
            return None;
        }
        let was = self.docs[self.active].id;
        let near = |i: &usize| !self.doc_popped(*i) && !self.docs[*i].placeholder;
        let after = (self.active + 1..self.docs.len()).find(near);
        let before = (0..self.active).rev().find(near);
        if let Some(at) = after.or(before) {
            self.active = at;
            self.pending_focus = true;
        }
        Some(was)
    }

    /// Once a frame, before anything is drawn: windows whose document has gone are let go, and the front tab is one
    /// the main window has.
    pub(super) fn popout_settle(&mut self, ctx: &Context) {
        let ids: Vec<u64> = self.docs.iter().map(|doc| doc.id).collect();
        let machines = self.machine_docs();
        self.popouts.retain(|id| ids.contains(&id), |id| machines.contains(&id), self.terminal.is_some(), self.debugging.is_some());
        // Terminals a project had in a window of their own, once they've started.
        if self.terminal.is_some()
            && let Some(place) = self.popouts_waiting_for_terminals.take()
        {
            self.popouts.add(Held::Terminals, place);
            self.popouts_live = true;
        }
        // Something chose a tab that's in a window of its own, such as Open on a file that's there: that window comes forward.
        if let Some(was) = self.settle_front_tab() {
            ctx.send_viewport_cmd_to(Self::popout_viewport(was), egui::ViewportCommand::Focus);
        }
        // Without a project, the windows the last run left open come back, for the files that are open at the start.
        if !self.popouts_started && self.screenshot.is_none() {
            self.popouts_started = true;
            if self.project.is_none() {
                self.popouts_from_side_file();
            }
        }
    }

    pub(super) fn popout_viewport(id: u64) -> egui::ViewportId {
        Self::popout_viewport_of(Held::Doc(id))
    }

    /// The documents that have a built-in machine running, whose screens can go to a window of their own.
    pub(super) fn machine_docs(&self) -> Vec<u64> {
        self.running
            .sessions
            .iter()
            .filter_map(|s| match &s.kind {
                SessionKind::BuiltIn { doc_id, .. } | SessionKind::Atari2600 { doc_id, .. } | SessionKind::Vectrex { doc_id, .. } | SessionKind::Micro { doc_id, .. } | SessionKind::Teaching { doc_id, .. } | SessionKind::Retro { doc_id, .. } | SessionKind::Acorn { doc_id, .. } | SessionKind::Archimedes { doc_id, .. } | SessionKind::Mac { doc_id, .. } | SessionKind::Pc { doc_id, .. } | SessionKind::Amiga { doc_id, .. } => Some(*doc_id),
                SessionKind::App { .. } => None,
            })
            .collect()
    }

    /// Whether the machine of the document in front is in a window of its own, so the main window leaves it out.
    pub(super) fn front_machine_popped(&self) -> bool {
        self.docs.get(self.active).is_some_and(|doc| self.popouts.holds_machine(doc.id) || self.machine_full_screen(doc.id))
    }

    /// Moves the terminals, a machine's screen or the debugger into a window of its own, or back.
    pub(super) fn pop_out_panel(&mut self, held: Held) {
        if self.popouts.add(held, Place::default()) {
            self.popouts_live = true;
        }
    }

    pub(super) fn put_back_panel(&mut self, held: Held) {
        self.popouts.remove(held);
    }

    /// What a window is called, and how big it opens when nothing is known about it.
    fn popout_title(&self, held: Held) -> Option<(String, egui::Vec2)> {
        Some(match held {
            Held::Doc(id) => (format!("{} - Limoniter", self.docs.iter().find(|d| d.id == id)?.name()), egui::vec2(900.0, 640.0)),
            Held::Terminals => (crate::i18n::tf!("{} - Limoniter", crate::i18n::tr("Terminals")), egui::vec2(860.0, 340.0)),
            Held::Machine(id) => (crate::i18n::tf!("{} - Limoniter", crate::i18n::tf!("Machine: {}", self.docs.iter().find(|d| d.id == id)?.name())), egui::vec2(600.0, 700.0)),
            Held::Debugger => (crate::i18n::tf!("{} - Limoniter", crate::i18n::tr("Debugger")), egui::vec2(420.0, 640.0)),
        })
    }

    fn popout_viewport_of(held: Held) -> egui::ViewportId {
        egui::ViewportId::from_hash_of(("limoniter-pop-out", held))
    }

    /// Draws every pop-out, each in a viewport of its own, and does what each asked for.
    pub(super) fn draw_popouts(&mut self, ctx: &Context) {
        let windows: Vec<(Held, Place, bool)> = self.popouts.list.iter().map(|p| (p.held, p.place, p.focused)).collect();
        // A picture of the window for the documentation shows the pop-outs as floating windows inside it, as nothing
        // can read another window's pixels back, and no extra window is opened.
        if self.screenshot.is_some() && !windows.is_empty() && !ctx.embed_viewports() {
            ctx.set_embed_viewports(true);
        }
        let mut back = Vec::new();
        for (held, place, focused) in windows {
            let Some((title, size)) = self.popout_title(held) else { continue };
            let mut builder = egui::ViewportBuilder::default().with_title(title).with_inner_size(place.size.map_or(size, |s| egui::vec2(s[0] as f32, s[1] as f32))).with_min_inner_size([240.0, 160.0]).with_app_id("com.limoniter.Limoniter");
            if let Some(icon) = crate::window_icon() {
                builder = builder.with_icon(icon);
            }
            if let Some(p) = place.position {
                builder = builder.with_position(egui::pos2(p[0] as f32, p[1] as f32));
            }
            builder = builder.with_maximized(place.maximised).with_fullscreen(place.full_screen);
            let mut asked = Asked::default();
            let mut seen = place;
            let viewport = Self::popout_viewport_of(held);
            ctx.show_viewport_immediate(viewport, builder, |ui, _class| {
                let ctx = ui.ctx().clone();
                if ctx.input(|i| i.viewport().close_requested()) {
                    asked.put_back = true;
                    return;
                }
                seen = Self::seen_place(&ctx, seen);
                self.popout_frame(ui, held, !focused, &mut asked);
                self.full_screen_question(&ctx);
            });
            if asked.put_back {
                back.push(held);
                continue;
            }
            if let Some(on) = asked.full_screen {
                ctx.send_viewport_cmd_to(viewport, egui::ViewportCommand::Fullscreen(on));
            }
            if let Some(kept) = self.popouts.list.iter_mut().find(|p| p.held == held) {
                kept.focused = true;
                kept.place = seen;
            }
        }
        for held in back {
            match held {
                Held::Doc(id) => self.put_back_doc(id),
                other => self.put_back_panel(other),
            }
        }
    }

    /// What's drawn in one window.
    pub(super) fn popout_frame(&mut self, ui: &mut Ui, held: Held, fresh: bool, asked: &mut Asked) {
        match held {
            Held::Doc(id) => self.popout_doc_frame(ui, id, fresh, asked),
            Held::Terminals => self.popout_panels_frame(ui, held, None, fresh, asked),
            Held::Machine(id) => self.popout_panels_frame(ui, held, Some(id), fresh, asked),
            Held::Debugger => self.popout_panels_frame(ui, held, None, fresh, asked),
        }
    }

    /// A panel in a window: its bar, then the panel as the main window draws it, with the rest left as the editor's
    /// background. A machine's document stands in as the one in front for the frame, as it does for a document's window.
    fn popout_panels_frame(&mut self, ui: &mut Ui, held: Held, machine_of: Option<u64>, fresh: bool, asked: &mut Asked) {
        let ctx = ui.ctx().clone();
        let main_front = self.docs.get(self.active).map(|doc| doc.id);
        if let Some(at) = machine_of.and_then(|id| self.docs.iter().position(|doc| doc.id == id)) {
            self.active = at;
        }
        if fresh {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let name = self.popout_title(held).map(|(t, _)| t.trim_end_matches(" - Limoniter").to_string()).unwrap_or_default();
        self.popout_bar(ui, name, asked);
        // The debugger's own F11 is Step in.
        if held == Held::Terminals && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            asked.full_screen = Some(!ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)));
        }
        match held {
            Held::Terminals => self.terminal_panel(ui),
            Held::Debugger => self.debug_panel(ui),
            _ => {
                if machine_of.is_some_and(|id| self.machine_full_screen(id)) {
                    self.full_screen_elsewhere(ui);
                } else {
                    // Its full screen is the picture alone, so this window has none of its own.
                    if asked.full_screen.take().is_some() || crate::full_screen::key(&ctx, true) {
                        crate::full_screen::ask(&ctx);
                    }
                    self.machine_panels(ui, true);
                }
            }
        }
        // A Mac's panel fills the window already.
        if !matches!(held, Held::Machine(id) if self.mac_of(id).is_some() && !self.machine_full_screen(id)) {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::editor_back())).show(ui, |_| {});
        }
        self.active = main_front.and_then(|front| self.docs.iter().position(|doc| doc.id == front)).unwrap_or(0);
    }

    /// Where a window is now, in whole points. Its place and size are kept as they were while it's maximised or full
    /// screen, so putting it back to a normal window goes where it was.
    pub(super) fn seen_place(ctx: &Context, before: Place) -> Place {
        ctx.input(|i| {
            let info = i.viewport();
            let (maximised, full_screen) = (info.maximized.unwrap_or(false), info.fullscreen.unwrap_or(false));
            let mut place = Place { maximised, full_screen, ..before };
            if !maximised && !full_screen {
                if let Some(outer) = info.outer_rect {
                    place.position = Some([outer.min.x.round() as i32, outer.min.y.round() as i32]);
                }
                if let Some(inner) = info.inner_rect {
                    place.size = Some([inner.width().round() as i32, inner.height().round() as i32]);
                }
            }
            place
        })
    }

    /// What's drawn in a document's window: a bar with its name and the ways back, and the document as the main window
    /// draws it. For this frame the document stands in as the one in front, so its keys, its commands and its
    /// menus' choices are about it; the main window's own is put back after.
    pub(super) fn popout_doc_frame(&mut self, ui: &mut Ui, id: u64, fresh: bool, asked: &mut Asked) {
        let ctx = ui.ctx().clone();
        let Some(index) = self.docs.iter().position(|doc| doc.id == id) else { return };
        let main_front = self.docs.get(self.active).map(|doc| doc.id);
        self.active = index;
        self.prepare_front_doc();
        charset_widths(&self.docs[index].text.format);
        self.apply_tab_size();
        self.apply_source_view();
        if fresh {
            let pane = self.docs[index].split.as_ref().map_or(0, |split| split.active);
            ctx.memory_mut(|m| m.request_focus(views::pane_id(pane)));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // Keys typed in this window are for what's in it.
        // Full screen is for this window, not the main one's.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            asked.full_screen = Some(!ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)));
        }
        self.vim_keys(ui, &ctx);
        self.paint_keys(ui);
        self.tracker_keys(ui);
        self.sound_keys(ui);
        self.chip_keys(ui);
        self.gamekit_keys(ui);
        self.keyboard_routes(&ctx);
        self.shortcuts(ui);
        // A command from those keys may have taken the document away.
        if let Some(now) = self.docs.iter().position(|doc| doc.id == id) {
            self.active = now;
            let name = format!("{}{}", self.docs[now].name(), if self.docs[now].is_modified() { " \u{25CF}" } else { "" });
            self.popout_bar(ui, name, asked);
            let view = self.text_view_options();
            let input_on = self.script.is_none() && matches!(self.dialog, Dialog::None) && self.pending.is_none() && !self.docs[now].is_busy();
            let mut command = None;
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::editor_back())).show(ui, |ui| {
                command = self.central(ui, false, view, input_on);
            });
            self.run_context_command(command, ui);
            if let Some(now) = self.docs.iter().position(|doc| doc.id == id) {
                if let Some(notice) = self.docs[now].text.notice.take() {
                    self.message("Limoniter", notice);
                }
                if let Some(notice) = self.docs[now].hex.notice.take() {
                    self.message("Limoniter", notice);
                }
            }
        }
        self.active = main_front.and_then(|front| self.docs.iter().position(|doc| doc.id == front)).unwrap_or(0);
    }

    /// The bar along the top of a window: the file's name, a button for full screen and one to put it back. A
    /// right-click on it offers the same.
    fn popout_bar(&mut self, ui: &mut Ui, name: String, asked: &mut Asked) {
        let full = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
        let bar = egui::Panel::top("pop-out-bar").show_separator_line(true).frame(egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin { left: 8, right: 8, top: 3, bottom: 3 })).show(ui, |ui| {
            let whole = ui.interact(ui.max_rect(), ui.scope_id().with("pop-out-bar-click"), egui::Sense::click());
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).color(theme::text()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(crate::i18n::tr("Put back")).on_hover_text(crate::i18n::tr("Put this back in the main window, among the tabs")).clicked() {
                        asked.put_back = true;
                    }
                    let label = if full { crate::i18n::tr("Leave full screen") } else { crate::i18n::tr("Full screen") };
                    if ui.small_button(label).on_hover_text(crate::i18n::tr("This window fills its monitor")).clicked() {
                        asked.full_screen = Some(!full);
                    }
                });
            });
            whole
        });
        crate::fit::context_menu(&bar.inner, |ui| {
            if ui.button(crate::i18n::tr("Put back in the main window")).clicked() {
                asked.put_back = true;
                ui.close();
            }
            let label = if full { crate::i18n::tr("Leave full screen") } else { crate::i18n::tr("Full screen") };
            if ui.button(label).clicked() {
                asked.full_screen = Some(!full);
                ui.close();
            }
        });
    }

    /// The tabs that are in windows of their own, as they're kept: by file, as only those can be found again.
    pub(super) fn popouts_kept(&self) -> Vec<Kept> {
        self.popouts
            .list
            .iter()
            .filter_map(|p| match p.held {
                Held::Doc(id) => Some(Kept { what: KeptWhat::File(self.docs.iter().find(|doc| doc.id == id)?.path.clone()?), place: p.place }),
                Held::Terminals => Some(Kept { what: KeptWhat::Terminals, place: p.place }),
                Held::Machine(_) | Held::Debugger => None,
            })
            .collect()
    }

    /// Opens the windows that were kept, for each file that's open now.
    pub(super) fn restore_popouts(&mut self, kept: &[Kept]) {
        for k in kept {
            match &k.what {
                KeptWhat::File(file) => {
                    if let Some(at) = self.docs.iter().position(|doc| doc.path.as_deref() == Some(file.as_path())) {
                        self.pop_out_doc(at, k.place);
                    }
                }
                // The terminals start a little after the files, so their window waits for them.
                KeptWhat::Terminals => self.popouts_waiting_for_terminals = Some(k.place),
            }
        }
    }

    /// Without a project, the windows are kept in a file of their own, and opened again from it at the start.
    pub(super) fn popouts_from_side_file(&mut self) {
        let Some(text) = side_file().and_then(|path| std::fs::read_to_string(path).ok()) else { return };
        let value = serde_json::from_str::<serde_json::Value>(&text).ok();
        let kept = crate::popout::from_json(value.as_ref(), None);
        self.restore_popouts(&kept);
    }

    /// Writes the layout where it's kept when it has changed: into the open project (saved with it), or the side file.
    pub(super) fn save_popouts_if_changed(&mut self) {
        let kept = self.popouts_kept();
        if let Some(project) = &mut self.project {
            project.popouts = kept;
            return;
        }
        let text = crate::popout::to_json(&kept, None).to_string();
        if text == self.popouts_saved || (!self.popouts_live && kept.is_empty()) {
            return;
        }
        if self.screenshot.is_none()
            && let Some(path) = side_file()
        {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, &text);
        }
        self.popouts_saved = text;
    }
}
