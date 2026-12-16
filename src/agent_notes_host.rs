//! The window's side of investigation notes (`agent_notes.rs`): the marks on a disassembly's lines, kept up to date
//! as agents record notes, and a small window listing every note in the project, where clicking one goes to its
//! line in the program's disassembly tab.

use super::*;
use crate::agent_notes::{self, Kind, NoteFile};
use crate::assemblers::Cpu;
use std::time::{Duration, Instant};

/// What a disassembly tab knows of where it came from.
pub(super) struct Listing {
    /// The program it was made from.
    pub program: PathBuf,
    /// The processor, when the listing can be assembled again to find each line's address.
    pub cpu: Option<Cpu>,
    /// Each line's address, worked out when the text last changed.
    pub addresses: Vec<Option<u64>>,
    version: u64,
    looked: Option<Instant>,
    /// The notes the marks were made from.
    seen: Vec<NoteFile>,
}

impl Listing {
    pub fn new(program: PathBuf, cpu: Option<Cpu>) -> Self {
        Listing { program, cpu, addresses: Vec::new(), version: u64::MAX, looked: None, seen: Vec::new() }
    }
}

#[derive(Default)]
pub(super) struct NotesUi {
    /// The window listing the notes is open.
    pub open: bool,
    /// The program the next disassembly tab is made from (the file in front when Disassemble was chosen).
    pub source: Option<PathBuf>,
    /// Show settled notes too.
    pub settled: bool,
    pub kind: Option<Kind>,
}

impl Limoniter {
    /// A disassembly put in a new tab, remembering which program it is of so its notes can be shown.
    pub(super) fn push_listing(&mut self, mut doc: Document, cpu: Option<Cpu>) {
        if let Some(program) = self.agents.notes.source.clone() {
            doc.listing = Some(Listing::new(program, cpu));
        }
        self.docs.push(doc);
    }

    /// The folders notes are looked for in: the project's and each session's own (a session in a copy of its own
    /// records there until its work is brought back).
    fn notes_roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = self.agent_folder().into_iter().collect();
        for tab in &self.agents.tabs {
            if !roots.contains(&tab.session.folder) {
                roots.push(tab.session.folder.clone());
            }
        }
        roots
    }

    /// All the notes of a program, from every folder they may be in.
    fn notes_of(&self, program: &Path) -> NoteFile {
        let mut merged = NoteFile::default();
        let roots = self.notes_roots();
        for (n, root) in roots.iter().enumerate() {
            let file = agent_notes::load(root, &program.to_string_lossy());
            if n == 0 {
                merged.program = file.program.clone();
            }
            for note in file.notes {
                if !merged.notes.iter().any(|m| m.id == note.id && m.text == note.text) {
                    merged.notes.push(note);
                }
            }
        }
        merged
    }

    /// Each time round: the marks on the disassembly in front are made from the notes as they are now.
    pub(super) fn notes_tick(&mut self) {
        let Some(program) = self.docs.get(self.active).and_then(|d| d.listing.as_ref()).map(|l| l.program.clone()) else { return };
        let looked = self.docs[self.active].listing.as_ref().and_then(|l| l.looked);
        if looked.is_some_and(|at| at.elapsed() < Duration::from_millis(800)) {
            return;
        }
        let file = self.notes_of(&program);
        let doc = &mut self.docs[self.active];
        let version = doc.text.version();
        let Some(listing) = doc.listing.as_mut() else { return };
        listing.looked = Some(Instant::now());
        let text_changed = listing.version != version;
        if !text_changed && listing.seen.first() == Some(&file) {
            return;
        }
        if text_changed {
            let text = (0..doc.text.line_count()).map(|n| doc.text.line(n).to_string()).collect::<Vec<_>>().join("\n");
            listing.addresses = match listing.cpu {
                Some(cpu) => agent_notes::listing_addresses(cpu, &text),
                None => vec![None; doc.text.line_count()],
            };
            listing.version = version;
        }
        let marks = agent_notes::marks(&file, &listing.addresses);
        listing.seen = vec![file];
        doc.text.note_marks = (!marks.is_empty()).then(|| std::sync::Arc::new(marks));
    }

    /// Tools, Investigation notes: the window listing them.
    pub(super) fn open_notes_window(&mut self) {
        self.agents.notes.open = true;
    }

    /// The window: every note in the project, a click goes to its line.
    pub(super) fn notes_window(&mut self, ctx: &Context) {
        if !self.agents.notes.open {
            return;
        }
        let files: Vec<NoteFile> = {
            let mut found: Vec<NoteFile> = Vec::new();
            for root in self.notes_roots() {
                for file in agent_notes::all(&root) {
                    match found.iter_mut().find(|f| f.program == file.program) {
                        Some(have) => {
                            for note in file.notes {
                                if !have.notes.iter().any(|m| m.id == note.id && m.text == note.text) {
                                    have.notes.push(note);
                                }
                            }
                        }
                        None => found.push(file),
                    }
                }
            }
            found
        };
        let mut open = true;
        let mut go: Option<(String, agent_notes::Note)> = None;
        let mut ui_state = (self.agents.notes.settled, self.agents.notes.kind);
        crate::fit::Dialog::new(crate::i18n::tr("Investigation notes")).open(&mut open).default_width(480.0).default_height(360.0).resizable(true).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut ui_state.0, crate::i18n::tr("Show settled"));
                for kind in Kind::ALL {
                    if ui.selectable_label(ui_state.1 == Some(kind), kind.label()).clicked() {
                        ui_state.1 = if ui_state.1 == Some(kind) { None } else { Some(kind) };
                    }
                }
            });
            ui.separator();
            if files.iter().all(|f| f.notes.is_empty()) {
                ui.label(RichText::new(crate::i18n::tr("No notes yet. An agent records what it finds out about a program with its record_note tool, and the notes show here and on the lines of the disassembly.")).color(theme::text_dim()));
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for file in &files {
                    let shown: Vec<&agent_notes::Note> = file.notes.iter().filter(|n| (ui_state.0 || n.settled.is_none()) && ui_state.1.is_none_or(|k| k == n.kind)).collect();
                    if shown.is_empty() {
                        continue;
                    }
                    ui.label(RichText::new(&file.program).strong());
                    for note in shown {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(note.kind.label()).color(note.kind.colour()).strong());
                            let place = note.place();
                            let mut line = RichText::new(format!("{}{}", if place.is_empty() { String::new() } else { format!("{place}  ") }, note.text));
                            if note.settled.is_some() {
                                line = line.strikethrough().color(theme::text_faint());
                            }
                            let response = ui.add(egui::Label::new(line).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if let Some(outcome) = &note.settled {
                                ui.label(RichText::new(crate::i18n::tf!("settled: {}", outcome)).color(theme::text_faint()).size(11.5));
                            }
                            if response.clicked() {
                                go = Some((file.program.clone(), note.clone()));
                            }
                        });
                    }
                    ui.add_space(6.0);
                }
            });
        });
        (self.agents.notes.settled, self.agents.notes.kind) = ui_state;
        if !open {
            self.agents.notes.open = false;
        }
        if let Some((program, note)) = go {
            self.notes_go_to(&program, &note);
        }
    }

    /// Brings the program's disassembly tab to the front, at the note's line.
    fn notes_go_to(&mut self, program: &str, note: &agent_notes::Note) {
        let root = self.agent_folder();
        let found = self.docs.iter().position(|d| {
            d.listing.as_ref().is_some_and(|l| {
                let key = match &root {
                    Some(root) => agent_notes::program_key(root, &l.program.to_string_lossy()),
                    None => l.program.to_string_lossy().replace('\\', "/"),
                };
                key == program
            })
        });
        let Some(index) = found else {
            return self.message("Investigation notes", crate::i18n::tf!("{} isn't open as a disassembly. Open it and choose Tools, Disassemble, and the notes show on its lines.", program));
        };
        self.active = index;
        self.pending_focus = true;
        // The disassembly's addresses are known once it has been in front for a moment.
        self.notes_tick();
        let addresses = self.docs[index].listing.as_ref().map(|l| l.addresses.clone()).unwrap_or_default();
        match agent_notes::line_for(note, &addresses) {
            Some(line) => {
                self.docs[index].text.go_to(&(line + 1).to_string());
            }
            None => self.message("Investigation notes", crate::i18n::tr("That address isn't in this listing.").into()),
        }
    }

    /// A step before a screenshot: a disassembly with notes on it, in a folder of its own that becomes the project's
    /// ("window" also opens the list of notes).
    pub(super) fn notes_screenshot_step(&mut self, value: &str) {
        let dir = std::env::temp_dir().join(format!("limoniter-notes-shot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::env::set_current_dir(&dir);
        let listing = "        org $C000\nStart:  ld a,0\n        ld hl,$4000\nFill:   ld (hl),a\n        inc hl\n        ld a,h\n        cp $5B\n        jr nz,Fill\n        ret\n";
        let mut doc = Document::untitled("elite.asm".into(), &PRESETS[0]);
        doc.text.set_content(listing.lines().map(str::to_string).collect());
        doc.listing = Some(Listing::new(PathBuf::from("games/elite.prg"), Some(Cpu::Z80)));
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        let call = |tool: &str, args: serde_json::Value| {
            let _ = agent_notes::call_in(&dir, "Claude Code 1", tool, &args);
        };
        call("record_note", serde_json::json!({"file": "games/elite.prg", "kind": "finding", "address": "$C000", "text": "Entry point: the loader jumps here after the checksum passes."}));
        call("record_note", serde_json::json!({"file": "games/elite.prg", "kind": "guess", "address": "$C005", "text": "Probably clears the screen: it walks HL up to the end of the pixels."}));
        call("record_note", serde_json::json!({"file": "games/elite.prg", "kind": "unknown", "address": "$C00A", "text": "Why does it compare against $5B and not $58?"}));
        call("record_note", serde_json::json!({"file": "games/elite.prg", "kind": "finding", "address": "$C00D", "text": "Returns to the loader."}));
        call("settle_note", serde_json::json!({"file": "games/elite.prg", "id": 4, "outcome": "confirmed with a breakpoint"}));
        if value.contains("window") {
            self.agents.notes.open = true;
        }
    }
}
