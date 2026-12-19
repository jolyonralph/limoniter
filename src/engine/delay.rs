//! The delay from a key to its sound: what was measured, what the system reported, and both put into words. The
//! window that takes the measurements is `sound_delay`.

use super::remote::Answer;
use crate::i18n::{tf, tr};

/// What's aimed at for playing live, in thousandths of a second.
pub const AIM_MS: f64 = 25.0;

/// The block sizes worth asking for, from the range the system allows.
pub fn sizes(choice: Option<(u32, u32)>) -> Vec<u32> {
    let Some((smallest, largest)) = choice else { return Vec::new() };
    (4..=12).map(|power| 1u32 << power).filter(|size| (smallest..=largest).contains(size)).collect()
}

/// The measurements taken at one block size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// The size asked for, or the system's own.
    pub asked: Option<u32>,
    /// The smallest and largest block the system really asked for.
    pub block: Option<(u32, u32)>,
    pub answers: Vec<Answer>,
    /// How many times the system said it ran out of sound.
    pub ran_dry: u32,
    /// Why this size couldn't be used.
    pub trouble: Option<String>,
}

/// A row's figures, in thousandths of a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figures {
    pub wait: f64,
    pub longest_wait: f64,
    pub delay: f64,
    pub total: f64,
    pub longest_total: f64,
}

pub fn figures(answers: &[Answer]) -> Option<Figures> {
    if answers.is_empty() {
        return None;
    }
    let ms = |nanos: u64| nanos as f64 / 1e6;
    let average = |of: fn(&Answer) -> u64| answers.iter().map(|a| ms(of(a))).sum::<f64>() / answers.len() as f64;
    let longest = |of: fn(&Answer) -> u64| answers.iter().map(|a| ms(of(a))).fold(0.0, f64::max);
    let (wait, delay) = (average(|a| a.wait), average(|a| a.delay));
    Some(Figures { wait, longest_wait: longest(|a| a.wait), delay, total: wait + delay, longest_total: longest(|a| a.wait.saturating_add(a.delay)) })
}

impl Row {
    pub fn name(&self) -> String {
        self.asked.map_or_else(|| tr("The system's own").to_string(), |size| size.to_string())
    }

    /// The block the system gives, in samples and in time.
    pub fn block_words(&self, rate: u32) -> String {
        let ms = |frames: u32| f64::from(frames) * 1000.0 / f64::from(rate.max(1));
        match self.block {
            None => tr("not known").to_string(),
            Some((a, b)) if a == b => tf!("{a} samples ({:.1} ms)", ms(a)),
            Some((a, b)) => tf!("{a} to {b} samples ({:.1} to {:.1} ms)", ms(a), ms(b)),
        }
    }
}

/// Everything found out about one device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub device: String,
    pub rate: u32,
    pub channels: u16,
    pub choice: Option<(u32, u32)>,
    pub rows: Vec<Row>,
    /// From the keys the person pressed, the last one last, and the block size they were pressed at.
    pub keys: Vec<Answer>,
    pub keys_at: Option<u32>,
    /// The same from MIDI keyboards.
    pub midi_keys: Vec<Answer>,
}

impl Report {
    /// Whether there's anything in it yet.
    pub fn any(&self) -> bool {
        !self.rows.is_empty() || !self.keys.is_empty() || !self.midi_keys.is_empty()
    }

    pub fn device_words(&self) -> String {
        tf!("{}, {} Hz, {} channels", self.device, self.rate, self.channels)
    }

    pub fn choice_words(&self) -> String {
        match self.choice {
            Some((a, b)) => tf!("The system lets a program ask for blocks of {a} to {b} samples."),
            None => tr("The system doesn't let a program choose its block size here.").to_string(),
        }
    }

    /// The last key pressed, and all of them.
    pub fn key_words(&self) -> Option<String> {
        let (last, all) = (figures(&self.keys[self.keys.len().saturating_sub(1)..])?, figures(&self.keys)?);
        Some(tf!("Last key: {:.1} ms. Keys pressed: {}, {:.1} ms on average, {:.1} ms at the longest.", last.total, self.keys.len(), all.total, all.longest_total))
    }

    pub fn midi_words(&self) -> Option<String> {
        let (last, all) = (figures(&self.midi_keys[self.midi_keys.len().saturating_sub(1)..])?, figures(&self.midi_keys)?);
        Some(tf!("Last MIDI key: {:.1} ms. MIDI keys pressed: {}, {:.1} ms on average, {:.1} ms at the longest.", last.total, self.midi_keys.len(), all.total, all.longest_total))
    }

    /// The figures as text, to copy.
    pub fn text(&self) -> String {
        let mut lines = vec![format!("Limoniter {}, {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS), tf!("Sound device: {}", self.device_words()), self.choice_words()];
        for row in &self.rows {
            lines.push(String::new());
            lines.push(tf!("Block size asked for: {}", row.name()));
            if let Some(trouble) = &row.trouble {
                lines.push(format!("  {trouble}"));
                continue;
            }
            lines.push(format!("  {}", tf!("Block the system gives (measured): {}", row.block_words(self.rate))));
            if let Some(f) = figures(&row.answers) {
                lines.push(format!("  {}", tf!("Key to its block (measured): {:.1} ms on average, {:.1} ms at the longest, of {}", f.wait, f.longest_wait, row.answers.len())));
                lines.push(format!("  {}", tf!("Output delay (the system's own word): {:.1} ms", f.delay)));
                lines.push(format!("  {}", tf!("Together: {:.1} ms on average, {:.1} ms at the longest", f.total, f.longest_total)));
            } else {
                lines.push(format!("  {}", tr("No test note was answered.")));
            }
            lines.push(format!("  {}", tf!("Times the system says the sound ran out: {}", row.ran_dry)));
        }
        let by_hand: Vec<String> = self.key_words().into_iter().chain(self.midi_words()).collect();
        if !by_hand.is_empty() {
            let at = Row { asked: self.keys_at, ..Row::default() };
            lines.push(String::new());
            lines.push(tf!("Keys pressed by hand, at block size: {}", at.name()));
            lines.extend(by_hand.iter().map(|words| format!("  {words}")));
        }
        lines.push(String::new());
        lines.push(not_counted().to_string());
        if !self.midi_keys.is_empty() {
            lines.push(midi_not_counted().to_string());
        }
        lines.join("\n") + "\n"
    }
}

/// What none of the figures can say.
pub fn not_counted() -> &'static str {
    tr("Not counted: the keyboard itself, the time the system takes to pass the key on, and the wait until Limoniter's window next looks for keys (up to 17 ms on a 60 Hz screen).")
}

/// The same for a MIDI keyboard's keys.
pub fn midi_not_counted() -> &'static str {
    tr("For a MIDI keyboard, not counted: the keyboard itself, and the time the system takes to pass a note on. Its notes go straight to the sound, so they don't wait for Limoniter's window.")
}
