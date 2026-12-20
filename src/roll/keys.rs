//! The computer's keys: the tab's own, and the letters, which play the chosen track's instrument as a piano's keys.

use super::RollTab;
use crate::synth::Held;
use crate::synth::ui::piano::{OCTAVES, STRUCK, semitones_up};
use eframe::egui::{Context, Event, Key};

impl RollTab {
    /// Takes the keys that are the tab's out of the window's events. `on` is whether they're its at all: not while
    /// something's being typed, or a box is open.
    pub fn keys(&mut self, ctx: &Context, on: bool) {
        if !on || !ctx.input(|i| i.focused) {
            self.release_all(Held::Computer);
            self.ui.computer.clear();
            return;
        }
        let events = ctx.input_mut(|i| std::mem::take(&mut i.events));
        let mut left = Vec::with_capacity(events.len());
        for event in events {
            let used = match &event {
                Event::Copy => self.copied(ctx, false),
                Event::Cut => self.copied(ctx, true),
                Event::Paste(text) => {
                    self.paste(text);
                    true
                }
                Event::Key { key, physical_key, pressed, repeat, modifiers } => {
                    let played = (!pressed || !modifiers.any()) && self.piano_key(physical_key.unwrap_or(*key), *pressed, *repeat);
                    played || *pressed && self.own_key(*key, modifiers.command, modifiers.shift, modifiers.alt, *repeat)
                }
                _ => false,
            };
            if !used {
                left.push(event);
            }
        }
        ctx.input_mut(|i| i.events = left);
    }

    fn copied(&mut self, ctx: &Context, cut: bool) -> bool {
        if let Some(text) = if cut { self.cut() } else { self.copy() } {
            ctx.copy_text(text);
        }
        true
    }

    fn own_key(&mut self, key: Key, ctrl: bool, shift: bool, alt: bool, repeat: bool) -> bool {
        match (key, ctrl, shift, alt) {
            (Key::Space, false, false, false) => {
                if !repeat {
                    self.play_or_stop();
                }
            }
            (Key::Space, false, true, false) => {
                if !repeat {
                    self.record_or_not();
                }
            }
            (Key::Enter, false, true, false) => {
                if !repeat {
                    self.keep_played();
                }
            }
            (Key::Z, true, false, false) => self.undo(),
            (Key::Z, true, true, false) | (Key::Y, true, false, false) => self.redo(),
            (Key::A, true, false, false) => self.pick_all(),
            (Key::Delete | Key::Backspace, false, false, false) => self.delete(),
            (Key::ArrowLeft, false, false, false) => self.nudge(-1, 0),
            (Key::ArrowRight, false, false, false) => self.nudge(1, 0),
            (Key::ArrowUp, false, _, false) => self.nudge(0, if shift { 12 } else { 1 }),
            (Key::ArrowDown, false, _, false) => self.nudge(0, if shift { -12 } else { -1 }),
            (Key::Home, false, false, false) => self.go_to(0),
            (Key::Escape, false, false, false) => {
                if self.ui.drag.take().is_none() {
                    self.picked.clear();
                }
            }
            (Key::PageUp, false, false, false) => self.octave = (self.octave + 1).min(*OCTAVES.end()),
            (Key::PageDown, false, false, false) => self.octave = self.octave.saturating_sub(1),
            _ => return false,
        }
        true
    }

    /// A key that's a piano's, by where it is, so that the piano's the same shape on every country's keyboard.
    fn piano_key(&mut self, key: Key, down: bool, repeat: bool) -> bool {
        if !down {
            // The note it began, though the octave may have been changed since.
            let Some(note) = self.ui.computer.remove(&key) else { return false };
            if !self.ui.computer.values().any(|n| *n == note) {
                self.release_key(Held::Computer, note);
            }
            return true;
        }
        let Some(up) = semitones_up(key) else { return false };
        let note = self.octave * 12 + 12 + up;
        if !repeat && note < 128 && self.ui.computer.insert(key, note).is_none() {
            self.press(Held::Computer, note, STRUCK);
        }
        true
    }
}
