//! The Themes box's list as a tree of folders: the Default folder, the person's folders, then themes at the root,
//! with a folder bar for making, renaming and deleting folders, and dragging or a menu to move a theme.

use super::theme_host::{Themes, ThemeBox};
use super::*;
use eframe::egui::{Response, Sense};
use crate::theme_folders::{Folders, Groups, Kind, DEFAULT};

/// What the right-click menu of a theme or folder in the list asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ListAsk {
    /// Make it the usual theme (for documents, or the window's).
    Use(String),
    /// A copy of it, to change.
    Copy(String),
    /// A theme to a folder, or to the root with `None`: by the menu, or by dragging it onto a folder.
    Move(String, Option<String>),
    /// A folder to be given another name, or to be deleted.
    RenameFolder(String),
    DeleteFolder(String),
}

/// What a folder bar is in the middle of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FolderEdit {
    /// A new folder, with the name typed so far.
    New(String),
    /// A folder (by its name now) with the name typed so far.
    Rename(String, String),
}

/// What's carried while a theme is dragged to a folder.
#[derive(Clone, Debug)]
struct Dragged(String);

fn folder_title(folder: &str) -> String {
    if folder == DEFAULT { crate::i18n::tr(DEFAULT).to_string() } else { folder.to_string() }
}

/// The list of themes: Limoniter's own with a lock in the Default folder, then your folders, then your themes at the
/// root. A click chooses a theme to see (and, if it's yours, to change); the right button offers Edit, Use, Make a
/// copy, and Move to folder; a theme can be dragged onto a folder (or onto "Not in a folder").
pub(super) fn theme_tree(ui: &mut Ui, groups: &Groups, folders: &mut Folders, chosen: &mut String, selected: &mut Option<String>, in_use: &[&str], use_words: &str) -> Option<ListAsk> {
    let mut asked = None;
    let names = folders.names();
    egui::ScrollArea::vertical().id_salt("theme-list").max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
        for (folder, list) in &groups.folders {
            let is_default = folder == DEFAULT;
            let open = folders.is_open(folder);
            let mut title = RichText::new(format!("{} ({})", folder_title(folder), list.len()));
            if selected.as_deref() == Some(folder.as_str()) {
                title = title.strong();
            }
            let shown = egui::CollapsingHeader::new(title).id_salt(("theme-folder", folder.as_str())).open(Some(open)).show(ui, |ui| {
                let example = |name: &String| crate::picture_examples::example(name).is_some();
                let mut heading_shown = false;
                for name in list.iter().filter(|n| !example(n)).chain(list.iter().filter(|n| example(n))) {
                    if is_default && example(name) && !heading_shown {
                        heading_shown = true;
                        ui.add_space(4.0);
                        ui.label(RichText::new(crate::i18n::tr("From pictures")).strong().color(theme::text_dim()));
                    }
                    theme_row(ui, name, is_default, &names, chosen, selected, in_use, use_words, &mut asked);
                }
            });
            let header = shown.header_response;
            if header.clicked() {
                folders.set_open(folder, !open);
                if !is_default {
                    *selected = Some(folder.clone());
                }
            }
            if !is_default && let Some(dragged) = drop_on(&header) {
                asked = Some(ListAsk::Move(dragged, Some(folder.clone())));
            }
            header.clone().on_hover_text(if is_default { crate::i18n::tr("Limoniter's own themes. This folder can't be changed.") } else { crate::i18n::tr("Your folder: drag themes onto it") });
            if !is_default {
                crate::fit::context_menu(&header, |ui| {
                    if ui.button(crate::i18n::tr("Rename folder\u{2026}")).clicked() {
                        asked = Some(ListAsk::RenameFolder(folder.clone()));
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Delete folder\u{2026}")).clicked() {
                        asked = Some(ListAsk::DeleteFolder(folder.clone()));
                        ui.close();
                    }
                });
            }
        }
        // Themes in no folder.
        ui.add_space(4.0);
        let heading = ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Not in a folder")).strong().color(theme::text_dim())).sense(Sense::click()));
        if heading.clicked() {
            *selected = None;
        }
        if let Some(dragged) = drop_on(&heading) {
            asked = Some(ListAsk::Move(dragged, None));
        }
        heading.on_hover_text(crate::i18n::tr("Drag a theme here to take it out of its folder"));
        for name in &groups.root {
            theme_row(ui, name, false, &names, chosen, selected, in_use, use_words, &mut asked);
        }
    });
    asked
}

/// The theme dropped on a row, if one was, and the row lit up while one is over it.
fn drop_on(response: &Response) -> Option<String> {
    if response.dnd_hover_payload::<Dragged>().is_some() {
        response.ctx.layer_painter(response.layer_id).rect_stroke(response.rect, 3.0, egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Inside);
    }
    response.dnd_release_payload::<Dragged>().map(|d| d.0.clone())
}

#[allow(clippy::too_many_arguments)]
fn theme_row(ui: &mut Ui, name: &String, built_in: bool, folders: &[String], chosen: &mut String, selected: &mut Option<String>, in_use: &[&str], use_words: &str, asked: &mut Option<ListAsk>) {
    let mut label = RichText::new(if built_in { format!("\u{1F512} {name}") } else { name.clone() });
    if in_use.contains(&name.as_str()) {
        label = label.strong();
    }
    let response = ui.selectable_label(chosen == name, label);
    let response = if built_in { response } else { response.interact(Sense::click_and_drag()) };
    let response = response.on_hover_text(if built_in { crate::i18n::tr("One of Limoniter's own themes: make a copy to change it") } else { crate::i18n::tr("Your own theme") });
    if response.drag_started() {
        response.dnd_set_drag_payload(Dragged(name.clone()));
    }
    if response.clicked() {
        chosen.clone_from(name);
        *selected = None;
    }
    crate::fit::context_menu(&response, |ui| {
        if ui.add_enabled(!built_in, egui::Button::new(crate::i18n::tr("Edit"))).on_disabled_hover_text(crate::i18n::tr("One of Limoniter's own themes: make a copy to change it")).clicked() {
            chosen.clone_from(name);
            ui.close();
        }
        if ui.add_enabled(!in_use.first().is_some_and(|u| *u == name.as_str()), egui::Button::new(crate::i18n::tr(use_words))).clicked() {
            *asked = Some(ListAsk::Use(name.clone()));
            ui.close();
        }
        if ui.button(crate::i18n::tr("Make a copy to change")).clicked() {
            *asked = Some(ListAsk::Copy(name.clone()));
            ui.close();
        }
        ui.add_enabled_ui(!built_in, |ui| {
            crate::fit::menu_button(ui, crate::i18n::tr("Move to folder"), |ui| {
                if ui.button(crate::i18n::tr("Not in a folder")).clicked() {
                    *asked = Some(ListAsk::Move(name.clone(), None));
                    ui.close();
                }
                for folder in folders {
                    if ui.button(folder.as_str()).clicked() {
                        *asked = Some(ListAsk::Move(name.clone(), Some(folder.clone())));
                        ui.close();
                    }
                }
            })
            .response
            .on_disabled_hover_text(crate::i18n::tr("One of Limoniter's own themes: they stay in the Default folder"));
        });
    });
}

/// The buttons above the list for making, renaming and deleting folders, and the question or name being typed. True
/// if the folders changed.
pub(super) fn folder_bar(ui: &mut Ui, themes: &mut Themes, state: &mut ThemeBox) -> bool {
    let mut changed = false;
    let own_selected = state.folder.clone().filter(|f| themes.folders.exists(f));
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(crate::i18n::tr("New folder")).on_hover_text(crate::i18n::tr("Folders hold both the document themes and the window themes")).clicked() {
            state.folder_edit = Some(FolderEdit::New(String::new()));
        }
        if ui.add_enabled(own_selected.is_some(), egui::Button::new(crate::i18n::tr("Rename folder")).small()).on_disabled_hover_text(crate::i18n::tr("Click one of your folders first")).clicked()
            && let Some(f) = &own_selected
        {
            state.folder_edit = Some(FolderEdit::Rename(f.clone(), f.clone()));
        }
        if ui.add_enabled(own_selected.is_some(), egui::Button::new(crate::i18n::tr("Delete folder")).small()).on_disabled_hover_text(crate::i18n::tr("Click one of your folders first")).clicked() {
            state.deleting_folder.clone_from(&own_selected);
        }
    });
    if let Some(edit) = state.folder_edit.clone() {
        let (mut text, old) = match &edit {
            FolderEdit::New(text) => (text.clone(), None),
            FolderEdit::Rename(old, text) => (text.clone(), Some(old.clone())),
        };
        let mut done = None;
        ui.horizontal(|ui| {
            let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(110.0).hint_text(crate::i18n::tr("Folder name")));
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.small_button(crate::i18n::tr("OK")).clicked() || enter {
                done = Some(true);
            }
            if ui.small_button(crate::i18n::tr("Cancel")).clicked() {
                done = Some(false);
            }
        });
        match done {
            Some(true) => {
                let result = match &old {
                    Some(old) => themes.folders.rename(old, &text),
                    None => themes.folders.add(&text),
                };
                match result {
                    Ok(name) => {
                        state.folder = Some(name);
                        state.folder_edit = None;
                        state.problem.clear();
                        changed = true;
                    }
                    Err(problem) => state.problem = problem,
                }
            }
            Some(false) => state.folder_edit = None,
            None => {
                state.folder_edit = Some(match old {
                    Some(old) => FolderEdit::Rename(old, text),
                    None => FolderEdit::New(text),
                })
            }
        }
    }
    if let Some(folder) = state.deleting_folder.clone() {
        let mut answer = None;
        egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(6, 2)).corner_radius(4.0).show(ui, |ui| {
            ui.label(crate::i18n::tf!("Delete the folder {folder}? Its themes, in both lists, move out of it to the root. None is deleted."));
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Delete it")).clicked() {
                    answer = Some(true);
                }
                if ui.button(crate::i18n::tr("Keep it")).clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                themes.folders.delete(&folder);
                if state.folder.as_deref() == Some(folder.as_str()) {
                    state.folder = None;
                }
                state.deleting_folder = None;
                changed = true;
            }
            Some(false) => state.deleting_folder = None,
            None => {}
        }
    }
    changed
}

/// Carries out what a folder or move request in the list asked for. True if anything changed.
pub(super) fn folder_ask(themes: &mut Themes, state: &mut ThemeBox, kind: Kind, ask: ListAsk) -> bool {
    match ask {
        ListAsk::Move(name, folder) => {
            let moved = themes.move_theme(kind, &name, folder.as_deref());
            if moved && let Some(f) = &folder {
                themes.folders.set_open(f, true);
            }
            moved
        }
        ListAsk::RenameFolder(folder) => {
            state.folder_edit = Some(FolderEdit::Rename(folder.clone(), folder));
            false
        }
        ListAsk::DeleteFolder(folder) => {
            state.deleting_folder = Some(folder);
            false
        }
        ListAsk::Use(_) | ListAsk::Copy(_) => false,
    }
}
