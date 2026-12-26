//! Settings, Slack: the channels Limoniter can post to, and whether it says there when something has finished. Choices are
//! kept as they're made (`slack::update`); an address goes straight to the system's secret store and the box is emptied.

use crate::i18n::{tf, tr};
use crate::slack;
use crate::theme;
use eframe::egui::{self, RichText, Ui};

/// What's being typed.
#[derive(Clone, Default)]
struct Page {
    name: String,
    address: String,
    note: Option<String>,
}

pub fn draw(ui: &mut Ui) {
    let id = ui.make_persistent_id("slack-settings");
    let mut page: Page = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut config = slack::config();
    let before = config.clone();
    let dim = |text: &str| RichText::new(text).color(theme::text_dim());

    ui.add(egui::Label::new(dim(tr("Tools, Send to Slack posts to these channels. Limoniter can only post: it never reads anything from Slack."))).wrap());
    let mut remove = None;
    for name in &config.channels {
        ui.horizontal(|ui| {
            ui.label(name.as_str());
            if ui.small_button(tr("Remove")).clicked() {
                remove = Some(name.clone());
            }
        });
    }
    ui.add(egui::Label::new(dim(tr("To add one: at api.slack.com/apps make an app for your workspace, turn on Incoming Webhooks, add a webhook for the channel, and paste its address here. The address is kept in the system's keychain, as anyone who has it can post there."))).wrap());
    ui.hyperlink_to(tr("Open Slack's page"), "https://api.slack.com/apps");
    ui.horizontal(|ui| {
        ui.label(tr("Channel"));
        ui.add(egui::TextEdit::singleline(&mut page.name).desired_width(130.0).hint_text("#general").char_limit(80));
    });
    // On a line of its own, so Add isn't past the box's edge.
    ui.horizontal(|ui| {
        ui.label(tr("Address"));
        ui.add(egui::TextEdit::singleline(&mut page.address).password(true).desired_width(240.0).hint_text("https://hooks.slack.com/services/\u{2026}"));
        if ui.add_enabled(!page.name.trim().is_empty() && !page.address.trim().is_empty(), egui::Button::new(tr("Add"))).clicked() {
            match slack::add_channel(&page.name, &page.address) {
                Ok(()) => {
                    page = Page { note: Some(tf!("{} is added.", page.name.trim())), ..Page::default() };
                }
                Err(problem) => page.note = Some(problem),
            }
        }
    });
    if let Some(note) = &page.note {
        ui.add(egui::Label::new(note.as_str()).wrap());
    }
    if !config.channels.is_empty() {
        ui.add_space(4.0);
        ui.checkbox(&mut config.builds, tr("Say when a command finishes")).on_hover_text(tr("A build, a test run or another command run from Limoniter. The message has the program's name, the project folder's name, how long it took and whether it went well, and nothing it printed"));
        ui.checkbox(&mut config.agents, tr("Say when an AI agent finishes")).on_hover_text(tr("The message has the agent's name, the project folder's name and how long it took, and nothing of the conversation"));
        if config.builds || config.agents {
            ui.horizontal(|ui| {
                ui.label(tr("Tell"));
                let told = config.told().cloned().unwrap_or_default();
                egui::ComboBox::from_id_salt("slack-told").width(160.0).selected_text(told.as_str()).show_ui(ui, |ui| {
                    for name in &config.channels {
                        if ui.selectable_label(*name == told, name.as_str()).clicked() {
                            config.tell.clone_from(name);
                        }
                    }
                });
                ui.label(tr("when it took at least"));
                ui.add(egui::DragValue::new(&mut config.minutes).range(0..=600).suffix(tr(" min")));
            });
        }
    }
    if config != before {
        // Only what this page changes, so a channel added a moment ago stays.
        slack::update(|c| {
            (c.builds, c.agents, c.minutes) = (config.builds, config.agents, config.minutes);
            c.tell.clone_from(&config.tell);
        });
    }
    if let Some(name) = remove {
        slack::remove_channel(&name);
        page.note = Some(tf!("{name} is removed from Limoniter. Its address still works until it's deleted in Slack."));
    }
    ui.data_mut(|d| d.insert_temp(id, page));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_fits_the_settings_box() {
        let ctx = egui::Context::default();
        let mut widest = 0.0f32;
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                let space = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(470.0, 470.0));
                let drawn = ui.scope_builder(egui::UiBuilder::new().max_rect(space), draw);
                widest = widest.max(drawn.response.rect.width());
            });
        }
        assert!(widest > 200.0 && widest <= 470.5, "{widest} wide in 470");
    }
}
