//! The window's side of Save as audio and Convert to audio, the one box for both: the format, the sound's rate,
//! depth and channels (with a preset for each old machine), how it's made (resampling, dither, level, trimming,
//! fade, how long a looping song plays), and a Listen button that plays the result as it will sound. Save writes the
//! file where asked; Convert opens it as a new untitled tab. The rendering and encoding run in the background.

use super::{Dialog, Limoniter, theme};
use crate::audio_out::{self as ao, Channels, Coding, Dither, Encoded, Format, Length, PRESETS, Settings};
use crate::theme_audio::{Engine, Settings as MixSettings, lock};
use crate::theme_music::{Music, Place};
use eframe::egui::{self, Context, Key, RichText, Ui};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

enum Purpose {
    Listen,
    Save(PathBuf),
    Convert,
}

pub(super) struct AudioOutBox {
    convert: bool,
    stem: String,
    name: String,
    bytes: Arc<Vec<u8>>,
    silenced: Vec<bool>,
    chip: Option<(usize, crate::chiptune::Options)>,
    /// A song from the tracker's chip editor, in place of a file's bytes.
    song: Option<crate::chiptrack::ChipSong>,
    settings: Settings,
    /// The music rendered at 44.1 kHz stereo, and for how long it was asked to play.
    frames: Option<Arc<Vec<f32>>>,
    frames_length: Length,
    render: Option<Receiver<Result<Vec<f32>, String>>>,
    work: Option<(Purpose, Receiver<Result<Encoded, String>>)>,
    note: String,
    engine: Engine,
    playing: Option<String>,
    folder: PathBuf,
    seq: u32,
    /// Seconds of sound the last encoding made and its size, to say what a save will be.
    last: Option<(f64, usize)>,
}

impl AudioOutBox {
    fn stop(&mut self) {
        self.playing = None;
        lock(&self.engine.mixer).set_front(None);
    }

    fn start_render(&mut self, ctx: &Context) {
        let (bytes, name, silenced, chip, length, song) = (self.bytes.clone(), self.name.clone(), self.silenced.clone(), self.chip, self.settings.length, self.song.clone());
        let (send, receive) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(match song {
                // A chip song from the tracker plays once through; a time cuts it short.
                Some(song) => {
                    let mut frames = crate::chiptrack::export::render_song(&song, crate::music_export::RATE, 3600.0);
                    if let Length::Seconds(t) = length {
                        frames.truncate(((t * f64::from(crate::music_export::RATE)) as usize * 2).min(frames.len()));
                    }
                    Ok(frames)
                }
                None => crate::music_export::render_for(&bytes, &name, &silenced, chip, length),
            });
            ctx.request_repaint();
        });
        self.render = Some(receive);
        self.frames_length = length;
    }

    fn start_encode(&mut self, ctx: &Context, purpose: Purpose) {
        let Some(frames) = self.frames.clone() else { return };
        let mut settings = self.settings.clone();
        settings.fix();
        let (send, receive) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(ao::encode(&frames, crate::music_export::RATE, &settings));
            ctx.request_repaint();
        });
        self.work = Some((purpose, receive));
        self.note.clear();
    }

    /// Plays what the file sounds like.
    fn listen(&mut self, encoded: &Encoded) {
        if let Err(why) = std::fs::create_dir_all(&self.folder) {
            self.note = crate::i18n::tf!("Couldn't make a place for the sound ({why}).");
            return;
        }
        self.seq += 1;
        // The formats the player reads itself are heard as they are; the others as a plain WAV of the same sound.
        let ending = if matches!(self.settings.format, Format::Mp3 | Format::Vorbis | Format::Flac) { self.settings.format.ending() } else { "wav" };
        let file = self.folder.join(format!("listen-{}.{ending}", self.seq));
        if let Err(why) = std::fs::write(&file, &encoded.listen) {
            self.note = crate::i18n::tf!("Couldn't write the sound ({why}).");
            return;
        }
        if let Err(why) = self.engine.open() {
            self.note = why;
            return;
        }
        let name = format!("audio-out-{}", self.seq);
        let file = file.to_string_lossy().into_owned();
        let mut mixer = lock(&self.engine.mixer);
        mixer.configure(MixSettings { volume: 0.8, fade: 0.05, ducked: false, paused: false });
        let mut places = std::collections::HashMap::new();
        places.insert(name.clone(), Place { file: file.clone(), seconds: 0.0, order: 0, row: 0 });
        mixer.set_places(places);
        mixer.set_front(Some((&name, &Music { files: vec![file], shuffle: false, looping: false, repeat_one: false, volume: 100, requests: Vec::new() })));
        drop(mixer);
        self.playing = Some(name);
    }
}

fn size_text(bytes: usize) -> String {
    if bytes >= 1 << 20 { format!("{:.1} MB", bytes as f64 / f64::from(1 << 20)) } else { format!("{:.0} KB", (bytes as f64 / 1024.0).max(1.0)) }
}

impl Limoniter {
    /// Opens the box for the music in front. `chip` is the song and options of a chip tune as the player has them.
    pub(super) fn open_audio_out(&mut self, convert: bool, silenced: Vec<bool>, chip: Option<(usize, crate::chiptune::Options)>) {
        let name = self.docs[self.active].name();
        let stem = std::path::Path::new(&name).file_stem().map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned());
        let stem = stem.strip_prefix("mod.").map(str::to_string).unwrap_or(stem);
        let bytes = Arc::new(self.front_bytes());
        self.show_audio_out(convert, name, stem, bytes, silenced, chip, None);
    }

    /// Opens the box for the chip song in the tracker's editor in tab `index`.
    pub(super) fn open_audio_out_song(&mut self, index: usize) {
        let Some(song) = self.docs[index].chip.as_ref().map(|tab| tab.editor.song.clone()) else { return };
        let name = self.docs[index].name();
        let stem = std::path::Path::new(&name).file_stem().map_or_else(|| "song".to_string(), |s| s.to_string_lossy().into_owned());
        self.show_audio_out(false, name, stem, Arc::new(Vec::new()), Vec::new(), None, Some(song));
    }

    #[allow(clippy::too_many_arguments)]
    fn show_audio_out(&mut self, convert: bool, name: String, stem: String, bytes: Arc<Vec<u8>>, silenced: Vec<bool>, chip: Option<(usize, crate::chiptune::Options)>, song: Option<crate::chiptrack::ChipSong>) {
        let mut settings = ao::remembered();
        settings.fix();
        self.dialog = Dialog::AudioOut(Box::new(AudioOutBox {
            convert,
            stem,
            name,
            bytes,
            silenced,
            chip,
            song,
            frames_length: settings.length,
            settings,
            frames: None,
            render: None,
            work: None,
            note: String::new(),
            engine: Engine::default(),
            playing: None,
            folder: std::env::temp_dir().join(format!("limoniter-audio-out-{}", std::process::id())),
            seq: 0,
            last: None,
        }));
    }

    /// For pictures: the music in front made into a file of a format at once, with the usual choices, and opened.
    pub(super) fn audio_out_now(&mut self, format: &str) {
        let name = self.docs[self.active].name();
        let stem = std::path::Path::new(&name).file_stem().map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned());
        let mut settings = Settings { format: Format::from_key(format).unwrap_or(Format::Wav), ..Settings::default() };
        settings.fix();
        let made = crate::music_export::render_for(&self.front_bytes(), &name, &[], None, settings.length).and_then(|frames| ao::encode(&frames, crate::music_export::RATE, &settings));
        if let Ok(encoded) = made {
            self.open_bytes_as_new(&format!("{stem}.{}", settings.ending()), encoded.bytes);
        }
    }

    pub(super) fn audio_out_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::AudioOut(state) = &mut self.dialog else {
            return false;
        };
        let state: &mut AudioOutBox = state;
        // The rendering of the music.
        if let Some(receive) = &state.render {
            match receive.try_recv() {
                Ok(Ok(frames)) => {
                    state.frames = Some(Arc::new(frames));
                    state.render = None;
                }
                Ok(Err(why)) => {
                    state.note = why;
                    state.render = None;
                    state.frames = Some(Arc::new(Vec::new()));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => state.render = None,
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        // Asked to play for a different length: render again.
        if state.render.is_none() && (state.frames.is_none() || state.frames_length != state.settings.length) && state.work.is_none() {
            if state.frames.as_ref().is_some_and(|f| f.is_empty()) && state.frames_length == state.settings.length {
                // Nothing to render: the note says why.
            } else {
                state.frames = None;
                state.start_render(ctx);
            }
        }
        let mut finished: Option<(Purpose, Result<Encoded, String>)> = None;
        if let Some((_, receive)) = &state.work {
            match receive.try_recv() {
                Ok(done) => {
                    if let Some((purpose, _)) = state.work.take() {
                        finished = Some((purpose, done));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => state.work = None,
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        let mut open_tab: Option<(String, Vec<u8>)> = None;
        if let Some((purpose, done)) = finished {
            match done {
                Err(why) => state.note = why,
                Ok(encoded) => {
                    state.last = Some((encoded.seconds, encoded.bytes.len()));
                    match purpose {
                        Purpose::Listen => state.listen(&encoded),
                        Purpose::Save(path) => {
                            state.note = match std::fs::write(&path, &encoded.bytes) {
                                Ok(()) => crate::i18n::tf!("Saved {} ({}, {}).", path.display(), size_text(encoded.bytes.len()), crate::sound::clock(encoded.seconds)),
                                Err(e) => crate::i18n::tf!("Couldn't save {}: {e}", path.display()),
                            };
                        }
                        Purpose::Convert => open_tab = Some((format!("{}.{}", state.stem, state.settings.ending()), encoded.bytes)),
                    }
                }
            }
        }
        if state.playing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            let name = state.playing.clone().unwrap_or_default();
            if !lock(&state.engine.mixer).is_playing(&name) {
                state.stop();
            }
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut listen, mut save, mut convert, mut stop) = (false, false, false, false);
        let title = if state.convert { crate::i18n::tr("Convert to audio") } else { crate::i18n::tr("Save as audio") };
        crate::fit::Dialog::new(title).collapsible(false).resizable(true).default_width(640.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => body(ui, state),
            crate::fit::Part::Buttons => {
                let busy = state.render.is_some() || state.work.is_some();
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let what = if state.render.is_some() { crate::i18n::tr("Playing the music through\u{2026}") } else { crate::i18n::tr("Making the sound\u{2026}") };
                        ui.label(RichText::new(what).color(theme::text_faint()));
                    });
                }
                if !state.note.is_empty() {
                    ui.label(RichText::new(&state.note).color(theme::text_dim()));
                }
                ui.horizontal(|ui| {
                    let ready = state.frames.as_ref().is_some_and(|f| !f.is_empty()) && !busy;
                    if state.playing.is_some() {
                        stop |= ui.button(crate::i18n::tr("\u{25A0} Stop")).clicked();
                    } else {
                        listen |= ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("\u{25B6} Listen"))).on_hover_text(crate::i18n::tr("Play it as it will sound in the file, with its rate and bits reduced")).clicked();
                    }
                    save |= ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Save as audio\u{2026}"))).on_hover_text(crate::i18n::tr("Write the sound to a file")).clicked();
                    convert |= ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Convert to audio"))).on_hover_text(crate::i18n::tr("Open the sound as a new tab, to look at, listen to and save later")).clicked();
                    close |= ui.button(crate::i18n::tr("Close")).clicked();
                });
            }
        });
        if stop {
            state.stop();
        }
        if listen {
            state.stop();
            state.start_encode(ctx, Purpose::Listen);
        }
        if save {
            let mut s = state.settings.clone();
            s.fix();
            let ending = s.ending();
            if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save as audio")).set_file_name(format!("{}.{ending}", state.stem)).add_filter(crate::i18n::tr(s.format.label()), &[ending]).save_file() {
                state.start_encode(ctx, Purpose::Save(path));
            }
        }
        if convert {
            state.start_encode(ctx, Purpose::Convert);
        }
        if let Some((name, bytes)) = open_tab {
            if let Dialog::AudioOut(state) = &mut self.dialog {
                ao::remember(&state.settings);
                state.stop();
                let _ = std::fs::remove_dir_all(&state.folder);
            }
            self.dialog = Dialog::None;
            self.open_bytes_as_new(&name, bytes);
            return true;
        }
        if close {
            if let Dialog::AudioOut(state) = &mut self.dialog {
                ao::remember(&state.settings);
                state.stop();
                let _ = std::fs::remove_dir_all(&state.folder);
            }
            self.dialog = Dialog::None;
            self.pending_focus = true;
        }
        true
    }
}

fn bits_label(format: Format, bits: u8) -> String {
    match bits {
        4 => crate::i18n::tr("4-bit").into(),
        8 => crate::i18n::tr("8-bit").into(),
        16 => crate::i18n::tr("16-bit").into(),
        24 => crate::i18n::tr("24-bit").into(),
        _ if format == Format::Raw => crate::i18n::tr("32-bit").into(),
        _ => crate::i18n::tr("32-bit float").into(),
    }
}

fn body(ui: &mut Ui, state: &mut AudioOutBox) {
    ui.set_min_width(600.0);
    let before = state.settings.clone();
    let s = &mut state.settings;
    egui::Grid::new("audio-out-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Machine"));
        let mut preset = s.preset;
        egui::ComboBox::from_id_salt("ao-preset").width(360.0).selected_text(crate::i18n::tr(PRESETS[preset].name)).show_ui(ui, |ui| {
            for (i, p) in PRESETS.iter().enumerate() {
                ui.selectable_value(&mut preset, i, crate::i18n::tr(p.name));
            }
        });
        if preset != s.preset {
            s.apply_preset(preset);
        }
        ui.end_row();

        ui.label(crate::i18n::tr("Format"));
        ui.horizontal(|ui| {
            let mut format = s.format;
            egui::ComboBox::from_id_salt("ao-format").width(240.0).selected_text(crate::i18n::tr(format.label())).show_ui(ui, |ui| {
                for f in Format::ALL {
                    ui.selectable_value(&mut format, f, crate::i18n::tr(f.label()));
                }
            });
            if format != s.format {
                s.format = format;
                s.preset = ao::CUSTOM;
            }
            match s.format {
                Format::Mp3 => {
                    let rates = ao::mp3_bitrates(s.rate);
                    egui::ComboBox::from_id_salt("ao-kbps").selected_text(format!("{} kbit/s", s.mp3_kbps)).show_ui(ui, |ui| {
                        for &b in rates {
                            ui.selectable_value(&mut s.mp3_kbps, b, format!("{b} kbit/s"));
                        }
                    });
                }
                Format::Vorbis => {
                    ui.label(crate::i18n::tr("Quality"));
                    ui.add(egui::Slider::new(&mut s.vorbis_quality, 0.0..=10.0).step_by(0.5)).on_hover_text(crate::i18n::tr("0 is smallest, 10 is best; 5 is a good middle"));
                }
                _ => {}
            }
        });
        ui.end_row();

        ui.label(crate::i18n::tr("Rate"));
        ui.horizontal(|ui| {
            let mut rate = s.rate;
            ui.add(egui::DragValue::new(&mut rate).range(1000.0..=192_000.0).speed(50.0).suffix(" Hz"));
            for r in [8000.0, 11_025.0, 22_050.0, 44_100.0, 48_000.0] {
                if ui.small_button(format!("{}", r as u32)).clicked() {
                    rate = r;
                }
            }
            if (rate - s.rate).abs() > f64::EPSILON {
                s.rate = rate;
                s.preset = ao::CUSTOM;
            }
            if s.format.lossy() || (s.file_rate() - s.rate).abs() > 0.5 && s.format != Format::Aiff {
                ui.label(RichText::new(crate::i18n::tf!("kept as {} Hz", s.file_rate().round() as u32)).color(theme::text_dim()));
            }
        });
        ui.end_row();

        if !s.format.lossy() {
            ui.label(crate::i18n::tr("Bits"));
            ui.horizontal(|ui| {
                let mut bits = s.bits;
                for &b in s.format.depths() {
                    ui.selectable_value(&mut bits, b, bits_label(s.format, b));
                }
                if bits != s.bits {
                    s.bits = bits;
                    s.preset = ao::CUSTOM;
                }
                if s.format.companded() {
                    let mut coding = s.coding;
                    ui.separator();
                    ui.selectable_value(&mut coding, Coding::Pcm, crate::i18n::tr("Linear"));
                    ui.selectable_value(&mut coding, Coding::MuLaw, "\u{3BC}-law");
                    ui.selectable_value(&mut coding, Coding::ALaw, "A-law");
                    if coding != s.coding {
                        s.coding = coding;
                        s.preset = ao::CUSTOM;
                    }
                }
            });
            ui.end_row();
        }

        ui.label(crate::i18n::tr("Channels"));
        ui.horizontal(|ui| {
            let mut channels = s.channels;
            egui::ComboBox::from_id_salt("ao-channels").width(240.0).selected_text(crate::i18n::tr(channels.label())).show_ui(ui, |ui| {
                for c in Channels::ALL {
                    ui.selectable_value(&mut channels, c, crate::i18n::tr(c.label()));
                }
            });
            if channels != s.channels {
                s.channels = channels;
                s.preset = ao::CUSTOM;
            }
            if s.format == Format::Svx {
                ui.label(RichText::new(crate::i18n::tr("8SVX holds one channel")).color(theme::text_dim()));
            }
        });
        ui.end_row();

        match s.format {
            Format::Svx => {
                ui.label(crate::i18n::tr("8SVX"));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.svx_packed, crate::i18n::tr("Fibonacci-delta packing")).on_hover_text(crate::i18n::tr("Half the size, with some noise: the packing the Amiga's own tools offer"));
                    ui.checkbox(&mut s.svx_loop, crate::i18n::tr("Loop it")).on_hover_text(crate::i18n::tr("Repeat the whole sound instead of playing it once"));
                });
                ui.end_row();
            }
            Format::Raw => {
                ui.label(crate::i18n::tr("Samples"));
                super::sound_edit_screen::raw_samples_row(ui, s);
                ui.end_row();
            }
            _ => {}
        }

        ui.label(crate::i18n::tr("Dither"));
        ui.horizontal(|ui| {
            let mut dither = s.dither;
            ui.add_enabled_ui(!s.format.lossy() && s.bits < 32, |ui| {
                egui::ComboBox::from_id_salt("ao-dither").selected_text(crate::i18n::tr(dither.label())).show_ui(ui, |ui| {
                    for d in Dither::ALL {
                        ui.selectable_value(&mut dither, d, crate::i18n::tr(d.label()));
                    }
                });
            });
            s.dither = dither;
            ui.label(RichText::new(crate::i18n::tr("hides the steps when bits are taken away")).color(theme::text_dim()));
        });
        ui.end_row();

        ui.label(crate::i18n::tr("Level"));
        ui.horizontal(|ui| {
            let mut on = s.normalise.is_some();
            ui.checkbox(&mut on, crate::i18n::tr("Normalise to a peak of"));
            let mut level = s.normalise.unwrap_or(-1.0);
            ui.add_enabled(on, egui::DragValue::new(&mut level).range(-30.0..=0.0).speed(0.1).suffix(" dB"));
            s.normalise = on.then_some(level);
        });
        ui.end_row();

        ui.label(crate::i18n::tr("Ends"));
        ui.horizontal(|ui| {
            ui.checkbox(&mut s.trim, crate::i18n::tr("Trim the silence"));
            ui.label(crate::i18n::tr("Fade out over"));
            ui.add(egui::DragValue::new(&mut s.fade).range(0.0..=60.0).speed(0.1).suffix(" s"));
        });
        ui.end_row();

        ui.label(crate::i18n::tr("Plays for"));
        ui.horizontal(|ui| {
            let mut kind = match s.length {
                Length::Once => 0,
                Length::Loops(_) => 1,
                Length::Seconds(_) => 2,
            };
            let was = kind;
            ui.selectable_value(&mut kind, 0, crate::i18n::tr("Once through"));
            ui.selectable_value(&mut kind, 1, crate::i18n::tr("Loops"));
            ui.selectable_value(&mut kind, 2, crate::i18n::tr("Seconds"));
            if kind != was {
                s.length = match kind {
                    0 => Length::Once,
                    1 => Length::Loops(2),
                    _ => Length::Seconds(120.0),
                };
            }
            match &mut s.length {
                Length::Loops(n) => {
                    ui.add(egui::DragValue::new(n).range(1..=32));
                    ui.label(crate::i18n::tr("times, for a module that loops"));
                }
                Length::Seconds(t) => {
                    ui.add(egui::DragValue::new(t).range(1.0..=3600.0).speed(1.0).suffix(" s"));
                }
                Length::Once => {}
            }
        });
        ui.end_row();
    });
    if state.settings != before {
        state.settings.fix();
        state.note.clear();
    }
    // What it will be.
    let s = &state.settings;
    let seconds = state.frames.as_ref().map_or(0.0, |f| f.len() as f64 / 2.0 / f64::from(crate::music_export::RATE));
    if seconds > 0.0 {
        let channels = s.channels.count() as f64;
        let size = match s.format {
            Format::Mp3 => Some(f64::from(s.mp3_kbps) * 1000.0 / 8.0 * seconds),
            Format::Flac | Format::Vorbis => None,
            _ => {
                let width = if s.coding != Coding::Pcm || s.bits == 4 { 1.0 } else { f64::from(s.bits) / 8.0 };
                let width = if s.format == Format::Svx && s.svx_packed { 0.5 } else { width };
                Some(s.file_rate() * channels * width * seconds)
            }
        };
        let text = match size {
            Some(bytes) => crate::i18n::tf!("About {} for {}", size_text(bytes as usize), crate::sound::clock(seconds)),
            None => crate::i18n::tf!("{} of music; the size is known once it's made", crate::sound::clock(seconds)),
        };
        ui.add_space(4.0);
        ui.label(RichText::new(text).color(theme::text_dim()));
    }
    if let Some((secs, bytes)) = state.last {
        ui.label(RichText::new(crate::i18n::tf!("Made last: {} for {}", size_text(bytes), crate::sound::clock(secs))).color(theme::text_faint()));
    }
}
