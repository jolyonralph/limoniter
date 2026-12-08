//! The sound editor as a tab: opening sounds (a file of any kind, a new one, a recording, a clip of a longer
//! track), its commands and keys (the keys only while it has the focus), playing with a moving line, saving in every
//! format Limoniter writes, the Convert sound files box, and the way in and out of the tracker (a sample edited
//! here and put back in the song as one undo step, a clip sent to the song as a new sample).
//! What it looks like is `sound_edit_screen`; what editing does is `sound_edit`.

use super::sound_edit_screen::{Link, SoundTab, settings_form};
use super::*;
use crate::audio_out::{self as ao, Settings};
use crate::i18n::{tf, tr};
use crate::sound_edit::{self as se, Clip, LoopKind, Meta, Sound, Wave};
use crate::sound_play::{Playback, Player};
use crate::tracker::doc::Slot;
use std::path::Path;

/// Everything the editor's menus, buttons and keys ask for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoundCmd {
    New,
    NewFromRecording,
    OpenThis,
    /// A file with no header opened as raw sound, through the box that says how it is laid out.
    OpenRaw,
    /// The hex view's selection (or all of its file) opened as raw sound.
    OpenRawHex,
    Save,
    SaveAs,
    SaveSelection,
    ConvertFiles,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    MixPaste,
    /// Mix paste, with the level (as the bits of an f32) the box chose.
    MixPasteNow(u32),
    Delete,
    Crop,
    SelectAll,
    SelectNone,
    InsertSilence,
    Gain,
    Normalise,
    FadeIn,
    FadeOut,
    FadeInOut,
    Reverse,
    Invert,
    RemoveDc,
    Smooth,
    Resample,
    Depth,
    ToMono,
    LeftOnly,
    RightOnly,
    MonoToStereo,
    SwapChannels,
    Restore8,
    Pitch,
    Autotune,
    Length,
    Play,
    PlaySelection,
    PlayLoop,
    PlayToggle,
    Stop,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    ZoomSelection,
    Snap,
    ToolSelect,
    ToolPencil,
    ToolLine,
    NewFromSelection,
    SendToTracker,
    Record,
    TrackerEdit,
    TrackerNewEmpty,
    TrackerNewFile,
    TrackerNewRecord,
    PutBack,
    /// The sample library's window.
    Library,
    /// The selection (or all of the sound) saved into the sample library.
    LibrarySave,
    /// An instrument from the library opened in the editor.
    LibraryOpen,
    /// The edited instrument put back where it came from in the library.
    LibraryPutBack,
    /// An instrument from the library put into the song's chosen sample slot.
    TrackerFromLibrary,
    /// The song's chosen sample added to the library.
    TrackerToLibrary,
    /// All the song's samples added to the library, in a folder named after the song.
    TrackerAllToLibrary,
    Tags,
}

impl SoundCmd {
    /// What it's called in menus and the command finder (English; shown through `tr`).
    pub const fn label(self) -> &'static str {
        match self {
            SoundCmd::New => "New sound\u{2026}",
            SoundCmd::NewFromRecording => "Record a new sound\u{2026}",
            SoundCmd::OpenThis => "Open in the sound editor",
            SoundCmd::OpenRaw => "Open raw sound\u{2026}",
            SoundCmd::OpenRawHex => "Open the selection as a raw sound\u{2026}",
            SoundCmd::Save => "Save the sound",
            SoundCmd::SaveAs => "Save the sound as\u{2026}",
            SoundCmd::SaveSelection => "Save the selection as\u{2026}",
            SoundCmd::ConvertFiles => "Convert sound files\u{2026}",
            SoundCmd::Undo => "Undo",
            SoundCmd::Redo => "Redo",
            SoundCmd::Cut => "Cut",
            SoundCmd::Copy => "Copy",
            SoundCmd::Paste => "Paste",
            SoundCmd::MixPaste => "Mix paste\u{2026}",
            SoundCmd::MixPasteNow(_) => "Mix paste",
            SoundCmd::Delete => "Delete",
            SoundCmd::Crop => "Crop to the selection",
            SoundCmd::SelectAll => "Select all",
            SoundCmd::SelectNone => "Select nothing",
            SoundCmd::InsertSilence => "Insert silence\u{2026}",
            SoundCmd::Gain => "Gain\u{2026}",
            SoundCmd::Normalise => "Normalise\u{2026}",
            SoundCmd::FadeIn => "Fade in\u{2026}",
            SoundCmd::FadeOut => "Fade out\u{2026}",
            SoundCmd::FadeInOut => "Fade in and out\u{2026}",
            SoundCmd::Reverse => "Reverse",
            SoundCmd::Invert => "Invert",
            SoundCmd::RemoveDc => "Remove DC offset",
            SoundCmd::Smooth => "Smooth the selection",
            SoundCmd::Resample => "Resample\u{2026}",
            SoundCmd::Depth => "Change the depth\u{2026}",
            SoundCmd::ToMono => "Mix to mono",
            SoundCmd::LeftOnly => "Keep the left channel only",
            SoundCmd::RightOnly => "Keep the right channel only",
            SoundCmd::MonoToStereo => "Mono to stereo",
            SoundCmd::SwapChannels => "Swap left and right",
            SoundCmd::Restore8 => "Restore 8-bit to 16-bit\u{2026}",
            SoundCmd::Pitch => "Find and change the pitch\u{2026}",
            SoundCmd::Autotune => "Correct to a key\u{2026}",
            SoundCmd::Length => "Change the length, keeping the pitch\u{2026}",
            SoundCmd::Play => "Play all",
            SoundCmd::PlaySelection => "Play the selection",
            SoundCmd::PlayLoop => "Play in a loop",
            SoundCmd::PlayToggle => "Play or stop",
            SoundCmd::Stop => "Stop",
            SoundCmd::ZoomIn => "Zoom in",
            SoundCmd::ZoomOut => "Zoom out",
            SoundCmd::ZoomFit => "Zoom to the whole sound",
            SoundCmd::ZoomSelection => "Zoom to the selection",
            SoundCmd::Snap => "Snap to zero crossings",
            SoundCmd::ToolSelect => "Select tool",
            SoundCmd::ToolPencil => "Pencil tool",
            SoundCmd::ToolLine => "Line tool",
            SoundCmd::NewFromSelection => "New sound from the selection",
            SoundCmd::SendToTracker => "Send to the tracker as a sample\u{2026}",
            SoundCmd::Record => "Record\u{2026}",
            SoundCmd::TrackerEdit => "Edit the sample in the sound editor",
            SoundCmd::TrackerNewEmpty => "New sample: empty, of a length\u{2026}",
            SoundCmd::TrackerNewFile => "New sample from a sound file\u{2026}",
            SoundCmd::TrackerNewRecord => "New sample from a recording\u{2026}",
            SoundCmd::PutBack => "Put back into the song",
            SoundCmd::Library => "Sample library\u{2026}",
            SoundCmd::LibrarySave => "Save the selection to the sample library\u{2026}",
            SoundCmd::LibraryOpen => "Open from the sample library\u{2026}",
            SoundCmd::LibraryPutBack => "Put back into the sample library",
            SoundCmd::TrackerFromLibrary => "From the sample library\u{2026}",
            SoundCmd::TrackerToLibrary => "Add this sample to the sample library\u{2026}",
            SoundCmd::TrackerAllToLibrary => "Add all of this song's samples to the sample library",
            SoundCmd::Tags => "Tags\u{2026}",
        }
    }

    /// The key it's on while the editor has the focus, for the menus.
    pub const fn key(self) -> &'static str {
        match self {
            SoundCmd::Save => "Ctrl+S",
            SoundCmd::SaveAs => "Ctrl+Shift+S",
            SoundCmd::Undo => "Ctrl+Z",
            SoundCmd::Redo => "Ctrl+Y",
            SoundCmd::Cut => "Ctrl+X",
            SoundCmd::Copy => "Ctrl+C",
            SoundCmd::Paste => "Ctrl+V",
            SoundCmd::MixPaste => "Ctrl+Alt+V",
            SoundCmd::Delete => "Delete",
            SoundCmd::SelectAll => "Ctrl+A",
            SoundCmd::PlayToggle => "Space",
            SoundCmd::PlayLoop => "Shift+Space",
            SoundCmd::Stop => "Esc",
            SoundCmd::ZoomIn => "Ctrl+=",
            SoundCmd::ZoomOut => "Ctrl+-",
            _ => "",
        }
    }

    pub fn works_without_file(self) -> bool {
        matches!(self, SoundCmd::New | SoundCmd::NewFromRecording | SoundCmd::OpenRaw | SoundCmd::ConvertFiles | SoundCmd::Library | SoundCmd::LibraryOpen)
    }

    /// Whether it's about a song's sample, so wants the tracker in front.
    fn is_tracker(self) -> bool {
        matches!(self, SoundCmd::TrackerEdit | SoundCmd::TrackerNewEmpty | SoundCmd::TrackerNewFile | SoundCmd::TrackerNewRecord | SoundCmd::TrackerFromLibrary | SoundCmd::TrackerToLibrary | SoundCmd::TrackerAllToLibrary)
    }
}

/// The New sound box.
pub struct NewBox {
    rate: f64,
    stereo: bool,
    seconds: f64,
}

/// Where Send to the tracker puts a clip.
pub struct SendBox {
    sound: u64,
    song: Option<u64>,
    new_slot: bool,
}

impl SendBox {
    #[cfg(test)]
    pub fn new(sound: u64, song: Option<u64>, new_slot: bool) -> SendBox {
        SendBox { sound, song, new_slot }
    }
}

/// The Convert sound files box.
pub struct ConvertFiles {
    files: Vec<PathBuf>,
    settings: Settings,
    out_dir: Option<PathBuf>,
    log: Vec<String>,
    work: Option<std::sync::mpsc::Receiver<Option<String>>>,
}

/// The rate a song's format plays a sample at its middle note: ProTracker's C-2 and FastTracker's C-4.
pub fn tracker_rate(amiga: bool) -> f64 {
    if amiga { 8287.0 } else { 8363.0 }
}

/// A sample's sound as a wave at the song's rate, with its loop and tuning.
pub fn wave_of_slot(slot: &Slot, amiga: bool) -> (Wave, Meta) {
    let chan: Vec<f32> = slot.data.iter().map(|&v| f32::from(v) / 32768.0).collect();
    let kind = if !slot.loops(amiga) {
        LoopKind::Off
    } else if !amiga && slot.kind & 3 == 2 {
        LoopKind::PingPong
    } else {
        LoopKind::Forward
    };
    let (sus_kind, sus_start, sus_end) = match slot.sustain {
        Some((a, b, back)) if !amiga && b > a => (if back { LoopKind::PingPong } else { LoopKind::Forward }, a, b),
        _ => (LoopKind::Off, 0, 0),
    };
    let meta = Meta { kind, loop_start: slot.loop_start, loop_end: slot.loop_start + slot.loop_len, sus_kind, sus_start, sus_end, relative: slot.relative, finetune: slot.finetune };
    (Wave { rate: tracker_rate(amiga), chans: vec![chan] }, meta)
}

/// The sample slot a wave makes, as the song's format holds it: mono, 16-bit (8-bit and even on the Amiga).
/// `base` brings the slot's name, volume and the rest.
pub fn slot_of_wave(wave: &Wave, meta: &Meta, base: Option<&Slot>, amiga: bool) -> Slot {
    let mut slot = base.cloned().unwrap_or_else(|| Slot { volume: 64, pan: 128, ..Slot::empty() });
    let mut data: Vec<i16> = wave.mixed(0, wave.len()).iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect();
    if amiga {
        data.truncate(131_070);
        for v in &mut data {
            *v = (*v >> 8) << 8;
        }
        if data.len() % 2 == 1 {
            data.pop();
        }
        slot.wide = false;
        slot.kind = 0;
    } else {
        slot.wide = true;
        slot.kind = 16;
    }
    slot.data = data;
    let n = slot.data.len();
    let (start, end) = (meta.loop_start.min(n), meta.loop_end.min(n));
    if meta.kind == LoopKind::Off || end <= start {
        slot.set_loop(amiga, 0, 0);
    } else {
        slot.set_loop(amiga, start, end - start);
        if !amiga && slot.loops(false) {
            slot.kind = (slot.kind & !3) | if meta.kind == LoopKind::PingPong { 2 } else { 1 };
        }
    }
    slot.sustain = (!amiga && meta.sus_kind != LoopKind::Off && meta.sus_end.min(n) > meta.sus_start.min(n)).then(|| (meta.sus_start.min(n), meta.sus_end.min(n), meta.sus_kind == LoopKind::PingPong));
    if amiga {
        slot.finetune = meta.finetune.clamp(-8, 7);
        slot.relative = 0;
    } else {
        slot.finetune = meta.finetune;
        slot.relative = meta.relative;
    }
    slot
}

impl Limoniter {
    pub(super) fn sound_front(&self) -> bool {
        self.docs.get(self.active).is_some_and(|d| d.sound.is_some())
    }

    pub(super) fn sound_tab(&mut self) -> Option<&mut SoundTab> {
        self.docs.get_mut(self.active).and_then(|d| d.sound.as_deref_mut())
    }

    /// Whether a command can be done now.
    pub(super) fn sound_can(&self, cmd: SoundCmd) -> bool {
        let doc = &self.docs[self.active];
        if cmd.works_without_file() {
            return true;
        }
        if cmd.is_tracker() {
            return doc.tracker.is_some();
        }
        if cmd == SoundCmd::OpenThis {
            return doc.sound.is_none() && doc.path.as_deref().and_then(|p| p.extension()).is_some_and(|e| {
                let e = e.to_string_lossy().to_ascii_lowercase();
                crate::sound::ENDINGS.contains(&e.as_str()) || crate::raw_sound::SOUND_ENDINGS.contains(&e.as_str())
            });
        }
        if cmd == SoundCmd::OpenRawHex {
            return doc.hex_mode;
        }
        let Some(tab) = &doc.sound else { return false };
        match cmd {
            SoundCmd::Undo => tab.sound.can_undo(),
            SoundCmd::Redo => tab.sound.can_redo(),
            SoundCmd::Cut | SoundCmd::Copy | SoundCmd::Delete | SoundCmd::Crop | SoundCmd::SaveSelection | SoundCmd::NewFromSelection | SoundCmd::ZoomSelection | SoundCmd::SelectNone => tab.sel.is_some(),
            SoundCmd::Paste | SoundCmd::MixPaste => self.sound_clip.is_some(),
            SoundCmd::PutBack => tab.link.is_some(),
            SoundCmd::LibraryPutBack => tab.lib_link.is_some(),
            SoundCmd::SendToTracker => tab.link.is_none(),
            _ => true,
        }
    }

    pub(super) fn sound_command(&mut self, cmd: SoundCmd) {
        match cmd {
            SoundCmd::New => self.sound_new = Some(NewBox { rate: 44_100.0, stereo: false, seconds: 1.0 }),
            SoundCmd::NewFromRecording => {
                let mut tab = SoundTab::new(Wave::new(44_100.0, 1, 0), Settings::default(), tr("New sound").to_string());
                tab.open_record();
                self.open_sound_tab(tab, self.next_sound_title(), None);
            }
            SoundCmd::OpenThis => self.sound_open_front(),
            SoundCmd::OpenRaw => self.raw_open_file(),
            SoundCmd::OpenRawHex => self.raw_open_hex(),
            SoundCmd::ConvertFiles => {
                self.sound_convert = Some(Box::new(ConvertFiles { files: Vec::new(), settings: ao::remembered(), out_dir: None, log: Vec::new(), work: None }));
            }
            SoundCmd::TrackerEdit | SoundCmd::TrackerNewEmpty | SoundCmd::TrackerNewFile | SoundCmd::TrackerNewRecord => {
                let at = self.active;
                self.tracker_to_sound(at, cmd);
            }
            SoundCmd::Library | SoundCmd::LibraryOpen | SoundCmd::TrackerFromLibrary | SoundCmd::TrackerToLibrary | SoundCmd::TrackerAllToLibrary => self.library_command(cmd),
            other => {
                let at = self.active;
                if self.docs[at].sound.is_some() {
                    self.sound_exec(at, other);
                }
            }
        }
    }

    fn next_sound_title(&self) -> String {
        let n = self.docs.iter().filter(|d| d.sound.is_some() && d.path.is_none() && d.sound.as_ref().is_some_and(|s| s.link.is_none())).count() + 1;
        tf!("Sound {n}.wav")
    }

    /// Opens a sound in a tab of its own.
    pub(super) fn open_sound_tab(&mut self, tab: SoundTab, title: String, path: Option<PathBuf>) {
        if self.no_file() {
            self.docs.clear();
        }
        let mut doc = Document::new(title);
        doc.text.read_only = true;
        doc.disk_stamp = path.as_deref().and_then(super::file_stamp);
        doc.path = path;
        doc.sound = Some(Box::new(tab));
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    /// The file in front (shown in the preview) opened in the sound editor.
    fn sound_open_front(&mut self) {
        let bytes = self.front_bytes();
        let (name, path) = (self.docs[self.active].name(), self.docs[self.active].path.clone());
        self.sound_open_bytes(&bytes, &name, path);
    }

    pub(super) fn sound_open_bytes(&mut self, bytes: &[u8], name: &str, path: Option<PathBuf>) {
        // A file that is only samples says nothing about itself, so the box asks how they are laid out.
        if crate::raw_sound::is_raw_name(name) {
            self.raw_box_open(bytes.to_vec(), name.to_string(), super::raw_sound_host::Target::Editor, String::new());
            return;
        }
        match se::load(bytes, name) {
            Ok(loaded) => {
                // The player's sound stops, so the editor's is the one heard.
                self.music = None;
                let mut tab = SoundTab::new(loaded.wave, loaded.settings, loaded.format_name);
                tab.source_tags = crate::sound::info(bytes, name).map(|i| i.tags).unwrap_or_default();
                if let Ok(tags) = crate::sound_tags::read(bytes) {
                    tab.set_tags(tags);
                }
                self.open_sound_tab(tab, name.to_string(), path);
            }
            Err(why) if !bytes.is_empty() => {
                let said = tf!("It couldn't be read as a sound file ({why}), so here it is as raw sound.");
                self.raw_box_open(bytes.to_vec(), name.to_string(), super::raw_sound_host::Target::Editor, said);
            }
            Err(why) => self.music_note = Some(why),
        }
    }

    /// The editor's menus, which are the whole bar while a sound tab is in front. Gives the first menu's id.
    pub(super) fn sound_menus(&mut self, ui: &mut Ui, chosen: &mut Option<Command>, picks: &mut Vec<menus::Pick>) -> egui::Id {
        let mut first = None;
        let tables: [(&str, &[menus::Entry]); 9] = [("File", menus::SOUND_FILE), ("Edit", menus::SOUND_EDIT), ("Effects", menus::SOUND_EFFECTS), ("Convert", menus::SOUND_CONVERT), ("Pitch", menus::SOUND_PITCH), ("Play", menus::SOUND_PLAY), ("View", menus::SOUND_VIEW), ("Window", menus::WINDOW), ("Help", menus::PAINT_HELP)];
        for (title, entries) in tables {
            self.bar_drawn.push(title);
            let menu = crate::fit::menu_button(ui, tr(title), |ui| {
                ui.set_min_width(menus::MENU_WIDTH);
                self.draw_entries(ui, entries, false, chosen, picks);
            });
            first.get_or_insert(menu.response.id);
        }
        first.unwrap_or_else(|| ui.scope_id())
    }

    /// Steps for a picture of the editor.
    pub(super) fn sound_screenshot_step(&mut self, name: &str, value: &str) {
        match name {
            "sound" => {
                let path = PathBuf::from(value);
                let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if let Ok(bytes) = std::fs::read(&path) {
                    self.sound_open_bytes(&bytes, &file, Some(path));
                }
            }
            "raw-guess" => {
                if let Some(b) = self.raw_open.as_mut() {
                    b.guess();
                }
            }
            "sound-sel" => {
                if let Some(tab) = self.sound_tab()
                    && let Some((a, b)) = value.split_once('-')
                {
                    let rate = tab.sound.wave.rate;
                    tab.select((a.parse::<f64>().unwrap_or(0.0) * rate) as usize, (b.parse::<f64>().unwrap_or(0.0) * rate) as usize);
                }
            }
            "sound-zoom" => {
                if let Some(tab) = self.sound_tab() {
                    // Seconds from the start and seconds across, as "from+width".
                    if let Some((from, width)) = value.split_once('+') {
                        let rate = tab.sound.wave.rate;
                        tab.view_start = from.parse::<f64>().unwrap_or(0.0) * rate;
                        tab.spp = (width.parse::<f64>().unwrap_or(1.0) * rate / 1200.0).max(1.0 / 32.0);
                        tab.zoom_by(1.0, tab.view_start);
                    }
                }
            }
            "sound-box" => {
                if let Some(tab) = self.sound_tab() {
                    let mut clip = None;
                    let cmd = match value {
                        "pitch" => SoundCmd::Pitch,
                        "autotune" => SoundCmd::Autotune,
                        "save" => SoundCmd::SaveAs,
                        "record" => SoundCmd::Record,
                        "resample" => SoundCmd::Resample,
                        "fade-in" | "fade-custom" => SoundCmd::FadeIn,
                        "fade-out" => SoundCmd::FadeOut,
                        "fade-inout" => SoundCmd::FadeInOut,
                        _ => SoundCmd::Gain,
                    };
                    tab.run(cmd, &mut clip);
                    if value == "fade-custom"
                        && let Some(super::sound_edit_screen::Dlg::Fade(f)) = &mut tab.dialog
                    {
                        f.envelope = crate::sound_edit::Envelope::Custom(vec![(0.0, 0.0), (0.25, 0.8), (0.55, 0.75), (1.0, 1.0)]);
                        f.quiet = 0.2;
                    }
                }
            }
            _ => {
                // A module opened in the tracker, its first sample opened in the editor.
                self.tracker_screenshot_step(Path::new(value), 0);
                let at = self.active;
                self.tracker_to_sound(at, SoundCmd::TrackerEdit);
            }
        }
    }

    // ---------- The tab ----------

    pub(super) fn sound_view(&mut self, ui: &mut Ui, input_on: bool) {
        let index = self.active;
        // The sound is playing in another player (LimAmp, the preview): this shows and works that one playback.
        let follow = self.sound_follow(index);
        let Some(mut tab) = self.docs[index].sound.take() else { return };
        let blocked = !matches!(self.dialog, Dialog::None);
        tab.follow = follow;
        tab.draw(ui, input_on && !blocked);
        let wanted = tab.seek_wanted.take();
        let cmds = std::mem::take(&mut tab.cmds);
        let writes = std::mem::take(&mut tab.writes);
        let tag_acts = std::mem::take(&mut tab.tag_acts);
        let owner = (self.docs[index].id, self.docs[index].name());
        self.docs[index].sound = Some(tab);
        for act in tag_acts {
            let picture = match act {
                crate::sound_tags_ui::Act::EditInPaint(i) => self.docs[index].sound.as_ref().and_then(|t| t.tags.pictures.get(i)).map(|p| (Some(i), p.bytes.to_vec(), p.is_jpeg())),
                crate::sound_tags_ui::Act::NewInPaint(size) => crate::sound_tags_ui::blank_square(size).ok().map(|b| (None, b, false)),
                _ => None,
            };
            if let Some((picture, bytes, jpeg)) = picture {
                self.tags_open_in_paint(owner.0, picture, bytes, jpeg, &owner.1);
            }
        }
        if let Some(frame) = wanted
            && let Some(p) = self.link_for_doc(index, crate::play_link::Who::SoundEditor)
        {
            let rate = self.docs[index].sound.as_ref().map_or(1.0, |t| t.sound.wave.rate.max(1.0));
            self.link_do(&p, crate::play_link::Ctl::Seek(frame as f64 / rate));
        }
        for cmd in cmds {
            self.sound_exec(index, cmd);
        }
        for (settings, selection) in writes {
            self.sound_ask_path(index, settings, selection);
        }
    }

    /// Does a command for the sound tab at `index`.
    pub(super) fn sound_exec(&mut self, index: usize, cmd: SoundCmd) {
        match cmd {
            SoundCmd::Save => {
                self.sound_save(index);
            }
            SoundCmd::PlayToggle | SoundCmd::Play | SoundCmd::PlaySelection | SoundCmd::PlayLoop | SoundCmd::Stop => self.sound_play(index, cmd),
            SoundCmd::MixPasteNow(bits) => {
                if let (Some(tab), Some(clip)) = (self.docs[index].sound.as_mut(), self.sound_clip.as_ref()) {
                    let at = tab.cursor.min(tab.len());
                    let end = tab.sound.mix_paste(at, clip, f32::from_bits(bits));
                    tab.select(at, end);
                }
            }
            SoundCmd::NewFromSelection => {
                let Some(tab) = self.docs[index].sound.as_ref() else { return };
                let Some((a, b)) = tab.sel else { return };
                let wave = Wave { rate: tab.sound.wave.rate, chans: tab.sound.wave.slice(a, b) };
                let new = SoundTab::new(wave, tab.settings.clone(), tab.format_name.clone());
                self.open_sound_tab(new, self.next_sound_title(), None);
            }
            SoundCmd::SendToTracker => {
                let id = self.docs[index].id;
                let song = self.docs.iter().find(|d| d.tracker.is_some()).map(|d| d.id);
                self.sound_send = Some(SendBox { sound: id, song, new_slot: true });
            }
            SoundCmd::PutBack => {
                self.sound_put_back(index);
            }
            SoundCmd::LibrarySave => self.library_save_selection(index),
            SoundCmd::LibraryPutBack => {
                self.library_put_back(index);
            }
            other => {
                if let Some(tab) = self.docs[index].sound.as_mut() {
                    tab.run(other, &mut self.sound_clip);
                }
            }
        }
    }

    fn sound_play(&mut self, index: usize, cmd: SoundCmd) {
        // The file is playing in another player: Play, Pause and Stop work that one playback. A selection or a loop is
        // the tab's own, and takes the speakers.
        if let Some(p) = self.link_for_doc(index, crate::play_link::Who::SoundEditor) {
            let selected = self.docs[index].sound.as_ref().is_some_and(|t| t.sel.is_some());
            use crate::play_link::Ctl;
            match cmd {
                SoundCmd::Stop => {
                    self.link_do(&p, Ctl::Stop);
                    return;
                }
                SoundCmd::PlayToggle if !selected => {
                    self.link_do(&p, Ctl::Toggle);
                    return;
                }
                SoundCmd::Play => {
                    self.link_do(&p, if p.paused { Ctl::Resume } else { Ctl::Seek(0.0) });
                    return;
                }
                _ => {}
            }
        }
        let Some(tab) = self.docs[index].sound.as_mut() else { return };
        // The tab's own playing of the whole sound, held by another view's Pause: Play carries on.
        if tab.play_whole && matches!(cmd, SoundCmd::Play | SoundCmd::PlayToggle) && tab.playing.as_ref().is_some_and(|p| p.paused() && !p.ended()) && (cmd == SoundCmd::Play || tab.sel.is_none()) {
            if let Some(p) = &tab.playing {
                p.set_paused(false);
            }
            return;
        }
        if cmd == SoundCmd::Stop || (cmd == SoundCmd::PlayToggle && tab.is_playing()) {
            tab.stop();
            return;
        }
        let (a, b, looped) = tab.play_range(cmd);
        if b <= a {
            tab.said = tr("There's nothing to play there.").to_string();
            return;
        }
        let player = Player::new(&tab.sound.wave, a, b, looped);
        let playback = if cfg!(test) { Ok(Playback::silent(player)) } else { Playback::start(player) };
        match playback {
            Ok(p) => {
                tab.playing = Some(p);
                tab.play_looped = looped;
                // From the start or the cursor to the end, with the whole sound as it is saved: one playback of the file.
                tab.play_whole = !looped && b == tab.len() && (cmd == SoundCmd::Play || (cmd == SoundCmd::PlayToggle && tab.sel.is_none()));
                tab.play_revision = tab.sound.revision;
                tab.said.clear();
            }
            Err(why) => tab.said = why,
        }
        // Only one thing plays at a time: the preview's music, and the other editors.
        if tab.playing.is_some() {
            self.music = None;
            self.theme_music.preview = None;
            for (i, d) in self.docs.iter_mut().enumerate() {
                if i != index && let Some(other) = d.sound.as_mut() {
                    other.stop();
                }
            }
        }
    }

    // ---------- Keys ----------

    pub(super) fn sound_keys(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        if !self.sound_front() || !matches!(self.dialog, Dialog::None) || self.pending.is_some() || self.sound_new.is_some() || self.sound_send.is_some() || self.sound_convert.is_some() || self.raw_open.is_some() {
            return;
        }
        let index = self.active;
        let Some(tab) = self.docs[index].sound.as_deref_mut() else { return };
        if tab.dialog.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut cmds = Vec::new();
        ctx.input_mut(|i| {
            let events = std::mem::take(&mut i.events);
            let mut keep = Vec::with_capacity(events.len());
            for event in events {
                if !tab.key_event(&event, &mut cmds) {
                    keep.push(event);
                }
            }
            i.events = keep;
        });
        tab.cmds.extend(cmds);
        ctx.request_repaint();
    }

    // ---------- Saving ----------

    pub(super) fn sound_save(&mut self, index: usize) -> bool {
        let Some(tab) = self.docs[index].sound.as_ref() else { return false };
        if tab.link.is_some() {
            return self.sound_put_back(index);
        }
        if tab.lib_link.is_some() {
            return self.library_put_back(index);
        }
        // Only the tags changed: they are written into the file and its sound is left as it is, which also keeps an MP3
        // or an Ogg from being encoded a second time.
        if tab.tags_changed() && !tab.sound.is_modified() && let Some(path) = self.docs[index].path.clone().filter(|p| p.is_file()) {
            return self.sound_save_tags_only(index, &path);
        }
        match self.docs[index].path.clone() {
            // A file that was MP3 or Ogg isn't written over with a second lossy copy without being asked.
            Some(path) if !tab.settings.format.lossy() => {
                let settings = tab.settings.clone();
                self.sound_write(index, &path, &settings, false)
            }
            _ => {
                if let Some(tab) = self.docs[index].sound.as_mut() {
                    tab.run(SoundCmd::SaveAs, &mut self.sound_clip);
                }
                false
            }
        }
    }

    /// Writes the tags into the file, which is rewritten safely and its sound kept as it is.
    fn sound_save_tags_only(&mut self, index: usize, path: &Path) -> bool {
        let Some(tab) = self.docs[index].sound.as_mut() else { return false };
        match crate::sound_tags::write_file(path, &tab.tags) {
            Ok(()) => {
                tab.tags_was = tab.tags.clone();
                tab.said = tf!("Saved the tags of {}.", path.display());
                self.docs[index].disk_stamp = super::file_stamp(path);
                true
            }
            Err(why) => {
                tab.said = why;
                false
            }
        }
    }

    pub(super) fn sound_save_as(&mut self, index: usize) -> bool {
        if let Some(tab) = self.docs[index].sound.as_mut() {
            if tab.link.is_some() {
                return self.sound_put_back(index);
            }
            if tab.lib_link.is_some() {
                return self.library_put_back(index);
            }
            tab.run(SoundCmd::SaveAs, &mut self.sound_clip);
        }
        false
    }

    /// The Save box was answered: ask where, then write.
    fn sound_ask_path(&mut self, index: usize, settings: Settings, selection: bool) {
        if cfg!(test) {
            return;
        }
        let ending = settings.ending();
        let stem = Path::new(&self.docs[index].name()).file_stem().map_or_else(|| "sound".to_string(), |s| s.to_string_lossy().into_owned());
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save the sound")).set_file_name(format!("{stem}.{ending}")).add_filter(tr(settings.format.label()), &[ending]).save_file() else { return };
        let path = if path.extension().is_none() { path.with_extension(ending) } else { path };
        self.sound_write(index, &path, &settings, selection);
    }

    pub(super) fn sound_write(&mut self, index: usize, path: &Path, settings: &Settings, selection: bool) -> bool {
        let Some(tab) = self.docs[index].sound.as_mut() else { return false };
        let (a, b) = if selection { tab.range() } else { (0, tab.len()) };
        let tags = tab.tags.clone();
        let result = se::encode(&tab.sound.wave, a, b, settings).map(|e| if tags.is_empty() { e.bytes } else { crate::sound_tags::embed(e.bytes, &tags) }).and_then(|bytes| std::fs::write(path, &bytes).map(|()| bytes.len()).map_err(|e| tf!("Couldn't save {}: {e}", path.display())));
        match result {
            Ok(size) => {
                tab.said = tf!("Saved {} ({} bytes).", path.display(), size);
                if !selection {
                    tab.settings = settings.clone();
                    tab.format_name = tr(settings.format.label()).to_string();
                    tab.sound.mark_saved();
                    tab.tags_was = tab.tags.clone();
                    self.docs[index].path = Some(path.to_path_buf());
                    self.docs[index].disk_stamp = super::file_stamp(path);
                }
                true
            }
            Err(why) => {
                tab.said = why;
                false
            }
        }
    }

    // ---------- The tracker ----------

    /// A sample of the song at `index` opened in an editor tab joined to it, or made new there.
    pub(super) fn tracker_to_sound(&mut self, index: usize, cmd: SoundCmd) {
        let Some(tab) = self.docs[index].tracker.as_ref() else { return };
        let (n, amiga) = (tab.editor.sample, tab.editor.module.target.is_amiga());
        let song_id = self.docs[index].id;
        let song_name = self.docs[index].name();
        let slot = tab.editor.module.slot(n).cloned();
        let rate = tracker_rate(amiga);
        let (wave, meta, record) = match cmd {
            SoundCmd::TrackerEdit => {
                // The sample is already open in an editor: that one comes to the front.
                if let Some(i) = self.docs.iter().position(|d| d.sound.as_ref().is_some_and(|s| s.link.is_some_and(|l| l.doc == song_id && l.sample == n))) {
                    self.active = i;
                    return;
                }
                let Some(slot) = slot.clone().filter(|s| !s.data.is_empty()) else {
                    if let Some(t) = self.docs[index].tracker.as_mut() {
                        t.said = tr("There's no sample in this slot: make a new one.").to_string();
                    }
                    return;
                };
                let (w, m) = wave_of_slot(&slot, amiga);
                (w, m, false)
            }
            SoundCmd::TrackerNewEmpty => (Wave::new(rate, 1, (rate / 2.0) as usize), Meta::default(), false),
            SoundCmd::TrackerNewRecord => (Wave::new(rate, 1, 0), Meta::default(), true),
            _ => {
                let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("A sound for the new sample")).add_filter(tr("Sound files"), &crate::sound::ENDINGS).pick_file() else { return };
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let loaded = std::fs::read(&path).map_err(|e| tf!("The file couldn't be read ({e}).")).and_then(|b| se::load(&b, &name));
                match loaded {
                    Ok(l) => {
                        let mono = Wave { rate: l.wave.rate, chans: vec![l.wave.mixed(0, l.wave.len())] };
                        let chans = mono.chans.iter().map(|c| ao::resample(c, mono.rate, rate)).collect();
                        (Wave { rate, chans }, Meta::default(), false)
                    }
                    Err(why) => {
                        if let Some(t) = self.docs[index].tracker.as_mut() {
                            t.said = why;
                        }
                        return;
                    }
                }
            }
        };
        let mut tab = SoundTab::new(wave, Settings { rate, channels: ao::Channels::Mono, bits: 16, ..Settings::default() }, tr("Tracker sample").to_string());
        tab.sound.meta = meta;
        tab.link = Some(Link { doc: song_id, sample: n, amiga });
        // A sample not yet in the song starts out changed, so closing asks about it.
        if cmd != SoundCmd::TrackerEdit {
            tab.sound.mark_dirty();
        }
        if record {
            tab.open_record();
        }
        let name = slot.as_ref().map(Slot::name_text).filter(|s| !s.is_empty()).unwrap_or_else(|| tf!("sample {n}"));
        let title = format!("{name} ({song_name})");
        self.open_sound_tab(tab, title, None);
        if let Some(t) = self.docs.last_mut().and_then(|d| d.sound.as_mut()) {
            t.said = tr("Put back into the song when it's done (File, Put back into the song, or Save).").to_string();
        }
    }

    /// The sound put into the song's slot as one undo step of the song.
    pub(super) fn sound_put_back(&mut self, index: usize) -> bool {
        let Some(tab) = self.docs[index].sound.as_ref() else { return false };
        let Some(link) = tab.link else { return false };
        let Some(song) = self.docs.iter().position(|d| d.id == link.doc && d.tracker.is_some()) else {
            if let Some(tab) = self.docs[index].sound.as_mut() {
                tab.said = tr("The song it came from is closed.").to_string();
            }
            return false;
        };
        let (wave, meta) = (tab.sound.wave.clone(), tab.sound.meta);
        let Some(t) = self.docs[song].tracker.as_mut() else { return false };
        let base = t.editor.module.slot(link.sample).cloned();
        let slot = slot_of_wave(&wave, &meta, base.as_ref(), link.amiga);
        let cut = link.amiga && wave.len() > 131_070;
        let keep = t.editor.sample;
        t.editor.sample = link.sample;
        t.editor.load_sample(slot);
        t.editor.sample = keep;
        let name = self.docs[song].name();
        if let Some(tab) = self.docs[index].sound.as_mut() {
            tab.sound.mark_saved();
            tab.said = if cut { tf!("Put back into {name}; an Amiga sample holds at most 131070 frames, so it was cut short.") } else { tf!("Put back into {name}.") };
        }
        true
    }

    // ---------- Boxes ----------

    /// The New sound, Send to the tracker and Convert sound files boxes.
    pub(super) fn sound_boxes(&mut self, ctx: &egui::Context) {
        self.new_sound_box(ctx);
        self.send_box(ctx);
        self.convert_files_box(ctx);
        self.raw_box(ctx);
    }

    fn new_sound_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.sound_new.take() else { return };
        let (mut go, mut cancel) = (false, false);
        crate::fit::Dialog::new(tr("New sound")).collapsible(false).resizable(false).show(ctx, |ui| {
            egui::Grid::new("new-sound-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Rate"));
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::DragValue::new(&mut b.rate).range(1000.0..=192_000.0).speed(50.0).suffix(" Hz"));
                    for r in [8363.0, 11_025.0, 22_050.0, 44_100.0, 48_000.0] {
                        if ui.small_button(format!("{}", r as u32)).clicked() {
                            b.rate = r;
                        }
                    }
                });
                ui.end_row();
                ui.label(tr("Channels"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut b.stereo, false, tr("Mono"));
                    ui.selectable_value(&mut b.stereo, true, tr("Stereo"));
                });
                ui.end_row();
                ui.label(tr("Length"));
                ui.add(egui::DragValue::new(&mut b.seconds).range(0.0..=3600.0).speed(0.05).suffix(" s"));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                go = ui.button(tr("Make it")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if go {
            let wave = Wave::new(b.rate, if b.stereo { 2 } else { 1 }, (b.seconds * b.rate).round() as usize);
            let settings = Settings { rate: b.rate, channels: if b.stereo { ao::Channels::Stereo } else { ao::Channels::Mono }, ..Settings::default() };
            let tab = SoundTab::new(wave, settings, tr("WAV").to_string());
            self.open_sound_tab(tab, self.next_sound_title(), None);
        } else if !cancel {
            self.sound_new = Some(b);
        }
    }

    fn send_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.sound_send.take() else { return };
        let songs: Vec<(u64, String, bool, usize)> = self.docs.iter().filter_map(|d| d.tracker.as_ref().map(|t| (d.id, d.name(), t.editor.module.target.is_amiga(), t.editor.sample))).collect();
        if !songs.iter().any(|s| Some(s.0) == b.song) {
            b.song = songs.first().map(|s| s.0);
        }
        let (mut go, mut cancel) = (false, false);
        crate::fit::Dialog::new(tr("Send to the tracker")).collapsible(false).resizable(false).show(ctx, |ui| {
            if songs.is_empty() {
                ui.label(tr("No song is open in the tracker. Make one with File, New as, Music, or open a module and choose Edit in the tracker."));
            }
            for (id, name, _, _) in &songs {
                ui.radio_value(&mut b.song, Some(*id), name);
            }
            if let Some((_, _, amiga, sample)) = songs.iter().find(|s| Some(s.0) == b.song) {
                ui.separator();
                ui.radio_value(&mut b.new_slot, false, tf!("Replace the song's chosen sample ({})", sample));
                ui.radio_value(&mut b.new_slot, true, tr("Put it in the first empty slot"));
                ui.label(egui::RichText::new(tf!("It is mixed to mono and resampled to {} Hz, the rate this kind of song plays a sample at its middle note ({}), and kept as {}.", tracker_rate(*amiga), if *amiga { tr("ProTracker's C-2") } else { tr("FastTracker's C-4") }, if *amiga { tr("8-bit") } else { tr("16-bit") })).small());
            }
            ui.horizontal(|ui| {
                go = ui.add_enabled(b.song.is_some(), egui::Button::new(tr("Send"))).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if go {
            self.sound_send_now(&b);
        } else if !cancel {
            self.sound_send = Some(b);
        }
    }

    /// The selection (or all) of a sound put in a song as a sample.
    pub(super) fn sound_send_now(&mut self, b: &SendBox) {
        let Some(from) = self.docs.iter().position(|d| d.id == b.sound && d.sound.is_some()) else { return };
        let Some(song) = b.song.and_then(|id| self.docs.iter().position(|d| d.id == id && d.tracker.is_some())) else { return };
        let (wave, stem) = {
            let tab = self.docs[from].sound.as_ref().expect("checked");
            let (x, y) = tab.range();
            let stem = Path::new(&self.docs[from].name()).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            (Wave { rate: tab.sound.wave.rate, chans: vec![tab.sound.wave.mixed(x, y)] }, stem)
        };
        let amiga = self.docs[song].tracker.as_ref().is_some_and(|t| t.editor.module.target.is_amiga());
        let rate = tracker_rate(amiga);
        let chans = wave.chans.iter().map(|c| ao::resample(c, wave.rate, rate)).collect();
        let wave = Wave { rate, chans };
        let Some(t) = self.docs[song].tracker.as_mut() else { return };
        let n = if b.new_slot { (1..=t.editor.module.slot_count()).find(|&n| t.editor.module.slot(n).is_none_or(|s| s.data.is_empty())) } else { Some(t.editor.sample) };
        let Some(n) = n else {
            t.said = tr("There's no empty slot in the song.").to_string();
            return;
        };
        let base = t.editor.module.slot(n).cloned();
        let mut slot = slot_of_wave(&wave, &Meta::default(), base.as_ref(), amiga);
        if b.new_slot || slot.name_text().is_empty() {
            slot.set_name(&stem);
        }
        let keep = t.editor.sample;
        t.editor.sample = n;
        t.editor.load_sample(slot);
        if !b.new_slot {
            t.editor.sample = keep;
        }
        t.said = tf!("Sample {n} is made from the sound.");
        if let Some(tab) = self.docs[from].sound.as_mut() {
            tab.said = tf!("Sent to the song as sample {n}, at {} Hz.", rate);
        }
    }

    fn convert_files_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.sound_convert.take() else { return };
        // The running work reports each file as it's done.
        let mut finished = false;
        if let Some(rx) = &b.work {
            loop {
                match rx.try_recv() {
                    Ok(Some(line)) => b.log.push(line),
                    Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(100));
                        break;
                    }
                }
            }
        }
        if finished {
            b.work = None;
        }
        let working = b.work.is_some();
        let (mut go, mut close) = (false, false);
        crate::fit::Dialog::new(tr("Convert sound files")).collapsible(false).resizable(true).default_width(560.0).show(ctx, |ui| {
            ui.add_enabled_ui(!working, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tr("Add files\u{2026}")).clicked()
                        && let Some(files) = crate::sys_dialogs::file_dialog().set_title(tr("Sound files to convert")).add_filter(tr("Sound files"), &crate::sound::ENDINGS).pick_files()
                    {
                        b.files.extend(files);
                    }
                    if ui.button(tr("Add a folder\u{2026}")).clicked()
                        && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(tr("A folder of sound files")).pick_folder()
                    {
                        b.files.extend(sound_files_in(&folder));
                    }
                    if ui.button(tr("Clear")).clicked() {
                        b.files.clear();
                        b.log.clear();
                    }
                });
                egui::ScrollArea::vertical().max_height(120.0).id_salt("convert-files").show(ui, |ui| {
                    if b.files.is_empty() {
                        ui.label(egui::RichText::new(tr("No files yet.")).color(theme::text_dim()));
                    }
                    for f in &b.files {
                        ui.label(f.display().to_string());
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Write them"));
                    let same = b.out_dir.is_none();
                    if ui.selectable_label(same, tr("beside each original")).clicked() {
                        b.out_dir = None;
                    }
                    if ui.selectable_label(!same, b.out_dir.as_ref().map_or_else(|| tr("in a folder\u{2026}").to_string(), |d| d.display().to_string())).clicked()
                        && let Some(d) = crate::sys_dialogs::folder_dialog().set_title(tr("Where to write the converted files")).pick_folder()
                    {
                        b.out_dir = Some(d);
                    }
                });
                ui.separator();
                settings_form(ui, &mut b.settings);
            });
            if !b.log.is_empty() {
                ui.separator();
                egui::ScrollArea::vertical().max_height(120.0).id_salt("convert-log").stick_to_bottom(true).show(ui, |ui| {
                    for l in &b.log {
                        ui.label(l);
                    }
                });
            }
            ui.horizontal(|ui| {
                go = ui.add_enabled(!working && !b.files.is_empty(), egui::Button::new(tr("Convert"))).clicked();
                close = ui.button(if working { tr("Close (the work goes on)") } else { tr("Close") }).clicked();
            });
        });
        if go {
            ao::remember(&b.settings);
            b.log.clear();
            let (files, settings, out) = (b.files.clone(), b.settings.clone(), b.out_dir.clone());
            let (tx, rx) = std::sync::mpsc::channel();
            b.work = Some(rx);
            std::thread::spawn(move || {
                for f in files {
                    let line = match convert_file(&f, out.as_deref(), &settings) {
                        Ok(to) => tf!("{} \u{2192} {}", f.display(), to.display()),
                        Err(why) => tf!("{}: {why}", f.display()),
                    };
                    if tx.send(Some(line)).is_err() {
                        return;
                    }
                }
                let _ = tx.send(None);
            });
        }
        if !close {
            self.sound_convert = Some(b);
        }
    }
}

/// The sound files in a folder (and the folders in it), by name.
pub fn sound_files_in(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| crate::sound::ENDINGS.contains(&x.to_string_lossy().to_ascii_lowercase().as_str())) {
                found.push(p);
            }
        }
    }
    found.sort();
    found
}

/// One file read and written as `settings` say, to `out_dir` or beside it; the file it made.
pub fn convert_file(path: &Path, out_dir: Option<&Path>, settings: &Settings) -> Result<PathBuf, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|e| tf!("The file couldn't be read ({e})."))?;
    let loaded = se::load(&bytes, &name)?;
    let mut s = settings.clone();
    // Mono stays mono, and a rate keeps the formats' own limits.
    s.fix();
    let encoded = se::encode(&loaded.wave, 0, loaded.wave.len(), &s)?;
    // The tags and pictures go with the sound, whatever it is written as.
    let encoded = match crate::sound_tags::read(&bytes) {
        Ok(tags) if !tags.is_empty() => ao::Encoded { bytes: crate::sound_tags::embed(encoded.bytes.clone(), &tags), ..encoded },
        _ => encoded,
    };
    let stem = path.file_stem().map_or_else(|| "sound".to_string(), |s| s.to_string_lossy().into_owned());
    let dir = out_dir.map_or_else(|| path.parent().map_or_else(PathBuf::new, Path::to_path_buf), Path::to_path_buf);
    let mut to = dir.join(format!("{stem}.{}", s.ending()));
    // Never over the file it came from.
    if to == path {
        to = dir.join(format!("{stem}-converted.{}", s.ending()));
    }
    std::fs::write(&to, encoded.bytes).map_err(|e| tf!("Couldn't save {}: {e}", to.display()))?;
    Ok(to)
}

#[allow(dead_code)]
fn _unused(_: Sound, _: Clip) {}
