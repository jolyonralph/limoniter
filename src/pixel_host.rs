//! The window's side of the character and sprite editor: its window, kept open beside the text, and what it asks
//! for: files, the source at the cursor, the selection, and a Spectrum listing's UDG pictures.

use super::*;
use crate::pixel_editor::{Asked, Editor, Kind, Sheet};

/// A file read into the editor: SpritePad's .spd as C64 sprites, a .prg (or .64c) without its load address, .spr
/// as Next sprites unless C64 ones are being drawn, and anything else as the kind being drawn.
fn load_into(editor: &mut Editor, path: &Path, bytes: &[u8]) -> Result<(), String> {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let kind = editor.sheet.kind;
    let colours = editor.sheet.colours;
    if ending == "spd" {
        let sheet = Sheet::from_spd(bytes).ok_or_else(|| crate::i18n::tf!("{} isn't a SpritePad file Limoniter knows.", path.display()))?;
        *editor = Editor::new(sheet.kind);
        editor.sheet = sheet;
        return Ok(());
    }
    let (kind, bytes, load) = match ending.as_str() {
        "spr" if !kind.c64() => (Kind::Sprites, bytes, None),
        "prg" | "64c" if bytes.len() > 2 => {
            let kind = if kind.c64() { kind } else { Kind::C64Characters };
            (kind, &bytes[2..], Some(u16::from_le_bytes([bytes[0], bytes[1]])))
        }
        _ if kind == Kind::Characters && !bytes.is_empty() => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let layout = crate::zx_udg::guess_layout(&name, bytes.len());
            let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let output = editor.output;
            *editor = crate::zx_udg::editor_from(Some(path), bytes, None, layout, &stem)?;
            editor.output = output;
            return Ok(());
        }
        _ => (kind, bytes, None),
    };
    *editor = Editor::new(kind);
    editor.sheet = Sheet::from_bytes(kind, bytes);
    editor.sheet.colours = colours;
    if let Some(load) = load {
        editor.load_address = load;
    }
    Ok(())
}

impl Limoniter {
    pub(super) fn pixel_editor_window(&mut self, ctx: &Context) {
        let Some(mut editor) = self.pixel_editor.take() else {
            return;
        };
        let spectrum_basic = !self.no_file() && self.docs[self.active].text.zx.is_some();
        let mut open = true;
        let mut asked = None;
        let shown = crate::fit::Dialog::new(crate::i18n::tr("Characters and sprites")).open(&mut open).resizable(false).default_pos([200.0, 120.0]).show(ctx, |ui| {
            asked = editor.draw(ui, spectrum_basic);
        });
        // Ctrl+S saves the raw file when the editor's the last thing clicked in.
        if let Some(shown) = shown
            && let Some(pos) = ctx.input(|i| i.pointer.press_origin())
        {
            self.pixel_hot = shown.response.rect.contains(pos);
        }
        if !open {
            asked = Some(Asked::Close);
        }
        let Some(asked) = asked else {
            self.pixel_editor = Some(editor);
            return;
        };
        match asked {
            Asked::Close => {
                if !self.pixel_confirm_close(&mut editor) {
                    self.pixel_editor = Some(editor);
                }
                return;
            }
            Asked::SaveFile => {
                self.pixel_save_file(&mut editor);
            }
            Asked::Load => {
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Open characters or sprites")).add_filter(crate::i18n::tr("UDGs, fonts and sprites"), &["udg", "chr", "ch8", "fnt", "spr", "bin", "prg", "64c", "spd"]).add_filter(crate::i18n::tr("Any file"), &["*"]).pick_file() {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            if let Err(problem) = load_into(&mut editor, &path, &bytes) {
                                self.message("Characters and sprites", problem);
                            }
                        }
                        Err(e) => self.message("Characters and sprites", crate::i18n::tf!("Couldn't read {}.\n\n{e}", path.display())),
                    }
                }
            }
            Asked::Save if editor.zx.is_some() => self.pixel_save_zx_as(&mut editor),
            Asked::Save => {
                let kind = editor.sheet.kind;
                let (filter, endings): (&str, &[&str]) = match kind {
                    Kind::Sprites => ("Next sprites", &["spr", "bin"]),
                    Kind::Characters => ("UDGs or a font", &["udg", "chr", "bin"]),
                    Kind::C64Sprites | Kind::C64MultiSprites => ("C64 sprites", &["bin", "prg", "spd"]),
                    _ => ("C64 characters", &["bin", "prg", "64c"]),
                };
                if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the characters or sprites")).set_file_name(format!("{}.{}", editor.label, endings[0])).add_filter(filter, endings).save_file() {
                    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    let bytes = match ending.as_str() {
                        "prg" | "64c" if kind.c64() => editor.prg(),
                        "spd" if kind.c64_sprite() => editor.sheet.to_spd(),
                        _ => editor.sheet.to_bytes(),
                    };
                    if let Err(e) = codec::write_file(&path, &bytes) {
                        self.message("Characters and sprites", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
                    }
                }
            }
            Asked::Insert => {
                let text = editor.sheet.to_form(&editor.label, editor.output);
                if self.no_file() || self.docs[self.active].hex_mode || self.docs[self.active].text.read_only {
                    self.message("Characters and sprites", crate::i18n::tr("Open the source to put them in, with the cursor where they go.").into());
                } else {
                    let doc = &mut self.docs[self.active];
                    doc.text.begin_undo_group(false);
                    doc.text.type_text(&text);
                    doc.text.end_undo_group();
                }
            }
            Asked::FromSelection => {
                let kind = editor.sheet.kind;
                let selected = if self.no_file() { String::new() } else { self.docs[self.active].text.selection_text() };
                match Sheet::from_text(kind, &selected) {
                    Some(sheet) => {
                        editor.sheet = sheet;
                        editor.current = 0;
                    }
                    None => self.message("Characters and sprites", crate::i18n::tr("Select DB lines (DB, DEFB, !byte or FCB) whose numbers are the pictures.").into()),
                }
            }
            Asked::UseAsUdgs => {
                let bytes = editor.sheet.to_bytes();
                let index = self.active;
                self.give_udg_pictures(index, crate::zx_graphics::udgs_from_bytes(&bytes, 0), crate::i18n::tr("the character editor").into());
            }
        }
        self.pixel_editor = Some(editor);
    }
}

/// Where the animation settings of the raw Spectrum files are kept, unless this is a test or a screenshot.
fn sequences_folder() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::settings::data_folder().map(|f| f.join("udg-sequences"))
}

impl Limoniter {
    /// Opens a raw ZX Spectrum UDG or font file in the Character and sprite editor, remembered for Save. `layout`
    /// is what the person chose, or None to let the file's name and size say.
    pub(super) fn open_zx_raw(&mut self, path: &Path, layout: Option<crate::zx_udg::Layout>) -> bool {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.message("Characters and sprites", crate::i18n::tf!("Couldn't read {}.\n\n{e}", path.display()));
                return false;
            }
        };
        // A tape's first CODE block opens with its address.
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tap") || e.eq_ignore_ascii_case("tzx")) {
            return match crate::zx_udg::tap_codes(&bytes).into_iter().find(|c| c.bytes.len() >= 8) {
                Some(code) => self.open_zx_code(&code.name, code.address, &code.bytes),
                None => {
                    self.message("Characters and sprites", crate::i18n::tf!("{} has no CODE block of 8 bytes or more.", path.display()));
                    false
                }
            };
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let layout = layout.unwrap_or_else(|| crate::zx_udg::guess_layout(&name, bytes.len()));
        match crate::zx_udg::editor_from(Some(path), &bytes, None, layout, &stem) {
            Ok(mut editor) => {
                if let (Some(zx), Some(root)) = (editor.zx.as_mut(), sequences_folder())
                    && let Some(anim) = crate::zx_udg::recall(&root, path)
                {
                    zx.anim = anim;
                }
                if let Some(old) = self.pixel_editor.take() {
                    let mut old = old;
                    if !self.pixel_confirm_close(&mut old) {
                        self.pixel_editor = Some(old);
                        return false;
                    }
                }
                self.pixel_editor = Some(Box::new(editor));
                self.pixel_hot = true;
                self.note_recent_file(path);
                true
            }
            Err(problem) => {
                self.message("Characters and sprites", problem);
                false
            }
        }
    }

    /// Opens bytes taken from a tape's CODE block in the editor, keeping where they load.
    pub(super) fn open_zx_code(&mut self, name: &str, address: u16, bytes: &[u8]) -> bool {
        let layout = if bytes.len() >= crate::zx_udg::SET_BYTES && bytes.len().is_multiple_of(crate::zx_udg::SET_BYTES) { crate::zx_udg::Layout::Sets } else { crate::zx_udg::Layout::Udgs };
        match crate::zx_udg::editor_from(None, bytes, Some(address), layout, name.trim_end_matches(".code")) {
            Ok(editor) => {
                if let Some(mut old) = self.pixel_editor.take()
                    && !self.pixel_confirm_close(&mut old)
                {
                    self.pixel_editor = Some(old);
                    return false;
                }
                self.pixel_editor = Some(Box::new(editor));
                self.pixel_hot = true;
                true
            }
            Err(problem) => {
                self.message("Characters and sprites", problem);
                false
            }
        }
    }

    /// File, Save and Save as go to the editor when it holds a raw file and was the last thing clicked in, or there's no file open.
    pub(super) fn pixel_save_wanted(&self) -> bool {
        self.pixel_editor.as_ref().and_then(|e| e.zx.as_ref()).is_some_and(|zx| zx.path.is_some() || self.pixel_hot) && (self.pixel_hot || self.no_file())
    }

    pub(super) fn pixel_save_command(&mut self, as_new: bool) {
        let Some(mut editor) = self.pixel_editor.take() else { return };
        if as_new || editor.zx.as_ref().is_some_and(|zx| zx.path.is_none()) {
            self.pixel_save_zx_as(&mut editor);
        } else {
            self.pixel_save_file(&mut editor);
        }
        self.pixel_editor = Some(editor);
    }

    /// Writes a raw file back to where it came from: exactly its bytes.
    fn pixel_save_file(&mut self, editor: &mut Editor) -> bool {
        let Some(path) = editor.zx.as_ref().and_then(|zx| zx.path.clone()) else {
            self.pixel_save_zx_as(editor);
            return editor.zx.as_ref().is_some_and(|zx| zx.path.is_some()) && !editor.zx_modified();
        };
        match codec::write_file(&path, &editor.zx_bytes()) {
            Ok(()) => {
                editor.zx_saved(None);
                self.keep_sequence(editor);
                true
            }
            Err(e) => {
                self.message("Characters and sprites", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display()));
                false
            }
        }
    }

    fn keep_sequence(&self, editor: &Editor) {
        if let (Some(zx), Some(root)) = (editor.zx.as_ref(), sequences_folder())
            && let Some(path) = &zx.path
        {
            crate::zx_udg::keep(&root, path, &zx.anim);
        }
    }

    /// Save as for a raw Spectrum file: raw bytes (which the editor then keeps as its file), or a TAP.
    fn pixel_save_zx_as(&mut self, editor: &mut Editor) {
        let Some(zx) = editor.zx.as_ref() else { return };
        let first = zx.path.as_ref().and_then(|p| p.extension()).map_or_else(|| "udg".to_string(), |e| e.to_string_lossy().into_owned());
        let mut picker = crate::sys_dialogs::file_dialog()
            .set_title(crate::i18n::tr("Save the UDGs or font"))
            .set_file_name(format!("{}.{first}", zx.name))
            .add_filter(crate::i18n::tr("Raw ZX Spectrum bytes"), &["udg", "bin", "chr"])
            .add_filter(crate::i18n::tr("TAP tape with one CODE block"), &["tap"]);
        if let Some(folder) = zx.path.as_deref().and_then(Path::parent) {
            picker = picker.set_directory(folder);
        }
        let Some(path) = picker.save_file() else { return };
        let tap = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tap"));
        let bytes = if tap { editor.zx_tap().unwrap_or_default() } else { editor.zx_bytes() };
        match codec::write_file(&path, &bytes) {
            Ok(()) => {
                if !tap {
                    editor.zx_saved(Some(&path));
                    self.keep_sequence(editor);
                }
                self.note_recent_file(&path);
            }
            Err(e) => self.message("Characters and sprites", crate::i18n::tf!("Couldn't save {}.\n\n{e}", path.display())),
        }
    }

    /// Whether the editor may go: a raw file with changes asks first.
    pub(super) fn pixel_confirm_close(&mut self, editor: &mut Editor) -> bool {
        self.keep_sequence(editor);
        if !editor.zx_modified() || editor.zx.as_ref().is_none_or(|zx| zx.path.is_none() && zx.saved.is_empty()) {
            return true;
        }
        let name = editor.zx.as_ref().and_then(|zx| zx.path.as_ref()).and_then(|p| p.file_name()).map_or_else(|| editor.label.clone(), |n| n.to_string_lossy().into_owned());
        let answer = crate::sys_dialogs::message_dialog().set_title(crate::i18n::tr("Characters and sprites")).set_level(MessageLevel::Warning).set_description(crate::i18n::tf!("Save changes to {name}?")).set_buttons(MessageButtons::YesNoCancel).show();
        match answer {
            MessageDialogResult::Yes => self.pixel_save_file(editor),
            MessageDialogResult::No => true,
            _ => false,
        }
    }

    /// Shows or puts away the Terminal panel, its shells running on; with none yet, starts one.
    pub(super) fn toggle_terminal(&mut self) {
        if self.terminal.is_some() {
            self.terminal_hidden = !self.terminal_hidden;
            if self.terminal_hidden {
                self.pending_focus = true;
            }
            return;
        }
        self.new_terminal(None);
    }

    /// Starts another terminal, in front of any others: in a folder, or the open folder's, or the file's.
    pub(super) fn new_terminal(&mut self, folder: Option<PathBuf>) {
        let shell = crate::terminal::Shell::from_id(&self.terminal_shell);
        self.new_terminal_with(folder, &shell);
    }

    /// A terminal running a shell of the kind given (a WSL distribution, Command Prompt…).
    pub(super) fn new_terminal_with(&mut self, folder: Option<PathBuf>, shell: &crate::terminal::Shell) {
        self.new_terminal_full(folder, shell, &Default::default());
    }

    /// The same, with a name, environment and start command (a restarted terminal keeps its own).
    pub(super) fn new_terminal_full(&mut self, folder: Option<PathBuf>, shell: &crate::terminal::Shell, extras: &crate::terminal_kept::Extras) {
        let folder = folder
            .or_else(|| self.project.as_ref().and_then(|p| p.root.clone()))
            .or_else(|| self.docs.get(self.active).and_then(|d| d.path.as_deref()).and_then(Path::parent).map(Path::to_path_buf))
            .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        match crate::terminal::Terminal::start_shell_with(shell, &folder, 12, 80, &extras.env) {
            Ok(mut terminal) => {
                terminal.extras = crate::terminal_kept::Extras { kept: None, ..extras.clone() };
                if let Some(bytes) = crate::terminal_kept::start_bytes(&extras.start, extras.run) {
                    terminal.send(&bytes);
                }
                self.show_terminal(terminal);
                // A WSL shell can be offered the limoniter command, if its distribution hasn't got it.
                if let crate::terminal::Shell::Wsl(name) = shell {
                    self.wsl_terminal_started(name);
                }
            }
            Err(problem) => self.message("Terminal", problem),
        }
    }

    /// Puts a terminal that's been started in front of any others.
    pub(super) fn show_terminal(&mut self, terminal: crate::terminal::Terminal) {
        self.show_terminal_plain(terminal);
        // With Settings saying so, a terminal made while a project is open is kept with it (not one restarted).
        if self.prefs.keep_new_terminals && !self.restarting_terminal && self.project.is_some() && self.terminal_menu_info(self.terminal_number).cannot.is_none() {
            self.keep_terminal(self.terminal_number);
        }
    }

    /// Puts a terminal in front without keeping it with the project.
    pub(super) fn show_terminal_plain(&mut self, terminal: crate::terminal::Terminal) {
        if let Some(front) = self.terminal.take() {
            self.terminals_behind.push((self.terminal_number, front));
        }
        self.terminals_made += 1;
        self.terminal_number = self.terminals_made;
        self.terminal = Some(Box::new(terminal));
        self.terminal_hidden = false;
    }

    /// Brings a terminal, by its number, to the front.
    pub(super) fn switch_terminal(&mut self, number: u32) {
        if let Some(at) = self.terminals_behind.iter().position(|(n, _)| *n == number)
            && let Some(front) = self.terminal.take()
        {
            let (n, chosen) = self.terminals_behind.remove(at);
            self.terminals_behind.push((self.terminal_number, front));
            self.terminal = Some(chosen);
            self.terminal_number = n;
        }
    }

    /// Ends the terminal in front; another, if there is one, comes forward.
    pub(super) fn close_terminal(&mut self) {
        self.terminal = None;
        if let Some(at) = (0..self.terminals_behind.len()).max_by_key(|&i| self.terminals_behind[i].0) {
            let (n, next) = self.terminals_behind.remove(at);
            self.terminal = Some(next);
            self.terminal_number = n;
        } else {
            self.pending_focus = true;
        }
    }

    pub(super) fn terminal_panel(&mut self, ui: &mut Ui) {
        let mut close = false;
        let mut restart = false;
        let mut new_with: Option<crate::terminal::Shell> = None;
        let mut new_ssh: Option<crate::remote::Site> = None;
        // Looked at before the terminal is borrowed: a new server's key to ask about, a password to keep.
        self.check_ssh_terminals();
        let servers = super::ssh_terminal_host::ssh_servers(&self.remote_sites);
        let mut default_shell: Option<String> = None;
        let font_size = self.text_view_options().font_size;
        let offer = self.wsl_command.offer.clone().map(|name| (self.wsl_on_path(&name), name));
        let mut wsl_answer = None;
        let mut menu_choice = None;
        let mut rename_done: Option<(u32, Option<String>)> = None;
        // What each terminal's right-click menu says, found before the front one is borrowed.
        let infos: Vec<(u32, super::terminal_kept_host::MenuInfo)> = self.terminal.iter().map(|_| self.terminal_number).chain(self.terminals_behind.iter().map(|(n, _)| *n)).map(|n| (n, self.terminal_menu_info(n))).collect();
        let info_of = |number: u32| infos.iter().find(|(n, _)| *n == number).map(|(_, i)| i.clone()).unwrap_or_default();
        let Some(terminal) = self.terminal.as_mut() else {
            return;
        };
        if terminal.changed.swap(false, std::sync::atomic::Ordering::Relaxed) {
            ui.ctx().request_repaint();
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        let folder = terminal.folder.display().to_string();
        // Every terminal's tab, in the order they were started: its number and its folder's name.
        let name_of = |t: &crate::terminal::Terminal| t.title();
        let mut tabs: Vec<(u32, String, String)> = self.terminals_behind.iter().map(|(n, t)| (*n, name_of(t), t.folder.display().to_string())).collect();
        tabs.push((self.terminal_number, name_of(terminal), folder.clone()));
        tabs.sort_by_key(|(n, ..)| *n);
        let shown = tab_names(&tabs.iter().map(|(_, name, _)| name.clone()).collect::<Vec<_>>());
        for ((_, name, _), label) in tabs.iter_mut().zip(shown) {
            *name = label;
        }
        let front = self.terminal_number;
        let (mut switch, mut new) = (None, false);
        Panel::bottom("terminal-panel").default_size(240.0).resizable(true).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (number, name, place) in &tabs {
                    let info = info_of(*number);
                    let label = if info.kept { format!("{name} \u{2022}") } else { name.clone() };
                    let hover = if info.kept { format!("{place}\n{}", crate::i18n::tr("Kept with the project")) } else { place.clone() };
                    if let Some(edit) = self.terminal_renaming.as_mut().filter(|r| r.number == *number) {
                        // The name is typed on the tab itself: Enter keeps it, Escape leaves it, clicking away keeps it.
                        let id = ui.scope_id().with(("terminal-rename", *number));
                        let mut out = egui::TextEdit::singleline(&mut edit.text).id(id).font(egui::FontId::proportional(12.5)).desired_width(120.0).show(ui);
                        if edit.first {
                            edit.first = false;
                            out.response.request_focus();
                            let end = egui::text::CCursor::new(edit.text.chars().count());
                            out.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
                            out.state.store(ui.ctx(), id);
                        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            rename_done = Some((*number, None));
                        } else if out.response.lost_focus() {
                            rename_done = Some((*number, Some(edit.text.clone())));
                        }
                        continue;
                    }
                    let response = ui.selectable_label(*number == front, RichText::new(label).size(12.5)).on_hover_text(hover);
                    if response.clicked() && *number != front {
                        switch = Some(*number);
                    }
                    if response.double_clicked() {
                        menu_choice = Some(super::terminal_kept_host::Choice::Rename(*number));
                    }
                    crate::fit::context_menu(&response, |ui| {
                        if let Some(choice) = super::terminal_kept_host::menu(ui, *number, &info) {
                            menu_choice = Some(choice);
                        }
                    });
                }
                let shells = crate::terminal::shells();
                if shells.len() < 2 && servers.is_empty() {
                    if ui.small_button("+").on_hover_text(crate::i18n::tr("Another terminal")).clicked() {
                        new = true;
                    }
                } else {
                    // On Windows, which shell: PowerShell, Command Prompt, Git Bash or a WSL distribution.
                    crate::fit::menu_button(ui, "+", |ui| {
                        for shell in &shells {
                            if ui.button(shell.label()).clicked() {
                                new_with = Some(shell.clone());
                                ui.close();
                            }
                        }
                        // The servers saved for SFTP, which a terminal can open on too.
                        for (name, site) in &servers {
                            if ui.button(crate::i18n::tf!("SSH: {name}")).on_hover_text(site.url("")).clicked() {
                                new_ssh = Some(site.clone());
                                ui.close();
                            }
                        }
                        if shells.len() > 1 {
                            ui.separator();
                            crate::fit::menu_button(ui, crate::i18n::tr("Open new terminals with"), |ui| {
                                for shell in &shells {
                                    if ui.radio(shell.id() == self.terminal_shell, shell.label()).clicked() {
                                        default_shell = Some(shell.id());
                                        ui.close();
                                    }
                                }
                            });
                        }
                    })
                    .response
                    .on_hover_text(crate::i18n::tr("Another terminal"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = crate::access::called(ui.small_button(crate::i18n::tr("\u{D7}")), "Close").on_hover_text(crate::i18n::tr("Close it, ending the shell")).clicked();
                    restart = ui.small_button(crate::i18n::tr("Restart")).on_hover_text(crate::i18n::tr("A fresh shell")).clicked();
                });
            });
            if let Some((on_path, name)) = &offer {
                wsl_answer = Self::wsl_offer_bar(ui, name, *on_path);
            }
            let screen = crate::terminal::draw(ui, terminal, font_size);
            crate::fit::context_menu(&screen, |ui| {
                crate::terminal::edit_menu(ui, terminal);
                if let Some(choice) = super::terminal_kept_host::menu(ui, front, &info_of(front)) {
                    menu_choice = Some(choice);
                }
            });
        });
        if let Some(answer) = wsl_answer {
            self.wsl_answered(answer);
        }
        if let Some((number, typed)) = rename_done {
            self.terminal_renaming = None;
            if let Some(typed) = typed {
                self.rename_terminal(number, &typed);
            }
        }
        if let Some(choice) = menu_choice {
            self.terminal_choice(choice);
        }
        if close {
            self.request_close_terminal();
        } else if restart {
            let (folder, shell) = self.terminal.as_ref().map_or((None, Default::default()), |t| (Some(t.folder.clone()), t.shell.clone()));
            let ssh = self.terminal.as_ref().and_then(|t| t.ssh.clone());
            // Its name, environment and start command go with it, and a project that keeps it still does.
            let extras = self.terminal.as_ref().map(|t| t.extras.clone()).unwrap_or_default();
            self.terminal = None;
            self.restarting_terminal = true;
            if let Some((site, folder)) = ssh {
                self.open_ssh_terminal_with(&site, folder, &extras);
            } else {
                self.new_terminal_full(folder, &shell, &extras);
            }
            self.restarting_terminal = false;
            if let Some(terminal) = self.terminal.as_mut() {
                terminal.extras.kept = extras.kept;
            }
            // A restarted one keeps its number and place.
            self.terminals_made -= 1;
            self.terminal_number = front;
        } else if let Some(number) = switch {
            self.switch_terminal(number);
        } else if new {
            self.new_terminal(None);
        } else if let Some(shell) = new_with {
            self.new_terminal_with(None, &shell);
        } else if let Some(site) = new_ssh {
            self.open_ssh_terminal(&site, None);
        }
        if let Some(id) = default_shell {
            self.terminal_shell = id;
            self.save_settings_if_changed();
        }
    }
}

/// The names on the terminals' tabs, in their order: each its own name (its folder, or the name it was given), and
/// a name that's already on a tab before it told apart as "app (2)", "app (3)". There are no numbers: they'd change
/// as terminals were closed, and the tab's place says which it is.
fn tab_names(names: &[String]) -> Vec<String> {
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    names
        .iter()
        .map(|name| {
            let count = seen.entry(name.as_str()).or_insert(0);
            *count += 1;
            if *count == 1 { name.clone() } else { format!("{name} ({count})") }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn terminal_tabs_show_their_names_with_a_repeated_one_told_apart() {
        let names: Vec<String> = ["app", "web", "app", "app", "web"].map(String::from).to_vec();
        assert_eq!(super::tab_names(&names), ["app", "web", "app (2)", "app (3)", "web (2)"]);
        assert!(super::tab_names(&[]).is_empty());
    }

    use super::super::tests::app_with;
    use super::*;

    #[test]
    fn terminals_have_tabs_and_hiding_the_panel_keeps_them_running() {
        let (mut app, ctx) = app_with("");
        app.toggle_terminal();
        assert!(app.terminal.is_some() && !app.terminal_hidden);
        app.new_terminal(Some(std::env::temp_dir()));
        app.new_terminal(None);
        assert_eq!((app.terminal_number, app.terminals_behind.len()), (3, 2));
        // Drawn with its three tabs.
        ctx.run_ui(Default::default(), |ui| app.terminal_panel(ui)).textures_delta.clear();
        app.switch_terminal(2);
        assert_eq!(app.terminal_number, 2);
        assert_eq!(app.terminal.as_ref().unwrap().folder, std::env::temp_dir());
        // Put away and back: still the same three.
        app.toggle_terminal();
        assert!(app.terminal_hidden && app.terminal.is_some());
        app.toggle_terminal();
        assert!(!app.terminal_hidden);
        // Closing the one in front brings the newest of the rest forward.
        app.close_terminal();
        assert_eq!((app.terminal_number, app.terminals_behind.len()), (3, 1));
        app.close_terminal();
        app.close_terminal();
        assert!(app.terminal.is_none());
    }

    #[test]
    fn the_window_draws_in_every_kind() {
        let (mut app, ctx) = app_with("");
        for kind in Kind::ALL {
            app.pixel_editor = Some(Box::new(Editor::new(kind)));
            for _ in 0..3 {
                ctx.run_ui(Default::default(), |ui| app.pixel_editor_window(ui.ctx())).textures_delta.clear();
            }
            assert!(app.pixel_editor.is_some());
        }
    }

    #[test]
    fn characters_go_into_the_source_and_come_back_from_it() {
        let (mut app, _ctx) = app_with("");
        app.new_document();
        let mut editor = Editor::new(Kind::Characters);
        editor.sheet = Sheet::from_bytes(Kind::Characters, &[0x18, 0x3C, 0x7E, 0xFF, 0xFF, 0x7E, 0x3C, 0x18]);
        editor.label = "ship".into();
        app.pixel_editor = Some(Box::new(editor));
        // Put in the source, as the button does.
        let text = app.pixel_editor.as_ref().unwrap().sheet.to_db("ship");
        app.doc().text.type_text(&text);
        assert_eq!(&*app.doc().text.line(1), "        db $18,$3C,$7E,$FF,$FF,$7E,$3C,$18");
        // Read back from a selection.
        app.doc().text.move_caret(0, 0, false);
        app.doc().text.move_caret(2, 0, true);
        let back = Sheet::from_text(Kind::Characters, &app.doc().text.selection_text()).unwrap();
        assert_eq!(back.to_bytes(), [0x18, 0x3C, 0x7E, 0xFF, 0xFF, 0x7E, 0x3C, 0x18]);
    }

    #[test]
    fn c64_files_load_by_their_kind() {
        // A charset .prg: its load address kept, the rest characters.
        let mut prg = vec![0x00, 0x30];
        prg.extend((0..2048).map(|i| i as u8));
        let mut editor = Editor::new(Kind::Characters);
        load_into(&mut editor, Path::new("font.prg"), &prg).unwrap();
        assert_eq!((editor.sheet.kind, editor.sheet.items.len(), editor.load_address), (Kind::C64Characters, 256, 0x3000));
        assert_eq!(editor.prg(), prg);
        // SpritePad's file becomes C64 sprites, whatever was being drawn.
        let mut sprites = Editor::new(Kind::C64MultiSprites);
        sprites.sheet.items[0][5] = 3;
        let spd = sprites.sheet.to_spd();
        load_into(&mut editor, Path::new("s.spd"), &spd).unwrap();
        assert_eq!((editor.sheet.kind, editor.sheet.items.len()), (Kind::C64MultiSprites, 8));
        assert_eq!(editor.sheet.to_spd(), spd);
        assert!(load_into(&mut editor, Path::new("bad.spd"), b"nothing").is_err());
        // .spr is the Next's, unless C64 sprites are being drawn.
        let mut next = Editor::new(Kind::Characters);
        load_into(&mut next, Path::new("a.spr"), &[0; 256]).unwrap();
        assert_eq!(next.sheet.kind, Kind::Sprites);
    }
}
