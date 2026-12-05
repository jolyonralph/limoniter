//! Coming from…: another editor's settings found on this computer (VS Code, UltraEdit, JetBrains IDEs), shown with
//! a tick for each, and what's ticked brought across. Opened from the first run's welcome (profiles20) and from
//! Settings, Import. The finding and applying are in `coming_from` and its readers; this is the box.

use super::*;
use crate::coming_from::{self, Group, Roots, Source, Targets};

#[derive(Default)]
pub(super) struct ComingFromBox {
    sources: Vec<Source>,
    /// What's happening or happened last, and whether it went wrong.
    status: String,
    problem: bool,
}

impl Limoniter {
    /// Opens the Coming from… box.
    pub(super) fn open_coming_from(&mut self) {
        self.open_coming_from_in(&Roots::from_env());
    }

    pub(super) fn open_coming_from_in(&mut self, roots: &Roots) {
        let mut sources = coming_from::find(roots);
        coming_from::fill_now(&mut sources, &self.current_settings());
        self.dialog = Dialog::ComingFrom(Box::new(ComingFromBox { sources, ..ComingFromBox::default() }));
    }

    /// A copy of the settings as they are now, beside the settings file, before anything is changed.
    fn write_coming_from_backup(&self) -> Option<PathBuf> {
        let folder = settings_folder()?;
        let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S");
        let backup = folder.join(format!("settings before coming from {stamp}.txt"));
        let text = crate::settings_file::bundle(&self.current_settings(), &self.encodings_text(), env!("CARGO_PKG_VERSION"), &stamp.to_string());
        std::fs::create_dir_all(&folder).ok()?;
        std::fs::write(&backup, text).ok().map(|()| backup)
    }

    /// Brings across what's ticked: the settings backed up first, then each thing put where Limoniter keeps it.
    fn bring_across(&mut self, ctx: &Context) {
        let Dialog::ComingFrom(state) = &mut self.dialog else { return };
        let sources = std::mem::take(&mut state.sources);
        let count: usize = sources.iter().map(Source::ticked).sum();
        if count == 0 {
            state.sources = sources;
            return;
        }
        if !ask_yes_no(crate::i18n::tr("Coming from\u{2026}"), &crate::i18n::tf!("Bring {count} things across into Limoniter?\n\nThe settings Limoniter has now are kept as a file beside them first, in case you want them back.")) {
            if let Dialog::ComingFrom(state) = &mut self.dialog {
                state.sources = sources;
            }
            return;
        }
        let kept = self.write_coming_from_backup();
        let targets = Targets { grammars: crate::highlight::grammars_folder(), tag_lists: crate::tag_lists::user_folder(), extensions: crate::vsix::folder() };
        let done = coming_from::apply(&sources, &self.current_settings(), &targets);
        let mut report = done.report.clone();
        self.apply_settings(ctx, done.settings.clone());
        if done.preset.is_some() || !done.keys.is_empty() {
            let (taken, left) = crate::user_keys::import(done.preset, &done.keys);
            report.push(crate::i18n::tf!("{taken} keys taken."));
            report.extend(left);
        }
        if done.extensions_changed {
            crate::vsix::reload();
            self.extensions_changed(ctx);
        }
        if done.grammars_changed {
            crate::highlight::reload(ctx.clone());
        }
        self.save_settings_if_changed();
        let note = kept.map_or_else(String::new, |kept| crate::i18n::tf!("\n\nThe settings it had before are in {}.", kept.display()));
        let n = done.done;
        self.message("Coming from\u{2026}", crate::i18n::tf!("{n} things brought across.{note}\n\n{}", report.join("\n")));
    }

    pub(super) fn coming_from_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::ComingFrom(state) = &mut self.dialog else { return false };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut bring, mut again, mut open_file) = (false, false, false);
        let total: usize = state.sources.iter().map(Source::ticked).sum();
        crate::fit::Dialog::new(crate::i18n::tr("Coming from\u{2026}")).collapsible(false).resizable(true).default_size([760.0, 600.0]).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.label(RichText::new(crate::i18n::tr("Settings found from other editors on this computer. Tick what to bring across: nothing is changed until you say so, and the settings Limoniter has now are kept first. Passwords, tokens and keys are never read.")).color(theme::text_dim()));
                ui.add_space(6.0);
                if state.sources.is_empty() {
                    ui.label(crate::i18n::tr("Nothing from VS Code, UltraEdit or a JetBrains IDE was found here. If you have exported settings (an UltraEdit .ini, a JetBrains settings ZIP, a VS Code settings.json), open the file."));
                }
                if !state.status.is_empty() {
                    let colour = if state.problem { theme::rainbow_mistake() } else { theme::text_dim() };
                    ui.label(RichText::new(&state.status).color(colour));
                }
                for (n, source) in state.sources.iter_mut().enumerate() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&source.label).strong().size(15.0));
                        ui.label(RichText::new(source.folder.display().to_string()).color(theme::text_faint()).size(11.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(crate::i18n::tr("None")).clicked() {
                                source.set_all(false);
                            }
                            if ui.small_button(crate::i18n::tr("All")).clicked() {
                                source.set_all(true);
                            }
                        });
                    });
                    egui::ScrollArea::vertical().id_salt(("coming-from", n)).max_height(250.0).auto_shrink([false, true]).show(ui, |ui| {
                        for group in Group::ALL {
                            if !source.items.iter().any(|i| i.group == group) {
                                continue;
                            }
                            ui.label(RichText::new(group.title()).strong().color(theme::accent()));
                            for item in source.items.iter_mut().filter(|i| i.group == group) {
                                ui.horizontal_wrapped(|ui| {
                                    let can = item.change.is_some();
                                    ui.add_enabled(can, egui::Checkbox::new(&mut item.ticked, RichText::new(&item.title)));
                                    if !item.becomes.is_empty() {
                                        let shown = if item.now.is_empty() { item.becomes.clone() } else { crate::i18n::tf!("{} \u{2192} {}", item.now, item.becomes) };
                                        ui.label(RichText::new(shown).color(theme::text_dim()).size(12.0));
                                    }
                                });
                                if !item.note.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.add_space(24.0);
                                        ui.label(RichText::new(&item.note).color(theme::text_faint()).size(11.5));
                                    });
                                }
                            }
                            ui.add_space(4.0);
                        }
                    });
                    ui.separator();
                }
            }
            crate::fit::Part::Buttons => {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    open_file = ui.button(crate::i18n::tr("Open an exported file\u{2026}")).on_hover_text(crate::i18n::tr("UltraEdit's exported settings (.ini), a JetBrains settings ZIP, or a VS Code settings.json")).clicked();
                    again = ui.button(crate::i18n::tr("Look again")).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(crate::i18n::tr("Close")).clicked() {
                            close = true;
                        }
                        bring = ui.add_enabled(total > 0, Button::new(crate::i18n::tf!("Bring across ({total})"))).clicked();
                    });
                });
            }
        });
        if open_file
            && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Open exported settings")).pick_file()
        {
            let found = coming_from::find_in_file(&path);
            let settings = self.current_settings();
            if let Dialog::ComingFrom(state) = &mut self.dialog {
                match found {
                    Ok(source) => {
                        let mut one = vec![source];
                        coming_from::fill_now(&mut one, &settings);
                        state.sources.extend(one);
                        state.status.clear();
                        state.problem = false;
                    }
                    Err(problem) => {
                        state.status = problem;
                        state.problem = true;
                    }
                }
            }
        }
        if again {
            self.open_coming_from();
        } else if bring {
            self.bring_across(ctx);
        } else if close {
            self.close_dialog();
        }
        true
    }

    /// A screenshot step: the box, looking in a made-up home folder instead of the real one.
    pub(super) fn coming_from_screenshot_step(&mut self, home: &str) {
        let home = PathBuf::from(home);
        let roots = Roots { home: home.clone(), appdata: Some(home.join("AppData")), config: Some(home.join(".config")), support: None };
        self.open_coming_from_in(&roots);
    }
}

#[cfg(test)]
mod tests {
    use super::menus::{Entry, MENUS};

    /// Every command name in the key tables, as the menus have it.
    fn menu_names() -> Vec<String> {
        fn walk(path: &str, entries: &[Entry], out: &mut Vec<String>) {
            for entry in entries {
                match entry {
                    Entry::Item(name, _) | Entry::Keyed(name, _, _) => out.push(format!("{path} \u{203A} {name}")),
                    Entry::Check(name, _) => out.push(format!("{path} \u{203A} {name}")),
                    Entry::Sub(name, inner) => walk(&format!("{path} \u{203A} {name}"), inner, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        for (name, entries) in MENUS {
            walk(name, entries, &mut out);
        }
        out
    }

    #[test]
    fn every_command_the_key_tables_name_is_in_the_menus() {
        let names = menu_names();
        let mut wrong = Vec::new();
        for (id, name) in crate::coming_from_keys::VSCODE.iter().chain(crate::coming_from_keys::JETBRAINS.iter()) {
            if !names.iter().any(|n| n == name) {
                wrong.push(format!("{id}: {name}"));
            }
        }
        assert!(wrong.is_empty(), "not in the menus: {wrong:#?}");
    }
}
