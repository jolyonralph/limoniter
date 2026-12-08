//! The Open raw sound box: bytes with no header (a .raw file, a hex selection, a sound nothing else reads, a
//! sample for the tracker) laid out as the person says, with the wave drawn as the choices change, and Guess.
//! What the choices mean is `raw_sound`.

use super::sound_edit_screen::SoundTab;
use super::*;
use crate::audio_out::{self as ao, Settings};
use crate::i18n::{tf, tr};
use crate::raw_sound::{self as raw, Kind, Params};
use crate::sound_edit::Wave;

/// Where the sound goes when the box is done.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    /// A tab of the sound editor.
    Editor,
    /// The tracker's chosen sample slot, in the song with this id.
    Tracker(u64),
}

/// The columns of the wave the box draws.
const COLUMNS: usize = 560;
/// The most bytes drawn: more is no clearer.
const DRAWN_BYTES: usize = 4_000_000;

pub struct RawBox {
    pub(super) bytes: Vec<u8>,
    pub(super) name: String,
    pub(super) target: Target,
    pub(super) params: Params,
    to_end: bool,
    pub(super) said: String,
    /// The peaks drawn, and the choices they were made for.
    shown: Option<(Params, Vec<(f32, f32)>, usize)>,
}

impl RawBox {
    pub fn new(bytes: Vec<u8>, name: String, target: Target, said: String) -> RawBox {
        let mut params = raw::remembered();
        if target != Target::Editor {
            // The tracker's samples are 8-bit signed to begin with.
            params = Params { kind: Kind::Bits8, signed: true, channels: 1, ..params };
        }
        RawBox { bytes, name, target, params, to_end: true, said, shown: None }
    }

    /// Guess, as the button does it.
    pub fn guess(&mut self) {
        let g = raw::guess(&self.bytes, &self.params);
        g.apply(&mut self.params);
        let how = if g.sureness > 0.6 {
            tr("quite sure")
        } else if g.sureness > 0.25 {
            tr("fairly sure")
        } else {
            tr("not sure at all")
        };
        self.said = tf!("Guessed {}, {}{}, {} ({}).", tr(g.kind.label()), if g.signed { tr("signed") } else { tr("unsigned") }, if g.kind.has_order() { format!(", {}", if g.big_endian { tr("big-endian") } else { tr("little-endian") }) } else { String::new() }, how, format!("{:.0}%", g.sureness * 100.0));
    }

    fn peaks(&mut self) -> (&[(f32, f32)], usize) {
        if self.shown.as_ref().is_none_or(|(p, _, _)| *p != self.params) {
            let (a, b) = self.params.span(self.bytes.len());
            let slice = &self.bytes[a..b.min(a + DRAWN_BYTES)];
            let wave = raw::decode(slice, &Params { offset: 0, length: None, ..self.params.clone() });
            let frames = wave.len();
            let mut peaks = Vec::with_capacity(COLUMNS);
            for col in 0..COLUMNS {
                let (lo, hi) = (col * frames / COLUMNS, ((col + 1) * frames / COLUMNS).max(col * frames / COLUMNS + 1).min(frames));
                let (mut mn, mut mx) = (0f32, 0f32);
                if lo < hi {
                    (mn, mx) = (f32::MAX, f32::MIN);
                    for c in &wave.chans {
                        for &v in &c[lo..hi] {
                            mn = mn.min(v);
                            mx = mx.max(v);
                        }
                    }
                }
                peaks.push((mn, mx));
            }
            let (full_a, full_b) = self.params.span(self.bytes.len());
            let total = (full_b - full_a) / (self.params.kind.width() * self.params.channels.clamp(1, 2));
            self.shown = Some((self.params.clone(), peaks, total));
        }
        let (_, peaks, total) = self.shown.as_ref().expect("made above");
        (peaks, *total)
    }

    /// The sound the choices make.
    pub fn wave(&self) -> Wave {
        raw::decode(&self.bytes, &self.params)
    }

    /// The settings a sound opened from these choices saves with.
    pub fn settings(&self) -> Settings {
        let p = &self.params;
        let bits = match p.kind {
            Kind::Bits4 => 4,
            Kind::Bits8 => 8,
            Kind::Bits24 => 24,
            Kind::Bits32 | Kind::Float32 => 32,
            _ => 16,
        };
        let mut s = Settings { format: ao::Format::Raw, rate: p.rate, bits, channels: if p.channels == 2 { ao::Channels::Stereo } else { ao::Channels::Mono }, raw_signed: p.signed, raw_big_endian: p.big_endian, raw_float: p.kind == Kind::Float32, ..Settings::default() };
        s.fix();
        s
    }
}

impl Limoniter {
    /// Opens the box on some bytes.
    pub(super) fn raw_box_open(&mut self, bytes: Vec<u8>, name: String, target: Target, said: String) {
        let mut b = RawBox::new(bytes, name, target, said);
        if b.params.length.is_some() {
            b.to_end = false;
        }
        self.raw_open = Some(Box::new(b));
    }

    pub(super) fn raw_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.raw_open.take() else { return };
        let (mut go, mut cancel) = (false, false);
        crate::fit::Dialog::new(tr("Open raw sound")).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label(egui::RichText::new(tf!("{} ({} bytes)", b.name, b.bytes.len())).color(theme::text_dim()));
            let before = b.params.clone();
            egui::Grid::new("raw-sound-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Samples"));
                ui.horizontal_wrapped(|ui| {
                    for k in Kind::ALL {
                        ui.selectable_value(&mut b.params.kind, k, tr(k.label()));
                    }
                });
                ui.end_row();
                ui.label(tr("Signs"));
                ui.add_enabled_ui(b.params.kind.has_sign(), |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut b.params.signed, true, tr("Signed"));
                        ui.selectable_value(&mut b.params.signed, false, tr("Unsigned"));
                    });
                });
                ui.end_row();
                ui.label(tr("Byte order"));
                ui.add_enabled_ui(b.params.kind.has_order(), |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut b.params.big_endian, false, tr("Little-endian (Intel, PC)"));
                        ui.selectable_value(&mut b.params.big_endian, true, tr("Big-endian (Motorola: Amiga, Atari ST, Mac)"));
                    });
                });
                ui.end_row();
                ui.label(tr("Channels"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut b.params.channels, 1, tr("Mono"));
                    ui.selectable_value(&mut b.params.channels, 2, tr("Stereo, interleaved"));
                });
                ui.end_row();
                ui.label(tr("Rate"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut b.params.rate).range(1000.0..=192_000.0).speed(50.0).suffix(" Hz"));
                    for r in [8000.0, 11_025.0, 22_050.0, 44_100.0, 48_000.0] {
                        if ui.small_button(format!("{}", r as u32)).clicked() {
                            b.params.rate = r;
                        }
                    }
                });
                ui.end_row();
                ui.label(tr("Start at byte"));
                ui.add(egui::DragValue::new(&mut b.params.offset).range(0..=b.bytes.len()).speed(16.0));
                ui.end_row();
                ui.label(tr("Length"));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut b.to_end, tr("To the end"));
                    if !b.to_end {
                        let mut n = b.params.length.unwrap_or(b.bytes.len().saturating_sub(b.params.offset));
                        ui.add(egui::DragValue::new(&mut n).range(0..=b.bytes.len()).speed(16.0).suffix(tr(" bytes")));
                        b.params.length = Some(n);
                    }
                });
                ui.end_row();
            });
            if b.to_end {
                b.params.length = None;
            }
            b.params.channels = b.params.channels.clamp(1, 2);
            let _ = before;
            // The wave, as the choices make it.
            let colour = ui.visuals().hyperlink_color;
            let (peaks, frames) = {
                let (p, f) = b.peaks();
                (p.to_vec(), f)
            };
            let (rect, _) = ui.allocate_exact_size(egui::vec2(COLUMNS as f32, 120.0), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
            painter.line_segment([rect.left_center(), rect.right_center()], egui::Stroke::new(1.0, theme::text_faint()));
            for (i, (lo, hi)) in peaks.iter().enumerate() {
                let x = rect.left() + i as f32 + 0.5;
                let y = |v: f32| rect.center().y - v.clamp(-1.0, 1.0) * rect.height() * 0.5;
                painter.line_segment([egui::pos2(x, y(*hi)), egui::pos2(x, y(*lo) + 1.0)], egui::Stroke::new(1.0, colour));
            }
            let seconds = frames as f64 / b.params.rate.max(1.0);
            ui.label(egui::RichText::new(tf!("{} samples, {:.2} seconds", frames, seconds)).color(theme::text_dim()));
            if !b.said.is_empty() {
                ui.label(b.said.clone());
            }
            ui.horizontal(|ui| {
                if ui.button(tr("Guess")).on_hover_text(tr("Tries the byte orders, signed and unsigned, and 8 against 16 bits, and takes the one whose wave is smoothest")).clicked() {
                    b.guess();
                }
                go = ui.add_enabled(frames > 0, egui::Button::new(if b.target == Target::Editor { tr("Open") } else { tr("Load it") })).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if go {
            raw::remember(&b.params);
            self.raw_box_finish(*b);
        } else if !cancel {
            self.raw_open = Some(b);
        }
    }

    /// Does what the box was for: a sound tab, or a sample in the song.
    pub(super) fn raw_box_finish(&mut self, b: RawBox) {
        match b.target {
            Target::Editor => {
                let tab = SoundTab::new(b.wave(), b.settings(), tr("Raw sound").to_string());
                let title = std::path::Path::new(&b.name).file_name().map_or_else(|| b.name.clone(), |n| n.to_string_lossy().into_owned());
                self.music = None;
                self.open_sound_tab(tab, title, None);
            }
            Target::Tracker(doc) => {
                let Some(at) = self.docs.iter().position(|d| d.id == doc && d.tracker.is_some()) else { return };
                let Some(t) = self.docs[at].tracker.as_mut() else { return };
                let amiga = t.editor.module.target.is_amiga();
                let wave = b.wave();
                let data: Vec<i16> = wave.mixed(0, wave.len()).iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect();
                let stem = std::path::Path::new(&b.name).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                t.said = if data.is_empty() {
                    tr("There's no sound in these bytes.").to_string()
                } else {
                    t.editor.load_sample(crate::tracker::import::slot_from_samples(data, &stem, amiga));
                    tf!("Loaded {}.", b.name)
                };
            }
        }
    }

    /// File, Open raw sound: any file, then the box.
    pub(super) fn raw_open_file(&mut self) {
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A file of raw sound")).pick_file() else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(&path) {
            Ok(bytes) => self.raw_box_open(bytes, name, Target::Editor, String::new()),
            Err(e) => self.music_note = Some(tf!("The file couldn't be read ({e}).")),
        }
    }

    /// The hex view's selection, or all of the file when nothing is selected, as raw sound.
    pub(super) fn raw_open_hex(&mut self) {
        let doc = &self.docs[self.active];
        if !doc.hex_mode {
            return;
        }
        let bytes = doc.hex.selected_or_all();
        let name = if doc.hex.has_selection() { tf!("{} (the selection)", doc.name()) } else { doc.name() };
        self.raw_box_open(bytes, name, Target::Editor, String::new());
    }
}
