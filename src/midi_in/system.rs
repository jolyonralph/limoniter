//! The system's own MIDI service, through midir: WinMM on Windows, CoreMIDI on the Mac, ALSA's sequencer on Linux.
//! Nothing here can be tried without a keyboard, so there's as little of it as can be. `made_up` takes its place in
//! the tests.

use super::{Driver, Found, Hear, Refused};
use midir::{ConnectErrorKind, MidiInput};

const US: &str = "Limoniter";

#[derive(Default)]
pub struct System {
    /// Only for looking at what's plugged in: opening an input uses one up.
    looking: Option<MidiInput>,
}

/// ALSA says on the terminal each time it can't find its sequencer, and it's looked for every second.
fn reachable() -> bool {
    !cfg!(target_os = "linux") || std::path::Path::new("/dev/snd/seq").exists()
}

impl Driver for System {
    fn list(&mut self) -> Result<Vec<Found>, String> {
        let none = || crate::i18n::tr("This system's MIDI service can't be reached.").to_string();
        if !reachable() {
            return Err(none());
        }
        if self.looking.is_none() {
            self.looking = Some(MidiInput::new(US).map_err(|_| none())?);
        }
        let Some(looking) = &self.looking else { return Err(none()) };
        let found = |port| Some(Found { name: name(&looking.port_name(&port).ok()?), id: port.id() });
        Ok(looking.ports().into_iter().filter_map(found).collect())
    }

    fn open(&mut self, id: &str, mut hear: Hear) -> Result<Box<dyn std::any::Any>, Refused> {
        let input = MidiInput::new(US).map_err(|e| Refused::Other(e.to_string()))?;
        let port = input.find_port_by_id(id).ok_or(Refused::Gone)?;
        match input.connect(&port, US, move |_, bytes, ()| hear(bytes), ()) {
            Ok(open) => Ok(Box::new(open)),
            Err(e) => Err(match e.kind() {
                ConnectErrorKind::InvalidPort => Refused::Gone,
                // Windows opens most inputs for one program at a time. Some drivers then say that it's taken, and
                // others that there's no memory, which midir doesn't tell apart: taken is by far the likeliest.
                ConnectErrorKind::Other(_) if cfg!(windows) => Refused::InUse,
                ConnectErrorKind::Other(why) => Refused::Other(why.to_string()),
            }),
        }
    }
}

/// The name to show, and to know the keyboard by next time. ALSA's is "client:port 20:0", whose numbers change with
/// each plugging in, and whose port's name mostly begins with the client's.
fn name(given: &str) -> String {
    let name = if cfg!(target_os = "linux") { alsa_name(given) } else { given.trim() };
    if name.is_empty() { crate::i18n::tr("MIDI input").to_string() } else { name.to_string() }
}

pub(super) fn alsa_name(given: &str) -> &str {
    let mut name = given.trim();
    let number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if let Some((front, numbers)) = name.rsplit_once(' ')
        && numbers.split_once(':').is_some_and(|(a, b)| number(a) && number(b))
    {
        name = front.trim_end();
    }
    match name.split_once(':') {
        Some((client, port)) if port.starts_with(client) => port,
        _ => name,
    }
}

/// To be called from the window's thread before anything else here. The Mac tells a program of keyboards plugged in
/// later only on the thread that first asked about MIDI, and only if that thread is one that takes events.
pub fn from_the_window() {
    #[cfg(target_os = "macos")]
    {
        thread_local! {
            static FIRST: Option<MidiInput> = MidiInput::new(US).ok();
        }
        FIRST.with(|_| ());
    }
}
