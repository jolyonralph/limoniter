//! The window's side of encrypting a file: File, This file, Encrypt with a password and Remove the password, and the
//! box that asks for the password when one of Limoniter's encrypted files is opened. The cipher itself is in
//! `file_password.rs`.

use super::*;
use crate::file_password::{self, Strength};

/// What the box is for.
pub(super) enum Mode {
    /// Choosing a password for the file in front, asked for twice.
    Encrypt,
    /// Taking the password off the file in front, after saying what that does.
    Remove,
    /// Asking for the password of the encrypted file at this path, which isn't open yet.
    Open(PathBuf),
}

pub(super) struct PasswordBox {
    pub mode: Mode,
    pub password: String,
    pub again: String,
    pub error: String,
}

impl PasswordBox {
    pub fn new(mode: Mode) -> Self {
        PasswordBox { mode, password: String::new(), again: String::new(), error: String::new() }
    }
}

impl Limoniter {
    /// Whether the file in front could be saved encrypted: one held whole in memory, written by Limoniter itself.
    pub(super) fn can_encrypt(&self) -> bool {
        if self.no_file() {
            return false;
        }
        let doc = &self.docs[self.active];
        doc.browser.is_none()
            && doc.paint.is_none()
            && doc.tracker.is_none()
            && doc.chip.is_none()
            && doc.gamekit.is_none()
            && doc.synth.is_none() && doc.roll.is_none()
            && doc.data.is_none()
            && doc.compare.is_none()
            && doc.merge.is_none()
            && doc.game.is_none()
            && doc.narrow.is_none()
            && doc.remote.is_none()
            && doc.scanning.is_none()
            && !doc.text.read_only
            && !(doc.hex_mode && doc.hex.is_on_disk())
            && !(!doc.hex_mode && doc.text.is_disk_backed())
    }

    pub(super) fn begin_encrypt(&mut self) {
        if !self.can_encrypt() {
            self.message("Encrypt with a password", crate::i18n::tr("This file can't be encrypted here: it's read-only, only part of it is showing, or it's too large to be held in memory whole.").into());
            return;
        }
        self.dialog = Dialog::Password(Box::new(PasswordBox::new(Mode::Encrypt)));
    }

    pub(super) fn begin_remove_password(&mut self) {
        if self.no_file() || self.docs[self.active].password.is_none() {
            self.message("Remove the password", crate::i18n::tr("This file isn't saved under a password.").into());
            return;
        }
        self.dialog = Dialog::Password(Box::new(PasswordBox::new(Mode::Remove)));
    }

    /// Makes the file in front encrypted under this password, saving it at once if it has been saved before. If that
    /// can't be done, it's as it was.
    pub(super) fn encrypt_active(&mut self, password: String) -> bool {
        let index = self.active;
        let before = self.docs[index].password.replace(password);
        if self.docs[index].path.is_some() && !self.save(index) {
            self.docs[index].password = before;
            return false;
        }
        self.print_status = crate::i18n::tr("The file is saved encrypted now, and on every save until the password is removed.").to_string();
        true
    }

    /// Takes the password off the file in front, and saves it as plain text at once if it has been saved before.
    pub(super) fn remove_password_active(&mut self) -> bool {
        let index = self.active;
        let before = self.docs[index].password.take();
        if self.docs[index].path.is_some() && !self.save(index) {
            self.docs[index].password = before;
            return false;
        }
        self.print_status = crate::i18n::tr("The password is removed. The file is saved as plain text now.").to_string();
        true
    }

    /// Opens an encrypted file with the password given. On a wrong one, says so.
    pub(super) fn open_encrypted(&mut self, path: &Path, password: &str) -> Result<(), String> {
        let sealed = std::fs::read(path).map_err(|e| crate::i18n::tf!("Couldn't open {}.\n\n{e}", path.display()))?;
        let plain = file_password::decrypt(&sealed, password).map_err(|failure| failure.said())?;
        let doc = Document::from_decrypted(path, plain, self.encoding_prefs.get(path), password);
        self.add_opened(doc, path);
        Ok(())
    }

    /// What happens when the button is pressed or Enter is: the mistakes are said in the box, and the rest done.
    pub(super) fn password_go(&mut self) {
        let Dialog::Password(state) = &mut self.dialog else {
            return;
        };
        match &state.mode {
            Mode::Encrypt => {
                if state.password.is_empty() {
                    state.error = crate::i18n::tr("Type a password.").into();
                } else if state.password != state.again {
                    state.error = crate::i18n::tr("The two passwords aren't the same.").into();
                } else {
                    let password = std::mem::take(&mut state.password);
                    self.dialog = Dialog::None;
                    self.pending_focus = true;
                    self.encrypt_active(password);
                }
            }
            Mode::Remove => {
                self.dialog = Dialog::None;
                self.pending_focus = true;
                self.remove_password_active();
            }
            Mode::Open(path) => {
                let (path, password) = (path.clone(), std::mem::take(&mut state.password));
                match self.open_encrypted(&path, &password) {
                    Ok(()) => self.dialog = Dialog::None,
                    Err(problem) => {
                        if let Dialog::Password(state) = &mut self.dialog {
                            state.error = problem;
                        }
                    }
                }
            }
        }
    }

    /// For tests: the box's button pressed without drawing it.
    #[cfg(test)]
    pub(super) fn password_dialog_step(&mut self, _ctx: &Context) -> bool {
        self.password_go();
        true
    }

    pub(super) fn password_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::Password(state) = &mut self.dialog else {
            return false;
        };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut go = false;
        let (title, action) = match &state.mode {
            Mode::Encrypt => (crate::i18n::tr("Encrypt with a password"), crate::i18n::tr("Encrypt")),
            Mode::Remove => (crate::i18n::tr("Remove the password"), crate::i18n::tr("Remove")),
            Mode::Open(_) => (crate::i18n::tr("Password"), crate::i18n::tr("Open")),
        };
        crate::fit::Dialog::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            match &state.mode {
                Mode::Encrypt => {
                    ui.label(crate::i18n::tr("The file is saved encrypted from now on, with AES-256. The password is kept only while the tab is open, and if it's lost, so is the file."));
                    ui.label(crate::i18n::tr("Password:"));
                    let field = ui.add(egui::TextEdit::singleline(&mut state.password).password(true));
                    field.request_focus();
                    ui.label(crate::i18n::tr("Password again:"));
                    let again = ui.add(egui::TextEdit::singleline(&mut state.again).password(true));
                    go = again.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let hint = Strength::of(&state.password).hint();
                    if !hint.is_empty() {
                        ui.label(hint);
                    }
                }
                Mode::Remove => {
                    ui.label(crate::i18n::tr("The file will be saved as plain text, which anyone can read. Remove the password?"));
                }
                Mode::Open(path) => {
                    ui.label(crate::i18n::tf!("{} is encrypted. Type its password:", path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())));
                    let field = ui.add(egui::TextEdit::singleline(&mut state.password).password(true));
                    field.request_focus();
                    go = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                }
            }
            if !state.error.is_empty() {
                ui.colored_label(theme::change_unsaved(), &state.error);
            }
            ui.horizontal(|ui| {
                go |= ui.button(action).clicked();
                close |= ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if go {
            self.password_go();
        } else if close {
            self.dialog = Dialog::None;
            self.pending_focus = true;
        }
        true
    }
}
