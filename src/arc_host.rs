//! The window's side of the built-in Acorn Archimedes: a panel beside the disc it was run from, as the built-in BBC
//! Micro has, with its screen, which takes the keyboard when clicked and whose pointer goes where the PC's is over it.
//! A game that puts its pointer away has the mouse held for it while it's played, and Esc lets it go. The panel has
//! which RISC OS is in and how much memory, its two drives, and the debugger: the registers, stepping and
//! breakpoints. With no RISC OS chosen yet, it asks for one.

use super::run_host::{Session, SessionKind};
use super::*;
use crate::arc_machine::{Archimedes, Floppy, keys};
use crate::arc_roms::Os;
use crate::i18n::{tf, tr};
use crate::running::{Format, Machine, Runnable};
use std::time::{Duration, Instant};

pub(super) const TARGET_NAME: &str = "Built-in Archimedes";

/// Frames a pointer has to be out before a mouse held for a game is let go, as one may show for a moment.
const POINTER_BACK: u32 = 50;

/// Whether the built-in Archimedes takes this; if not, why not.
pub(super) fn takes(run: &Runnable) -> Result<(), String> {
    if run.machine != Machine::Archimedes {
        return Err(tf!("The built-in Archimedes doesn't run {} programs.", run.machine.name()));
    }
    match run.format {
        Format::Absolute | Format::RiscBasic => Ok(()),
        Format::Adf if run.bytes.len() > crate::arc_machine::LARGEST => Err(tr("The built-in Archimedes' drive takes 800K discs, and this is a 1.6 MB one.").into()),
        Format::Adf => Ok(()),
        _ => Err(tf!("The built-in Archimedes doesn't take .{} files.", run.format.ending())),
    }
}

/// What goes in its drive: a disc as it is, or a disc made with an application on it that runs the program.
fn on_a_disc(run: Runnable) -> Result<Runnable, String> {
    let kind = match run.format {
        Format::Absolute => crate::archimedes_run::ABSOLUTE,
        Format::RiscBasic => crate::archimedes_run::BASIC,
        _ => return Ok(run),
    };
    let stem = run.name.rsplit_once(',').map_or(run.name.as_str(), |(stem, _)| stem);
    crate::archimedes_run::runnable(stem, kind, &run.bytes)
}

/// Whether the PC's mouse is the machine's alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Hold {
    #[default]
    No,
    /// For a program with no pointer out, until it has one again.
    ForNow,
    /// Asked for with the button, until it's let go.
    ByHand,
}

/// One that's switched on.
pub(super) struct Running {
    machine: Box<Archimedes>,
    os: &'static Os,
    hold: Hold,
    /// Frames its pointer has been out while the mouse is held.
    pointer_out: u32,
    had_keys: bool,
    /// When what its battery keeps was last written down.
    kept: Instant,
    /// Where drive 1's disc came from, by name.
    second: Option<String>,
    break_at: String,
}

impl Running {
    /// What programs have set in the clock chip's memory is written down, every so often while it runs and as it goes.
    fn keep_battery(&mut self) {
        // A machine still putting its usual settings in a blank memory has nothing to keep yet.
        let cmos = &mut self.machine.board.cmos;
        if cmos.changed && !cmos.settling {
            cmos.changed = false;
            crate::arc_roms::keep_battery(self.os, &cmos.memory);
        }
        self.kept = Instant::now();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.keep_battery();
    }
}

/// The machine in the panel: switched on, or waiting for a RISC OS to be chosen.
pub(super) enum ArcRun {
    Running(Running),
    NeedsRoms,
}

impl ArcRun {
    /// Lets go of the mouse and keys before it's drawn in another window.
    pub(super) fn leave_window(&mut self, ctx: &Context) {
        if let ArcRun::Running(on) = self {
            on.let_go(ctx);
        }
    }

    pub(super) fn holds_mouse(&self) -> bool {
        matches!(self, ArcRun::Running(on) if on.hold != Hold::No)
    }

    /// Switches it on with the disc in drive 0, if there's a RISC OS; `afresh` forgets what its battery kept.
    fn start(run: &Runnable, speaker: Option<crate::speaker::Speaker>, afresh: bool) -> Result<ArcRun, String> {
        takes(run)?;
        let disc = Floppy::from_image(&run.bytes)?;
        let chosen = crate::arc_roms::chosen();
        let Some(os) = chosen.version() else { return Ok(ArcRun::NeedsRoms) };
        let rom = crate::arc_roms::rom(os)?;
        let battery = if afresh { None } else { crate::arc_roms::battery(os) };
        let mut machine = Archimedes::new(&rom, usize::from(chosen.megabytes.unwrap_or(4)) << 20, battery, speaker);
        machine.board.fdc.insert(0, Some(disc));
        if crate::arc_machine::starts_by_itself(&run.bytes) {
            machine.start_from_disc();
        }
        Ok(ArcRun::Running(Running { machine: Box::new(machine), os, hold: Hold::No, pointer_out: 0, had_keys: false, kept: Instant::now(), second: None, break_at: String::new() }))
    }

    pub(super) fn heard(&self) -> bool {
        matches!(self, ArcRun::Running(on) if on.machine.heard())
    }

    pub(super) fn hush(&self, on: bool) {
        if let ArcRun::Running(running) = self {
            running.machine.hush(on);
        }
    }
}

/// The key of its keyboard where a PC's is. Copy, which a PC's hasn't got, is End, as on the other Acorns.
fn matrix_key(key: egui::Key) -> Option<u8> {
    use egui::Key;
    use keys::matrix;
    const FUNCTIONS: [Key; 12] = [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12];
    if let Some(n) = FUNCTIONS.iter().position(|k| *k == key) {
        return Some(matrix::ESCAPE + 1 + n as u8);
    }
    Some(match key {
        Key::Escape => matrix::ESCAPE,
        Key::Backspace => matrix::BACKSPACE,
        Key::Insert => matrix::INSERT,
        Key::Home => matrix::HOME,
        Key::PageUp => matrix::PAGE_UP,
        Key::PageDown => matrix::PAGE_DOWN,
        Key::Tab => matrix::TAB,
        Key::Delete => matrix::DELETE,
        Key::End => matrix::COPY,
        Key::Enter => matrix::RETURN,
        Key::Space => matrix::SPACE,
        Key::ArrowUp => matrix::UP,
        Key::ArrowDown => matrix::DOWN,
        Key::ArrowLeft => matrix::LEFT,
        Key::ArrowRight => matrix::RIGHT,
        // egui has the sign for sums for one, and the other by its name.
        Key::Quote => return keys::key_for('\'').map(|(key, _)| key),
        Key::Minus => return keys::key_for('-').map(|(key, _)| key),
        // The rest say what they type, with no Shift.
        _ => {
            let typed = key.symbol_or_name();
            let mut letters = typed.chars();
            let (Some(c), None) = (letters.next(), letters.next()) else { return None };
            return keys::key_for(c.to_ascii_lowercase()).filter(|(_, shift)| !shift).map(|(key, _)| key);
        }
    })
}

/// The machine's three buttons, in the order they're on its mouse: the PC's left, middle and right.
fn mouse_key(button: egui::PointerButton) -> Option<u8> {
    match button {
        egui::PointerButton::Primary => Some(keys::matrix::SELECT),
        egui::PointerButton::Middle => Some(keys::matrix::MENU),
        egui::PointerButton::Secondary => Some(keys::matrix::ADJUST),
        _ => None,
    }
}

/// Where a place on the panel is on the shown part of the machine's screen, in its own pixels.
fn on_screen(machine: &Archimedes, rect: egui::Rect, at: egui::Pos2) -> (i32, i32) {
    let (left, top, ..) = machine.shown();
    let picture = machine.picture();
    let part = (at - rect.min) / rect.size();
    ((part.x * picture.width as f32) as i32 - left, (part.y * picture.height as f32) as i32 - top)
}

pub(super) fn hold_mouse(ctx: &Context, on: bool) {
    // Windows and the Mac keep a locked pointer where it is; Linux's windows can always keep it inside, and its
    // moves are still told past the edge.
    let grab = match (on, cfg!(any(windows, target_os = "macos"))) {
        (false, _) => egui::viewport::CursorGrab::None,
        (true, true) => egui::viewport::CursorGrab::Locked,
        (true, false) => egui::viewport::CursorGrab::Confined,
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(grab));
    ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(!on));
}

/// What the debugger's part of the panel shows while the machine is stopped, and what it asked for.
fn debugger(ui: &mut Ui, on: &mut Running) {
    let machine = &mut on.machine;
    ui.separator();
    let pc = machine.cpu.pc;
    if machine.stops.paused {
        let why = machine.stops.reason.clone().unwrap_or_else(|| tf!("Stopped at &{pc:X}"));
        ui.add(egui::Label::new(RichText::new(why).color(theme::text_dim()).size(12.0)).wrap());
        ui.horizontal(|ui| {
            if ui.small_button(tr("Carry on")).clicked() {
                machine.carry_on();
            }
            if ui.small_button(tr("Step")).on_hover_text(tr("Runs one instruction")).clicked() {
                machine.step();
            }
            if ui.small_button(tr("Step over")).on_hover_text(tr("Runs one instruction, or the whole of what a BL or a SWI calls")).clicked() {
                machine.step_over();
            }
        });
        let flag = |bit: u32, on: char, off: char| if machine.cpu.psr & bit != 0 { on } else { off };
        use crate::arm2_cpu::{C, F, I, N, V, Z};
        let mode = ["USR", "FIQ", "IRQ", "SVC"][machine.cpu.mode() as usize & 3];
        let mut text = String::new();
        for (n, value) in machine.cpu.r.iter().enumerate() {
            text += &format!("R{n:<2} {value:08X}{}", if n % 4 == 3 { "\n" } else { "  " });
        }
        text += &format!("PC  {pc:08X}\n{mode}  {}{}{}{}{}{}\n\n", flag(N, 'N', '-'), flag(Z, 'Z', '-'), flag(C, 'C', '-'), flag(V, 'V', '-'), flag(I, 'I', '-'), flag(F, 'F', '-'));
        for at in (0..12).map(|n| pc.wrapping_sub(8).wrapping_add(n * 4) & 0x03FF_FFFC) {
            let mark = if at == pc { '>' } else { ' ' };
            match machine.board.peek_word(at) {
                Some(word) => {
                    let words = crate::arm_disasm::instruction(word, at, &|a| format!("&{a:X}")).unwrap_or_default();
                    text += &format!("{mark}{at:07X} {word:08X}  {words}\n");
                }
                None => text += &format!("{mark}{at:07X} --------\n"),
            }
        }
        ui.add(egui::Label::new(RichText::new(text.trim_end()).monospace().size(12.0).color(theme::text())).wrap_mode(egui::TextWrapMode::Extend));
    }
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(RichText::new(tr("An address: &")).color(theme::text_dim()).size(12.0));
        let field = ui.add(egui::TextEdit::singleline(&mut on.break_at).desired_width(70.0)).labelled_by(label.id);
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let address = u32::from_str_radix(on.break_at.trim().trim_start_matches(['&', '$']), 16).ok().filter(|a| *a < 1 << 26);
        if (ui.add_enabled(address.is_some(), Button::new(tr("Add a breakpoint")).small()).clicked() || entered)
            && let Some(address) = address
        {
            on.machine.stops.breakpoints.insert(address & !3);
            on.break_at.clear();
        }
        let mut watched = on.machine.watched().to_vec();
        if ui.add_enabled(address.is_some(), Button::new(tr("Stop when it's written to")).small()).clicked()
            && let Some(address) = address
        {
            watched.push((address & !3, address | 3));
            on.machine.set_watched(watched.clone());
            on.break_at.clear();
        }
        let before = watched.len();
        watched.retain(|(address, _)| !ui.small_button(tf!("Writing to &{address:X} \u{D7}")).on_hover_text(tr("Stops watching it")).clicked());
        if watched.len() != before {
            on.machine.set_watched(watched);
        }
        let mut gone = None;
        for address in &on.machine.stops.breakpoints {
            if ui.small_button(format!("&{address:X} \u{D7}")).on_hover_text(tr("Takes this breakpoint away")).clicked() {
                gone = Some(*address);
            }
        }
        if let Some(gone) = gone {
            on.machine.stops.breakpoints.remove(&gone);
        }
    });
}

impl Limoniter {
    /// Switches the built-in Archimedes on with this, in place of anything it was running for the same file.
    pub(super) fn run_archimedes(&mut self, run: Runnable) -> Result<(), String> {
        takes(&run)?;
        let run = on_a_disc(run)?;
        let machine = ArcRun::start(&run, self.speaker(), false)?;
        let doc_id = self.docs[self.active].id;
        self.running.sessions.retain(|s| !matches!(s.kind, SessionKind::Archimedes { doc_id: d, .. } if d == doc_id));
        self.running.sessions.push(Session { target: TARGET_NAME.into(), machine: run.machine, file: run.name.clone(), kind: SessionKind::Archimedes { machine: Box::new(machine), doc_id, run: Box::new(run), texture: None, error: None, shown: u64::MAX }, started: Instant::now() });
        Ok(())
    }

    /// The panel for the built-in Archimedes running the disc in front.
    pub(super) fn archimedes_panel(&mut self, ui: &mut Ui) {
        let Some(doc_id) = self.docs.get(self.active).map(|doc| doc.id) else { return };
        let Some(index) = self.running.sessions.iter().position(|s| matches!(&s.kind, SessionKind::Archimedes { doc_id: d, .. } if *d == doc_id)) else { return };
        let focus_id = egui::Id::unique("built-in-archimedes-screen");
        let (mut stop, mut restart, mut afresh, mut insert) = (false, false, false, false);
        let mut save_disc: Option<(usize, bool)> = None;
        let mut choose_roms: Option<bool> = None;
        let ctx = ui.ctx().clone();
        let source = self.archimedes_disc_source(index);
        let session = &mut self.running.sessions[index];
        let title = format!("{}: {}", session.target.trim_start_matches("Built-in "), session.file);
        let SessionKind::Archimedes { machine: state, texture, error, shown, .. } = &mut session.kind else { return };
        if let ArcRun::Running(on) = state.as_mut() {
            on.machine.catch_up();
            if on.kept.elapsed() > Duration::from_secs(2) {
                on.keep_battery();
            }
            if *shown != on.machine.picture_number() || texture.is_none() {
                *shown = on.machine.picture_number();
                let picture = on.machine.picture();
                if picture.width > 0 && picture.pixels.len() == picture.width * picture.height * 4 {
                    let image = egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.pixels);
                    match texture {
                        Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                        None => *texture = Some(ctx.load_texture("built-in-archimedes", image, egui::TextureOptions::LINEAR)),
                    }
                }
            }
        }
        let focused = ctx.memory(|m| m.has_focus(focus_id));
        let mut screen: Option<(egui::Rect, bool)> = None;
        Panel::right("archimedes-panel").default_size(660.0).size_range(260.0..=1600.0).resizable(true).frame(egui::Frame::new().fill(theme::field()).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).color(theme::text_dim()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    stop = crate::access::called(ui.add(Button::new(RichText::new(tr("\u{D7}")).color(theme::text_dim())).frame(false)), "Switch it off").on_hover_text(tr("Switch it off")).clicked();
                    crate::full_screen::button(ui);
                    let ArcRun::Running(on) = state.as_mut() else { return };
                    restart = ui.small_button(tr("Restart")).on_hover_text(tr("Switches it off and on with the disc as it was when it was run")).clicked();
                    let paused = on.machine.stops.paused;
                    if ui.small_button(tr(if paused { "Carry on" } else { "Pause" })).clicked() {
                        if paused {
                            on.machine.carry_on();
                        } else {
                            on.machine.stops.paused = true;
                        }
                    }
                    if on.machine.has_speaker() {
                        let muted = on.machine.muted();
                        if ui.small_button(tr(if muted { "Sound on" } else { "Mute" })).clicked() {
                            on.machine.set_muted(!muted);
                        }
                    }
                });
            });
            ui.separator();
            let ArcRun::Running(on) = state.as_mut() else {
                ui.add(egui::Label::new(RichText::new(tr("The Archimedes needs RISC OS, which Limoniter can't include: it's under copyright. Choose the ROMs of your own machine, or ones you've bought (RISC OS Open and others sell them). RISC OS 2 and 3.1 both work, and Limoniter knows them as one file, as four chips or eight, and in a ZIP archive such as MAME's aa310.")).color(theme::text_dim())).wrap());
                if let Some(problem) = error.as_ref() {
                    ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::rainbow_mistake())).wrap());
                }
                ui.add_space(6.0);
                if ui.button(tr("Choose the ROM files\u{2026}")).on_hover_text(tr("One file, or all the chips at once")).clicked() {
                    choose_roms = Some(false);
                }
                if ui.button(tr("Choose a folder they're in\u{2026}")).on_hover_text(tr("Looks through the folder, and the folders in it, ZIP archives too")).clicked() {
                    choose_roms = Some(true);
                }
                return;
            };
            ui.horizontal_wrapped(|ui| {
                let chosen = crate::arc_roms::chosen();
                let list = egui::ComboBox::from_id_salt("archimedes-os").selected_text(on.os.name).show_ui(ui, |ui| {
                    for os in chosen.versions() {
                        if ui.selectable_label(os == on.os, os.name).clicked() && os != on.os {
                            crate::arc_roms::change(|c| c.using = Some(os.id.into()));
                            restart = true;
                        }
                    }
                    if ui.selectable_label(false, tr("Another\u{2026}")).clicked() {
                        choose_roms = Some(false);
                    }
                });
                crate::access::named(&list.response, egui::Role::ComboBox, &tf!("Its ROMs: {}", on.os.name));
                list.response.on_hover_text(tr("The RISC OS in it: choosing another switches it off and on"));
                let megabytes = chosen.megabytes.unwrap_or(4);
                let list = egui::ComboBox::from_id_salt("archimedes-memory").width(60.0).selected_text(tf!("{megabytes} MB")).show_ui(ui, |ui| {
                    for choice in [1, 4] {
                        if ui.selectable_label(choice == megabytes, tf!("{choice} MB")).clicked() && choice != megabytes {
                            crate::arc_roms::change(|c| c.megabytes = Some(choice));
                            restart = true;
                        }
                    }
                });
                crate::access::named(&list.response, egui::Role::ComboBox, &tf!("Memory: {megabytes} MB"));
                list.response.on_hover_text(tr("Its memory: some early games want an unexpanded machine's 1 MB, and most later programs 4"));
                if ui.small_button(tr("Hold the mouse")).on_hover_text(tr("Gives it the mouse until Esc is pressed. It's done by itself when a game has no pointer and its screen is clicked")).clicked() {
                    on.hold = Hold::ByHand;
                    hold_mouse(&ctx, true);
                    ui.memory_mut(|m| m.request_focus(focus_id));
                }
                crate::fit::menu_button(ui, tr("Press\u{2026}"), |ui| {
                    for (name, key) in [(tr("Caps Lock"), keys::matrix::CAPS), (tr("Break"), keys::matrix::BREAK), (tr("Print"), keys::matrix::PRINT), (tr("Scroll Lock"), keys::matrix::SCROLL_LOCK)] {
                        if ui.button(name).clicked() {
                            on.machine.press(key);
                            ui.close();
                        }
                    }
                    if ui.button(tr("Its reset button")).on_hover_text(tr("The button on the back of its keyboard: RISC OS starts again, with the discs left in")).clicked() {
                        on.machine.reset();
                        ui.close();
                    }
                });
                crate::fit::menu_button(ui, tr("Discs\u{2026}"), |ui| {
                    if ui.button(tr("Put a disc in drive 1\u{2026}")).on_hover_text(tr("For RISC OS to see a second drive, its settings must say there is one: *Configure Floppies 2")).clicked() {
                        insert = true;
                        ui.close();
                    }
                    if let Some(name) = &on.second
                        && ui.button(tf!("Take {name} out of drive 1")).clicked()
                    {
                        on.machine.board.fdc.insert(1, None);
                        on.second = None;
                        ui.close();
                    }
                    if ui.button(tr("Restart with its usual settings")).on_hover_text(tr("Forgets what *Configure has set, as holding Delete down while switching on does")).clicked() {
                        afresh = true;
                        ui.close();
                    }
                });
                for (drive, in_it) in on.machine.board.fdc.drives.iter().enumerate() {
                    if !in_it.disc.as_ref().is_some_and(|d| d.changed) {
                        continue;
                    }
                    let label = if drive == 0 { tr("Save disc\u{2026}") } else { tr("Save drive 1's disc\u{2026}") };
                    match source.as_ref().filter(|_| drive == 0) {
                        Some(path) => {
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            crate::fit::menu_button(ui, label, |ui| {
                                if ui.button(tf!("Over {name}\u{2026}")).on_hover_text(tr("Writes the disc as programs have left it over the file it came from, after asking")).clicked() {
                                    save_disc = Some((drive, true));
                                    ui.close();
                                }
                                if ui.button(tr("As a new file\u{2026}")).clicked() {
                                    save_disc = Some((drive, false));
                                    ui.close();
                                }
                            });
                        }
                        None => {
                            if ui.small_button(label).on_hover_text(tr("Saves the disc as programs have left it, as a new file")).clicked() {
                                save_disc = Some((drive, false));
                            }
                        }
                    }
                }
            });
            if let Some(problem) = error.as_ref() {
                ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::rainbow_mistake())).wrap());
            }
            // Stopped, its registers and program want room under the screen.
            let under = if on.machine.stops.paused { 400.0 } else { 100.0 };
            let room = (ui.available_height() - under).max(220.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let ratio = 1.0 / on.machine.picture().aspect.max(0.1);
                let width = ui.available_width().min(room / ratio);
                let size = egui::vec2(width, width * ratio);
                let rect = ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - width).max(0.0) / 2.0);
                    ui.allocate_exact_size(size, egui::Sense::hover()).0
                }).inner;
                crate::full_screen::Screen::new(focus_id).own_f11().show(ui, rect, |ui, rect, _| {
                    let response = ui.interact(rect, focus_id, egui::Sense::click_and_drag());
                    crate::access::named(&response, egui::Role::Canvas, tr("The Archimedes' screen: typing goes to it while it has the keyboard"));
                    ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
                    if let Some(texture) = texture {
                        ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    if response.contains_pointer() && ui.input(|i| i.pointer.any_pressed()) {
                        response.request_focus();
                    }
                    if focused {
                        crate::full_screen::ring(ui, rect);
                        ui.memory_mut(|m| m.set_focus_lock_filter(focus_id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
                    }
                    screen = Some((rect, response.contains_pointer()));
                });
                let words = match on.hold {
                    Hold::No if on.machine.typing() => tr("Typing it in\u{2026}"),
                    Hold::No if focused => tr("The keys are where they are on its keyboard, and End is Copy. The mouse's middle button is Menu. Click the text to type there again."),
                    Hold::No => tr("Click the screen to type on the Archimedes. The mouse's middle button is Menu."),
                    Hold::ForNow | Hold::ByHand => tr("The Archimedes has the mouse: press Esc to let it go."),
                };
                ui.add(egui::Label::new(RichText::new(words).color(theme::text_faint()).size(12.0)).wrap());
                if let Some(drive) = on.machine.board.fdc.light() {
                    ui.add(egui::Label::new(RichText::new(tf!("Drive {drive} is turning")).color(theme::text_faint()).size(12.0)));
                }
                debugger(ui, on);
            });
        });
        if let ArcRun::Running(on) = state.as_mut() {
            if let Some((rect, over)) = screen {
                on.input(&ctx, rect, over, focused);
            }
            if stop || restart || afresh {
                on.let_go(&ctx);
            }
            if !on.machine.stops.paused {
                ctx.request_repaint_after(Duration::from_millis(15));
            }
        }
        if let Some(folder) = choose_roms {
            let dialog = crate::sys_dialogs::file_dialog().set_title(tr("RISC OS ROMs"));
            let picked = if folder { dialog.pick_folder().map(|f| vec![f]) } else { dialog.add_filter(tr("ROM"), &["rom", "bin", "zip", "*"]).pick_files() };
            if let Some(picked) = picked {
                match crate::arc_roms::choose(&picked) {
                    Ok(_) => restart = true,
                    Err(problem) => self.message("RISC OS ROMs", problem),
                }
            }
        }
        if let Some((drive, over)) = save_disc {
            self.archimedes_save_disc(index, drive, over);
        }
        if insert {
            self.archimedes_second_disc(index);
        }
        if restart || afresh {
            self.restart_archimedes(index, afresh);
        }
        if stop {
            self.running.sessions.remove(index);
            self.pending_focus = true;
        }
    }

    fn restart_archimedes(&mut self, index: usize, afresh: bool) {
        let SessionKind::Archimedes { machine, run, .. } = &mut self.running.sessions[index].kind else { return };
        let run = (**run).clone();
        // The old one goes first, so that what its battery kept is written down for the new one to read.
        **machine = ArcRun::NeedsRoms;
        let fresh = ArcRun::start(&run, self.speaker(), afresh);
        if let SessionKind::Archimedes { machine, error, shown, .. } = &mut self.running.sessions[index].kind {
            *shown = u64::MAX;
            *error = match fresh {
                Ok(fresh) => {
                    **machine = fresh;
                    None
                }
                Err(problem) => Some(problem),
            };
        }
    }

    /// The file drive 0's disc came from whole, if it's the one open beside it: where Save disc can write it back.
    fn archimedes_disc_source(&self, index: usize) -> Option<std::path::PathBuf> {
        let SessionKind::Archimedes { doc_id, run, .. } = &self.running.sessions.get(index)?.kind else { return None };
        let path = self.docs.iter().find(|d| d.id == *doc_id)?.path.clone()?;
        (path.file_name()?.to_string_lossy() == run.name).then_some(path)
    }

    fn archimedes_floppy(&mut self, index: usize, drive: usize) -> Option<&mut Floppy> {
        match &mut self.running.sessions.get_mut(index)?.kind {
            SessionKind::Archimedes { machine, .. } => match machine.as_mut() {
                ArcRun::Running(on) => on.machine.board.fdc.drives[drive].disc.as_mut(),
                ArcRun::NeedsRoms => None,
            },
            _ => None,
        }
    }

    /// Save disc: a disc as programs have left it, over the file it came from (after asking) or as a new file.
    fn archimedes_save_disc(&mut self, index: usize, drive: usize, over: bool) {
        let source = self.archimedes_disc_source(index).filter(|_| over && drive == 0);
        let stem = self.running.sessions.get(index).map(|s| crate::running::file_stem(&s.file)).unwrap_or_default();
        let Some(bytes) = self.archimedes_floppy(index, drive).map(|d| d.to_image()) else { return };
        let path = match source {
            Some(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if !ask_yes_no("Save disc", &tf!("Write the disc as programs have left it over {name}?\n\nWhat was in the file is replaced.")) {
                    return;
                }
                path
            }
            None => {
                let picked = crate::sys_dialogs::file_dialog().set_title(tr("Save the disc")).set_file_name(format!("{stem}-saved.adf")).add_filter(tr("Disc image"), &["adf"]).save_file();
                let Some(path) = picked else { return };
                path
            }
        };
        if let Err(problem) = crate::codec::write_file(&path, &bytes) {
            self.message("Save disc", tf!("The disc couldn't be saved: {problem}"));
            return;
        }
        if let Some(disc) = self.archimedes_floppy(index, drive) {
            disc.changed = false;
        }
        // A disc image open in Limoniter's browser is shown again as it is now.
        for doc in self.docs.iter_mut().filter(|d| d.path.as_deref() == Some(path.as_path())) {
            if let Some(browser) = doc.browser.as_mut() {
                let _ = browser.reopen(bytes.clone());
            }
        }
    }

    /// A disc from a file put in drive 1.
    fn archimedes_second_disc(&mut self, index: usize) {
        let picked = crate::sys_dialogs::file_dialog().set_title(tr("A disc for drive 1")).add_filter(tr("Disc image"), &["adf", "adl", "img", "ima"]).pick_file();
        let Some(path) = picked else { return };
        match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| Floppy::from_image(&bytes)) {
            Ok(disc) => {
                if let Some(Session { kind: SessionKind::Archimedes { machine, .. }, .. }) = self.running.sessions.get_mut(index)
                    && let ArcRun::Running(on) = machine.as_mut()
                {
                    on.machine.board.fdc.insert(1, Some(disc));
                    on.second = path.file_name().map(|n| n.to_string_lossy().into_owned());
                }
            }
            Err(problem) => self.message("Drive 1", problem),
        }
    }

    /// For a screenshot: the built-in Archimedes runs on for a number of frames.
    pub(super) fn run_archimedes_frames_for_screenshot(&mut self, frames: usize) {
        for session in &mut self.running.sessions {
            if let SessionKind::Archimedes { machine, .. } = &mut session.kind
                && let ArcRun::Running(on) = machine.as_mut()
            {
                (0..frames).for_each(|_| on.machine.frame());
            }
        }
    }

    /// For a screenshot: its mouse's left button clicked at a place on its screen ("x/y", twice for "x/y/2"), or the
    /// machine stopped where it is, for the debugger ("stop").
    pub(super) fn click_on_archimedes_for_screenshot(&mut self, what: &str) {
        for session in &mut self.running.sessions {
            if let SessionKind::Archimedes { machine, .. } = &mut session.kind
                && let ArcRun::Running(on) = machine.as_mut()
            {
                let numbers: Vec<i32> = what.split('/').filter_map(|n| n.parse().ok()).collect();
                let [x, y, times @ ..] = numbers.as_slice() else {
                    on.machine.step();
                    continue;
                };
                on.machine.point_at(Some((*x, *y)));
                for _ in 0..times.first().copied().unwrap_or(1) {
                    on.machine.mouse_button(keys::matrix::SELECT, true);
                    on.machine.mouse_button(keys::matrix::SELECT, false);
                }
                (0..150).for_each(|_| on.machine.frame());
            }
        }
    }
}

impl Running {
    /// The PC's mouse goes back to being its own, and every key held is let go.
    fn let_go(&mut self, ctx: &Context) {
        if self.hold != Hold::No {
            hold_mouse(ctx, false);
            self.hold = Hold::No;
        }
        self.pointer_out = 0;
        self.machine.point_at(None);
        self.machine.release_all();
        self.had_keys = false;
    }

    /// This frame's typing and mouse, for a screen at `rect` with the PC's pointer over it or not.
    fn input(&mut self, ctx: &Context, rect: egui::Rect, over: bool, focused: bool) {
        let (events, modifiers, at, window_focused) = ctx.input(|i| (i.events.clone(), i.modifiers, i.pointer.hover_pos(), i.focused));
        if !(focused && window_focused) && (self.had_keys || self.hold != Hold::No) {
            self.let_go(ctx);
        }
        let has_pointer = self.machine.pointer().is_some();
        if self.hold == Hold::ForNow {
            self.pointer_out = if has_pointer { self.pointer_out + 1 } else { 0 };
            if self.pointer_out > POINTER_BACK {
                self.let_go(ctx);
            }
        }
        let held = self.hold != Hold::No;
        // The machine's own pointer stands for the PC's while it's over the screen.
        if held || (over && has_pointer) {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        self.machine.point_at(at.filter(|_| over && !held).map(|at| on_screen(&self.machine, rect, at)));
        for event in events {
            match event {
                egui::Event::PointerButton { pos, button, pressed, .. } => {
                    let Some(key) = mouse_key(button) else { continue };
                    // One let go of anywhere is let go of, or it would stay down.
                    if pressed && !held && !(over && rect.contains(pos)) {
                        continue;
                    }
                    if pressed && !held && !has_pointer {
                        self.hold = Hold::ForNow;
                        self.pointer_out = 0;
                        hold_mouse(ctx, true);
                        continue;
                    }
                    self.had_keys = true;
                    if held {
                        self.machine.key(key, pressed);
                    } else {
                        self.machine.mouse_button(key, pressed);
                    }
                }
                egui::Event::MouseMoved(by) if held => self.machine.move_mouse(by.x.round() as i32, -by.y.round() as i32),
                egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } if held => {
                    self.let_go(ctx);
                    return;
                }
                egui::Event::Key { key, physical_key, pressed, repeat: false, .. } if focused => {
                    if let Some(key) = matrix_key(physical_key.unwrap_or(key)) {
                        self.machine.key(key, pressed);
                        self.had_keys = true;
                    }
                }
                // Ctrl with C, X and V come as these. The PC's clipboard is typed in.
                egui::Event::Copy if focused => self.machine.press(keys::key_for('c').map_or(0, |k| k.0)),
                egui::Event::Cut if focused => self.machine.press(keys::key_for('x').map_or(0, |k| k.0)),
                egui::Event::Paste(text) if focused => self.machine.type_text(&text.replace("\r\n", "\n")),
                _ => {}
            }
        }
        // What's being typed in has Shift for itself.
        if focused && window_focused && !self.machine.typing() {
            for (key, down) in [(keys::matrix::SHIFT, modifiers.shift), (keys::matrix::CTRL, modifiers.ctrl), (keys::matrix::ALT, modifiers.alt)] {
                if down || self.had_keys {
                    self.machine.modifier(key, down);
                    self.had_keys |= down;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "arc_host_tests.rs"]
mod tests;
