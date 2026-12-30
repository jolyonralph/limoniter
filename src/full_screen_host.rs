//! The window's side of a machine's full screen: which monitor, asked with a plan of them when there's more than one
//! and remembered if wished; the window on it, with the machine's picture alone; and the way back.
//!
//! The machine goes back to where it was shown, whether that's beside its file, in a window of its own or in the
//! Machines panel: each of those leaves it out while it's full screen.

use super::*;
use crate::full_screen::{self, Monitor};
use crate::i18n::{tf, tr};
use run_host::SessionKind;
use std::time::Instant;

/// How long the words about leaving stay.
const HINT: Duration = Duration::from_secs(5);

struct On {
    doc: u64,
    monitor: usize,
    /// The window it was asked for in, which has the keyboard again after.
    from: egui::ViewportId,
    since: Instant,
    looked: Instant,
    /// Its window has been asked to come to the front.
    shown: bool,
    bar: bool,
}

#[derive(Default)]
pub(super) struct FullScreen {
    list: Vec<Monitor>,
    /// The one Limoniter's main window is on.
    here: Option<usize>,
    asked: Option<(u64, egui::ViewportId)>,
    choosing: Option<(u64, egui::ViewportId)>,
    remember: bool,
    kept: Option<Monitor>,
    read: bool,
    on: Option<On>,
    /// The machine whose monitor was unplugged.
    lost: Option<u64>,
}

/// Kept beside the settings and never among them, so an older version can't drop it by rewriting them.
fn side_file() -> Option<PathBuf> {
    settings::data_folder().map(|dir| dir.join("full-screen.json"))
}

fn viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("limoniter-machine-full-screen")
}

/// What a monitor is called: the names systems give them say little.
fn name_of(n: usize, monitor: &Monitor) -> String {
    tf!("Monitor {}: {} \u{D7} {}", n + 1, monitor.size[0], monitor.size[1])
}

impl Limoniter {
    pub(super) fn machine_full_screen(&self, doc: u64) -> bool {
        self.full_screen_machine.on.as_ref().is_some_and(|on| on.doc == doc)
    }

    /// Every machine's panel, for the one that belongs to the document in front, and then full screen if it asked.
    pub(super) fn machine_panels(&mut self, ui: &mut Ui, fill: bool) {
        self.machine_panel(ui);
        self.atari2600_panel(ui);
        self.retro_panel(ui);
        self.vectrex_panel(ui);
        self.micro_panel(ui);
        self.acorn_panel(ui);
        self.archimedes_panel(ui);
        self.mac_panel(ui, fill);
        self.pc_panel(ui);
        self.built_in_amiga_panel(ui);
        self.teaching_panel(ui);
        self.full_screen_asked(ui.ctx());
    }

    /// Takes up what a panel's button or F11 asked, for the machine of the document in front.
    pub(super) fn full_screen_asked(&mut self, ctx: &Context) {
        if !full_screen::take_asked(ctx) {
            return;
        }
        let Some(doc) = self.docs.get(self.active).map(|d| d.id).filter(|id| self.machine_docs().contains(id)) else { return };
        self.machine_lets_go(doc, ctx);
        self.full_screen_machine.asked = Some((doc, ctx.viewport_id()));
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    /// The mouse and the keys a machine is holding in this window are let go before it's drawn in another.
    fn machine_lets_go(&mut self, doc: u64, ctx: &Context) {
        for session in &mut self.running.sessions {
            match &mut session.kind {
                SessionKind::Retro { machine, doc_id, .. } if *doc_id == doc => machine.leave_window(ctx),
                SessionKind::Archimedes { machine, doc_id, .. } if *doc_id == doc => machine.leave_window(ctx),
                SessionKind::Mac { machine, doc_id, .. } if *doc_id == doc => machine.leave_window(ctx),
                SessionKind::Pc { machine, doc_id, .. } if *doc_id == doc => machine.leave_window(ctx),
                SessionKind::Amiga { machine, doc_id, .. } if *doc_id == doc => machine.leave_window(ctx),
                _ => {}
            }
        }
    }

    fn read_kept_monitor(&mut self) {
        let state = &mut self.full_screen_machine;
        if !std::mem::replace(&mut state.read, true) {
            state.kept = side_file().and_then(|path| std::fs::read_to_string(path).ok()).and_then(|text| Monitor::from_json(serde_json::from_str::<serde_json::Value>(&text).ok()?.get("monitor")?));
        }
    }

    fn keep_monitor(&mut self, monitor: Option<Monitor>) {
        if self.full_screen_machine.kept == monitor {
            return;
        }
        self.full_screen_machine.kept = monitor;
        if let Some(path) = side_file() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let kept = self.full_screen_machine.kept.as_ref().map(Monitor::to_json);
            let _ = std::fs::write(path, serde_json::json!({ "monitor": kept }).to_string());
        }
    }

    /// Before each frame: the monitors are looked at if they're wanted, which only the main window can do.
    pub(super) fn full_screen_look(&mut self, frame: &eframe::Frame) {
        let state = &mut self.full_screen_machine;
        let stale = state.on.as_mut().is_some_and(|on| {
            let stale = on.looked.elapsed() > Duration::from_secs(2);
            if stale {
                on.looked = Instant::now();
            }
            stale
        });
        if state.asked.is_none() && !stale {
            return;
        }
        let Some(window) = frame.winit_window() else { return };
        let here = window.current_monitor();
        let (mut list, mut at) = (Vec::new(), None);
        for (n, m) in window.available_monitors().enumerate() {
            if here.as_ref() == Some(&m) {
                at = Some(n);
            }
            list.push(Monitor { name: m.name().unwrap_or_default(), position: [m.position().x, m.position().y], size: [m.size().width, m.size().height] });
        }
        self.full_screen_monitors(list, at);
    }

    /// The monitors there are now: one that's gone takes its full screen with it.
    pub(super) fn full_screen_monitors(&mut self, list: Vec<Monitor>, here: Option<usize>) {
        let state = &mut self.full_screen_machine;
        if let Some(on) = &mut state.on
            && let Some(was) = state.list.get(on.monitor)
        {
            match full_screen::find(&list, was) {
                Some(now) => on.monitor = now,
                None => state.lost = state.on.take().map(|on| on.doc),
            }
        }
        (state.list, state.here) = (list, here);
    }

    /// Each frame, once the monitors are known: goes to full screen, asks which monitor first, or lets it go.
    pub(super) fn full_screen_step(&mut self, ctx: &Context) {
        if let Some(doc) = self.full_screen_machine.lost.take() {
            self.machine_lets_go(doc, ctx);
        }
        let running = self.machine_docs();
        let state = &mut self.full_screen_machine;
        if state.on.as_ref().is_some_and(|on| !running.contains(&on.doc)) {
            state.on = None;
        }
        if state.choosing.is_some_and(|(doc, _)| !running.contains(&doc)) {
            state.choosing = None;
        }
        let Some((doc, from)) = state.asked.take() else { return };
        self.read_kept_monitor();
        let state = &mut self.full_screen_machine;
        let kept = state.kept.as_ref().and_then(|m| full_screen::find(&state.list, m));
        if state.list.len() < 2 {
            self.full_screen_on(doc, 0, from);
        } else if let Some(monitor) = kept {
            self.full_screen_on(doc, monitor, from);
        } else {
            state.remember = false;
            state.choosing = Some((doc, from));
        }
    }

    fn full_screen_on(&mut self, doc: u64, monitor: usize, from: egui::ViewportId) {
        let now = Instant::now();
        self.full_screen_machine.choosing = None;
        self.full_screen_machine.on = Some(On { doc, monitor, from, since: now, looked: now, shown: false, bar: false });
    }

    /// The box that asks which monitor, in the window full screen was asked for in.
    pub(super) fn full_screen_question(&mut self, ctx: &Context) {
        let Some((doc, from)) = self.full_screen_machine.choosing.filter(|(_, from)| *from == ctx.viewport_id()) else { return };
        let (list, here) = (self.full_screen_machine.list.clone(), self.full_screen_machine.here);
        let mut remember = self.full_screen_machine.remember;
        // The keys are the box's now, and not the machine's.
        full_screen::take_keys(ctx);
        let mut picked = ctx.input(|i| (0..list.len().min(9)).find(|n| i.key_pressed([egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9][*n])));
        let mut cancel = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        crate::fit::Dialog::new(tr("Full screen")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(tr("Which monitor should it fill? Click one, or press its number."));
            ui.add_space(6.0);
            let (all, _) = ui.allocate_exact_size(egui::vec2(420.0, 170.0), egui::Sense::hover());
            for (n, place) in full_screen::plan(&list, all.size()).into_iter().enumerate() {
                let rect = place.translate(all.min.to_vec2()).shrink(2.0);
                let response = ui.interact(rect, ui.scope_id().with(("monitor", n)), egui::Sense::click()).on_hover_text(list[n].name.as_str());
                crate::access::named(&response, egui::Role::Button, &name_of(n, &list[n]));
                let back = if response.hovered() || response.has_focus() { theme::mix(theme::field(), theme::accent(), 0.35) } else { theme::field() };
                ui.painter().rect(rect, 4.0, back, egui::Stroke::new(if here == Some(n) { 2.0 } else { 1.0 }, if here == Some(n) { theme::accent() } else { theme::text_faint() }), egui::StrokeKind::Inside);
                let painter = ui.painter().with_clip_rect(rect);
                painter.text(rect.center() - egui::vec2(0.0, 10.0), egui::Align2::CENTER_CENTER, n + 1, egui::FontId::proportional(26.0), theme::text());
                painter.text(rect.center() + egui::vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, format!("{} \u{D7} {}", list[n].size[0], list[n].size[1]), egui::FontId::proportional(12.0), theme::text_dim());
                if here == Some(n) {
                    painter.text(rect.center() + egui::vec2(0.0, 30.0), egui::Align2::CENTER_CENTER, tr("Limoniter is here"), egui::FontId::proportional(11.0), theme::text_faint());
                }
                if response.clicked() {
                    picked = Some(n);
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut remember, tr("Remember this monitor")).on_hover_text(tr("Goes straight to it from then on, for every machine. In full screen, move the pointer to the top of the screen to choose another or be asked again."));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| cancel |= ui.button(tr("Cancel")).clicked());
            });
        });
        self.full_screen_machine.remember = remember;
        if let Some(n) = picked {
            if remember {
                self.keep_monitor(Some(list[n].clone()));
            }
            self.full_screen_on(doc, n, from);
        } else if cancel {
            self.full_screen_machine.choosing = None;
        }
    }

    /// The window that fills the monitor.
    pub(super) fn draw_full_screen(&mut self, ctx: &Context) {
        self.full_screen_question(ctx);
        let Some(on) = &mut self.full_screen_machine.on else { return };
        let (doc, monitor, from) = (on.doc, on.monitor, on.from);
        let first = !std::mem::replace(&mut on.shown, true);
        let Some(name) = self.docs.iter().find(|d| d.id == doc).map(Document::name) else { return };
        if self.screenshot.is_some() && !ctx.embed_viewports() {
            ctx.set_embed_viewports(true);
        }
        let mut builder = egui::ViewportBuilder::default().with_title(tf!("{} - Limoniter", name)).with_app_id("com.limoniter.Limoniter");
        builder = if self.full_screen_machine.list.is_empty() { builder.with_fullscreen(true) } else { builder.with_monitor(monitor) };
        if let Some(icon) = crate::window_icon() {
            builder = builder.with_icon(icon);
        }
        let mut leave = false;
        ctx.show_viewport_immediate(viewport(), builder, |ui, _class| {
            let ctx = ui.ctx().clone();
            if first {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                full_screen::give_keys(&ctx, ctx.viewport_id());
            }
            leave = ctx.input(|i| i.viewport().close_requested()) | self.full_screen_frame(ui, doc);
            if leave {
                self.machine_lets_go(doc, &ctx);
            }
        });
        if leave {
            self.full_screen_machine.on = None;
            full_screen::give_keys(ctx, from);
            ctx.send_viewport_cmd_to(from, egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }
    }

    /// What's drawn in it. True to leave.
    pub(super) fn full_screen_frame(&mut self, ui: &mut Ui, doc: u64) -> bool {
        let ctx = ui.ctx().clone();
        let mut leave = full_screen::key(&ctx, true);
        let main_front = self.docs.get(self.active).map(|d| d.id);
        let Some(at) = self.docs.iter().position(|d| d.id == doc) else { return true };
        self.active = at;
        full_screen::set_drawing(&ctx, true);
        self.machine_panels(ui, true);
        full_screen::set_drawing(&ctx, false);
        // Its own button was hidden behind the picture, so nothing in here asks for full screen again.
        self.full_screen_machine.asked = None;
        self.active = main_front.and_then(|front| self.docs.iter().position(|d| d.id == front)).unwrap_or(0);
        leave |= self.full_screen_bar(&ctx);
        leave
    }

    /// The bar at the top, there while the pointer is; and for the first few seconds, how to leave.
    fn full_screen_bar(&mut self, ctx: &Context) -> bool {
        let whole = ctx.content_rect();
        let kept = self.full_screen_machine.kept.clone();
        let state = &mut self.full_screen_machine;
        let Some(on) = &mut state.on else { return false };
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let deep = if on.bar { 44.0 } else { 3.0 };
        // A mouse that a machine is holding isn't the person's pointer.
        let holding = self.running.sessions.iter().find_map(|s| match &s.kind {
            SessionKind::Amiga { machine, doc_id, .. } => (*doc_id == on.doc && machine.holds_mouse()).then_some("F12"),
            SessionKind::Pc { machine, doc_id, .. } => (*doc_id == on.doc && machine.holds_mouse()).then_some("F12"),
            SessionKind::Retro { machine, doc_id, .. } => (*doc_id == on.doc && machine.holds_mouse()).then_some("F12"),
            SessionKind::Mac { machine, doc_id, .. } => (*doc_id == on.doc && machine.holds_mouse()).then_some("Esc"),
            SessionKind::Archimedes { machine, doc_id, .. } => (*doc_id == on.doc && machine.holds_mouse()).then_some("Esc"),
            _ => None,
        });
        let own_f11 = self.running.sessions.iter().any(|s| matches!(&s.kind, SessionKind::Archimedes { doc_id, .. } | SessionKind::Retro { doc_id, .. } if *doc_id == on.doc));
        on.bar = holding.is_none() && pointer.is_some_and(|p| p.y <= whole.top() + deep);
        let hint = on.since.elapsed() < HINT;
        if hint {
            ctx.request_repaint_after(HINT - on.since.elapsed());
        }
        if !on.bar && !hint {
            return false;
        }
        let key = if own_f11 { "Ctrl+F11" } else { "F11" };
        let (bar, monitor) = (on.bar, on.monitor);
        let (mut leave, mut to, mut remember) = (false, None, None);
        let shown = egui::Area::new(egui::Id::unique("machine-full-screen-bar")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_TOP, [0.0, 0.0]).show(ctx, |ui| {
            egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
                if !bar {
                    let words = if let Some(free) = holding { tf!("{key} leaves full screen, and {free} lets go of the mouse.") } else { tf!("{key} leaves full screen. Move the pointer up here for more.") };
                    ui.label(RichText::new(words).color(theme::text()));
                    return;
                }
                ui.horizontal(|ui| {
                    leave = ui.button(tr("Leave full screen")).on_hover_text(key).clicked();
                    if state.list.len() > 1 {
                        ui.separator();
                        for (n, m) in state.list.iter().enumerate() {
                            if ui.selectable_label(n == monitor, name_of(n, m)).on_hover_text(m.name.as_str()).clicked() && n != monitor {
                                to = Some(n);
                            }
                        }
                        ui.separator();
                        let mut tick = kept.as_ref().and_then(|k| full_screen::find(&state.list, k)) == Some(monitor);
                        if ui.checkbox(&mut tick, tr("Remember this monitor")).on_hover_text(tr("Goes straight to it from then on, for every machine. Without it you're asked each time.")).changed() {
                            remember = Some(tick);
                        }
                    }
                });
            });
        });
        ctx.move_to_top(shown.response.layer_id);
        if let Some(n) = to {
            on.monitor = n;
            // One that's remembered stays so: it's the new one now.
            if kept.is_some() {
                remember = Some(true);
            }
        }
        let now = state.list.get(on.monitor).cloned();
        match remember {
            Some(true) => self.keep_monitor(now),
            Some(false) => self.keep_monitor(None),
            None => {}
        }
        leave
    }

    /// Said where the machine was, while it's full screen.
    pub(super) fn full_screen_elsewhere(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            ui.label(RichText::new(tr("The machine is full screen.")).color(theme::text_dim()));
            if ui.button(tr("Leave full screen")).clicked() {
                self.full_screen_machine.on = None;
            }
        });
    }

    /// For a picture: the question with three monitors made up for it ("ask"), or full screen itself ("on").
    pub(super) fn full_screen_for_screenshot(&mut self, value: &str) {
        let monitor = |name: &str, x: i32, y: i32, w: u32, h: u32| Monitor { name: name.into(), position: [x, y], size: [w, h] };
        self.full_screen_monitors(vec![monitor("1", 0, 0, 2560, 1440), monitor("2", 2560, 180, 1920, 1080), monitor("3", -1080, 0, 1080, 1920)], Some(0));
        let doc = self.docs[self.active].id;
        if value == "ask" {
            self.full_screen_machine.choosing = Some((doc, egui::ViewportId::ROOT));
        } else {
            self.full_screen_on(doc, 1, egui::ViewportId::ROOT);
        }
    }

    #[cfg(test)]
    pub(super) fn kept_monitor(&self) -> Option<&Monitor> {
        self.full_screen_machine.kept.as_ref()
    }

    #[cfg(test)]
    pub(super) fn choosing_monitor(&self) -> bool {
        self.full_screen_machine.choosing.is_some()
    }
}

#[cfg(test)]
#[path = "full_screen_host_tests.rs"]
mod tests;
