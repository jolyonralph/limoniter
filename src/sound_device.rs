//! The speakers, opened the same way everywhere.
//!
//! cpal opens "whatever the system's default output is" through Windows' asynchronous activation, which lets a
//! stream follow the default when it changes. Windows has refused that inside Limoniter ("Cannot change thread
//! mode after it is set", opening the tracker while another sound played), so when it does, the same device is
//! asked for by name, which Windows opens the older, direct way.

use cpal::traits::{DeviceTrait, HostTrait};

/// The speakers and the setup they play best at. `none` is what's said when there aren't any.
pub fn speakers(none: &str) -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    // A test never reaches the speakers: every system then runs the tests as one with no sound device does (the game
    // kit's Play once opened them on Windows, played its test sound and found it already over).
    if cfg!(test) {
        return Err(none.to_string());
    }
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(|| none.to_string())?;
    match device.default_output_config() {
        Ok(config) => Ok((device, config)),
        Err(first) => match by_name(&host, &device) {
            Some(found) => Ok(found),
            None => Err(crate::i18n::tf!("The sound device can't be used ({first}).")),
        },
    }
}

/// The default device found in the list of devices, by its id, with its setup.
fn by_name(host: &cpal::Host, default: &cpal::Device) -> Option<(cpal::Device, cpal::SupportedStreamConfig)> {
    let id = default.id().ok()?;
    let device = host.output_devices().ok()?.find(|d| d.id().ok().as_ref() == Some(&id))?;
    let config = device.default_output_config().ok()?;
    Some((device, config))
}
