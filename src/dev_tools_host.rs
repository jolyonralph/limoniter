//! The Developer tools window (Tools, Developer): JWT decoder, UUIDs, hashes, Unix time and dates, and cron in
//! words, kept open beside the text. Each takes what's selected, or else the line at the cursor, when asked; what it
//! makes is copied or put at the cursor. What each does is in `dev_jwt`, `dev_uuid`, `dev_hash`, `dev_time` and
//! `dev_cron`.

use super::*;
use crate::dev_hash::Kind;
use crate::dev_tools::Tab;
use chrono::{DateTime, Local, SecondsFormat, Utc};

#[derive(Default)]
pub(super) struct DevTools {
    tab: Tab,
    jwt: String,
    secret: String,
    uuid_made: String,
    uuid_count: u32,
    uuid_upper: bool,
    uuid_plain: bool,
    uuid_read: String,
    /// The hashes worked out, and of what.
    hashes: Vec<(Kind, String)>,
    hash_of: String,
    hash_typed: String,
    hash_compare: String,
    /// How far a huge file's hashes have got (0 to 1) while they're being worked out in the background.
    hashing: Option<f32>,
    time: String,
    cron: String,
}

/// What the window asks of the application.
enum Asked {
    /// The selection, or the line at the cursor, into the text box of the page shown.
    UseCursor,
    Insert(String),
    Hash,
    /// Stop the background hashing of a huge file.
    StopHash,
}

impl Limoniter {
    /// Opens the window at a page, taking what's at the cursor into it if it reads there.
    pub(super) fn open_dev_tools(&mut self, tab: Tab) {
        let here = self.dev_cursor_text();
        let tools = self.dev_tools.get_or_insert_with(|| Box::new(DevTools { uuid_count: 1, ..DevTools::default() }));
        tools.tab = tab;
        if let Some(here) = here {
            tools.fill(&here, true);
        }
    }

    /// The selection, else the line at the cursor, of the file in front.
    fn dev_cursor_text(&mut self) -> Option<String> {
        if self.no_file() || self.docs[self.active].hex_mode {
            return None;
        }
        let text = &self.docs[self.active].text;
        let found = if text.has_selection() { text.selection_or_all()? } else { text.line(text.caret_line).to_string() };
        (found.len() <= 20_000).then_some(found)
    }

    pub(super) fn dev_tools_window(&mut self, ctx: &Context) {
        let Some(mut tools) = self.dev_tools.take() else { return };
        let mut open = true;
        let mut asked = None;
        tools.hashing = self.big_job.as_ref().filter(|job| job.title == "Hashes").map(|job| job.share().min(1.0));
        crate::fit::Dialog::new(crate::i18n::tr("Developer tools")).open(&mut open).collapsible(false).resizable(true).default_width(560.0).default_pos([120.0, 60.0]).show(ctx, |ui| {
            asked = tools.draw(ui);
        });
        match asked {
            Some(Asked::UseCursor) => match self.dev_cursor_text() {
                Some(here) => tools.fill(&here, false),
                None => self.message("Developer tools", crate::i18n::tr("Open a file and put the cursor on the text first.").into()),
            },
            Some(Asked::Insert(text)) => self.insert_from_tool("Developer tools", &text),
            Some(Asked::Hash) => self.dev_hash(&mut tools),
            Some(Asked::StopHash) => {
                if let Some(job) = self.big_job.as_ref().filter(|job| job.title == "Hashes") {
                    job.cancel();
                }
            }
            None => {}
        }
        if open {
            self.dev_tools = Some(tools);
        }
    }

    /// Hashes the selection or the file in front into the window; a file too large to hold is worked through in the
    /// background (with a progress bar and Stop here) and its hashes come into the window as rows, with Copy.
    fn dev_hash(&mut self, tools: &mut DevTools) {
        tools.hashes.clear();
        if !tools.hash_typed.is_empty() {
            tools.hash_of = crate::i18n::tr("The text typed here").into();
            tools.hashes = crate::dev_hash::KINDS.iter().map(|k| (*k, crate::dev_hash::hash(*k, tools.hash_typed.as_bytes()))).collect();
            return;
        }
        if self.no_file() || self.docs[self.active].hex_mode {
            self.message("Hashes", crate::i18n::tr("Open a text file, or type some text to hash, first.").into());
            return;
        }
        let doc = &self.docs[self.active];
        let scope = if doc.text.has_selection() { "The selection" } else { "This document" };
        match doc.text.selection_or_all() {
            Some(text) => {
                tools.hash_of = crate::i18n::tf!("{}, as text", crate::i18n::tr(scope));
                tools.hashes = crate::dev_hash::KINDS.iter().map(|k| (*k, crate::dev_hash::hash(*k, text.as_bytes()))).collect();
            }
            None if doc.text.is_disk_backed() => {
                if self.big_job.is_some() {
                    self.message("Hashes", crate::i18n::tr("Please wait for the file being worked through to finish.").into());
                    return;
                }
                let doc = &self.docs[self.active];
                let (from, to) = if doc.text.has_selection() {
                    let (top, bottom) = doc.text.convert_bounds();
                    (top, bottom + 1)
                } else {
                    (0, doc.text.line_count())
                };
                self.big_job = Some(crate::big_jobs::hashes(doc.text.store().clone(), from, to, scope, doc.id));
            }
            None => self.message("Hashes", crate::i18n::tr("This file is too large to hash as text.").into()),
        }
    }

    /// A huge file's hashes, finished in the background: shown on the Hashes page, which is opened if it was closed.
    pub(super) fn show_big_hashes(&mut self, of: String, rows: Vec<(Kind, String)>) {
        let tools = self.dev_tools.get_or_insert_with(|| Box::new(DevTools { uuid_count: 1, ..DevTools::default() }));
        tools.tab = Tab::Hashes;
        tools.hash_of = of;
        tools.hashes = rows;
    }

    /// A page of the window, for a screenshot: `jwt`, `uuid`, `hashes`, `time` or `cron`, with the text to show on it
    /// after a `/`.
    pub(super) fn dev_tools_screenshot_step(&mut self, value: &str) {
        let (key, text) = value.split_once('/').unwrap_or((value, ""));
        self.open_dev_tools(Tab::from_key(key).unwrap_or_default());
        if let Some(tools) = self.dev_tools.as_mut() {
            if !text.is_empty() {
                tools.fill(text, false);
            }
            match tools.tab {
                Tab::Uuid => tools.make_uuids(false),
                Tab::Hashes => {
                    tools.hash_typed = if text.is_empty() { "abc".into() } else { text.into() };
                    tools.hashes = crate::dev_hash::KINDS.iter().map(|k| (*k, crate::dev_hash::hash(*k, tools.hash_typed.as_bytes()))).collect();
                    tools.hash_of = crate::i18n::tr("The text typed here").into();
                }
                _ => {}
            }
        }
    }
}

impl DevTools {
    /// Puts text in the box of the page shown. With `quietly`, only if it reads there.
    fn fill(&mut self, text: &str, quietly: bool) {
        let text = text.trim_end_matches(['\r', '\n']);
        match self.tab {
            Tab::Jwt => {
                if !quietly || crate::dev_jwt::find_token(text).is_some() {
                    self.jwt = crate::dev_jwt::find_token(text).unwrap_or_else(|| text.to_string());
                }
            }
            Tab::Uuid => {
                if !quietly || crate::dev_uuid::find_in(text).is_some() {
                    self.uuid_read = crate::dev_uuid::find_in(text).unwrap_or_else(|| text.to_string());
                }
            }
            Tab::Hashes => {
                if !quietly {
                    self.hash_typed = text.to_string();
                }
            }
            Tab::Time => {
                if !quietly || crate::dev_time::explain(text, Utc::now()).is_ok() {
                    self.time = text.trim().to_string();
                }
            }
            Tab::Cron => {
                if let Some(found) = crate::dev_cron::find_expression(text) {
                    self.cron = found;
                } else if !quietly {
                    self.cron = text.to_string();
                }
            }
        }
    }

    fn make_uuids(&mut self, seven: bool) {
        let made: Vec<String> = (0..self.uuid_count.clamp(1, 1000))
            .map(|_| {
                let one = if seven { crate::dev_uuid::v7() } else { crate::dev_uuid::v4() };
                let one = if self.uuid_plain { one.replace('-', "") } else { one };
                if self.uuid_upper { one.to_uppercase() } else { one }
            })
            .collect();
        self.uuid_made = made.join("\n");
    }

    fn draw(&mut self, ui: &mut egui::Ui) -> Option<Asked> {
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            for tab in Tab::ALL {
                ui.selectable_value(&mut self.tab, tab, crate::i18n::tr(tab.title()));
            }
        });
        ui.separator();
        match self.tab {
            Tab::Jwt => self.draw_jwt(ui, &mut asked),
            Tab::Uuid => self.draw_uuid(ui, &mut asked),
            Tab::Hashes => self.draw_hashes(ui, &mut asked),
            Tab::Time => self.draw_time(ui, &mut asked),
            Tab::Cron => self.draw_cron(ui, &mut asked),
        }
        asked
    }

    fn label(ui: &mut egui::Ui, text: &str) {
        ui.label(RichText::new(crate::i18n::tr(text)).small().color(crate::theme::text_dim()));
    }

    fn output(ui: &mut egui::Ui, id: &str, text: &str, rows: usize) {
        let mut shown = text;
        ui.push_id(id, |ui| {
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut shown).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(rows));
            });
        });
    }

    fn buttons(ui: &mut egui::Ui, copy: &str, asked: &mut Option<Asked>, what: &str) {
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Copy")).on_hover_text(crate::i18n::tr(what)).clicked() {
                ui.ctx().copy_text(copy.to_string());
            }
            if ui.button(crate::i18n::tr("Put at the cursor")).on_hover_text(crate::i18n::tr(what)).clicked() {
                *asked = Some(Asked::Insert(copy.to_string()));
            }
        });
    }

    fn draw_jwt(&mut self, ui: &mut egui::Ui, asked: &mut Option<Asked>) {
        Self::label(ui, "The token (a line such as Authorization: Bearer \u{2026} works):");
        ui.add(egui::TextEdit::multiline(&mut self.jwt).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(3));
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Use the cursor's text")).clicked() {
                *asked = Some(Asked::UseCursor);
            }
        });
        if self.jwt.trim().is_empty() {
            return;
        }
        // A shared secret is typed hidden; a public key is long, so it gets a box of its own.
        let uses_secret = crate::dev_jwt::decode(&self.jwt, "").ok().and_then(|d| d.header.get("alg").and_then(|a| a.as_str().map(|a| a.starts_with("HS")))).unwrap_or(true);
        if uses_secret {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Secret (HS256, HS384, HS512):"));
                ui.add(egui::TextEdit::singleline(&mut self.secret).password(true).desired_width(180.0));
            });
        } else {
            Self::label(ui, "The sender's public key (a PEM public key or certificate, a JWK, or a JWKS):");
            ui.add(egui::TextEdit::multiline(&mut self.secret).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(4));
        }
        match crate::dev_jwt::decode(&self.jwt, &self.secret) {
            Ok(decoded) => {
                let report = crate::dev_jwt::report(&decoded, Utc::now().timestamp());
                Self::output(ui, "jwt", &report, 14);
                let payload = serde_json::to_string_pretty(&decoded.payload).unwrap_or_default();
                Self::buttons(ui, &payload, asked, "The payload, as JSON");
            }
            Err(problem) => {
                ui.colored_label(crate::theme::rainbow_mistake(), problem);
            }
        }
    }

    fn draw_uuid(&mut self, ui: &mut egui::Ui, asked: &mut Option<Asked>) {
        if self.uuid_count == 0 {
            self.uuid_count = 1;
        }
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("How many:"));
            ui.add(egui::DragValue::new(&mut self.uuid_count).range(1..=1000));
            ui.checkbox(&mut self.uuid_upper, crate::i18n::tr("Capitals"));
            ui.checkbox(&mut self.uuid_plain, crate::i18n::tr("No dashes"));
        });
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("New v4 (random)")).clicked() {
                self.make_uuids(false);
            }
            if ui.button(crate::i18n::tr("New v7 (by time, sortable)")).clicked() {
                self.make_uuids(true);
            }
        });
        if !self.uuid_made.is_empty() {
            let made = self.uuid_made.clone();
            Self::output(ui, "uuids", &made, self.uuid_made.lines().count().clamp(1, 10));
            Self::buttons(ui, &made, asked, "The UUIDs made");
        }
        ui.separator();
        Self::label(ui, "A UUID to read:");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.uuid_read).font(egui::TextStyle::Monospace).desired_width(320.0));
            if ui.button(crate::i18n::tr("Use the cursor's text")).clicked() {
                *asked = Some(Asked::UseCursor);
            }
        });
        if !self.uuid_read.trim().is_empty() {
            match crate::dev_uuid::describe(&self.uuid_read) {
                Ok(text) => Self::output(ui, "uuid-read", &text, 5),
                Err(problem) => {
                    ui.colored_label(crate::theme::rainbow_mistake(), problem);
                }
            }
        }
    }

    fn draw_hashes(&mut self, ui: &mut egui::Ui, asked: &mut Option<Asked>) {
        Self::label(ui, "Text to hash (leave empty to hash the selection, or the file in front):");
        ui.add(egui::TextEdit::multiline(&mut self.hash_typed).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(3));
        if let Some(share) = self.hashing {
            // A huge file is being read in the background.
            ui.horizontal(|ui| {
                ui.add(egui::ProgressBar::new(share).show_percentage().desired_width(300.0));
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    *asked = Some(Asked::StopHash);
                }
            });
            ui.ctx().request_repaint();
        } else if ui.button(crate::i18n::tr("Work out the hashes")).clicked() {
            *asked = Some(Asked::Hash);
        }
        if self.hashes.is_empty() {
            return;
        }
        ui.label(&self.hash_of);
        egui::Grid::new("hashes").num_columns(3).show(ui, |ui| {
            for (kind, value) in &self.hashes {
                ui.label(kind.name());
                ui.label(RichText::new(value).monospace());
                if ui.small_button(crate::i18n::tr("Copy")).clicked() {
                    ui.ctx().copy_text(value.clone());
                }
                ui.end_row();
            }
        });
        ui.separator();
        Self::label(ui, "Compare with a hash pasted here:");
        ui.add(egui::TextEdit::singleline(&mut self.hash_compare).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
        if !self.hash_compare.trim().is_empty() {
            match crate::dev_hash::matching(&self.hashes, &self.hash_compare) {
                Some(kind) => ui.colored_label(crate::theme::accent(), crate::i18n::tf!("It matches the {}.", kind.name())),
                None => ui.colored_label(crate::theme::rainbow_mistake(), crate::i18n::tr("It matches none of them.")),
            };
        }
    }

    fn draw_time(&mut self, ui: &mut egui::Ui, asked: &mut Option<Asked>) {
        Self::label(ui, "A Unix time (seconds, milliseconds or microseconds) or an ISO 8601 date; empty is now:");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.time).font(egui::TextStyle::Monospace).desired_width(300.0));
            if ui.button(crate::i18n::tr("Use the cursor's text")).clicked() {
                *asked = Some(Asked::UseCursor);
            }
            if ui.button(crate::i18n::tr("Now")).clicked() {
                self.time.clear();
            }
        });
        let now = Utc::now();
        let shown = if self.time.trim().is_empty() { crate::dev_time::explain(&now.timestamp().to_string(), now) } else { crate::dev_time::explain(&self.time, now) };
        match shown {
            Ok(text) => {
                Self::output(ui, "time", &text, 12);
                if let Some(time) = self.time_value(now) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::i18n::tr("Put at the cursor:"));
                        let local = time.with_timezone(&Local);
                        let forms = [
                            ("Seconds", time.timestamp().to_string()),
                            ("Milliseconds", time.timestamp_millis().to_string()),
                            ("ISO, UTC", time.to_rfc3339_opts(SecondsFormat::Secs, true)),
                            ("ISO, local", local.to_rfc3339_opts(SecondsFormat::Secs, false)),
                            ("RFC 2822", time.to_rfc2822()),
                        ];
                        for (name, value) in forms {
                            if ui.small_button(crate::i18n::tr(name)).on_hover_text(&value).clicked() {
                                *asked = Some(Asked::Insert(value));
                            }
                        }
                    });
                }
            }
            Err(problem) => {
                ui.colored_label(crate::theme::rainbow_mistake(), problem);
            }
        }
        // The seconds count on.
        if self.time.trim().is_empty() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    fn time_value(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if self.time.trim().is_empty() {
            return Some(now);
        }
        match crate::dev_time::read_number(&self.time) {
            Some((n, unit)) => crate::dev_time::from_number(n, unit.unwrap_or_else(|| crate::dev_time::Unit::guess(n))),
            None => crate::dev_time::read_iso(&self.time).ok(),
        }
    }

    fn draw_cron(&mut self, ui: &mut egui::Ui, asked: &mut Option<Asked>) {
        Self::label(ui, "A cron expression: 5 fields, 6 with seconds first, or @daily and the like:");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.cron).font(egui::TextStyle::Monospace).desired_width(320.0));
            if ui.button(crate::i18n::tr("Use the cursor's text")).clicked() {
                *asked = Some(Asked::UseCursor);
            }
        });
        if self.cron.trim().is_empty() {
            return;
        }
        match crate::dev_cron::parse(&self.cron) {
            Ok(schedule) => {
                let words = schedule.in_words();
                ui.label(RichText::new(&words).strong());
                let runs = schedule.next_runs(Local::now().naive_local(), 10);
                if runs.is_empty() {
                    ui.label(crate::i18n::tr("It doesn't run at a time that can be worked out."));
                } else {
                    Self::label(ui, "The next times it runs (this computer's time):");
                    let list: String = runs.iter().map(|t| t.format("%a %Y-%m-%d %H:%M:%S").to_string()).collect::<Vec<_>>().join("\n");
                    Self::output(ui, "cron", &list, runs.len());
                }
                Self::buttons(ui, &words, asked, "The schedule in words");
            }
            Err(error) => {
                // The expression with a line of ^ under the part that's wrong.
                let pointer: String = (0..error.end.max(error.start + 1)).map(|i| if i >= error.start { '^' } else { ' ' }).collect();
                ui.label(RichText::new(format!("{}\n{pointer}", self.cron)).monospace().color(crate::theme::rainbow_mistake()));
                ui.colored_label(crate::theme::rainbow_mistake(), error.message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;

    fn run(app: &mut Limoniter, ctx: &Context) {
        for _ in 0..3 {
            ctx.run_ui(Default::default(), |ui| app.dev_tools_window(ui.ctx())).textures_delta.clear();
        }
    }

    #[test]
    fn every_page_draws_and_reads_what_is_at_the_cursor() {
        let (mut app, ctx) = app_with("");
        app.open_dev_tools(Tab::Jwt);
        for (tab, text) in [
            (Tab::Jwt, "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc"),
            (Tab::Uuid, "c232ab00-9414-11ec-b3c8-9f6bdeced846"),
            (Tab::Hashes, "hello"),
            (Tab::Time, "1700000000"),
            (Tab::Cron, "*/5 * * * *"),
            (Tab::Cron, "99 * * * *"),
        ] {
            app.dev_tools_screenshot_step(&format!("{tab:?}/{text}"));
            run(&mut app, &ctx);
            assert!(app.dev_tools.is_some());
        }
    }

    #[test]
    fn the_cursor_opens_the_page_with_what_reads() {
        let (mut app, _ctx) = app_with("");
        app.new_document();
        app.doc().text.type_text("x = \"c232ab00-9414-11ec-b3c8-9f6bdeced846\"");
        app.open_dev_tools(Tab::Uuid);
        assert_eq!(app.dev_tools.as_ref().unwrap().uuid_read, "c232ab00-9414-11ec-b3c8-9f6bdeced846");
        app.open_dev_tools(Tab::Cron);
        assert!(app.dev_tools.as_ref().unwrap().cron.is_empty(), "a line that isn't cron isn't put in");
    }

    #[test]
    fn hashes_of_typed_text() {
        let (mut app, _ctx) = app_with("");
        app.open_dev_tools(Tab::Hashes);
        let mut tools = app.dev_tools.take().unwrap();
        tools.hash_typed = "abc".into();
        app.dev_hash(&mut tools);
        assert_eq!(tools.hashes.len(), 5);
        assert_eq!(tools.hashes[0].1, "900150983cd24fb0d6963f7d28e17f72");
    }
}
