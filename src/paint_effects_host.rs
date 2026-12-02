//! The window's side of Picture, Effects and Remove stray pixels: one box in two modes, with a preview of the whole
//! picture as it would be (and the magnifying glass over it). The sums are `paint::effects`'s.

use super::*;
use crate::i18n::{tf, tr};
use crate::paint::effects::{self, Change, Effect, Settings, StrayOptions};
use crate::paint::page::Page;
use crate::paint::select::Selection;
use crate::quantise::Dither;

/// Which of the two boxes this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Effects,
    Stray,
}

/// What the preview was made from, to know when it is out of date.
#[derive(Clone, PartialEq)]
struct Key {
    mode: Mode,
    settings: Settings,
    dither: Dither,
    stray: StrayOptions,
}

struct Shown {
    key: Key,
    change: Result<Change, String>,
    texture: egui::TextureHandle,
}

pub(super) struct EffectsBox {
    /// The Paint tab, by its document's number.
    doc: u64,
    pub(super) mode: Mode,
    pub(super) settings: Settings,
    pub(super) dither: Dither,
    pub(super) stray: StrayOptions,
    shown: Option<Shown>,
}

impl EffectsBox {
    pub(super) fn new(doc: u64, mode: Mode) -> EffectsBox {
        EffectsBox { doc, mode, settings: Settings::default(), dither: Dither::FloydSteinberg, stray: StrayOptions::default(), shown: None }
    }

    fn key(&self) -> Key {
        Key { mode: self.mode, settings: self.settings.clone(), dither: self.dither, stray: self.stray }
    }

    /// The change the box has now, for this picture.
    pub(super) fn made(&self, page: &Page, sel: Option<&Selection>) -> Result<Change, String> {
        match self.mode {
            Mode::Effects => effects::make(page, sel, &self.settings, self.dither),
            Mode::Stray => effects::stray(page, sel, self.stray),
        }
    }

    fn step_name(&self) -> &'static str {
        match self.mode {
            Mode::Effects => "Effects",
            Mode::Stray => "Remove stray pixels",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Stay,
    Apply,
    Cancel,
}

/// The size the preview is kept within.
const PREVIEW: egui::Vec2 = egui::vec2(480.0, 320.0);

impl Limoniter {
    /// Picture, Effects (or Remove stray pixels): opens the box, or says why the layer can't be changed.
    pub(super) fn open_paint_effects(&mut self, mode: Mode) {
        let doc = self.docs[self.active].id;
        let Some(tab) = self.docs[self.active].paint.as_deref() else { return };
        if let Some(why) = effects::refusal(&tab.editor.page) {
            self.message("Limonite Paint", why);
            return;
        }
        self.paint_effects = Some(Box::new(EffectsBox::new(doc, mode)));
    }

    /// Puts the box's change into its picture as one undo step.
    pub(super) fn apply_paint_effects(&mut self, b: &EffectsBox) {
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref_mut() else { return };
        let made = b.made(&tab.editor.page, tab.editor.selection.as_ref());
        match made {
            Ok(change) => {
                tab.editor.apply_change(b.step_name(), &change);
            }
            Err(why) => self.message("Limonite Paint", why),
        }
    }

    pub(super) fn paint_effects_window(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.paint_effects.take() else { return };
        let Some(at) = self.docs.iter().position(|d| d.id == b.doc && d.paint.is_some()) else { return };
        let Some(tab) = self.docs[at].paint.as_deref() else { return };
        let (page, selection) = (&tab.editor.page, tab.editor.selection.as_ref());
        let mut open = true;
        let mut reply = Reply::Stay;
        let title = match b.mode {
            Mode::Effects => tr("Effects"),
            Mode::Stray => tr("Remove stray pixels"),
        };
        crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| reply = effects_ui(ui, &mut b, page, selection));
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            reply = Reply::Cancel;
        }
        match reply {
            Reply::Stay => self.paint_effects = Some(b),
            Reply::Cancel => {}
            Reply::Apply => self.apply_paint_effects(&b),
        }
    }
}

/// A slider with its name on the left and a note on hover.
fn adjust(ui: &mut egui::Ui, name: &str, note: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>) {
    ui.add(egui::Slider::new(value, range).text(name).smart_aim(false)).on_hover_text(note);
}

fn adjustments_ui(ui: &mut egui::Ui, s: &mut Settings) {
    adjust(ui, tr("Brightness"), tr("Lighter or darker"), &mut s.brightness, -100.0..=100.0);
    adjust(ui, tr("Contrast"), tr("How far light and dark are pulled apart"), &mut s.contrast, -100.0..=100.0);
    adjust(ui, tr("Saturation"), tr("How colourful: less goes towards grey, more makes colours stronger"), &mut s.saturation, -100.0..=100.0);
    adjust(ui, tr("Hue"), tr("Turns every colour round the colour wheel by this many degrees"), &mut s.hue, -180.0..=180.0);
    adjust(ui, tr("Gamma"), tr("Lightens or darkens the middle tones, leaving the lightest and darkest as they are"), &mut s.gamma, -100.0..=100.0);
    adjust(ui, tr("Blur"), tr("Softens the picture; the number is how far, in pixels, the softness spreads"), &mut s.blur, 0.0..=20.0);
    adjust(ui, tr("Sharpen"), tr("Makes edges crisper"), &mut s.sharpen, 0.0..=200.0);
    adjust(ui, tr("Sepia"), tr("The warm brown tint of an old photograph"), &mut s.sepia, 0.0..=100.0);
    adjust(ui, tr("Red"), tr("More or less red light"), &mut s.red, -100.0..=100.0);
    adjust(ui, tr("Green"), tr("More or less green light"), &mut s.green, -100.0..=100.0);
    adjust(ui, tr("Blue"), tr("More or less blue light"), &mut s.blue, -100.0..=100.0);
    ui.checkbox(&mut s.invert, tr("Invert")).on_hover_text(tr("Every colour turned into its opposite, like a photographic negative"));
}

fn effect_ui(ui: &mut egui::Ui, s: &mut Settings) {
    ui.horizontal(|ui| {
        ui.label(tr("Effect"));
        egui::ComboBox::from_id_salt("paint-effects-effect").selected_text(tr(s.effect.name())).show_ui(ui, |ui| {
            for e in Effect::ALL {
                let was = s.effect;
                if ui.selectable_label(s.effect == e, tr(e.name())).on_hover_text(e.note()).clicked() && was != e {
                    s.choose(e);
                }
            }
        });
        if s.effect.is_random() && ui.button(tr("Another pattern")).on_hover_text(tr("The same effect with its random parts made differently")).clicked() {
            s.seed = s.seed.wrapping_add(1);
        }
    });
    ui.label(egui::RichText::new(s.effect.note()).italics().weak());
    for (n, slider) in s.effect.sliders().into_iter().enumerate() {
        ui.add(egui::Slider::new(&mut s.params[n], slider.min..=slider.max).text(slider.name.as_str()).smart_aim(false));
    }
}

fn stray_ui(ui: &mut egui::Ui, o: &mut StrayOptions) {
    ui.label(tr("Pixels that are alone, surrounded by one other colour, take that colour."));
    ui.horizontal(|ui| {
        ui.radio_value(&mut o.corners, true, tr("8 neighbours")).on_hover_text(tr("Pixels that touch at a corner count as joined"));
        ui.radio_value(&mut o.corners, false, tr("4 neighbours")).on_hover_text(tr("Only pixels above, below and beside count as joined"));
    });
    let mut size = o.size as f32;
    ui.add(egui::Slider::new(&mut size, 1.0..=4.0).integer().text(tr("Size")).smart_aim(false)).on_hover_text(tr("The most joined pixels a speck may have and still be filled in"));
    o.size = size.round().clamp(1.0, 4.0) as usize;
}

fn effects_ui(ui: &mut egui::Ui, b: &mut EffectsBox, page: &Page, selection: Option<&Selection>) -> Reply {
    let mut reply = Reply::Stay;
    let mut reset = false;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(300.0);
            ui.spacing_mut().slider_width = 130.0;
            ui.label(if selection.is_some() { tr("Applied inside the selection") } else { tr("Applied to the whole layer") });
            ui.add_space(4.0);
            match b.mode {
                Mode::Effects => {
                    adjustments_ui(ui, &mut b.settings);
                    ui.separator();
                    effect_ui(ui, &mut b.settings);
                    reset = ui.add_enabled(!b.settings.is_none(), egui::Button::new(tr("As it is"))).on_hover_text(tr("Back to the picture's own colours: every adjustment and the effect off")).clicked();
                }
                Mode::Stray => stray_ui(ui, &mut b.stray),
            }
            if page.is_indexed() && b.mode == Mode::Effects {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(tr("Dither"));
                    egui::ComboBox::from_id_salt("paint-effects-dither").selected_text(tr(b.dither.name())).show_ui(ui, |ui| {
                        for d in Dither::ALL {
                            ui.selectable_value(&mut b.dither, d, tr(d.name()));
                        }
                    }).response.on_hover_text(tr("How colours between the palette's are made: the result only ever uses the picture's own colours"));
                });
            }
        });
        ui.vertical(|ui| {
            preview_ui(ui, b, page, selection);
        });
    });
    if reset {
        let seed = b.settings.seed;
        b.settings = Settings { seed, ..Settings::default() };
    }
    ui.add_space(6.0);
    let can_apply = b.shown.as_ref().is_some_and(|s| s.change.as_ref().is_ok_and(|c| !c.inks.is_empty()));
    ui.horizontal(|ui| {
        if ui.add_enabled(can_apply, egui::Button::new(tr("OK"))).clicked() {
            reply = Reply::Apply;
        }
        if ui.button(tr("Cancel")).clicked() {
            reply = Reply::Cancel;
        }
    });
    reply
}

/// The preview, made again when what it was made from has changed.
fn preview_ui(ui: &mut egui::Ui, b: &mut EffectsBox, page: &Page, selection: Option<&Selection>) {
    let key = b.key();
    if b.shown.as_ref().is_none_or(|s| s.key != key) {
        let change = b.made(page, selection);
        let image = match &change {
            Ok(c) => {
                let pixels = effects::preview(page, c).iter().map(|c| egui::Color32::from_rgb(c[0], c[1], c[2])).collect();
                egui::ColorImage { size: [page.width, page.height], source_size: egui::vec2(page.width as f32, page.height as f32), pixels }
            }
            Err(_) => egui::ColorImage::new([1, 1], vec![egui::Color32::TRANSPARENT]),
        };
        let texture = ui.ctx().load_texture("paint-effects-preview", image, egui::TextureOptions::NEAREST);
        b.shown = Some(Shown { key, change, texture });
    }
    let Some(shown) = &b.shown else { return };
    match &shown.change {
        Ok(change) => {
            // The pixels are as wide as the machine makes them.
            let natural = egui::vec2(page.width as f32 * page.aspect, page.height as f32);
            let k = (PREVIEW.x / natural.x).min(PREVIEW.y / natural.y);
            let k = if k >= 1.0 { k.floor() } else { k };
            let response = ui.add(egui::Image::new((shown.texture.id(), natural * k)).sense(egui::Sense::hover()));
            crate::loupe::over(ui, &response, shown.texture.id(), [page.width, page.height], response.rect);
            match b.mode {
                Mode::Stray => {
                    ui.label(effects::stray_note(change.found));
                }
                Mode::Effects => {
                    if change.inks.is_empty() {
                        ui.label(tr("Nothing would change."));
                    } else {
                        let n = change.found;
                        ui.label(if n == 1 { tr("1 pixel changes.").to_string() } else { tf!("{n} pixels change.") });
                    }
                }
            }
        }
        Err(why) => {
            ui.label(why.as_str());
        }
    }
}
