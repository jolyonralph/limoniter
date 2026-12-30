//! The window's side of debugging an Amiga program in an emulator: the emulator started with its GDB server on,
//! told to stop the program as it starts, and the debugger's panel beside the source, where the other emulators'
//! is (see `amiga_debug` for the debugger, and `debug_panel::stopped_68k` for the panel's insides).

use super::*;
use crate::amiga_debug::{AmigaAsk, Program};
use crate::remote_debug::Ask;

/// Why an emulator can't debug Amiga programs, and what can.
const NO_SERVER: &str = "so the program runs without stopping at its breakpoints.\n\nTo debug Amiga programs, choose the FS-UAE that comes with uae-dap (for Linux, macOS and Windows), or WinUAE with Bartman's GDB server (from vscode-amiga-debug or uae-dap), in Devices and emulators.";

impl Limoniter {
    /// The program to debug, if the Amiga program run from this document can be debugged in this emulator: 68000
    /// source assembled here into hunks, run on an FS-UAE or WinUAE with a GDB server. If it can't be only because
    /// the emulator has no GDB server, and the source has breakpoints, says so.
    pub(super) fn amiga_debuggable(&mut self, doc_id: u64, emulator: &Emulator, program: &Path, run: &Runnable) -> Option<Program> {
        if run.format != crate::running::Format::Hunk || !matches!(emulator.id, "fs-uae" | "winuae") {
            return None;
        }
        let assembly = self.running.assembled.as_ref().filter(|c| c.doc_id == doc_id && c.runnable.is_ok()).map(|c| c.assembly.clone())?;
        if assembly.sections.is_empty() {
            return None;
        }
        if crate::amiga_debug::has_gdb_server(&on_path(program)) {
            return Some(Program::of(&assembly));
        }
        let breakpoints = self.docs.iter().find(|d| d.id == doc_id).and_then(|d| d.text.code.as_ref()).is_some_and(|c| !c.breakpoints.is_empty());
        if breakpoints {
            self.message("Run on machine", crate::i18n::tf!("This {} has no GDB server, {NO_SERVER}", emulator.name));
        }
        None
    }

    /// The addresses of a document's breakpoints in the Amiga program assembled from it, as assembled.
    pub(super) fn amiga_breakpoints(&self, doc_id: u64) -> Vec<i64> {
        match (self.running.assembled.as_ref().filter(|c| c.doc_id == doc_id), self.docs.iter().find(|d| d.id == doc_id).and_then(|d| d.text.code.as_ref())) {
            (Some(cache), Some(code)) => code.breakpoints.iter().filter_map(|line| cache.assembly.address_of(0, *line)).collect(),
            _ => Vec::new(),
        }
    }

    /// Starts the emulator with its GDB server on, told to stop the program as it starts, and the debugger, which
    /// waits for it. `config` is the configuration made for the run, beside the Amiga's drive.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_amiga_debugging(&mut self, device: &Device, emulator: &'static Emulator, run: &Runnable, config: &Path, args: Vec<String>, program: &Path, debug: Program) -> Result<(), String> {
        let doc_id = self.docs[self.active].id;
        let folder = config.parent().ok_or(crate::i18n::tr("The run has no folder."))?.to_path_buf();
        // The program's name as the startup-sequence runs it: the emulator stops as that starts.
        let trigger = std::fs::read_to_string(folder.join("dh0").join("s").join("startup-sequence")).ok().and_then(|text| text.lines().next().map(|l| l.trim().to_string())).filter(|t| !t.is_empty()).ok_or(crate::i18n::tr("The Amiga's drive has no program to start."))?;
        let port = if emulator.id == "winuae" {
            let port = crate::amiga_debug::WINUAE_PORT;
            if std::net::TcpListener::bind(("127.0.0.1", port)).is_err() {
                return Err(crate::i18n::tf!("WinUAE's GDB server always listens on port {port}, and something else is using it: another WinUAE being debugged, perhaps."));
            }
            port
        } else {
            free_port().ok_or(crate::i18n::tr("No port was free for the emulator's debugger."))?
        };
        let mut text = std::fs::read_to_string(config).map_err(|e| e.to_string())?;
        text.push_str(&crate::amiga_debug::config_lines(emulator.id, port, &trigger));
        std::fs::write(config, text).map_err(|e| crate::i18n::tf!("The emulator's configuration couldn't be written.\n\n{e}"))?;
        let log = folder.join("emulator.log");
        let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        let mut command = crate::platform::command(program);
        command.args(&args).stdin(std::process::Stdio::null()).stdout(out).stderr(err);
        if let Some(home) = program.parent().filter(|p| !p.as_os_str().is_empty()) {
            command.current_dir(home);
            // uae-dap's FS-UAE for Linux keeps its libraries beside it.
            if cfg!(target_os = "linux") && home.join("libSDL2-2.0.so.0").is_file() {
                command.env("LD_LIBRARY_PATH", home);
            }
        }
        let child = command.spawn().map_err(|e| crate::i18n::tf!("Couldn't start {} ({}).\n\n{e}", emulator.name, program.display()))?;
        let wake = self.waker.clone();
        let remote = crate::remote_debug::RemoteDebug::start_amiga(port, debug, self.amiga_breakpoints(doc_id), move || {
            if let Some(ctx) = &wake {
                ctx.request_repaint();
            }
        });
        let debug = Some(Box::new(Debugging { doc_id, remote, breakpoints: Vec::new(), watches: Vec::new(), watching: Default::default(), memory_before: None, memory_now: None, z80: false }));
        self.running.sessions.push(Session { target: device.name.clone(), machine: run.machine, file: run.name.clone(), kind: SessionKind::App { child: Some(child), emulator, port: Some(port), log, debug }, started: Instant::now() });
        Ok(())
    }

    /// While an Amiga program from the document in front is being debugged: where it's stopped, its registers and
    /// the rest, and the buttons, in the debugger's panel beside the source.
    pub(super) fn amiga_debug_panel(&mut self, ui: &mut Ui, doc_id: u64) {
        // The built-in Amiga's program is as it was assembled for the run, and any document that's a part of it can be in
        // front; in another emulator it's the document's own.
        let run = debugging_of(&mut self.running.sessions, doc_id).and_then(|(_, debug)| debug.remote.amiga.as_ref()?.assembly.clone());
        let parts = self.parts_of(doc_id, run.as_deref());
        let assembly = run.or_else(|| self.running.assembled.as_ref().filter(|c| c.doc_id == doc_id).map(|c| c.assembly.clone()));
        let breakpoints = self.amiga_breakpoints(doc_id);
        let (doc_index, file) = parts.iter().copied().find(|(index, _)| *index == self.active).map_or((self.docs.iter().position(|d| d.id == doc_id), 0), |(index, file)| (Some(index), file));
        let cursor = doc_index.and_then(|i| assembly.as_ref().and_then(|a| a.address_of(file, self.docs[i].text.caret_line)));
        let marked: Vec<(usize, crate::text_buffer::CodeMarks)> = parts.iter().filter_map(|(index, file)| Some((*file, self.docs[*index].text.code.as_deref()?.clone()))).collect();
        let mut code = doc_index.and_then(|i| self.docs[i].text.code.take());
        let line_texts: std::collections::BTreeMap<usize, String> = match (doc_index, &code) {
            (Some(i), Some(code)) => code.breakpoints.iter().filter(|l| **l < self.docs[i].text.line_count()).map(|l| (*l, self.docs[i].text.line(*l).to_string())).collect(),
            _ => Default::default(),
        };
        let Some((target, debugging)) = debugging_of(&mut self.running.sessions, doc_id) else {
            if let (Some(i), Some(code)) = (doc_index, code) {
                self.docs[i].text.code = Some(code);
            }
            return;
        };
        let remote = &mut debugging.remote;
        remote.check();
        let mut shown = remote.amiga.take().unwrap_or_default();
        let mut asks: Vec<Ask> = Vec::new();
        // The built-in Amiga's own debugger, which judges the marks' rules itself.
        let inside = shown.live.clone();
        // A new stop: the one before is kept, for what's changed to stand out, and a breakpoint's condition is
        // tested, carrying straight on if it isn't true.
        if let Some(now) = remote.stopped.as_ref().and_then(|s| s.amiga.as_deref()).cloned() {
            let new = shown.now.as_ref().map(|n| n.serial) != Some(now.serial);
            if new {
                shown.before = shown.now.take();
                if let (None, Some(code), Some(assembly), Some(source)) = (&inside, &code, &assembly, now.source)
                    && let Some((0, line)) = assembly.line_at(source)
                    && code.breakpoints.contains(&line)
                    && let Some(condition) = code.conditions.get(&line)
                {
                    let labels = crate::amiga_debug::relocate_symbols(&assembly.symbols, &shown.program, &now.bases);
                    let names = |name: &str| crate::amiga_debug::register_value(name, &now.registers);
                    let peek = |a: u32| now.peek(a).unwrap_or(0);
                    let wide = crate::debug_panel::Wide { names: &names, peek: &peek };
                    let reason = match crate::debug_panel::eval_wide(condition, &wide, Some(&labels)) {
                        Ok(0) => {
                            asks.push(Ask::CarryOn);
                            None
                        }
                        Ok(_) => Some(crate::i18n::tf!("Stopped because {condition}")),
                        Err(problem) => Some(crate::i18n::tf!("The condition {condition} couldn't be worked out: {problem}")),
                    };
                    if let Some(stop) = remote.stopped.as_mut() {
                        stop.reason = reason.or(stop.reason.take());
                    }
                }
            }
            shown.now = Some(now);
        }
        if inside.is_some() {
            let marks = own_marks(&marked, assembly.as_deref(), &shown);
            if shown.marks.as_ref() != Some(&marks) {
                shown.marks = Some(marks.clone());
                asks.push(Ask::Amiga(AmigaAsk::Marks(Box::new(marks))));
            }
        } else if shown.breakpoints.as_ref() != Some(&breakpoints) {
            shown.breakpoints = Some(breakpoints.clone());
            asks.push(Ask::Amiga(AmigaAsk::Breakpoints(breakpoints)));
        }
        // The addresses whose writing stops it, once it's known where the program is.
        if let (None, Some(code), Some(now)) = (&inside, &code, &shown.now) {
            let labels = assembly.as_ref().map(|a| crate::amiga_debug::relocate_symbols(&a.symbols, &shown.program, &now.bases));
            let watches = write_watches(code, labels.as_ref());
            if shown.watches.as_ref() != Some(&watches) {
                shown.watches = Some(watches.clone());
                asks.push(Ask::Amiga(AmigaAsk::Watches(watches)));
            }
        }
        let stopped = remote.stopped.clone();
        let problem = remote.problem.clone();
        let waiting = shown.now.is_none() && inside.is_none();
        let (mut loaded, mut ended) = (true, None);
        if let Some(live) = &inside {
            let live = live.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (loaded, ended) = (live.loaded, live.ended.clone());
            if let (Some(code), Some(assembly)) = (code.as_mut(), &assembly) {
                let counts: Vec<(usize, u64)> = code.hit_rules.keys().filter_map(|line| Some((*line, *live.hits.get(&assembly.address_of(file, *line)?)?))).collect();
                code.hit_counts.extend(counts);
            }
        }
        // The built-in Amiga's stays out of the way until there's something to stop for.
        let any = marked.iter().any(|(_, code)| !code.breakpoints.is_empty() || !code.watchpoints.is_empty());
        let open = inside.is_none() || stopped.is_some() || shown.open.unwrap_or(any);
        let mut pause = false;
        if open {
        Panel::right("remote-debug").default_size(400.0).resizable(true).frame(egui::Frame::new().fill(theme::field()).inner_margin(egui::Margin::symmetric(8, 6))).show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tf!("Debugging in {target}")).color(theme::text_dim()).size(12.5));
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if let Some(problem) = &problem {
                    ui.add(egui::Label::new(RichText::new(problem).color(theme::problem_mark())).wrap());
                }
                match &stopped {
                    Some(stop) => {
                        let mut scratch = crate::text_buffer::CodeMarks::default();
                        let marks: &mut crate::text_buffer::CodeMarks = match code.as_mut() {
                            Some(code) => code,
                            None => &mut scratch,
                        };
                        asks.extend(crate::debug_panel::stopped_68k(ui, stop, &mut shown, assembly.as_deref(), marks, cursor));
                    }
                    None if problem.is_some() => {}
                    None if waiting => {
                        ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Waiting for the Amiga to start the program: it stops at its first breakpoint, or on its first line if there's one there.")).color(theme::text_dim())).wrap());
                    }
                    None => {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Running"));
                            if !loaded && !shown.program.hunks.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr("The program hasn't started")).color(theme::text_dim()).size(12.0));
                            }
                            pause = ui.small_button(crate::i18n::tr("Pause")).on_hover_text(crate::i18n::tr("Stops it where it is")).clicked();
                        });
                        ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Click beside a line's number for a breakpoint; it stops there.")).color(theme::text_faint()).size(11.5)).wrap());
                    }
                }
                if let Some(ended) = &ended {
                    ui.label(RichText::new(ended).color(theme::text_dim()).size(12.0));
                }
                if let (Some(code), true) = (code.as_mut(), assembly.is_some()) {
                    let support = if inside.is_some() {
                        crate::debug_panel::Support::all()
                    } else {
                        crate::debug_panel::Support { reads: Err(crate::i18n::tr("The Amiga's debugger watches writes only").into()), rules: Err(crate::i18n::tr("The Amiga's debugger can't judge the value").into()), ..crate::debug_panel::Support::all() }
                    };
                    crate::debug_panel::breakpoints(ui, code, &|line| line_texts.get(&line).cloned().unwrap_or_default(), &support);
                }
                if inside.is_some() {
                    own_part(ui, &mut shown);
                }
            });
        });
        }
        if pause {
            asks.push(Ask::Pause);
        }
        for ask in asks {
            remote.ask(ask);
        }
        let now = stopped.as_ref().and_then(|s| s.amiga.as_deref());
        let place = now.and_then(|now| now.source).and_then(|source| assembly.as_ref()?.line_at(source));
        let dsp = now.and_then(|now| now.dsp.as_deref()).and_then(|dsp| Some((dsp.stopped, assembly.as_ref()?.dsp_line_at(dsp.coming?, &dsp.first)?)));
        // A new stop is gone to, in whichever part of the program it is, the signal processor's if that's what stopped.
        let new = now.is_some_and(|now| shown.gone_to != now.serial);
        shown.gone_to = now.map_or(shown.gone_to, |now| now.serial);
        remote.amiga = Some(shown);
        if let (Some(i), Some(code)) = (doc_index, code) {
            self.docs[i].text.code = Some(code);
        }
        let go_to = dsp.filter(|(stopped, _)| *stopped).map(|(_, place)| place).or(place);
        // One that isn't open yet is opened, and marked the next time round.
        if let (true, Some((there, line))) = (new, go_to)
            && !parts.iter().any(|(_, file)| *file == there)
            && let Some(path) = assembly.as_ref().and_then(|a| a.files.get(there)).filter(|path| path.is_file())
        {
            self.go_to_place(&path.to_string_lossy(), line + 1);
        }
        for (index, file) in parts {
            let doc = &mut self.docs[index];
            let stopped_line = [place, dsp.map(|(_, place)| place)].into_iter().flatten().find(|(there, _)| *there == file).map(|(_, line)| line);
            if let Some(code) = &mut doc.text.code {
                code.stopped = stopped_line;
            }
            if let (true, Some(line)) = (new && go_to.is_some_and(|(there, _)| there == file), stopped_line) {
                doc.text.move_caret(line, 0, false);
                self.active = index;
            }
        }
    }

    /// The documents open that are parts of a program, each with the number of its file: the one it was run from, and any
    /// taken in with INCLUDE or INCDSP.
    fn parts_of(&self, doc_id: u64, assembly: Option<&crate::asm::Assembly>) -> Vec<(usize, usize)> {
        let files = assembly.map_or(&[][..], |assembly| &assembly.files);
        let part = |doc: &Document| if doc.id == doc_id { Some(0) } else { files.iter().skip(1).position(|file| doc.path.as_deref().is_some_and(|path| crate::app::same_path(path, file))).map(|n| n + 1) };
        self.docs.iter().enumerate().filter_map(|(index, doc)| Some((index, part(doc)?))).collect()
    }

    /// For a picture: the source in front run in the built-in Amiga for up to a number of frames, with a breakpoint.
    pub(in crate::app) fn amiga_debug_screenshot_step(&mut self, value: &str) {
        let (line, frames) = value.split_once(',').unwrap_or((value, "600"));
        crate::highlight::load_now();
        self.doc().update_syntax();
        self.assembly_tick();
        if let Some(code) = &mut self.doc().text.code {
            code.breakpoints.insert(line.parse::<usize>().unwrap_or(1).saturating_sub(1));
        }
        self.leave_dsp_for_its_program();
        self.doc().update_syntax();
        self.assembly_tick();
        self.amiga_screenshot_step("0");
        let doc_id = self.docs[self.active].id;
        let run = debugging_of(&mut self.running.sessions, doc_id).and_then(|(_, debug)| debug.remote.amiga.as_ref()?.assembly.clone());
        let marked: Vec<(usize, crate::text_buffer::CodeMarks)> = self.parts_of(doc_id, run.as_deref()).iter().filter_map(|(index, file)| Some((*file, self.docs[*index].text.code.as_deref()?.clone()))).collect();
        if let Some((_, debug)) = debugging_of(&mut self.running.sessions, doc_id)
            && let Some(shown) = &debug.remote.amiga
        {
            let marks = own_marks(&marked, run.as_deref(), shown);
            debug.remote.ask(Ask::Amiga(AmigaAsk::Marks(Box::new(marks))));
        }
        self.run_amiga_frames_for_screenshot(frames.parse().unwrap_or(600));
    }

    /// The document whose program is being debugged in the built-in Amiga, if the one in front is a part of it.
    pub(in crate::app) fn debugged_with(&self, front: usize) -> Option<u64> {
        let own = self.docs.get(front).map(|doc| doc.id)?;
        if self.running.sessions.iter().any(|session| matches!(&session.kind, SessionKind::Amiga { doc_id, .. } if *doc_id == own)) {
            return Some(own);
        }
        self.running.sessions.iter().find_map(|session| {
            let SessionKind::Amiga { machine, doc_id, .. } = &session.kind else { return None };
            let assembly = machine.debug.as_ref()?.remote.amiga.as_ref()?.assembly.as_deref()?;
            self.parts_of(*doc_id, Some(assembly)).iter().any(|(index, _)| *index == front).then_some(*doc_id)
        })
    }

    /// The program in front, or that the file in front is a part of, if the built-in Amiga's debugger has it stopped.
    fn amiga_stopped(&mut self) -> Option<&mut Box<Debugging>> {
        let doc_id = self.debugged_with(self.active).or_else(|| self.docs.get(self.active).map(|doc| doc.id))?;
        let (_, debug) = debugging_of(&mut self.running.sessions, doc_id)?;
        (debug.remote.stopped.is_some() && debug.remote.amiga.as_ref().is_some_and(|shown| shown.live.is_some())).then_some(debug)
    }

    pub(in crate::app) fn amiga_debug_stopped(&mut self) -> bool {
        self.amiga_stopped().is_some()
    }

    /// The debugger's keys, for a program in the built-in Amiga.
    pub(in crate::app) fn amiga_debug_key(&mut self, what: &str) {
        let Some(debug) = self.amiga_stopped() else { return };
        let dsp = debug.remote.stopped.as_ref().and_then(|stop| stop.amiga.as_ref()?.dsp.as_ref()).is_some_and(|dsp| dsp.stopped);
        debug.remote.ask(match what {
            "continue" => Ask::CarryOn,
            "stepIn" | "next" if dsp => Ask::Amiga(AmigaAsk::StepDsp),
            "stepIn" => Ask::Step,
            "next" => Ask::StepOver,
            _ => return,
        });
    }
}

/// The debugger of a program run from a document, in an emulator or the built-in Amiga, with where it's running.
pub(in crate::app) fn debugging_of(sessions: &mut [Session], doc_id: u64) -> Option<(String, &mut Box<Debugging>)> {
    sessions.iter_mut().find_map(|session| match &mut session.kind {
        SessionKind::App { debug: Some(debug), .. } if debug.doc_id == doc_id => Some((session.target.clone(), debug)),
        SessionKind::Amiga { machine, doc_id: its, .. } if *its == doc_id => machine.debug.as_mut().map(|debug| (session.target.clone(), debug)),
        _ => None,
    })
}

/// What the built-in Amiga is to stop for: the marks of each file of the program, and the panel's own.
fn own_marks(parts: &[(usize, crate::text_buffer::CodeMarks)], assembly: Option<&crate::asm::Assembly>, shown: &crate::amiga_debug::Shown) -> crate::amiga_own_debug::Marks {
    let mut marks = crate::amiga_own_debug::Marks { places: shown.places.clone(), crashes: !shown.no_crashes, ..Default::default() };
    let Some(assembly) = assembly else { return marks };
    marks.symbols = assembly.symbols.clone();
    for (file, code) in parts {
        let point = |line: &usize| {
            let condition = code.conditions.get(line).filter(|text| !text.trim().is_empty()).cloned();
            Some(crate::amiga_own_debug::Point { at: assembly.address_of(*file, *line)?, condition, rule: code.hit_rules.get(line).copied().unwrap_or_default() })
        };
        marks.points.extend(code.breakpoints.iter().filter_map(point));
        marks.watches.extend(code.watchpoints.iter().cloned());
        marks.dsp.extend(code.breakpoints.iter().filter_map(|line| assembly.dsp.iter().find(|p| (p.file, p.line) == (*file, *line)).map(|p| p.address as u32)));
    }
    marks
}

/// What only the built-in Amiga's debugger has: places to stop at that aren't lines, and whether it stops at a crash.
fn own_part(ui: &mut Ui, shown: &mut crate::amiga_debug::Shown) {
    let mut crashes = !shown.no_crashes;
    ui.checkbox(&mut crashes, crate::i18n::tr("Stop when the program crashes")).on_hover_text(crate::i18n::tr("On the instruction that did it, before the system's Guru or Software Failure"));
    shown.no_crashes = !crashes;
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(RichText::new(crate::i18n::tr("Stop at an address: $")).color(theme::text_dim()).size(12.0));
        let field = ui.add(egui::TextEdit::singleline(&mut shown.place).desired_width(76.0)).labelled_by(label.id);
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let address = u32::from_str_radix(shown.place.trim().trim_start_matches('$'), 16).ok();
        if (ui.add_enabled(address.is_some(), egui::Button::new(crate::i18n::tr("Add")).small()).clicked() || entered)
            && let Some(address) = address.map(|address| address & !1)
        {
            if !shown.places.contains(&address) {
                shown.places.push(address);
            }
            shown.place.clear();
        }
        shown.places.retain(|address| !ui.small_button(format!("${address:X} \u{D7}")).on_hover_text(crate::i18n::tr("Takes this breakpoint away")).clicked());
    });
}

/// The memory whose writing stops it, from what's written in the list: an address or label, or a range as
/// label..label+n.
fn write_watches(code: &crate::text_buffer::CodeMarks, labels: Option<&std::collections::BTreeMap<String, i64>>) -> Vec<(u32, u32)> {
    let names = |_: &str| None;
    let peek = |_: u32| 0;
    let wide = crate::debug_panel::Wide { names: &names, peek: &peek };
    let value = |text: &str| crate::debug_panel::eval_wide(text, &wide, labels).ok();
    code.write_watches
        .iter()
        .filter_map(|watch| match watch.split_once("..") {
            Some((from, to)) => {
                let (from, to) = (value(from)?, value(to)?);
                Some((from as u32, (to - from + 1).clamp(1, 0x1000) as u32))
            }
            None => Some((value(watch)? as u32, 1)),
        })
        .collect()
}

/// A program named without a folder, found where the system looks for programs.
pub(super) fn on_path(program: &Path) -> PathBuf {
    if program.components().count() > 1 || program.is_file() {
        return program.to_path_buf();
    }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|dir| dir.join(program)).find(|p| p.is_file())).unwrap_or_else(|| program.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::amiga_debug::tests as fake;
    use crate::remote_debug::RemoteDebug;

    /// The test program in a document, assembled.
    fn app_with_program() -> (Limoniter, Context) {
        crate::highlight::load_now();
        let (mut app, ctx) = crate::app::tests::app_with("");
        app.new_document();
        app.doc().untitled = "t.s".into();
        app.doc().text.set_content(fake::SOURCE.lines().map(str::to_string).collect());
        app.doc().update_syntax();
        let run = app.runnable().unwrap().unwrap();
        assert_eq!(run.format, crate::running::Format::Hunk);
        (app, ctx)
    }

    fn marks(app: &mut Limoniter) -> &mut crate::text_buffer::CodeMarks {
        app.doc().text.code.get_or_insert_with(Default::default)
    }

    /// The panel, against a made-up GDB server: breakpoints from the gutter go to it, the line it stops at is
    /// marked, watches have their memory read, and a breakpoint whose condition isn't true is carried on from.
    #[test]
    fn the_panel_follows_an_amiga_program() {
        let (mut app, ctx) = app_with_program();
        let doc_id = app.doc().id;
        marks(&mut app).breakpoints.insert(2);
        let assembly = app.running.assembled.as_ref().unwrap().assembly.clone();
        let (port, heard) = fake::fake_server(&assembly);
        let remote = RemoteDebug::start_amiga(port, Program::of(&assembly), app.amiga_breakpoints(doc_id), || {});
        let debug = Some(Box::new(Debugging { doc_id, remote, breakpoints: Vec::new(), watches: Vec::new(), watching: Default::default(), memory_before: None, memory_now: None, z80: false }));
        let emulator = emulators::by_id("fs-uae").unwrap();
        app.running.sessions.push(Session { target: "FS-UAE".into(), machine: Machine::Amiga, file: "t.exe".into(), kind: SessionKind::App { child: None, emulator, port: Some(port), log: PathBuf::new(), debug }, started: Instant::now() });
        let until = |app: &mut Limoniter, line: usize| {
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(30) && marks(app).stopped != Some(line) {
                ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(marks(app).stopped, Some(line));
        };
        until(&mut app, 2);
        assert_eq!(app.doc().text.caret_line, 2, "the cursor goes to the line");
        // A watch on memory that hasn't been read; a breakpoint on line 7 only when D7 is 99, which it never is;
        // and one on line 9.
        marks(&mut app).watches = vec!["long[value]".into(), "d0".into()];
        marks(&mut app).breakpoints.insert(6);
        marks(&mut app).conditions.insert(6, "d7 == 99".into());
        marks(&mut app).breakpoints.insert(8);
        for _ in 0..20 {
            ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
            std::thread::sleep(Duration::from_millis(10));
        }
        match &mut app.running.sessions[0].kind {
            SessionKind::App { debug: Some(d), .. } => d.remote.ask(Ask::CarryOn),
            _ => panic!("debugging"),
        }
        until(&mut app, 8);
        let heard = heard.lock().unwrap().clone();
        assert!(heard.contains(&format!("Z0,{:x},2", fake::line_address(&assembly, 6))), "{heard:?}");
        assert!(heard.iter().any(|p| p.starts_with(&format!("m{:x},", fake::BASES[1] & !0x7F))), "the watch's memory is read: {heard:?}");
        app.running.sessions.clear();
    }

    /// With LIMONITER_AMIGA_GDB naming uae-dap's FS-UAE (with a screen, as xvfb-run gives): Run on machine boots
    /// the program on FS-UAE's own AROS and stops at the breakpoint set beside its line, which is marked; a step
    /// goes to the next line.
    #[test]
    #[ignore]
    fn an_amiga_program_stops_at_its_breakpoint_in_a_real_fs_uae() {
        let Some(program) = std::env::var_os("LIMONITER_AMIGA_GDB") else { return };
        crate::highlight::load_now();
        let (mut app, ctx) = crate::app::tests::app_with("");
        app.sends.devices = vec![Device { name: "FS-UAE".into(), place: Place::Emulator { emulator: "fs-uae".into(), program: program.into(), options: String::new() }, preset: None, eject: false }];
        app.new_document();
        app.doc().untitled = "hello.s".into();
        app.doc().text.set_content(include_str!("asm/testdata/amiga_hello.s").lines().map(str::to_string).collect());
        app.doc().update_syntax();
        app.runnable().unwrap();
        marks(&mut app).breakpoints.insert(6);
        app.run_on_target(Target::Device(0));
        assert!(matches!(app.dialog, Dialog::None));
        let until = |app: &mut Limoniter, line: usize, wait: u64| {
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(wait) && marks(app).stopped != Some(line) {
                ctx.run_ui(Default::default(), |ui| app.remote_debug_panel(ui)).textures_delta.clear();
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        until(&mut app, 6, 120);
        let problem = match &app.running.sessions.first().map(|s| &s.kind) {
            Some(SessionKind::App { debug: Some(d), .. }) => d.remote.problem.clone(),
            _ => Some("the session ended".into()),
        };
        assert_eq!(marks(&mut app).stopped, Some(6), "{problem:?}");
        match &mut app.running.sessions[0].kind {
            SessionKind::App { debug: Some(d), .. } => d.remote.ask(Ask::Step),
            _ => panic!("debugging"),
        }
        until(&mut app, 7, 20);
        assert_eq!(marks(&mut app).stopped, Some(7));
        app.stop_all_sessions();
    }

    /// Run on machine with an FS-UAE that has a GDB server: its configuration turns the server on, told the
    /// program's name, and the debugger waits for it (a stand-in program, with the server's option written in
    /// it). Without a server, with a breakpoint set, it runs, and says why it won't stop.
    #[cfg(unix)]
    #[test]
    fn running_on_an_emulator_with_a_gdb_server_debugs() {
        let (mut app, _ctx) = app_with_program();
        let folder = std::env::temp_dir().join(format!("limoniter-amiga-debug-host-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("fs-uae");
        std::fs::write(&program, "#!/bin/sh\n# remote_debugger_trigger\nsleep 3\n").unwrap();
        crate::platform::command("chmod").arg("+x").arg(&program).status().unwrap();
        app.sends.devices = vec![Device { name: "FS-UAE".into(), place: Place::Emulator { emulator: "fs-uae".into(), program: program.clone(), options: String::new() }, preset: None, eject: false }];
        app.run_on_target(Target::Device(0));
        assert!(matches!(app.dialog, Dialog::None));
        let SessionKind::App { debug: Some(debug), log, port: Some(port), .. } = &app.running.sessions[0].kind else { panic!("debugging") };
        assert!(debug.remote.amiga.is_some());
        let config = std::fs::read_to_string(log.parent().unwrap().join("amiga.fs-uae")).unwrap();
        assert!(config.contains(&format!("remote_debugger_port = {port}\nremote_debugger_trigger = t\n")), "{config}");
        app.stop_all_sessions();
        std::fs::write(&program, "#!/bin/sh\nsleep 3\n").unwrap();
        marks(&mut app).breakpoints.insert(2);
        app.run_on_target(Target::Device(0));
        let Dialog::Message { body, .. } = &app.dialog else { panic!("it says why") };
        assert!(body.contains("no GDB server"), "{body}");
        assert!(matches!(&app.running.sessions[0].kind, SessionKind::App { debug: None, .. }));
        app.stop_all_sessions();
        let _ = std::fs::remove_dir_all(&folder);
    }
}
