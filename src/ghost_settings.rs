//! Settings, AI completion: the switch, where the code goes, which source, its address, model and key, and the
//! tokens used today. Choices are kept as they're made (`ghost::update`); a key goes straight to the system's
//! secret store and the box is emptied.

use crate::ghost::{self, Config, Found, LocalKind, Source};
use crate::theme;
use eframe::egui::{self, RichText, Ui};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the page remembers between frames: the key being typed and what the search for servers found.
#[derive(Clone, Default)]
struct Page {
    key: String,
    found: Arc<Mutex<Option<Vec<Found>>>>,
    searching: bool,
    /// The last search found nothing.
    none: bool,
    note: Option<String>,
}

pub fn draw(ui: &mut Ui) {
    let id = ui.make_persistent_id("ai-completion-settings");
    let mut page: Page = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut config = ghost::config();
    let before = config.clone();
    let dim = |text: String| RichText::new(text).color(theme::text_dim());

    ui.checkbox(&mut config.enabled, crate::i18n::tr("Finish my code as I type, in grey")).on_hover_text(crate::i18n::tr("After a short pause in typing, text that could come next is shown in grey after the cursor. Tab takes it, Ctrl+Right takes a word, Esc drops it. Also under Code, Assistant"));
    ui.add(egui::Label::new(dim(config.destination())).wrap());
    ui.add(egui::Label::new(dim(crate::i18n::tr("It is never used on files Git ignores, files that look like they hold secrets (.env, keys, certificates), files of 64 MB and more, or read-only files.").to_string())).wrap());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Where answers come from"));
        egui::ComboBox::from_id_salt("ai-completion-source").width(280.0).selected_text(crate::i18n::tr(config.source.label())).show_ui(ui, |ui| {
            for source in Source::ALL {
                ui.selectable_value(&mut config.source, source, crate::i18n::tr(source.label()));
            }
        });
    });
    ui.add_space(2.0);
    match config.source {
        Source::Local => local_section(ui, &mut config, &mut page),
        Source::Anthropic => {
            ui.label(crate::i18n::tf!("The model is {}.", config.anthropic_model));
            key_section(ui, &mut page, Source::Anthropic);
        }
        Source::OpenAi => {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Address"));
                ui.add(egui::TextEdit::singleline(&mut config.openai_url).desired_width(300.0).hint_text("https://api.example.com/v1"));
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Model"));
                ui.add(egui::TextEdit::singleline(&mut config.openai_model).desired_width(220.0).hint_text("codestral-latest"));
            });
            ui.add(egui::Label::new(dim(crate::i18n::tr("Asked as a completion with the text after the cursor where the server has that, and as a chat otherwise.").to_string())).wrap());
            key_section(ui, &mut page, Source::OpenAi);
        }
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Wait after typing stops"));
        ui.add(egui::DragValue::new(&mut config.delay_ms).range(50..=5000).suffix(" ms"));
    });
    ui.checkbox(&mut config.next_edit, crate::i18n::tr("Suggest the next edit too")).on_hover_text(crate::i18n::tr("After an edit, a mark in the margin shows where the same change probably belongs next. Tab jumps there, and Tab again makes it"));
    ui.checkbox(&mut config.mid_line_always, crate::i18n::tr("Suggest in the middle of a line, whatever follows")).on_hover_text(crate::i18n::tr("Off, text is offered in the middle of a line only when what follows the cursor is closing brackets and quotes. The rest of the line is moved along to make room"));
    if config.source != Source::Local {
        ui.label(dim(ghost::usage_words(&config)));
    }
    for language in config.off_languages.clone() {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tf!("Off for {language} files"));
            if ui.small_button(crate::i18n::tr("Turn on")).clicked() {
                config.off_languages.retain(|l| *l != language);
            }
        });
    }
    for project in config.off_projects.clone() {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tf!("Off for the project in {project}"));
            if ui.small_button(crate::i18n::tr("Turn on")).clicked() {
                config.off_projects.retain(|p| *p != project);
            }
        });
    }
    if let Some(note) = &page.note {
        ui.label(dim(note.clone()));
    }
    if config != before {
        ghost::update(|saved| *saved = config);
    }
    ui.data_mut(|d| d.insert_temp(id, page));
}

fn local_section(ui: &mut Ui, config: &mut Config, page: &mut Page) {
    let dim = |text: String| RichText::new(text).color(theme::text_dim());
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Server"));
        let before = config.local_kind;
        egui::ComboBox::from_id_salt("ai-completion-local").width(180.0).selected_text(config.local_kind.label()).show_ui(ui, |ui| {
            for kind in LocalKind::ALL {
                ui.selectable_value(&mut config.local_kind, kind, kind.label());
            }
        });
        if config.local_kind != before {
            config.local_url = config.local_kind.default_url().to_string();
        }
    });
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Address"));
        ui.add(egui::TextEdit::singleline(&mut config.local_url).desired_width(260.0));
    });
    if config.local_kind != LocalKind::LlamaCpp {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Model"));
            ui.add(egui::TextEdit::singleline(&mut config.local_model).desired_width(220.0).hint_text(ghost::SUGGESTED_MODEL));
        });
    }
    if let Some(done) = page.found.lock().ok().and_then(|mut f| f.take()) {
        page.searching = false;
        page.note = None;
        if let Some(first) = done.first() {
            config.local_kind = first.kind;
            config.local_url = first.url.clone();
            if let Some(model) = ghost::best_model(&first.models) {
                config.local_model = model;
            }
            page.note = Some(crate::i18n::tf!("Found {} at {} with {} model(s). The first code model is chosen.", first.kind.label(), ghost::host_of(&first.url), first.models.len()));
        }
        page.none = done.is_empty();
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(!page.searching, egui::Button::new(crate::i18n::tr("Look for a server on this computer"))).clicked() {
            page.searching = true;
            let (slot, ctx) = (page.found.clone(), ui.ctx().clone());
            let _ = std::thread::Builder::new().name("ai-completion-find".into()).spawn(move || {
                let found = ghost::find_local(Duration::from_millis(700));
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some(found);
                }
                ctx.request_repaint();
            });
        }
        if page.searching {
            ui.spinner();
        }
    });
    if page.none && !page.searching {
        ui.add(egui::Label::new(dim(crate::i18n::tr("Nothing answered. To get a small model made for code (about 1 GB), install Ollama from ollama.com and run this in a terminal. Limoniter won't run it for you:").to_string())).wrap());
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(ghost::PULL_COMMAND).monospace()).selectable(true));
            if ui.button(crate::i18n::tr("Copy")).clicked() {
                ui.ctx().copy_text(ghost::PULL_COMMAND.to_string());
            }
        });
    }
}

fn key_section(ui: &mut Ui, page: &mut Page, source: Source) {
    let dim = |text: String| RichText::new(text).color(theme::text_dim());
    let has = ghost::key_for(source).is_some();
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Key"));
        ui.add(egui::TextEdit::singleline(&mut page.key).password(true).desired_width(260.0).hint_text(if has { crate::i18n::tr("A key is saved") } else { crate::i18n::tr("Paste the key") }.to_string())).on_hover_text(crate::i18n::tr("Kept in the system's keychain, never in a file, and never written to a log"));
        if ui.add_enabled(!page.key.trim().is_empty(), egui::Button::new(crate::i18n::tr("Save"))).clicked() {
            page.note = Some(match ghost::set_key(source, &page.key) {
                Ok(()) => crate::i18n::tr("The key is saved.").to_string(),
                Err(e) => crate::i18n::tf!("The key couldn't be saved: {e}"),
            });
            page.key.clear();
        }
        if has && ui.button(crate::i18n::tr("Remove")).clicked() {
            let _ = ghost::set_key(source, "");
            page.note = Some(crate::i18n::tr("The key is removed.").to_string());
        }
    });
    ui.add(egui::Label::new(dim(crate::i18n::tr("Anthropic and OpenAI-style keys are each kept separately.").to_string())).wrap());
}
