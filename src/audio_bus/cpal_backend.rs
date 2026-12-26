//! cpal's devices for the buses: WASAPI in shared mode on Windows (cpal's own), Core Audio on the Mac, ALSA or
//! PulseAudio on Linux. A device is always opened by its name, never as "whatever the default is", so a stream
//! never follows the system to another device by itself (the headphones' USB device may become the default when
//! it's plugged in, and Master must not go with it).

use super::backend::{Backend, DeviceInfo, Opens, Stream, Wish};
use super::ring::Feed;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub struct CpalBackend;

fn name_of(device: &cpal::Device) -> String {
    device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| crate::i18n::tr("A sound device").to_string())
}

impl Backend for CpalBackend {
    fn devices(&self) -> Vec<DeviceInfo> {
        // A test never reaches the speakers.
        if cfg!(test) {
            return Vec::new();
        }
        let host = cpal::default_host();
        let default = host.default_output_device().map(|d| name_of(&d));
        let Ok(devices) = host.output_devices() else { return Vec::new() };
        let mut out: Vec<DeviceInfo> = Vec::new();
        for device in devices {
            let name = name_of(&device);
            if out.iter().any(|d| d.name == name) {
                continue;
            }
            let mut info = DeviceInfo { default: default.as_deref() == Some(name.as_str()), name, ..DeviceInfo::default() };
            if let Ok(configs) = device.supported_output_configs() {
                for c in configs {
                    info.channels = info.channels.max(c.channels());
                    let range = (c.min_sample_rate(), c.max_sample_rate());
                    if !info.rates.contains(&range) {
                        info.rates.push(range);
                    }
                    let format = format!("{} ({} bit)", c.sample_format(), c.sample_format().bits_per_sample());
                    if !info.formats.contains(&format) {
                        info.formats.push(format);
                    }
                    if let cpal::SupportedBufferSize::Range { min, max } = c.buffer_size() {
                        info.buffers = Some(info.buffers.map_or((*min, *max), |(a, b)| (a.min(*min), b.max(*max))));
                    }
                }
            }
            if let Ok(c) = device.default_output_config() {
                info.channels = info.channels.max(c.channels());
                info.opens = Some(Opens { rate: c.sample_rate(), channels: c.channels(), bits: c.sample_format().bits_per_sample(), float: c.sample_format().is_float() });
            }
            out.push(info);
        }
        out
    }

    fn open(&self, name: &str, wish: Wish, feed: &dyn Fn(u16, u32) -> Arc<Feed>) -> Result<Box<dyn Stream>, String> {
        if cfg!(test) {
            return Err(crate::i18n::tr("There's no sound device under test.").to_string());
        }
        let host = cpal::default_host();
        let device = host.output_devices().map_err(|e| e.to_string())?.find(|d| name_of(d) == name).ok_or_else(|| crate::i18n::tr("it isn't connected").to_string())?;
        let default = device.default_output_config().map_err(|e| e.to_string())?;
        // The rate asked for, with enough channels, if the device has it; else its own setup, if that has enough
        // channels; else the first setup that does.
        let ranges: Vec<cpal::SupportedStreamConfigRange> = device.supported_output_configs().map(Iterator::collect).unwrap_or_default();
        let usable = |c: &cpal::SupportedStreamConfigRange| c.channels() >= wish.channels && matches!(c.sample_format(), cpal::SampleFormat::F32 | cpal::SampleFormat::I16 | cpal::SampleFormat::I32 | cpal::SampleFormat::U16);
        let supported = wish
            .rate
            .and_then(|rate| ranges.iter().filter(|c| usable(c)).find_map(|c| c.try_with_sample_rate(rate)))
            .or_else(|| (default.channels() >= wish.channels).then_some(default))
            .or_else(|| ranges.iter().find(|c| usable(c)).map(|c| c.try_with_sample_rate(default.sample_rate()).unwrap_or_else(|| c.with_max_sample_rate())))
            .ok_or_else(|| crate::i18n::tf!("it hasn't {count} channels", count = wish.channels))?;
        let mut config = supported.config();
        let buffer = match (supported.buffer_size(), wish.buffer) {
            (cpal::SupportedBufferSize::Range { min, max }, Some(want)) => Some(want.clamp(*min, *max)),
            _ => None,
        };
        if let Some(b) = buffer {
            config.buffer_size = cpal::BufferSize::Fixed(b);
        }
        let feed = feed(config.channels, config.sample_rate);
        fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, feed: Arc<Feed>) -> Result<cpal::Stream, String> {
            let lost = feed.clone();
            let channels = usize::from(config.channels).max(1);
            device
                .build_output_stream::<T, _, _>(
                    *config,
                    move |data: &mut [T], _| {
                        // A piece at a time through a buffer on the stack: nothing is allocated here.
                        let mut piece = [0.0f32; 1024];
                        let size = (1024 / channels).max(1) * channels;
                        for chunk in data.chunks_mut(size) {
                            let part = &mut piece[..chunk.len()];
                            feed.fill(part);
                            for (o, s) in chunk.iter_mut().zip(part.iter()) {
                                *o = T::from_sample(*s);
                            }
                        }
                    },
                    move |e| {
                        if e.kind() == cpal::ErrorKind::DeviceNotAvailable {
                            lost.lost.store(true, Ordering::Relaxed);
                        }
                    },
                    None,
                )
                .map_err(|e| e.to_string())
        }
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, feed),
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, feed),
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, feed),
            cpal::SampleFormat::I32 => build::<i32>(&device, &config, feed),
            other => Err(crate::i18n::tf!("it wants samples as {other}")),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Box::new(Playing { _stream: stream, rate: config.sample_rate, channels: config.channels, buffer }))
    }
}

struct Playing {
    _stream: cpal::Stream,
    rate: u32,
    channels: u16,
    buffer: Option<u32>,
}

impl Stream for Playing {
    fn rate(&self) -> u32 {
        self.rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn buffer(&self) -> Option<u32> {
        self.buffer
    }
}
