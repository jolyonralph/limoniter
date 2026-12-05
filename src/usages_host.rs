//! The Usages panel, in the Search panel's style: what uses a file or a folder (asked for in the right-click menu of
//! the Explorer, the Project panel or a tab), first those that land on it, and then, apart, the possible matches
//! where its name is written but doesn't land on it. A click opens the place.

use super::*;
use crate::find_files::Hit;
use crate::usages::{self, Usage, UsagesJob};
use std::collections::HashSet;
use std::time::Instant;

/// The most rows drawn; past that, what's found is still counted.
const MOST_ROWS: usize = 20_000;

pub(super) struct UsagesPanel {
    target: PathBuf,
    folder: bool,
    root: PathBuf,
    job: Arc<UsagesJob>,
    /// Files, and the two lists as a whole (a path of "" for the list), folded shut: (possible, file).
    shut: HashSet<(bool, PathBuf)>,
}

#[derive(Clone, Copy)]
enum Row {
    Heading(bool),
    File(bool, usize),
    Line(bool, usize, usize),
}

enum Act {
    Open(Hit),
    Toggle((bool, PathBuf)),
    Stop,
    Close,
}

impl Limoniter {
    /// Looks for what uses a file or a folder, over the project's files if it's in the project, else over the
    /// project-like folder it's in.
    pub(super) fn find_usages(&mut self, path: &Path) {
        if let Some(old) = self.usages.take() {
            old.job.cancel.store(true, Ordering::Relaxed);
        }
        let folder = path.is_dir();
        let in_project = self.project.as_ref().filter(|p| path.starts_with(p.folder()) || p.contains(path));
        let (root, files, walk) = match in_project {
            Some(project) => (project.folder(), project.searchable(), false),
            None => (usages::scope_root(path), Vec::new(), true),
        };
        let include_dirs = crate::amiga_ndk::current().and_then(|n| n.include_folder()).into_iter().collect();
        let job = usages::start(usages::Ask { target: path.to_path_buf(), folder, root: root.clone(), files, walk, include_dirs });
        self.usages = Some(UsagesPanel { target: path.to_path_buf(), folder, root, job, shut: HashSet::new() });
    }

    /// Asks for the usages and waits for them, for a screenshot.
    pub(super) fn find_usages_now(&mut self, path: &Path) {
        self.find_usages(path);
        if let Some(panel) = &self.usages {
            let began = Instant::now();
            while !panel.job.finished.load(Ordering::SeqCst) && began.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    /// The Usages panel, at the left.
    pub(super) fn usages_panel(&mut self, ui: &mut Ui) {
        let Some(panel) = self.usages.as_ref() else { return };
        let job = panel.job.clone();
        let finished = job.finished.load(Ordering::SeqCst);
        if !finished {
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        }
        let resolved = usages::grouped(&job.resolved.lock().unwrap());
        let possible = usages::grouped(&job.possible.lock().unwrap());
        let count = |list: &[(PathBuf, Vec<Usage>)]| list.iter().map(|(_, h)| h.len()).sum::<usize>();
        let (n_resolved, n_possible) = (count(&resolved), count(&possible));
        let lists = [&resolved, &possible];
        let mut rows: Vec<Row> = Vec::new();
        for (which, list) in lists.iter().enumerate() {
            let is_possible = which == 1;
            if list.is_empty() {
                continue;
            }
            rows.push(Row::Heading(is_possible));
            if panel.shut.contains(&(is_possible, PathBuf::new())) {
                continue;
            }
            for (f, (path, hits)) in list.iter().enumerate() {
                rows.push(Row::File(is_possible, f));
                if !panel.shut.contains(&(is_possible, path.clone())) {
                    rows.extend((0..hits.len()).map(|h| Row::Line(is_possible, f, h)));
                }
                if rows.len() >= MOST_ROWS {
                    break;
                }
            }
        }
        let name = panel.target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (root, folder, target) = (panel.root.clone(), panel.folder, panel.target.clone());
        let shut = panel.shut.clone();
        let (done, total) = (job.done.load(Ordering::Relaxed), job.total.load(Ordering::Relaxed));
        let truncated = job.truncated.load(Ordering::Relaxed);
        let mut acts: Vec<Act> = Vec::new();
        Panel::left("usages-panel").default_size(320.0).size_range(200.0..=900.0).resizable(true).frame(egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin::symmetric(6, 4))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::tf!("Usages of {name}")).color(theme::text()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::access::called(ui.add(egui::Button::new(RichText::new(crate::i18n::tr("\u{D7}")).color(theme::text_dim())).frame(false)), "Close").on_hover_text(crate::i18n::tr("Close")).clicked() {
                        acts.push(Act::Close);
                    }
                    if !finished && crate::access::called(ui.add(egui::Button::new(crate::i18n::tr("Stop"))), "Stop").on_hover_text(crate::i18n::tr("Stop looking; what's found so far stays")).clicked() {
                        acts.push(Act::Stop);
                    }
                });
            });
            ui.label(RichText::new(target.display().to_string()).color(theme::text_faint()).size(11.0));
            let summary = if !finished {
                crate::i18n::tf!("Looking\u{2026} {done} of {total} files, {n_resolved} found")
            } else if job.cancel.load(Ordering::Relaxed) {
                crate::i18n::tf!("Stopped after {done} of {total} files: {n_resolved} usages, {n_possible} possible matches")
            } else if n_resolved == 0 && n_possible == 0 {
                if folder { crate::i18n::tr("Nothing in the project refers to anything in this folder.").to_string() } else { crate::i18n::tr("Nothing in the project refers to this file.").to_string() }
            } else if truncated {
                crate::i18n::tf!("{n_resolved} usages, {n_possible} possible matches (stopped listing at {})", usages::MOST_USAGES)
            } else {
                crate::i18n::tf!("{n_resolved} usages, {n_possible} possible matches")
            };
            ui.label(RichText::new(summary).color(theme::text_dim()).size(12.0));
            if !finished && total > 0 {
                ui.add(egui::ProgressBar::new(done as f32 / total as f32).desired_height(4.0));
            }
            ui.separator();
            let font = egui::FontId::monospace(12.5);
            let row_height = ui.text_style_height(&egui::TextStyle::Body).max(18.0) + 3.0;
            egui::ScrollArea::vertical().id_salt("usages-results").auto_shrink([false, false]).show_rows(ui, row_height, rows.len(), |ui, range| {
                for row in &rows[range] {
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_height), egui::Sense::click());
                    if response.hovered() {
                        ui.painter().rect_filled(rect, 3.0, theme::hover());
                    }
                    match *row {
                        Row::Heading(is_possible) => {
                            let open = !shut.contains(&(is_possible, PathBuf::new()));
                            let (words, n) = if is_possible { (crate::i18n::tr("Possible matches"), n_possible) } else { (crate::i18n::tr("Resolves to it"), n_resolved) };
                            let words = if is_possible { words.to_string() } else if folder { crate::i18n::tr("Resolves to something in it").to_string() } else { words.to_string() };
                            let mut job = egui::text::LayoutJob::default();
                            job.append(if open { "\u{25BE} " } else { "\u{25B8} " }, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: theme::text_dim(), ..Default::default() });
                            job.append(&format!("{words} ({n})"), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: theme::text(), ..Default::default() });
                            let galley = ui.painter().layout_job(job);
                            ui.painter().with_clip_rect(rect).galley(egui::pos2(rect.min.x + 2.0, rect.center().y - galley.size().y / 2.0), galley, theme::text());
                            let response = if is_possible { response.on_hover_text(crate::i18n::tr("Where its name is written, but what's written doesn't reach it")) } else { response };
                            crate::access::button(&response, &words);
                            if response.clicked() {
                                acts.push(Act::Toggle((is_possible, PathBuf::new())));
                            }
                        }
                        Row::File(is_possible, f) => {
                            let (path, hits) = &lists[is_possible as usize][f];
                            let open = !shut.contains(&(is_possible, path.clone()));
                            let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let place = path.parent().map(|d| crate::explorer::relative(&root, d)).unwrap_or_default();
                            let mut job = egui::text::LayoutJob::default();
                            job.append(if open { "  \u{25BE} " } else { "  \u{25B8} " }, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: theme::text_dim(), ..Default::default() });
                            job.append(&file_name, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: theme::text(), ..Default::default() });
                            job.append(&format!("  {place}"), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: theme::text_faint(), ..Default::default() });
                            let galley = ui.painter().layout_job(job);
                            ui.painter().with_clip_rect(egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x - 34.0, rect.max.y))).galley(egui::pos2(rect.min.x + 2.0, rect.center().y - galley.size().y / 2.0), galley, theme::text());
                            let badge = egui::Rect::from_min_size(egui::pos2(rect.max.x - 30.0, rect.min.y + 2.0), egui::vec2(28.0, row_height - 4.0));
                            ui.painter().rect_filled(badge, 8.0, theme::selected());
                            ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, hits.len().to_string(), egui::FontId::proportional(11.0), theme::text_dim());
                            let response = response.on_hover_text(path.display().to_string());
                            crate::access::button(&response, &format!("{file_name}, {}", hits.len()));
                            if response.clicked() {
                                acts.push(Act::Toggle((is_possible, path.clone())));
                            }
                        }
                        Row::Line(is_possible, f, h) => {
                            let usage = &lists[is_possible as usize][f].1[h];
                            let hit = &usage.hit;
                            let text = &hit.text;
                            let (start, end) = (hit.start.min(text.len()), hit.end.min(text.len()));
                            let (start, end) = if text.is_char_boundary(start) && text.is_char_boundary(end) { (start, end) } else { (0, 0) };
                            let before = text[..start].trim_start();
                            let before: String = if before.chars().count() > 24 { format!("\u{2026}{}", before.chars().rev().take(23).collect::<Vec<_>>().into_iter().rev().collect::<String>()) } else { before.to_string() };
                            let plain = egui::TextFormat { font_id: font.clone(), color: theme::text_dim(), ..Default::default() };
                            let mut job = egui::text::LayoutJob::default();
                            job.append(&before, 0.0, plain.clone());
                            job.append(&text[start..end], 0.0, egui::TextFormat { font_id: font.clone(), color: theme::text(), background: theme::highlight_all(), ..Default::default() });
                            job.append(text[end..].trim_end(), 0.0, plain);
                            // For a folder, which of its files this lands on.
                            if let (true, Some(to)) = (folder, &usage.to) {
                                job.append(&format!("   \u{2192} {}", crate::explorer::relative(&target, to)), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: theme::text_faint(), ..Default::default() });
                            }
                            let galley = ui.painter().layout_job(job);
                            ui.painter().with_clip_rect(rect).galley(egui::pos2(rect.min.x + 22.0, rect.center().y - galley.size().y / 2.0), galley, theme::text());
                            let response = response.on_hover_text(crate::i18n::tf!("Line {}", hit.line + 1));
                            crate::access::button(&response, &format!("{}: {}", hit.line + 1, text.trim()));
                            if response.clicked() {
                                acts.push(Act::Open(hit.clone()));
                            }
                        }
                    }
                }
            });
        });
        for act in acts {
            match act {
                Act::Open(hit) => self.open_hit(&hit),
                Act::Toggle(key) => {
                    if let Some(panel) = &mut self.usages
                        && !panel.shut.remove(&key)
                    {
                        panel.shut.insert(key);
                    }
                }
                Act::Stop => job.cancel.store(true, Ordering::Relaxed),
                Act::Close => {
                    job.cancel.store(true, Ordering::Relaxed);
                    self.usages = None;
                    self.pending_focus = true;
                }
            }
        }
    }
}
