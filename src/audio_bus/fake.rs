//! Sound devices for the tests, which play nowhere: a test lists the devices there are, plays a device's callback
//! by hand as its clock would, and pulls one out.

use super::backend::{Backend, DeviceInfo, Opens, Stream, Wish};
use super::ring::Feed;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct World {
    pub devices: Vec<DeviceInfo>,
    /// The feeds of the devices opened, by name, newest last.
    pub open: Vec<(String, Arc<Feed>, u32)>,
    /// Devices that refuse to open, though listed.
    pub refuse: Vec<String>,
}

pub type Shared = Arc<Mutex<World>>;

pub fn device(name: &str, channels: u16, rate: u32, default: bool) -> DeviceInfo {
    DeviceInfo { name: name.into(), default, channels, rates: vec![(rate, rate)], formats: vec!["f32 (32 bit)".into()], buffers: Some((64, 4096)), opens: Some(Opens { rate, channels, bits: 32, float: true }) }
}

pub fn world(devices: Vec<DeviceInfo>) -> Shared {
    Arc::new(Mutex::new(World { devices, ..World::default() }))
}

pub struct FakeBackend(pub Shared);

struct FakeStream {
    rate: u32,
    channels: u16,
}

impl Stream for FakeStream {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn buffer(&self) -> Option<u32> {
        Some(256)
    }
}

impl Backend for FakeBackend {
    fn devices(&self) -> Vec<DeviceInfo> {
        crate::theme_audio::lock(&self.0).devices.clone()
    }

    fn open(&self, name: &str, wish: Wish, feed: &dyn Fn(u16, u32) -> Arc<Feed>) -> Result<Box<dyn Stream>, String> {
        let mut w = crate::theme_audio::lock(&self.0);
        if w.refuse.iter().any(|r| r == name) {
            return Err("it refused".into());
        }
        let info = w.devices.iter().find(|d| d.name == name).cloned().ok_or_else(|| "it isn't connected".to_string())?;
        if info.channels < wish.channels {
            return Err("too few channels".into());
        }
        let rate = info.opens.map_or(48_000, |o| o.rate);
        let f = feed(info.channels, rate);
        w.open.retain(|(n, _, _)| n != name);
        w.open.push((name.to_string(), f, rate));
        Ok(Box::new(FakeStream { rate, channels: info.channels }))
    }
}

/// The feed a device was last opened with.
pub fn feed(world: &Shared, name: &str) -> Option<Arc<Feed>> {
    crate::theme_audio::lock(world).open.iter().rev().find(|(n, _, _)| n == name).map(|(_, f, _)| f.clone())
}

/// Plays `frames` frames of a device's callback, giving them interleaved.
pub fn pull(world: &Shared, name: &str, frames: usize) -> Vec<f32> {
    let Some(f) = feed(world, name) else { return Vec::new() };
    let mut out = vec![0.0; frames * f.channels];
    f.fill(&mut out);
    out
}

/// Pulls a device out: its stream says so, and it's no longer listed.
pub fn unplug(world: &Shared, name: &str) {
    let mut w = crate::theme_audio::lock(world);
    w.devices.retain(|d| d.name != name);
    if let Some((_, f, _)) = w.open.iter().find(|(n, _, _)| n == name) {
        f.lost.store(true, Ordering::Relaxed);
    }
}
