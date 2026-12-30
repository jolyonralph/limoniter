//! The window's side of HAM pictures in Paint: Picture, Re-encode HAM (its box, which tries the encoder's options and
//! shows the error before and after), and the question put before Edit colours merges layers.

use super::paint_screen::PaintTab;
use super::*;
use crate::i18n::{tf, tr};
use crate::paint::ham_encode::Options;
use crate::paint::format::{Format, Kind};
use crate::paint::page::{Page, Surface};
use crate::quantise::Dither;
use std::path::PathBuf;

/// What opening a HAM picture does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum HamOpen {
    /// Ask each time.
    #[default]
    Ask,
    /// A HAM picture: the values kept.
    Ham,
    /// The colours it shows, as an ordinary true colour picture.
    TrueColour,
}

impl HamOpen {
    pub(super) const ALL: [HamOpen; 3] = [HamOpen::Ask, HamOpen::Ham, HamOpen::TrueColour];

    pub(super) fn name(self) -> &'static str {
        match self {
            HamOpen::Ask => tr("Ask"),
            HamOpen::Ham => tr("Open it as HAM"),
            HamOpen::TrueColour => tr("Open it as true colour"),
        }
    }

    pub(super) fn code(self) -> &'static str {
        match self {
            HamOpen::Ask => "ask",
            HamOpen::Ham => "ham",
            HamOpen::TrueColour => "true",
        }
    }

    pub(super) fn from_code(code: &str) -> HamOpen {
        HamOpen::ALL.into_iter().find(|o| o.code() == code).unwrap_or_default()
    }
}

/// A HAM picture read from a file, before it is opened one way or the other.
pub(super) struct HamAsk {
    path: PathBuf,
    name: String,
    page: Page,
    template: Option<crate::paint::ilbm::Ilbm>,
    dont_ask: bool,
}

impl HamAsk {
    pub(super) fn new(path: PathBuf, name: String, page: Page, template: Option<crate::paint::ilbm::Ilbm>) -> HamAsk {
        HamAsk { path, name, page, template, dont_ask: false }
    }
}

/// The colours a HAM picture shows as an ordinary true colour picture of the same size and pixel shape: nothing of
/// HAM is kept.
pub(super) fn true_colour_of(ham: &Page) -> Page {
    let mut format = Format::custom(ham.width, ham.height, 2);
    format.kind = Kind::TrueColour;
    format.depth = 8;
    format.size_fixed = false;
    format.aspect = ham.aspect;
    let mut page = Page::new(format);
    page.aspect = ham.aspect;
    let flat = ham.flatten();
    page.layers[0].surface = Surface::Rgb(flat.rgb);
    page.layers[0].mask.fill(255);
    page
}

impl Limoniter {
    /// Opens the picture of `ask` the way chosen.
    pub(super) fn paint_ham_opened(&mut self, ask: HamAsk, choice: HamOpen) {
        let HamAsk { path, page, template, .. } = ask;
        let (page, template) = if choice == HamOpen::TrueColour { (true_colour_of(&page), None) } else { (page, template) };
        self.open_paint_page(page, Some(path.clone()));
        if let Some(tab) = self.paint_tab() {
            tab.template = template;
        }
        self.note_recent_file(&path);
    }

    pub(super) fn paint_ham_ask_window(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.paint_ham_ask.take() else { return };
        let mut open = true;
        let mut choice: Option<Option<HamOpen>> = None;
        let name = ask.name.clone();
        let kind = ask.page.ham_name().unwrap_or("HAM");
        crate::fit::Dialog::new(tr("Open a HAM picture")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(tf!("{name} is a {kind} picture. Open it as {kind}, keeping its HAM values, or as true colour, the colours it shows with no HAM limits?"));
            ui.add_space(6.0);
            ui.checkbox(&mut ask.dont_ask, tr("Don't ask again")).on_hover_text(tr("The choice you make is kept. It can be changed under Prefs, When a HAM picture is opened"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tf!("Open as {kind}")).clicked() {
                    choice = Some(Some(HamOpen::Ham));
                }
                if ui.button(tr("Open as true colour")).clicked() {
                    choice = Some(Some(HamOpen::TrueColour));
                }
                if ui.button(tr("Cancel")).clicked() {
                    choice = Some(None);
                }
            });
        });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            choice = Some(None);
        }
        match choice {
            None => self.paint_ham_ask = Some(ask),
            Some(None) => {}
            Some(Some(c)) => {
                if ask.dont_ask {
                    self.paint_prefs.ham_open = c;
                    self.save_settings_if_changed();
                }
                self.paint_ham_opened(*ask, c);
            }
        }
    }
}

/// The requester of a HAM picture that is open on a Paint tab.
pub(super) enum HamBox {
    Reencode(Reencode),
    /// Going back to editing colours with more than one layer: they are merged into the one the values show.
    Merge(usize),
}

/// Re-encode HAM's working copy: Ok applies it as one step, Cancel gives it up.
pub(super) struct Reencode {
    look_ahead: usize,
    dither: Dither,
    strength: f32,
    find_base: bool,
    /// What the last Try made: the base colours it chose (when asked) and its error.
    tried: Option<(Option<Vec<[u8; 3]>>, f32)>,
}

pub(super) enum Reply {
    Stay,
    Ok,
    Cancel,
}

impl Reencode {
    fn options(&self) -> Options {
        Options { look_ahead: self.look_ahead, dither: self.dither, strength: self.strength }
    }
}

impl HamBox {
    pub(super) fn title(&self) -> &'static str {
        match self {
            HamBox::Reencode(_) => tr("Re-encode HAM"),
            HamBox::Merge(_) => tr("Edit colours"),
        }
    }
}

impl PaintTab {
    /// Picture, Re-encode HAM: the box opens with the best encoder's options.
    pub(super) fn open_ham_reencode(&mut self) {
        if self.editor.page.is_ham() && !self.editor.page.ham_values_mode() {
            let o = Options::best();
            self.tool_box = Some(super::paint_tools_host::ToolBox::Ham(Box::new(HamBox::Reencode(Reencode { look_ahead: o.look_ahead, dither: o.dither, strength: o.strength, find_base: false, tried: None }))));
        }
    }

    /// Mode, Edit HAM values and Edit colours. Going back to colours asks first when layers would be merged.
    pub(super) fn ham_values_mode(&mut self, on: bool) {
        let page = &self.editor.page;
        if !page.is_ham() || page.ham_values_mode() == on {
            return;
        }
        if !on && page.layers.len() > 1 {
            self.tool_box = Some(super::paint_tools_host::ToolBox::Ham(Box::new(HamBox::Merge(page.layers.len()))));
        } else {
            self.editor.set_ham_values_mode(on);
        }
    }

    pub(super) fn ham_ui(&mut self, ui: &mut egui::Ui, b: &mut HamBox) -> Reply {
        let mut reply = Reply::Stay;
        match b {
            HamBox::Merge(n) => {
                ui.label(tf!("The picture has {n} layers. Editing colours again merges them into one: the picture the HAM values show."));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tr("Merge and edit colours")).clicked() {
                        reply = Reply::Ok;
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        reply = Reply::Cancel;
                    }
                });
            }
            HamBox::Reencode(r) => {
                let page = &self.editor.page;
                let before = page.ham_error();
                egui::Grid::new("paint-ham-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(tr("Look ahead"));
                    ui.add(egui::DragValue::new(&mut r.look_ahead).range(0..=16)).on_hover_text(tr("How many pixels the encoder looks ahead before it chooses (0: the nearest colour only)"));
                    ui.end_row();
                    ui.label(tr("Dither"));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("paint-ham-dither").selected_text(tr(r.dither.name())).show_ui(ui, |ui| {
                            for d in Dither::ALL {
                                ui.selectable_value(&mut r.dither, d, tr(d.name()));
                            }
                        });
                        ui.add_enabled(r.dither != Dither::None, egui::Slider::new(&mut r.strength, 0.0..=1.0).text(tr("Strength")));
                    });
                    ui.end_row();
                    ui.label(tr("Base colours"));
                    ui.checkbox(&mut r.find_base, tr("Find base colours for this picture")).on_hover_text(tr("Chooses the colours the picture is encoded from, keeping those that are locked"));
                    ui.end_row();
                });
                ui.add_space(6.0);
                if ui.button(tr("Try")).on_hover_text(tr("Encodes the picture with these choices, without changing it, and shows its error")).clicked() {
                    let o = r.options();
                    let base = if r.find_base { page.ham_find_base(&o) } else { None };
                    if let Some(t) = page.ham_trial(base.as_deref(), &o) {
                        r.tried = Some((base, t.error));
                    }
                }
                let now = before.map_or_else(String::new, |e| format!("{e:.4}"));
                ui.label(tf!("Error now: {now}"));
                if let Some((_, e)) = &r.tried {
                    let after = format!("{e:.4}");
                    ui.label(tf!("Error after: {after}"));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tr("OK")).clicked() {
                        reply = Reply::Ok;
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        reply = Reply::Cancel;
                    }
                });
            }
        }
        reply
    }

    /// Does what the box was asked to.
    pub(super) fn ham_apply(&mut self, b: &HamBox) {
        match b {
            HamBox::Merge(_) => {
                self.editor.set_ham_values_mode(false);
            }
            HamBox::Reencode(r) => {
                let o = r.options();
                let base = if r.find_base { self.editor.page.ham_find_base(&o) } else { None };
                self.editor.ham_reencode(base, &o);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::Kind;

    fn app() -> Limoniter {
        let mut app = Limoniter::build(String::new(), None, Some(PathBuf::from("never-written.png")));
        app.new_document();
        app
    }

    /// A HAM6 file on disk, and the bytes it holds.
    fn ham_file(name: &str) -> (PathBuf, Vec<u8>) {
        let mut f = Format::custom(32, 8, 16);
        f.kind = Kind::Ham6;
        f.depth = 4;
        f.size_fixed = false;
        f.aspect = 0.5;
        let mut p = Page::new(f);
        p.ham_load_values((0..256).map(|i| ((i * 7) % 64) as u16).collect());
        let bytes = crate::paint::files::iff_bytes(&p, None).unwrap();
        let dir = std::env::temp_dir().join(format!("limoniter-ham-open-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pic.iff");
        std::fs::write(&path, &bytes).unwrap();
        (path, bytes)
    }

    fn front(app: &mut Limoniter) -> &mut PaintTab {
        let at = app.active;
        app.docs[at].paint.as_deref_mut().unwrap()
    }

    #[test]
    fn opening_a_ham_picture_asks_and_as_ham_keeps_the_values() {
        let (path, bytes) = ham_file("ham");
        let mut app = app();
        assert!(app.open_paint_file(&path));
        assert!(app.paint_ham_ask.is_some(), "it asks first");
        let ask = *app.paint_ham_ask.take().unwrap();
        app.paint_ham_opened(ask, HamOpen::Ham);
        let t = front(&mut app);
        assert_eq!(t.editor.page.ham_bits(), Some(4));
        assert_eq!(crate::paint::files::iff_bytes(&t.editor.page, t.template.as_ref()).unwrap(), bytes);
        assert_eq!(app.paint_prefs.ham_open, HamOpen::Ask);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn as_true_colour_keeps_the_colours_and_nothing_of_ham() {
        let (path, _) = ham_file("true");
        let mut app = app();
        assert!(app.open_paint_file(&path));
        let ask = *app.paint_ham_ask.take().unwrap();
        let shown = ask.page.flatten().rgb;
        app.paint_ham_opened(ask, HamOpen::TrueColour);
        let t = front(&mut app);
        let p = &t.editor.page;
        assert!(!p.is_ham() && t.template.is_none());
        assert_eq!((p.format.kind, p.width, p.height, p.aspect), (Kind::TrueColour, 32, 8, 0.5));
        assert_eq!(p.flatten().rgb, shown);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_remembered_choice_opens_without_asking() {
        let (path, bytes) = ham_file("kept");
        let mut app = app();
        app.paint_prefs.ham_open = HamOpen::TrueColour;
        assert!(app.open_paint_file(&path));
        assert!(app.paint_ham_ask.is_none());
        assert!(!front(&mut app).editor.page.is_ham());
        // The choice survives the settings.
        let again = paint_host::PaintPrefs::from_settings(&app.paint_prefs.to_settings());
        assert_eq!(again.ham_open, HamOpen::TrueColour);
        // And HAM remembered opens as HAM with the file's bytes.
        let mut app = self::app();
        app.paint_prefs.ham_open = HamOpen::Ham;
        assert!(app.open_paint_file(&path));
        assert!(app.paint_ham_ask.is_none());
        let t = front(&mut app);
        assert_eq!(crate::paint::files::iff_bytes(&t.editor.page, t.template.as_ref()).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
