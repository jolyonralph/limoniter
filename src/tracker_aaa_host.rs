//! The box for a song for the AAA Amiga: which channel each track plays on and on which side, its samples' rates, and
//! the files that a program plays it from (`tracker::aaa`).

use super::*;
use crate::chiptune::tfmx;
use crate::i18n::{tf, tr};
use crate::tracker::aaa::{self, Clock, Setup, Writer};
use crate::tracker::ops::Editor;

pub struct AaaBox {
    pub doc: u64,
    /// As they're being changed: the song has them, as one step to undo, when the mouse lets go.
    setup: Setup,
    changed: bool,
    rate: Option<(usize, u32)>,
    pub clock: Clock,
    pub writer: Writer,
    /// With the source of a program that plays it.
    pub program: bool,
    pub said: String,
}

impl Limoniter {
    pub(super) fn open_aaa_box(&mut self, index: usize) {
        let Some(tab) = self.docs[index].tracker.as_mut() else { return };
        let Some(setup) = tab.editor.module.aaa.clone() else {
            tab.said = tr("Convert the song to an AAA Amiga one first.").to_string();
            return;
        };
        self.tracker_aaa = Some(Box::new(AaaBox { doc: self.docs[index].id, setup, changed: false, rate: None, clock: Clock::Pal, writer: Writer::Processor, program: true, said: String::new() }));
    }

    pub(super) fn aaa_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.tracker_aaa.take() else { return };
        let Some(index) = self.docs.iter().position(|d| d.id == b.doc && d.tracker.is_some()) else { return };
        // Nothing's kept until the mouse has let go, and then the song's own is shown again, whatever's been undone.
        let held = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
        let Some(tab) = self.docs[index].tracker.as_mut() else { return };
        if !held {
            if b.changed {
                tab.editor.set_aaa(&b.setup);
                b.changed = false;
            } else if let Some(own) = &tab.editor.module.aaa {
                b.setup.clone_from(own);
            }
            if let Some((sample, rate)) = b.rate.take() {
                tab.editor.set_sample_rate(sample, rate);
            }
        }
        let mut keep = true;
        let mut export = false;
        crate::fit::Dialog::new(tr("AAA Amiga song")).open(&mut keep).collapsible(false).resizable(true).default_width(520.0).show(ctx, |ui| {
            let before = b.setup.clone();
            b.tracks(ui);
            b.changed |= before != b.setup;
            ui.separator();
            b.samples(ui, &mut tab.editor);
            ui.separator();
            ui.label(egui::RichText::new(tr("For a program to play")).strong());
            ui.horizontal(|ui| {
                ui.label(tr("The Amiga's clock"));
                ui.selectable_value(&mut b.clock, Clock::Pal, "PAL");
                ui.selectable_value(&mut b.clock, Clock::Ntsc, "NTSC");
            });
            ui.horizontal(|ui| {
                ui.label(tr("Played by"));
                ui.selectable_value(&mut b.writer, Writer::Processor, tr("The processor"));
                ui.selectable_value(&mut b.writer, Writer::Copper, tr("The copper")).on_hover_text(tr("A tick in each frame, so the tempo has to be 150 for 60 frames a second or 125 for 50. The song is in the chips' memory too, and can't be turned down"));
            });
            ui.checkbox(&mut b.program, tr("With the 68030 replayer's source and a program that plays the song"));
            export = ui.button(tr("Export\u{2026}")).clicked();
            if !b.said.is_empty() {
                ui.label(&b.said);
            }
        });
        if export {
            let stem = std::path::Path::new(&self.docs[index].name()).file_stem().map_or_else(|| "song".to_string(), |s| s.to_string_lossy().into_owned());
            if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Export the song")).set_file_name(format!("{stem}.lta")).add_filter(tr("AAA Amiga song data"), &["lta"]).save_file() {
                b.said = self.aaa_export(index, &path, (b.clock, b.writer), b.program).unwrap_or_else(|why| why);
            }
        }
        if keep {
            self.tracker_aaa = Some(b);
        }
    }

    /// Exports the song in a tab, and says what was saved.
    pub(super) fn aaa_export(&mut self, index: usize, path: &std::path::Path, (clock, writer): (Clock, Writer), program: bool) -> Result<String, String> {
        let Some(tab) = self.docs[index].tracker.as_ref() else { return Err(String::new()) };
        save(&aaa::pack(&tab.editor.module.to_song()?, clock, writer)?, path, clock, program)
    }

    /// A TFMX song kept just as it plays, for a program on an AAA Amiga: the box for where, and what was saved.
    pub(super) fn tfmx_export(&mut self, song: usize) {
        let name = self.docs[self.active].name();
        let made = tfmx::TfmxFile::read(&self.front_song()).and_then(|file| tfmx::convert::exact(&std::sync::Arc::new(file), song, Writer::Processor));
        self.music_note = match made {
            Ok(packed) => crate::sys_dialogs::file_dialog().set_title(tr("Export the song")).set_file_name(format!("{}.lta", tfmx_stem(&name))).add_filter(tr("AAA Amiga song data"), &["lta"]).save_file()
                .map(|path| save(&packed, &path, Clock::Pal, true).unwrap_or_else(|why| why)),
            Err(why) => Some(why),
        };
    }

    /// A TFMX song made into one to edit, in a tab of its own.
    pub(super) fn tfmx_to_tracker(&mut self, song: usize) {
        let name = tfmx_stem(&self.docs[self.active].name());
        match tfmx::TfmxFile::read(&self.front_song()).and_then(|file| tfmx::convert::module(&std::sync::Arc::new(file), song)) {
            Ok((module, report)) => {
                let said = [vec![tr("Made from a TFMX song: its macros are the instruments' programs.").to_string()], report].concat().join(" ");
                self.open_tracker(Editor::new(module), None, Some(format!("{name}.mdat")), Some(said));
            }
            Err(why) => self.music_note = Some(why),
        }
    }
}

/// A TFMX file's name without what says it is one, at either end.
fn tfmx_stem(name: &str) -> String {
    let name = name.rsplit('\u{203A}').next().unwrap_or(name).trim();
    let ends = |end: &str| name.len() > end.len() && name.is_char_boundary(name.len() - end.len()) && name[name.len() - end.len()..].eq_ignore_ascii_case(end);
    let name = [".pp", ".mdat", ".tfx", ".tfmx"].into_iter().find(|end| ends(end)).map_or(name, |end| &name[..name.len() - end.len()]);
    let name = name.get(..5).filter(|start| start.eq_ignore_ascii_case("mdat.")).map_or(name, |_| &name[5..]);
    if name.is_empty() { "song".into() } else { name.into() }
}

/// Writes a song's files, the others beside the one that was named, and says what there is of them. Source that's there
/// already is left as it is: it may have been changed.
fn save(packed: &aaa::Packed, path: &std::path::Path, clock: Clock, program: bool) -> Result<String, String> {
    let writer = packed.writer;
    let stem = path.file_stem().map_or_else(|| "song".to_string(), |s| s.to_string_lossy().into_owned());
    let folder = path.parent().unwrap_or(std::path::Path::new(""));
    let mut kept = Vec::new();
    for (name, bytes) in aaa::files(packed, &stem, clock, program) {
        let to = folder.join(&name);
        if !name.ends_with(".lta") && !name.ends_with(".smp") && std::fs::read(&to).is_ok_and(|have| have != bytes) {
            kept.push(name);
            continue;
        }
        std::fs::write(&to, bytes).map_err(|e| tf!("Couldn't save {}: {e}", to.display()))?;
    }
    let (song, samples) = (packed.song.len().div_ceil(1024), packed.samples.len().div_ceil(1024));
    let mut said = match writer {
        Writer::Processor => tf!("Saved in {}: {song} KB for the song, which any memory will do for, and {samples} KB of samples for the chips' memory.", folder.display()),
        Writer::Copper => tf!("Saved in {}: {song} KB for the song and {samples} KB of samples, both for the chips' memory.", folder.display()),
    };
    said.push('\n');
    said += &tf!("{} ticks, with {} writes to the chips at most and {:.1} on average.", packed.ticks, packed.most, packed.average);
    if let Some(frames) = packed.frames_a_second {
        said.push('\n');
        said += &tf!("Its tempo never changes, so at {frames} frames a second each can play a tick.");
    }
    if !kept.is_empty() {
        said.push('\n');
        said += &tf!("Left as they were, being different from Limoniter's: {}.", kept.join(", "));
    }
    Ok(said)
}

impl AaaBox {
    fn tracks(&mut self, ui: &mut Ui) {
        egui::Grid::new("aaa-tracks").num_columns(5).striped(true).show(ui, |ui| {
            for title in [tr("Track"), tr("Channel"), tr("Left"), tr("Right"), tr("Volume")] {
                ui.label(egui::RichText::new(title).strong());
            }
            ui.end_row();
            for n in 0..aaa::TRACKS {
                ui.label(format!("{}", n + 1));
                let mut channel = self.setup.tracks[n].channel;
                egui::ComboBox::from_id_salt(("aaa-channel", n)).width(60.0).selected_text(channel.to_string()).show_ui(ui, |ui| {
                    for c in 0..aaa::TRACKS as u8 {
                        ui.selectable_value(&mut channel, c, c.to_string());
                    }
                }).response.on_hover_text(tr("The track that has the channel you choose gets this one's"));
                if channel != self.setup.tracks[n].channel {
                    self.setup.put_on(n, channel);
                }
                let track = &mut self.setup.tracks[n];
                ui.checkbox(&mut track.left, "");
                ui.checkbox(&mut track.right, "");
                ui.add(egui::Slider::new(&mut track.volume, 0..=64));
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("Divide the sound by"));
            for n in 0..4u8 {
                ui.selectable_value(&mut self.setup.divide, n, (1 << n).to_string());
            }
        }).response.on_hover_text(tr("One channel at full volume is half of what a side can have, so four on a side need it divided by 2"));
    }

    fn samples(&mut self, ui: &mut Ui, editor: &mut Editor) {
        ui.label(egui::RichText::new(tr("Samples a second for the note C-4")).strong());
        egui::ScrollArea::vertical().max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("aaa-samples").num_columns(4).striped(true).show(ui, |ui| {
                for n in 1..=editor.module.slot_count() {
                    let Some(slot) = editor.module.slot(n).filter(|slot| !slot.data.is_empty()) else { continue };
                    let (wide, name, own) = (slot.wide, editor.module.slot_name(n), slot.rate());
                    ui.label(format!("{n:02X}"));
                    if ui.selectable_label(editor.sample == n, name).clicked() {
                        editor.sample = n;
                    }
                    ui.label(if wide { tr("16-bit") } else { tr("8-bit") });
                    let mut rate = self.rate.filter(|r| r.0 == n).map_or(own, |r| r.1);
                    if ui.add(egui::DragValue::new(&mut rate).range(500..=96_000).speed(20.0).suffix(" Hz")).changed() {
                        self.rate = Some((n, rate));
                    }
                    ui.end_row();
                }
            });
        });
    }
}

#[cfg(test)]
#[path = "tracker_aaa_tests.rs"]
mod tests;
