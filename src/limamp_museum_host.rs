//! The "Get skins" box: the Winamp Skin Museum's skins as a grid of screenshots, a search, a chosen skin's larger
//! picture and readme, "Use this skin" and "Open in the museum". Only what's shown is fetched (a page of 40, the next
//! when scrolled to, a screenshot when its cell is in view), a few requests at once, and everything is kept for a week
//! (see `limamp_museum`). Skins already downloaded work offline. Also the skin chooser of the theme boxes.

use super::Limoniter;
use crate::limamp_museum::{self as museum, Cache, Detail, Museum, Nsfw, Page, SkinRef};
use crate::theme_skins::{Choice, Kind, ThemeSkins};
use eframe::egui::{self, Color32, Context, RichText, TextureHandle, Ui, vec2};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// The most requests going at once (the screenshots), and the least gap between pages.
const MOST_AT_ONCE: usize = 4;
const PAGE_GAP: Duration = Duration::from_millis(1000);
/// How many pages are fetched on their own to fill the box when most skins are left out by the NSFW choice.
const AUTO_PAGES: u8 = 6;

enum Shot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

enum Msg {
    Page(usize, Result<Page, String>),
    Search(String, Result<Vec<SkinRef>, String>),
    Detail(String, Result<Detail, String>),
    Shot(String, Result<Vec<u8>, String>),
    Downloaded(String, Result<(String, Vec<u8>), String>),
}

/// What the box asks Limoniter to do.
enum Event {
    Use(String),
    Note(String),
}

/// A skin kept in the skins folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Installed {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Default)]
pub(super) struct State {
    pub open: bool,
    query: String,
    /// The search being shown, and what it found (unfiltered).
    searched: Option<String>,
    found: Vec<SkinRef>,
    searching: bool,
    browse: Vec<SkinRef>,
    count: usize,
    next_offset: usize,
    page_busy: bool,
    last_page: Option<Instant>,
    auto_budget: u8,
    shots: HashMap<String, Shot>,
    details: HashMap<String, Detail>,
    pub chosen: Option<String>,
    busy: usize,
    downloading: Option<String>,
    pub museum: Option<Museum>,
    chan: Option<(Sender<Msg>, Receiver<Msg>)>,
    error: String,
    installed: Vec<Installed>,
    installed_at: Option<Instant>,
    started: bool,
    nsfw_seen: Nsfw,
    /// Where skins are written (none: not at all, as in tests until set).
    pub folder: Option<PathBuf>,
}

/// The skins in the skins folder, by name.
pub(super) fn installed_in(dir: Option<&std::path::Path>) -> Vec<Installed> {
    let Some(dir) = dir else { return Vec::new() };
    let mut list: Vec<Installed> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("wsz") || x.eq_ignore_ascii_case("zip")))
                .map(|e| Installed { name: e.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), path: e.path() })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by_key(|a| a.name.to_lowercase());
    list
}

/// The part of an md5 a downloaded skin's file name ends with.
fn tail_of(file_stem: &str) -> Option<&str> {
    let tail = file_stem.rsplit('-').next()?;
    (tail.len() == 8 && tail.bytes().all(|b| b.is_ascii_hexdigit())).then_some(tail)
}

impl State {
    fn museum(&mut self) -> Museum {
        let folder = crate::limamp::museum_cache_folder();
        self.museum.get_or_insert_with(|| Museum { fetch: Arc::new(museum::Http), cache: Cache { dir: folder } }).clone()
    }

    /// The skins to show with the choice about NSFW applied, and how many it left out.
    pub fn shown(&self, nsfw: Nsfw) -> (Vec<SkinRef>, usize) {
        let all = if self.searched.is_some() { self.found.clone() } else { self.browse.clone() };
        nsfw.filter(all)
    }

    /// Something is being fetched (a picture waits for it).
    pub fn working(&self) -> bool {
        self.open && (self.page_busy || self.searching || self.busy > 0 || self.downloading.is_some() || (!self.started && self.error.is_empty()))
    }

    fn more_to_come(&self) -> bool {
        self.searched.is_none() && self.next_offset < self.count.max(if self.started { 1 } else { 0 })
    }

    fn spawn(&mut self, ctx: &Context, job: impl FnOnce(Museum) -> Msg + Send + 'static) {
        let m = self.museum();
        let tx = self.chan.get_or_insert_with(channel).0.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job(m));
            ctx.request_repaint();
        });
    }

    fn ask_page(&mut self, ctx: &Context) {
        self.page_busy = true;
        self.last_page = Some(Instant::now());
        self.started = true;
        let offset = self.next_offset;
        self.spawn(ctx, move |m| Msg::Page(offset, m.page(offset, museum::now_secs())));
    }

    fn ask_search(&mut self, ctx: &Context, query: String) {
        self.searching = true;
        self.found.clear();
        self.searched = Some(query.clone());
        self.spawn(ctx, move |m| Msg::Search(query.clone(), m.search(&query, museum::now_secs())));
    }

    fn ask_shot(&mut self, ctx: &Context, md5: &str) {
        self.shots.insert(md5.to_string(), Shot::Loading);
        self.busy += 1;
        let md5 = md5.to_string();
        self.spawn(ctx, move |m| Msg::Shot(md5.clone(), m.screenshot(&md5, museum::now_secs())));
    }

    fn ask_detail(&mut self, ctx: &Context, md5: &str) {
        if self.details.contains_key(md5) {
            return;
        }
        let md5 = md5.to_string();
        self.spawn(ctx, move |m| Msg::Detail(md5.clone(), m.detail(&md5, museum::now_secs())));
    }

    fn ask_download(&mut self, ctx: &Context, md5: &str) {
        self.downloading = Some(md5.to_string());
        let md5 = md5.to_string();
        self.spawn(ctx, move |m| Msg::Downloaded(md5.clone(), m.download(&md5, museum::now_secs())));
    }

    /// Takes in what the fetching threads have sent.
    fn pump(&mut self, ctx: &Context) -> Vec<Event> {
        let mut events = Vec::new();
        let msgs: Vec<Msg> = self.chan.as_ref().map(|(_, rx)| rx.try_iter().collect()).unwrap_or_default();
        for msg in msgs {
            match msg {
                Msg::Page(offset, result) => {
                    self.page_busy = false;
                    match result {
                        Ok(page) => {
                            self.error.clear();
                            if offset == self.next_offset {
                                self.next_offset += museum::PAGE;
                                self.count = page.count;
                                let known: HashSet<String> = self.browse.iter().map(|s| s.md5.clone()).collect();
                                self.browse.extend(page.skins.into_iter().filter(|s| !known.contains(&s.md5)));
                            }
                        }
                        Err(why) => self.error = why,
                    }
                }
                Msg::Search(query, result) => {
                    if self.searched.as_deref() == Some(query.as_str()) {
                        self.searching = false;
                        match result {
                            Ok(found) => {
                                self.error.clear();
                                self.found = found;
                            }
                            Err(why) => self.error = why,
                        }
                    }
                }
                Msg::Detail(md5, result) => match result {
                    Ok(d) => {
                        self.details.insert(md5, d);
                    }
                    Err(why) => self.error = why,
                },
                Msg::Shot(md5, result) => {
                    self.busy = self.busy.saturating_sub(1);
                    let shot = result.ok().and_then(|bytes| crate::geo_tiles::decode_png(&bytes)).map(|(w, h, rgba)| ctx.load_texture(format!("museum-{md5}"), egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), egui::TextureOptions::LINEAR));
                    self.shots.insert(md5, shot.map_or(Shot::Failed, Shot::Ready));
                }
                Msg::Downloaded(md5, result) => {
                    self.downloading = None;
                    match result {
                        Ok((name, bytes)) => match self.folder.clone() {
                            Some(dir) => {
                                let path = dir.join(&name);
                                match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, bytes)) {
                                    Ok(()) => {
                                        self.installed = installed_in(Some(&dir));
                                        events.push(Event::Use(path.to_string_lossy().into_owned()));
                                        events.push(Event::Note(crate::i18n::tf!("Now using {name}.")));
                                    }
                                    Err(e) => events.push(Event::Note(crate::i18n::tf!("The skin couldn't be kept ({e})."))),
                                }
                            }
                            None => events.push(Event::Note(crate::i18n::tr("There is nowhere to keep skins.").to_string())),
                        },
                        Err(why) => events.push(Event::Note(why)),
                    }
                    let _ = md5;
                }
            }
        }
        events
    }
}

const CELL: (f32, f32) = (137.0, 58.0);

impl Limoniter {
    /// The "Get skins" box, when it's open.
    pub(super) fn limamp_museum_box(&mut self, ctx: &Context) {
        if !self.limamp.museum.open {
            self.limamp.museum.started = false;
            return;
        }
        let nsfw = self.limamp.prefs.nsfw;
        let mut m = std::mem::take(&mut self.limamp.museum);
        if m.folder.is_none() {
            m.folder = crate::limamp::skins_folder();
        }
        if m.installed_at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            m.installed = installed_in(m.folder.as_deref());
            m.installed_at = Some(Instant::now());
        }
        if m.nsfw_seen != nsfw {
            m.nsfw_seen = nsfw;
            m.auto_budget = AUTO_PAGES;
        }
        let events = m.pump(ctx);
        let mut chosen_to_use = None;
        let mut open = true;
        let mut new_nsfw = nsfw;
        let mut open_page = None;
        crate::fit::Dialog::new(crate::i18n::tr("Get skins")).id(egui::Id::unique("limamp-museum")).open(&mut open).default_size([860.0, 600.0]).resizable(true).show(ctx, |ui| {
            museum_ui(ui, ctx, &mut m, &mut new_nsfw, &mut chosen_to_use, &mut open_page, self.limamp.prefs.skin.as_deref());
        });
        m.open = open;
        self.limamp.museum = m;
        if new_nsfw != nsfw {
            self.limamp.prefs.nsfw = new_nsfw;
        }
        if let Some(address) = open_page {
            let _ = crate::platform::open_web_page(&address);
        }
        if let Some(path) = chosen_to_use {
            self.limamp_skin_chosen(Some(path));
        }
        for e in events {
            match e {
                Event::Use(path) => self.limamp_skin_chosen(Some(path)),
                Event::Note(n) => self.limamp.note = n,
            }
        }
    }
}

fn link(ui: &mut Ui, text: &str, address: &str, open: &mut Option<String>) {
    if ui.link(text).on_hover_text(address).clicked() {
        *open = Some(address.to_string());
    }
}

fn museum_ui(ui: &mut Ui, ctx: &Context, m: &mut State, nsfw: &mut Nsfw, use_path: &mut Option<String>, open_page: &mut Option<String>, current: Option<&str>) {
    // The search and the choice about NSFW.
    ui.horizontal(|ui| {
        let edit = ui.add(egui::TextEdit::singleline(&mut m.query).hint_text(crate::i18n::tr("Search the museum")).desired_width(260.0));
        let go = ui.button(crate::i18n::tr("Search")).clicked() || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        if go {
            let q = museum::normalise(&m.query);
            if q.is_empty() {
                m.searched = None;
                m.found.clear();
                m.searching = false;
            } else if m.searched.as_deref() != Some(q.as_str()) {
                m.ask_search(ctx, q);
            }
        }
        if m.searched.is_some() && ui.button(crate::i18n::tr("Show all")).clicked() {
            m.query.clear();
            m.searched = None;
            m.found.clear();
            m.searching = false;
        }
        ui.separator();
        for (n, label) in [(Nsfw::No, "No NSFW"), (Nsfw::Allowed, "NSFW allowed"), (Nsfw::Only, "Only NSFW")] {
            ui.radio_value(nsfw, n, crate::i18n::tr(label));
        }
    });
    let (shown, left_out) = m.shown(*nsfw);
    ui.horizontal(|ui| {
        let what = if m.searched.is_some() {
            if m.searching { crate::i18n::tr("Searching\u{2026}").to_string() } else { crate::i18n::tf!("{} found", shown.len()) }
        } else if m.count > 0 {
            crate::i18n::tf!("{} skins in the museum", m.count)
        } else {
            String::new()
        };
        ui.label(RichText::new(what).color(crate::theme::text_dim()));
        if left_out > 0 {
            let text = match *nsfw {
                Nsfw::Only => crate::i18n::tf!("{left_out} not marked NSFW left out"),
                _ => crate::i18n::tf!("{left_out} marked NSFW left out"),
            };
            ui.label(RichText::new(text).color(crate::theme::text_dim()));
        }
    });
    if !m.error.is_empty() {
        ui.horizontal(|ui| {
            ui.colored_label(crate::theme::rainbow_mistake(), crate::i18n::tf!("The museum can't be reached just now: {}", m.error));
            if ui.button(crate::i18n::tr("Try again")).clicked() {
                m.error.clear();
            }
        });
    }
    let installed_tails: HashSet<String> = m.installed.iter().filter_map(|i| tail_of(&i.name).map(str::to_string)).collect();
    // The credit goes at the foot; the rest is the grid and the chosen skin.
    egui::Panel::bottom("limamp-museum-credit").show_separator_line(false).show(ui, |ui| {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.label(RichText::new(crate::i18n::tr("The skins come from the")).color(crate::theme::text_dim()).small());
            link(ui, crate::i18n::tr("Winamp Skin Museum"), museum::MUSEUM, open_page);
            ui.label(RichText::new(crate::i18n::tr("(by Jordan Eldredge) and the Internet Archive's")).color(crate::theme::text_dim()).small());
            link(ui, crate::i18n::tr("winampskins collection"), museum::ARCHIVE, open_page);
            ui.label(RichText::new(crate::i18n::tr("and belong to their makers.")).color(crate::theme::text_dim()).small());
        });
    });
    egui::Panel::right("limamp-museum-detail").default_size(300.0).size_range(240.0..=500.0).resizable(true).show(ui, |ui| {
        detail_ui(ui, ctx, m, use_path, open_page, &installed_tails, current);
    });
    egui::CentralPanel::default().show(ui, |ui| {
        grid_ui(ui, ctx, m, &shown, *nsfw, &installed_tails);
    });
}

fn grid_ui(ui: &mut Ui, ctx: &Context, m: &mut State, shown: &[SkinRef], nsfw: Nsfw, installed_tails: &HashSet<String>) {
    if !m.started && m.searched.is_none() && !m.page_busy && m.error.is_empty() {
        m.ask_page(ctx);
    }
    let columns = ((ui.available_width() - 14.0) / (CELL.0 + 10.0)).floor().max(1.0) as usize;
    let rows = shown.len().div_ceil(columns);
    let more = m.more_to_come();
    let row_h = CELL.1 + 24.0;
    let mut want_shots: Vec<String> = Vec::new();
    let mut last_visible = 0;
    let out = egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rows + usize::from(more || m.page_busy), |ui, range| {
        last_visible = range.end;
        for row in range {
            ui.horizontal(|ui| {
                for col in 0..columns {
                    let Some(skin) = shown.get(row * columns + col) else { break };
                    let is_chosen = m.chosen.as_deref() == Some(skin.md5.as_str());
                    let have = installed_tails.contains(&skin.md5[..8]);
                    let (rect, response) = ui.allocate_exact_size(vec2(CELL.0 + 6.0, row_h - 4.0), egui::Sense::click());
                    let paint = ui.painter();
                    if is_chosen {
                        paint.rect_filled(rect, 3.0, crate::theme::selected());
                    } else if response.hovered() {
                        paint.rect_filled(rect, 3.0, crate::theme::hover());
                    }
                    let pic = egui::Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(CELL.0, CELL.1));
                    match m.shots.get(&skin.md5) {
                        Some(Shot::Ready(tex)) => {
                            paint.image(tex.id(), pic, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        Some(Shot::Failed) => {
                            paint.rect_filled(pic, 0.0, crate::theme::field());
                            paint.text(pic.center(), egui::Align2::CENTER_CENTER, "\u{2205}", egui::FontId::proportional(14.0), crate::theme::text_faint());
                        }
                        _ => {
                            paint.rect_filled(pic, 0.0, crate::theme::field());
                            if ui.is_rect_visible(rect) && !m.shots.contains_key(&skin.md5) {
                                want_shots.push(skin.md5.clone());
                            }
                        }
                    }
                    let label = format!("{}{}", if have { "\u{2713} " } else { "" }, skin.name);
                    let galley = paint.layout(label, egui::FontId::proportional(10.5), crate::theme::text(), CELL.0);
                    let at = rect.min + vec2(3.0, CELL.1 + 6.0);
                    paint.with_clip_rect(egui::Rect::from_min_size(at, vec2(CELL.0, 14.0))).galley(at, galley, crate::theme::text());
                    if response.clicked() {
                        m.chosen = Some(skin.md5.clone());
                        want_shots.push(skin.md5.clone());
                    }
                    response.on_hover_text(&skin.name);
                }
            });
        }
    });
    let _ = out;
    // Only what's in view is fetched, a few at a time.
    for md5 in want_shots {
        if m.busy >= MOST_AT_ONCE {
            break;
        }
        if !m.shots.contains_key(&md5) {
            m.ask_shot(ctx, &md5);
        }
    }
    if let Some(md5) = m.chosen.clone() {
        m.ask_detail(ctx, &md5);
    }
    // The next page, when the end of what there is has been scrolled to (or the grid doesn't fill the box), a second after the last.
    let at_end = last_visible >= rows;
    let waited = m.last_page.is_none_or(|t| t.elapsed() >= PAGE_GAP);
    let sparse = nsfw != Nsfw::Allowed && shown.len() < 12;
    let allowed = !sparse || m.auto_budget > 0;
    if more && at_end && !m.page_busy && m.error.is_empty() && waited && allowed {
        if sparse {
            m.auto_budget -= 1;
        }
        m.ask_page(ctx);
    } else if more && at_end && !allowed && !m.page_busy {
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Look further")).clicked() {
                m.auto_budget = 3;
            }
        });
    }
    if m.page_busy || m.searching || m.busy > 0 || (more && at_end && !m.page_busy && !waited) {
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

fn detail_ui(ui: &mut Ui, ctx: &Context, m: &mut State, use_path: &mut Option<String>, open_page: &mut Option<String>, installed_tails: &HashSet<String>, current: Option<&str>) {
    let _ = ctx;
    // The skins already downloaded work without the museum.
    egui::CollapsingHeader::new(RichText::new(crate::i18n::tf!("Downloaded ({})", m.installed.len())).color(crate::theme::text())).default_open(m.error.is_empty() && m.installed.is_empty() || !m.error.is_empty()).show(ui, |ui| {
        if m.installed.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("None yet. \u{201C}Use this skin\u{201D} keeps one here.")).color(crate::theme::text_dim()).small());
        }
        egui::ScrollArea::vertical().id_salt("limamp-installed").max_height(110.0).show(ui, |ui| {
            for i in &m.installed {
                let path = i.path.to_string_lossy().into_owned();
                if ui.selectable_label(current == Some(path.as_str()), &i.name).clicked() {
                    *use_path = Some(path);
                }
            }
        });
    });
    ui.separator();
    let Some(md5) = m.chosen.clone() else {
        ui.label(RichText::new(crate::i18n::tr("Choose a skin to see it larger.")).color(crate::theme::text_dim()));
        return;
    };
    let name = m.browse.iter().chain(m.found.iter()).find(|s| s.md5 == md5).map(|s| s.name.clone()).unwrap_or_default();
    ui.label(RichText::new(&name).strong());
    if let Some(Shot::Ready(tex)) = m.shots.get(&md5) {
        let size = tex.size_vec2();
        let scale = (ui.available_width() / size.x).clamp(1.0, 2.0);
        ui.image((tex.id(), size * scale.min(2.0)));
    }
    let have = installed_tails.contains(&md5[..8]);
    ui.horizontal(|ui| {
        let busy = m.downloading.is_some();
        let label = if m.downloading.as_deref() == Some(md5.as_str()) {
            crate::i18n::tr("Downloading\u{2026}")
        } else if have {
            crate::i18n::tr("Use this skin (downloaded)")
        } else {
            crate::i18n::tr("Use this skin")
        };
        if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
            if have && let Some(i) = m.installed.iter().find(|i| tail_of(&i.name).is_some_and(|t| md5.starts_with(t))) {
                *use_path = Some(i.path.to_string_lossy().into_owned());
            } else {
                m.ask_download(ctx, &md5);
            }
        }
        if ui.button(crate::i18n::tr("Open in the museum")).clicked() {
            *open_page = Some(m.details.get(&md5).map(|d| d.museum_url.clone()).filter(|u| u.starts_with("https://skins.webamp.org/")).unwrap_or_else(|| museum::museum_page(&md5)));
        }
    });
    match m.details.get(&md5) {
        Some(d) => {
            if d.nsfw {
                ui.label(RichText::new(crate::i18n::tr("The museum marks this skin NSFW.")).color(crate::theme::text_dim()).small());
            }
            egui::ScrollArea::vertical().id_salt("limamp-readme").show(ui, |ui| {
                let text = if d.readme.trim().is_empty() { crate::i18n::tr("This skin has no readme.").to_string() } else { d.readme.chars().take(6000).collect() };
                ui.add(egui::Label::new(RichText::new(text).monospace().size(11.0).color(crate::theme::text_dim())).wrap());
            });
        }
        None => {
            ui.label(RichText::new(crate::i18n::tr("Looking for the readme\u{2026}")).color(crate::theme::text_dim()));
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The skin chooser of the theme boxes

/// "LimAmp skin:" with a list: none first (LimAmp's own choice stands), LimAmp's own, the skins kept, another file.
pub(super) fn skin_section(ui: &mut Ui, skins: &mut ThemeSkins, kind: Kind, theme: &str) -> bool {
    let mut changed = false;
    let current = skins.get(kind, theme).cloned();
    let label = |c: &Option<Choice>| match c {
        None => crate::i18n::tr("None").to_string(),
        Some(Choice::Own) => crate::i18n::tr("LimAmp (matches the theme)").to_string(),
        Some(Choice::Fixed(s)) => crate::limamp_look::Look::from_setting(Some(s)).title().to_string(),
        Some(Choice::File(p)) => std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
    };
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("LimAmp skin:"));
        egui::ComboBox::from_id_salt(("theme-limamp-skin", kind == Kind::Window)).selected_text(label(&current)).width(220.0).show_ui(ui, |ui| {
            if ui.selectable_label(current.is_none(), crate::i18n::tr("None")).on_hover_text(crate::i18n::tr("LimAmp keeps the skin it was given")).clicked() {
                skins.set(kind, theme, None);
                changed = true;
            }
            if ui.selectable_label(current == Some(Choice::Own), crate::i18n::tr("LimAmp (matches the theme)")).clicked() {
                skins.set(kind, theme, Some(Choice::Own));
                changed = true;
            }
            for look in [crate::limamp_look::Look::Light, crate::limamp_look::Look::Dark, crate::limamp_look::Look::Grey, crate::limamp_look::Look::Matched] {
                let choice = Choice::Fixed(look.setting().unwrap_or_default());
                if ui.selectable_label(current.as_ref() == Some(&choice), look.title()).clicked() {
                    skins.set(kind, theme, Some(choice));
                    changed = true;
                }
            }
            for i in installed_in(crate::limamp::skins_folder().as_deref()) {
                let choice = Choice::File(i.path.to_string_lossy().into_owned());
                if ui.selectable_label(current.as_ref() == Some(&choice), &i.name).clicked() {
                    skins.set(kind, theme, Some(choice));
                    changed = true;
                }
            }
            if ui.selectable_label(false, crate::i18n::tr("Another skin file\u{2026}")).clicked()
                && let Some(path) = crate::sys_dialogs::file_dialog().add_filter(crate::i18n::tr("Winamp classic skins"), &["wsz", "zip"]).pick_file()
            {
                skins.set(kind, theme, Some(Choice::File(path.to_string_lossy().into_owned())));
                changed = true;
            }
        }).response.on_hover_text(if kind == Kind::Document { crate::i18n::tr("The skin LimAmp wears while a document with this theme is in front. It wins over the window theme's.") } else { crate::i18n::tr("The skin LimAmp wears with this window theme, unless the document in front has a theme with a skin.") });
    });
    changed
}

impl Limoniter {
    /// The skin LimAmp should wear now: the document theme in front's, else the window theme's, else LimAmp's own
    /// choice. `None` is LimAmp's own skin.
    pub(super) fn limamp_skin_wanted(&self) -> Option<String> {
        let document = self.document_theme_of(self.active).name.clone();
        let theme = self.window_theme_wanted();
        let setting = match self.themes.skins.pick(Some(&document), Some(&theme.name)) {
            Some(choice) => choice.path(),
            None => self.limamp.prefs.skin.clone(),
        };
        // Following the theme is settled now, so the skin is drawn again when the theme changes.
        crate::limamp_look::Look::from_setting(setting.as_deref()).resolved(theme.light).setting()
    }

    /// From LimAmp's skin menu: the skin that matches the window theme in force is chosen and tied to that theme, in
    /// one go.
    pub(super) fn limamp_skin_made_for_theme(&mut self) {
        let setting = crate::limamp_look::Look::Matched.setting();
        let name = self.window_theme_wanted().name.clone();
        self.limamp_skin_chosen(setting.clone());
        self.themes.skins.set(Kind::Window, &name, setting.map(Choice::Fixed));
        self.save_settings_if_changed();
    }

    /// From LimAmp's skin menu: the skin now showing is written as a `.wsz` skin file, which real Winamp reads too. The
    /// person chooses where; it starts in the skins folder, which LimAmp lists skins from.
    pub(super) fn limamp_save_skin_file(&mut self) {
        let project = self.limamp_skin_project();
        let folder = crate::limamp::skins_folder();
        if let Some(folder) = &folder {
            let _ = std::fs::create_dir_all(folder);
        }
        let mut dialog = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save this look as a skin file")).set_file_name(format!("{}.wsz", crate::picture_skin::file_stem(&project.name))).add_filter(crate::i18n::tr("Winamp classic skins"), &["wsz"]);
        if let Some(folder) = &folder {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.save_file() else { return };
        let path = if path.extension().is_some() { path } else { path.with_extension("wsz") };
        self.limamp.note = match crate::picture_skin::write_project(&project, &path) {
            Ok(()) => crate::i18n::tf!("Saved the skin as {name}.", name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            Err(why) => why,
        };
    }

    /// From LimAmp's skin menu: the skin now showing goes to the window theme in force, or the document theme in front.
    pub(super) fn limamp_skin_for_theme(&mut self, document: bool) {
        let wearing = self.limamp_skin_wanted();
        let follows = crate::limamp_look::Look::from_setting(self.limamp.prefs.skin.as_deref()) == crate::limamp_look::Look::Theme;
        let choice = Some(match wearing {
            Some(s) if s.starts_with("limamp:") => if follows { Choice::Own } else { Choice::Fixed(s) },
            Some(path) => Choice::File(path),
            None => Choice::Own,
        });
        if document {
            let name = self.document_theme_of(self.active).name.clone();
            self.themes.skins.set(Kind::Document, &name, choice);
        } else {
            let name = self.window_theme_wanted().name.clone();
            self.themes.skins.set(Kind::Window, &name, choice);
        }
        self.save_settings_if_changed();
    }
}

#[cfg(test)]
#[path = "limamp_museum_host_tests.rs"]
mod tests;
