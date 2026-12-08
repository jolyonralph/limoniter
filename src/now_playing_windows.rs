//! Now playing on Windows: the system media transport controls (the same session the volume flyout and the media keys
//! use). The current session's program, title, artist, album, state, position and length, and its cover; and play,
//! pause, next and previous. The calls block, so this runs on the polling thread (see `now_playing`).
//!
//! The polling thread joins the multithreaded apartment itself before its first WinRT call (one unsafe call).
//! Written against the `windows` 0.62.2 sources and not yet built on Windows: see NOTES.md for what to check.

use crate::now_playing::{Art, Backend, Command, Cover, Track, friendly_app};
use std::sync::Arc;
use std::time::Duration;
use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};

#[derive(Default)]
pub struct Windows {
    manager: Option<Manager>,
    /// The track whose cover was read last, and what came of it (the thumbnail is only read when the track changes).
    cover_of: String,
    cover: Option<Cover>,
}

impl Windows {
    fn manager(&mut self) -> Option<Manager> {
        if self.manager.is_none() {
            // WinRT needs COM on the thread that calls it: the polling thread is this backend's own, so it joins the
            // multithreaded apartment once, before anything else uses COM on it (as the spelling checker's thread does).
            // SAFETY: CoInitializeEx has no preconditions beyond being called on the thread it sets up; a second call
            // only returns S_FALSE, and a thread already in another apartment just keeps it (the result is ignored).
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            self.manager = Manager::RequestAsync().ok().and_then(|op| op.join().ok());
        }
        self.manager.clone()
    }

    fn session(&mut self) -> Option<Session> {
        self.manager()?.GetCurrentSession().ok()
    }
}

/// A TimeSpan (100 ns ticks) as a Duration, if it's a real time.
fn span(ticks: i64) -> Option<Duration> {
    u64::try_from(ticks).ok().map(|t| Duration::from_nanos(t.saturating_mul(100)))
}

fn read_thumbnail(reference: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok().filter(|s| (1..=16 << 20).contains(s))?;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

impl Backend for Windows {
    fn poll(&mut self) -> Option<Track> {
        let session = self.session()?;
        let id = session.SourceAppUserModelId().ok()?.to_string();
        // Limoniter's own session, if Windows shows one, isn't another program's.
        if id.to_lowercase().contains("limoniter") {
            return None;
        }
        let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let text = |r: windows::core::Result<windows::core::HSTRING>| r.map(|h| h.to_string()).unwrap_or_default();
        let (title, artist, album) = (text(props.Title()), text(props.Artist()), text(props.AlbumTitle()));
        let playing = session.GetPlaybackInfo().ok().and_then(|i| i.PlaybackStatus().ok()) == Some(Status::Playing);
        let (mut position, mut length) = (None, None);
        if let Ok(timeline) = session.GetTimelineProperties() {
            position = timeline.Position().ok().and_then(|t| span(t.Duration));
            if let (Ok(start), Ok(end)) = (timeline.StartTime(), timeline.EndTime()) {
                length = span(end.Duration - start.Duration).filter(|l| !l.is_zero());
            }
        }
        let key = format!("{id}\n{title}\n{artist}\n{album}");
        if key != self.cover_of {
            self.cover = props.Thumbnail().ok().and_then(|r| read_thumbnail(&r)).map(|bytes| Cover { key: key.clone(), art: Art::Encoded(Arc::from(bytes)) });
            self.cover_of = key;
        }
        Some(Track { app: friendly_app(&id), title, artist, album, playing, position, length, cover: self.cover.clone() })
    }

    fn send(&mut self, command: Command) {
        let Some(session) = self.session() else { return };
        let _ = match command {
            Command::Play => session.TryPlayAsync(),
            Command::Pause => session.TryPauseAsync(),
            Command::Next => session.TrySkipNextAsync(),
            Command::Previous => session.TrySkipPreviousAsync(),
        }
        .and_then(|op| op.join());
    }
}
