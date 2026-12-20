//! How it's recorded, kept in a file of its own beside the settings.

use crate::i18n::{tf, tr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metronome {
    Off,
    Recording,
    Always,
}

impl Metronome {
    pub const ALL: [Metronome; 3] = [Metronome::Off, Metronome::Recording, Metronome::Always];

    pub fn words(self) -> &'static str {
        match self {
            Metronome::Off => tr("Off"),
            Metronome::Recording => tr("While recording"),
            Metronome::Always => tr("Always"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    /// In bars.
    pub count_in: u8,
    pub metronome: Metronome,
    /// 1 is as it comes.
    pub click: f32,
    /// What's played clears what's under it.
    pub replace: bool,
    /// Round a loop, each pass is a take of its own to choose from.
    pub takes: bool,
    /// To the snap that's chosen.
    pub quantise: bool,
    /// In thousandths of a second: later, or before 0 sooner.
    pub later: i32,
}

impl Default for Choices {
    fn default() -> Choices {
        Choices { count_in: 1, metronome: Metronome::Off, click: 0.7, replace: false, takes: false, quantise: false, later: 0 }
    }
}

pub const MOST_LATER: i32 = 200;
const LOUDEST: f32 = 1.5;

impl Choices {
    pub fn to_text(&self) -> String {
        let metronome = Metronome::ALL.iter().position(|m| *m == self.metronome).unwrap_or(0);
        format!(
            "count-in={}\nmetronome={metronome}\nclick={}\nreplace={}\ntakes={}\nquantise={}\nlater={}\n",
            self.count_in,
            (self.click * 100.0).round(),
            u8::from(self.replace),
            u8::from(self.takes),
            u8::from(self.quantise),
            self.later
        )
    }

    pub fn from_text(text: &str) -> Choices {
        let mut choices = Choices::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let Ok(number) = value.trim().parse::<i32>() else { continue };
            match key {
                "count-in" => choices.count_in = number.clamp(0, 2) as u8,
                "metronome" => choices.metronome = Metronome::ALL[number.clamp(0, 2) as usize],
                "click" => choices.click = (number as f32 / 100.0).clamp(0.0, LOUDEST),
                "replace" => choices.replace = number == 1,
                "takes" => choices.takes = number == 1,
                "quantise" => choices.quantise = number == 1,
                "later" => choices.later = number.clamp(-MOST_LATER, MOST_LATER),
                _ => {}
            }
        }
        choices
    }

    fn file() -> Option<std::path::PathBuf> {
        if cfg!(test) { None } else { crate::settings::data_folder().map(|folder| folder.join("piano-roll-recording.txt")) }
    }

    pub fn own() -> Option<Choices> {
        std::fs::read_to_string(Choices::file()?).ok().map(|text| Choices::from_text(&text))
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Choices::file() else { return Ok(()) };
        let write = || path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, self.to_text()));
        write().map_err(|e| tf!("Couldn't keep that choice: {}", e))
    }
}
