//! What a sound device is to the bus layer. cpal's devices are the only ones now (WASAPI shared on Windows, Core
//! Audio on the Mac, ALSA or PulseAudio on Linux); ASIO is to come as a helper program of its own, whose stream
//! will be one more [`Backend`], so nothing above this changes for it.

use super::ring::Feed;
use std::sync::Arc;

/// A device as listed: what it can do, and what it will be opened with.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DeviceInfo {
    pub name: String,
    /// The system's default output.
    pub default: bool,
    /// The most output channels it has.
    pub channels: u16,
    /// The rates it can run at, lowest and highest, in hertz.
    pub rates: Vec<(u32, u32)>,
    /// The sample formats it takes, such as "f32" or "i16", with their bits.
    pub formats: Vec<String>,
    /// The smallest and biggest buffer it allows, in frames, when it says.
    pub buffers: Option<(u32, u32)>,
    /// What the driver opens it with: rate, channels and format.
    pub opens: Option<Opens>,
}

/// What the driver will open a device with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opens {
    pub rate: u32,
    pub channels: u16,
    pub bits: u32,
    pub float: bool,
}

/// What's asked when a device is opened.
#[derive(Clone, Copy, Debug)]
pub struct Wish {
    /// The rate wanted (the first device's, so the second needn't be resampled more than its drift): taken if the
    /// device can, else its own.
    pub rate: Option<u32>,
    /// The fewest channels it must have (the highest channel routed to it, plus one).
    pub channels: u16,
    /// A buffer size to ask for, in frames, if the device allows one.
    pub buffer: Option<u32>,
}

/// An open device: it plays from its feed until dropped.
pub trait Stream {
    /// The rate and channels it was opened with.
    fn rate(&self) -> u32;
    fn channels(&self) -> u16;
    /// The buffer it asked the driver for, in frames, when known before it runs.
    fn buffer(&self) -> Option<u32>;
}

/// Somewhere devices come from.
pub trait Backend: Send {
    /// The output devices there are now.
    fn devices(&self) -> Vec<DeviceInfo>;
    /// Opens a device by its name, to play from `feed` (whose channels it is given once opened). The reason, if it
    /// can't be.
    fn open(&self, name: &str, wish: Wish, feed: &dyn Fn(u16, u32) -> Arc<Feed>) -> Result<Box<dyn Stream>, String>;
}
