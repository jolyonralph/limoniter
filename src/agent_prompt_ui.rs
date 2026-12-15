//! The parts of the box you type in that carry more than words: the row of what will go with the next prompt, the
//! thumbnails of pictures waiting to go, the `/` list, and bringing in a picture (pasted, dropped or chosen).
//! `agent_panel.rs` draws the box and calls these.

use crate::agent_panel::Tab;
use crate::agent_prompt::{self, Image, SlashCommand};
use crate::agent_session::{Item, Session};
use crate::theme;
use eframe::egui::{self, Key, Modifiers, RichText, Ui};
use std::path::PathBuf;

/// The most commands the `/` list shows at once.
const MOST_LISTED: usize = 8;
/// The side of a thumbnail.
const THUMB: f32 = 48.0;

/// The row above the box saying what will go with the next prompt: "main.rs · lines 3–9 · 2 problems", each part with
/// a × to leave it out of that prompt (and a + to put it back). With the setting off, it offers them for the next
/// message only.
pub fn context_row(ui: &mut Ui, session: &mut Session) {
    let Some((file, selection, problems)) = session.editor.as_ref().map(|editor| editor.labels(&session.folder)) else { return };
    if file.is_none() {
        return;
    }
    // With the setting off only the file's name goes; what's selected and the problems are offered for one message.
    let only_name = !session.send_context && !session.send_once;
    let offered = [selection.clone(), problems.clone()].into_iter().flatten().collect::<Vec<_>>().join(" \u{B7} ");
    let (selection, problems) = if only_name { (None, None) } else { (selection, problems) };
    // What the conversation was told already doesn't go again: said, so the row doesn't promise what isn't sent.
    let fresh = session.context_to_send();
    let already = |label: Option<String>, goes: bool| label.map(|label| if goes { label } else { crate::i18n::tf!("{} (the agent has it)", label) });
    let selection = already(selection, fresh.as_ref().is_some_and(|f| f.selection.is_some()) || session.left_out.selection);
    let problems = already(problems, fresh.as_ref().is_some_and(|f| !f.problems.is_empty()) || session.left_out.problems);
    let heading = if fresh.is_none() && !session.left_out.file { crate::i18n::tr("The agent has these already:") } else { crate::i18n::tr("Goes with your next message:") };
    let mut left_out = session.left_out;
    let mut add = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(heading).color(theme::text_faint()).size(11.0));
        let part = |ui: &mut Ui, label: Option<String>, out: &mut bool, hidden: bool| {
            let Some(label) = label else { return };
            if hidden {
                return;
            }
            if *out {
                if ui.small_button(RichText::new(format!("+ {label}")).strikethrough().color(theme::text_faint()).size(11.0)).on_hover_text(crate::i18n::tr("Put it back")).clicked() {
                    *out = false;
                }
            } else {
                ui.label(RichText::new(label).color(theme::text_dim()).size(11.0));
                if ui.small_button("\u{D7}").on_hover_text(crate::i18n::tr("Leave this out of the next message")).clicked() {
                    *out = true;
                }
            }
        };
        part(ui, file, &mut left_out.file, false);
        // The selection and the problems are of the file, so with the file left out they aren't offered.
        let file_out = left_out.file;
        part(ui, selection, &mut left_out.selection, file_out);
        part(ui, problems, &mut left_out.problems, file_out);
        if only_name && !file_out && !offered.is_empty() {
            let hint = crate::i18n::tr("Sends what's selected in the file, and its problems, with your next message too. Otherwise only the file's name goes, and the agent reads what it needs itself.");
            if ui.small_button(RichText::new(format!("+ {offered}")).color(theme::text_faint()).size(11.0)).on_hover_text(hint).clicked() {
                add = true;
            }
        }
    });
    session.left_out = left_out;
    if add {
        session.send_once = true;
    }
}

/// The thumbnails of the pictures waiting, each with a ×.
pub fn pictures_row(ui: &mut Ui, tab: &mut Tab) {
    if tab.session.pictures.is_empty() {
        tab.thumbs.clear();
        return;
    }
    if tab.thumbs.len() != tab.session.pictures.len() {
        tab.thumbs = tab.session.pictures.iter().map(|image| thumbnail(ui.ctx(), image)).collect();
    }
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        for (n, image) in tab.session.pictures.iter().enumerate() {
            ui.vertical(|ui| {
                match tab.thumbs.get(n).and_then(Option::as_ref) {
                    Some(texture) => {
                        ui.add(egui::Image::new((texture.id(), texture.size_vec2())).max_size(egui::vec2(THUMB, THUMB))).on_hover_text(&image.name);
                    }
                    None => {
                        ui.label(RichText::new(&image.name).color(theme::text_dim()).size(11.0));
                    }
                }
                if ui.small_button("\u{D7}").on_hover_text(crate::i18n::tr("Don't send this picture")).clicked() {
                    remove = Some(n);
                }
            });
        }
    });
    if let Some(n) = remove {
        tab.session.pictures.remove(n);
        if n < tab.thumbs.len() {
            tab.thumbs.remove(n);
        }
    }
}

/// A small copy of a picture to show, if it can be read (a GIF can't be here, and shows its name instead).
fn thumbnail(ctx: &egui::Context, image: &Image) -> Option<egui::TextureHandle> {
    let picture = crate::quantise::read_picture(&image.name, &image.data).ok()?;
    let (width, height, rgba) = agent_prompt::shrink(picture.width, picture.height, &picture.rgba, 96);
    let colours = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
    Some(ctx.load_texture(&image.name, colours, egui::TextureOptions::LINEAR))
}

/// Brings picture files in, ready to go with the next message. A file that can't be read, or is too big to be sent
/// even scaled down, is told of in the transcript.
pub fn attach_files(session: &mut Session, paths: &[PathBuf]) {
    for path in paths {
        if session.pictures.len() >= agent_prompt::MOST_IMAGES {
            session.items.push(Item::Notice(crate::i18n::tf!("Only {} pictures can go with one message.", agent_prompt::MOST_IMAGES)));
            break;
        }
        let name = path.display().to_string();
        match std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| agent_prompt::prepare(&name, &bytes)) {
            Ok(image) => session.pictures.push(image),
            Err(why) => session.items.push(Item::Notice(crate::i18n::tf!("Couldn't use {}: {}", name, why))),
        }
    }
}

/// Takes the picture on the clipboard, if there is one.
pub fn paste_picture(session: &mut Session) {
    let Ok(mut clipboard) = arboard::Clipboard::new() else { return };
    let Ok(picture) = clipboard.get_image() else { return };
    if session.pictures.len() >= agent_prompt::MOST_IMAGES {
        return;
    }
    match agent_prompt::from_pixels(crate::i18n::tr("Pasted picture"), picture.width, picture.height, &picture.bytes) {
        Ok(image) => session.pictures.push(image),
        Err(why) => session.items.push(Item::Notice(why)),
    }
}

/// Asks for picture files to send.
pub fn choose_pictures(session: &mut Session) {
    let chosen = crate::sys_dialogs::file_dialog().add_filter(crate::i18n::tr("Pictures"), &["png", "jpg", "jpeg", "gif", "webp", "bmp", "iff", "lbm", "pcx"]).pick_files();
    if let Some(paths) = chosen {
        attach_files(session, &paths);
    }
}

/// What the keys did to the `/` list.
#[derive(Default)]
pub struct SlashKeys {
    /// A command was chosen: the box now holds its name.
    pub chosen: bool,
    /// Enter was pressed on a command typed in full: it is sent as it is.
    pub send: bool,
}

/// The commands to list for what's in the box, or none if it isn't a `/` at the start (or the list was closed).
fn listed(tab: &Tab) -> Vec<SlashCommand> {
    let session = &tab.session;
    let Some(typed) = agent_prompt::slash_at_start(&session.draft) else { return Vec::new() };
    if tab.slash_closed.as_deref() == Some(session.draft.as_str()) {
        return Vec::new();
    }
    let offered: Vec<SlashCommand> = session.offered_commands().into_iter().cloned().collect();
    agent_prompt::filter_commands(&offered, typed, MOST_LISTED).into_iter().cloned().collect()
}

/// How much room the box needs above its text for what this adds: thumbnails, the row of context, the list.
pub fn extra_height(tab: &Tab) -> f32 {
    let session = &tab.session;
    let mut height = 0.0;
    if !session.pictures.is_empty() {
        height += THUMB + 50.0;
    }
    if session.editor.as_ref().is_some_and(|e| e.file.is_some()) {
        height += 48.0;
    }
    let rows = listed(tab).len();
    if rows > 0 {
        height += rows as f32 * 50.0 + 14.0;
    }
    height
}

/// Whether the list is showing for what's in the box. While it is, the box keeps Tab and Esc for choosing and closing,
/// which egui would otherwise use to move the focus away.
pub fn list_open(tab: &Tab) -> bool {
    !listed(tab).is_empty()
}

/// What the box keeps for itself while the list is open.
pub fn event_filter(open: bool) -> egui::EventFilter {
    egui::EventFilter { tab: open, escape: open, horizontal_arrows: true, vertical_arrows: true }
}

/// Arrows, Enter and Tab choose from the list, and Esc closes it. This is called before the box is drawn, so what it
/// takes the box doesn't see.
pub fn slash_keys(ui: &mut Ui, tab: &mut Tab, focused: bool) -> SlashKeys {
    let mut keys = SlashKeys::default();
    let found = listed(tab);
    if found.is_empty() || !focused {
        return keys;
    }
    let typed = agent_prompt::slash_at_start(&tab.session.draft).unwrap_or("").to_string();
    // A new thing typed starts again at the top.
    if tab.slash_last != typed {
        tab.slash_last.clone_from(&typed);
        tab.session.command_pick = 0;
    }
    let pick = tab.session.command_pick.min(found.len() - 1);
    let mut pick_now = pick;
    let (down, up, tab_key, enter, escape) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Tab), !i.modifiers.shift && i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape)));
    if down {
        pick_now = (pick + 1) % found.len();
    }
    if up {
        pick_now = (pick + found.len() - 1) % found.len();
    }
    tab.session.command_pick = pick_now;
    if escape {
        tab.slash_closed = Some(tab.session.draft.clone());
    }
    // Enter on a name typed in full sends it; on part of one, it completes it.
    if tab_key || enter {
        let command = &found[pick_now];
        if enter && command.name == typed {
            keys.send = true;
        } else {
            agent_prompt::complete_command(&mut tab.session.draft, command);
            keys.chosen = true;
        }
    }
    keys
}

/// Draws the list above the box. Returns the command clicked, which is put in the box.
pub fn slash_list(ui: &mut Ui, tab: &mut Tab) {
    let found = listed(tab);
    if found.is_empty() {
        return;
    }
    let pick = tab.session.command_pick.min(found.len() - 1);
    let mut clicked = None;
    egui::Frame::new().stroke(egui::Stroke::new(1.0, theme::border())).corner_radius(4.0).inner_margin(4.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (n, command) in found.iter().enumerate() {
            let mut title = format!("/{}", command.name);
            if !command.hint.is_empty() {
                title.push(' ');
                title.push_str(&command.hint);
            }
            let response = ui.selectable_label(n == pick, RichText::new(title).strong().size(12.0));
            if !command.description.is_empty() {
                let shown: String = command.description.chars().take(110).collect();
                ui.label(RichText::new(shown).color(theme::text_faint()).size(10.5));
            }
            if response.clicked() {
                clicked = Some(command.clone());
            }
        }
    });
    if let Some(command) = clicked {
        agent_prompt::complete_command(&mut tab.session.draft, &command);
    }
}

/// Puts the caret at the end of the box, after the box's content was changed from here.
pub fn caret_to_end(ctx: &egui::Context, id: egui::Id, text: &str) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(text.chars().count()))));
        state.store(ctx, id);
    }
}
