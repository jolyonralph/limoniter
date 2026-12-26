//! Where each logical output goes: a device and a pair of its channels (or one channel, for a splitter cable), kept
//! inside (Record), following another output (Preview follows Headphones), or nowhere.
//!
//! The one rule that is never bent: a channel that carries public sound (Master, Booth, Record, the deck feeds)
//! never also carries private sound (Headphones, Preview). A routing is checked before it is used, again whenever a
//! device is opened (the system's default device may have become another), and again before a fallback is taken; a
//! routing that would break the rule is refused whole, and the one before stays.

use super::Output;
use super::backend::DeviceInfo;

/// One channel's worth of an output, or two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Left and right on two channels side by side.
    Stereo,
    /// Left and right summed onto one channel.
    Mono,
}

/// The channels of a device an output is written to: the first (counted from 0), and how many it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channels {
    pub first: u16,
    pub layout: Layout,
}

impl Channels {
    pub const FRONT: Channels = Channels { first: 0, layout: Layout::Stereo };

    pub fn stereo(first: u16) -> Channels {
        Channels { first, layout: Layout::Stereo }
    }

    pub fn mono(first: u16) -> Channels {
        Channels { first, layout: Layout::Mono }
    }

    pub fn count(self) -> u16 {
        match self.layout {
            Layout::Stereo => 2,
            Layout::Mono => 1,
        }
    }

    /// The last channel it takes, counted from 0.
    pub fn last(self) -> u16 {
        self.first + self.count() - 1
    }

    pub fn overlaps(self, other: Channels) -> bool {
        self.first <= other.last() && other.first <= self.last()
    }

    /// As shown: channels counted from 1, as a sound interface's sockets are.
    pub fn label(self) -> String {
        match self.layout {
            Layout::Stereo => format!("{}\u{2013}{}", self.first + 1, self.first + 2),
            Layout::Mono => crate::i18n::tf!("{channel} (mono)", channel = self.first + 1),
        }
    }

    /// Every choice for a device with `count` channels: the pairs, then each channel alone.
    pub fn choices(count: u16) -> Vec<Channels> {
        let count = count.max(2);
        let mut out: Vec<Channels> = (0..count / 2).map(|k| Channels::stereo(k * 2)).collect();
        out.extend((0..count).map(Channels::mono));
        out
    }
}

/// A device as the routing names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceRef {
    /// Whatever the system's default output is when it's opened.
    Default,
    Named(String),
}

impl DeviceRef {
    pub fn label(&self) -> String {
        match self {
            DeviceRef::Default => crate::i18n::tr("The system's default device").to_string(),
            DeviceRef::Named(n) => n.clone(),
        }
    }

    /// The device's own name, with the default looked up in the list of devices (or kept as "default" when there's
    /// no list, as in a venue with the hardware missing).
    pub fn resolve(&self, devices: &[DeviceInfo]) -> String {
        match self {
            DeviceRef::Named(n) => n.clone(),
            DeviceRef::Default => devices.iter().find(|d| d.default).map_or_else(|| DEFAULT_KEY.to_string(), |d| d.name.clone()),
        }
    }
}

/// The name the default device has when the list of devices doesn't say which it is.
pub const DEFAULT_KEY: &str = "\u{1}default";

/// Where one output goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Off,
    /// Made, but kept inside (Record, for recording or streaming).
    Internal,
    /// Wherever another output goes, summed with it there (Preview following Headphones).
    Follow(Output),
    Device(DeviceRef, Channels),
}

/// What to do when an output's device is lost: nothing (it goes silent) unless the DJ chose a fallback.
pub type Fallback = Option<(DeviceRef, Channels)>;

/// The whole routing: a target for each output, and each output's fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routing {
    pub routes: [Target; 10],
    pub fallbacks: [Fallback; 10],
}

impl Default for Routing {
    fn default() -> Self {
        Preset::Standard.routing(&[])
    }
}

impl Routing {
    pub fn get(&self, output: Output) -> &Target {
        &self.routes[output.index()]
    }

    pub fn set(&mut self, output: Output, target: Target) {
        self.routes[output.index()] = target;
    }

    pub fn fallback(&self, output: Output) -> &Fallback {
        &self.fallbacks[output.index()]
    }

    /// Nothing but Master on a device: ordinary playback, which needs no buses at all.
    pub fn is_standard(&self) -> bool {
        *self == Preset::Standard.routing(&[])
    }

    /// The same routing with an output moved to its fallback, if it has one.
    pub fn with_fallback(&self, output: Output) -> Option<Routing> {
        let (device, channels) = self.fallback(output).clone()?;
        let mut moved = self.clone();
        moved.set(output, Target::Device(device, channels));
        Some(moved)
    }
}

/// An output placed on a device's channels, after Follow and the default device are worked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub output: Output,
    /// The device's own name (or [`DEFAULT_KEY`]).
    pub device: String,
    pub channels: Channels,
}

/// Why a routing can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Private sound would be heard on a channel that carries public sound.
    Leak { private: Output, public: Output, device: String },
    /// An output follows one that follows another, or itself.
    FollowsAFollower(Output),
    /// The device is there but hasn't the channels asked for.
    NoSuchChannels { output: Output, device: String, has: u16 },
}

impl Refusal {
    pub fn words(&self) -> String {
        match self {
            Refusal::Leak { private, public, device } => crate::i18n::tf!("Refused: {private} would be heard on {device}'s channels that carry {public}. Private sound never reaches the audience or the recording.", private = crate::i18n::tr(private.label()), public = crate::i18n::tr(public.label()), device = shown_name(device)),
            Refusal::FollowsAFollower(o) => crate::i18n::tf!("Refused: {output} can follow an output that has a place of its own, not one that follows another.", output = crate::i18n::tr(o.label())),
            Refusal::NoSuchChannels { output, device, has } => crate::i18n::tf!("Refused: {device} has {count} channels, too few for where {output} was put.", device = shown_name(device), count = has, output = crate::i18n::tr(output.label())),
        }
    }
}

/// A device's name as shown (the default device's stand-in name said in words).
pub fn shown_name(name: &str) -> String {
    if name == DEFAULT_KEY { crate::i18n::tr("the system's default device").to_string() } else { name.to_string() }
}

/// A routing that has passed the check: where every output that reaches a device goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub routing: Routing,
    pub placed: Vec<Placed>,
}

impl Checked {
    /// The devices to open, the one carrying Master first (its clock is the one the others follow).
    pub fn devices(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let master = self.placed.iter().filter(|p| p.output == Output::Master).chain(self.placed.iter());
        for p in master {
            if !out.contains(&p.device) {
                out.push(p.device.clone());
            }
        }
        out
    }

    /// What goes to a device, in the order the outputs are listed.
    pub fn on(&self, device: &str) -> impl Iterator<Item = &Placed> {
        self.placed.iter().filter(move |p| p.device == device)
    }
}

/// Checks a routing against the devices there are (an empty list when none is known), and works out where each
/// output lands. A device that isn't there isn't refused (a venue's setup is kept until its hardware is plugged in),
/// but its channels are still checked against the rest by name.
pub fn check(routing: &Routing, devices: &[DeviceInfo]) -> Result<Checked, Refusal> {
    let mut placed = Vec::new();
    for output in Output::ALL {
        let target = match routing.get(output) {
            Target::Follow(other) => {
                let followed = routing.get(*other);
                if matches!(followed, Target::Follow(_)) || *other == output {
                    return Err(Refusal::FollowsAFollower(output));
                }
                followed
            }
            t => t,
        };
        if let Target::Device(device, channels) = target {
            let name = device.resolve(devices);
            if let Some(info) = devices.iter().find(|d| d.name == name)
                && channels.last() >= info.channels
            {
                return Err(Refusal::NoSuchChannels { output, device: name, has: info.channels });
            }
            placed.push(Placed { output, device: name, channels: *channels });
        }
    }
    for p in placed.iter().filter(|p| p.output.private()) {
        if let Some(q) = placed.iter().find(|q| !q.output.private() && q.device == p.device && q.channels.overlaps(p.channels)) {
            return Err(Refusal::Leak { private: p.output, public: q.output, device: p.device.clone() });
        }
    }
    Ok(Checked { routing: routing.clone(), placed })
}

/// The ready-made routings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// One stereo output: LimAmp as it always was.
    Standard,
    /// Master on the computer's own output, Headphones on a USB sound device.
    LaptopDj,
    /// Master and Headphones on two pairs of one multichannel interface.
    ProfessionalDj,
    /// A splitter cable: mono Master on the left, mono Headphones on the right.
    SplitMono,
    /// Each deck's own sound on a pair of its own, for a hardware mixer to mix and cue.
    ExternalMixer,
    /// Anything else, as set in the matrix.
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 6] = [Preset::Standard, Preset::LaptopDj, Preset::ProfessionalDj, Preset::SplitMono, Preset::ExternalMixer, Preset::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Standard => "Standard playback",
            Preset::LaptopDj => "Laptop DJ (two devices)",
            Preset::ProfessionalDj => "Professional DJ (one interface)",
            Preset::SplitMono => "Split mono (splitter cable)",
            Preset::ExternalMixer => "External mixer",
            Preset::Custom => "Custom",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Preset::Standard => "One stereo output on the system's default device, as LimAmp has always played",
            Preset::LaptopDj => "Master on the computer's own output, your headphones on a USB sound device (the first other device found)",
            Preset::ProfessionalDj => "Master on channels 1\u{2013}2 and your headphones on 3\u{2013}4 of one sound interface with four or more outputs (without one, Master goes on the default device and the headphones are left for you to place)",
            Preset::SplitMono => "A DJ splitter cable in the one headphone socket: Master in mono on the left, your headphones' mix in mono on the right",
            Preset::ExternalMixer => "Deck A on channels 1\u{2013}2 and Deck B on 3\u{2013}4 of a four-output interface, each before its fader, for a hardware mixer. Recording the hardware's mix needs a return feed, which isn't built yet",
            Preset::Custom => "Whatever is set in the matrix below",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Preset::Standard => "standard",
            Preset::LaptopDj => "laptop-dj",
            Preset::ProfessionalDj => "professional-dj",
            Preset::SplitMono => "split-mono",
            Preset::ExternalMixer => "external-mixer",
            Preset::Custom => "custom",
        }
    }

    pub fn from_key(key: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.key() == key)
    }

    /// The preset's routing for the devices there are. Where two devices are used they're named, never "the
    /// default": the system may make the headphones' device its default when it's plugged in, and Master mustn't
    /// follow it there.
    pub fn routing(self, devices: &[DeviceInfo]) -> Routing {
        let mut routes: [Target; 10] = std::array::from_fn(|_| Target::Off);
        routes[Output::Record.index()] = Target::Internal;
        routes[Output::Preview.index()] = Target::Follow(Output::Headphones);
        let default = devices.iter().find(|d| d.default).map(|d| DeviceRef::Named(d.name.clone())).unwrap_or(DeviceRef::Default);
        let wide = devices.iter().find(|d| d.channels >= 4).map(|d| DeviceRef::Named(d.name.clone()));
        match self {
            Preset::Standard | Preset::Custom => {
                routes[Output::Master.index()] = Target::Device(DeviceRef::Default, Channels::FRONT);
            }
            Preset::LaptopDj => {
                routes[Output::Master.index()] = Target::Device(default.clone(), Channels::FRONT);
                let other = devices.iter().find(|d| !d.default).map(|d| DeviceRef::Named(d.name.clone()));
                routes[Output::Headphones.index()] = other.map_or(Target::Off, |d| Target::Device(d, Channels::FRONT));
            }
            // Without an interface of four outputs or more, the headphones are left off for the DJ to place.
            Preset::ProfessionalDj => {
                routes[Output::Master.index()] = Target::Device(wide.clone().unwrap_or(default), Channels::FRONT);
                if let Some(device) = wide {
                    routes[Output::Headphones.index()] = Target::Device(device, Channels::stereo(2));
                }
            }
            Preset::SplitMono => {
                routes[Output::Master.index()] = Target::Device(default.clone(), Channels::mono(0));
                routes[Output::Headphones.index()] = Target::Device(default, Channels::mono(1));
            }
            Preset::ExternalMixer => {
                routes[Output::DeckA.index()] = Target::Device(wide.clone().unwrap_or(default), Channels::FRONT);
                if let Some(device) = wide {
                    routes[Output::DeckB.index()] = Target::Device(device, Channels::stereo(2));
                }
            }
        }
        Routing { routes, fallbacks: std::array::from_fn(|_| None) }
    }
}

/// The routing as written in its file, a line for each output and fallback.
pub fn write(routing: &Routing) -> String {
    let mut out = String::new();
    let place = |device: &DeviceRef, channels: &Channels| {
        let d = match device {
            DeviceRef::Default => "default".to_string(),
            DeviceRef::Named(n) => format!("\"{}\"", n.replace('"', "'")),
        };
        let l = if channels.layout == Layout::Stereo { "stereo" } else { "mono" };
        format!("device {d} {} {l}", channels.first + 1)
    };
    for output in Output::ALL {
        let t = match routing.get(output) {
            Target::Off => "off".to_string(),
            Target::Internal => "internal".to_string(),
            Target::Follow(o) => format!("follow {}", o.key()),
            Target::Device(d, c) => place(d, c),
        };
        out.push_str(&format!("route {} {t}\n", output.key()));
        if let Some((d, c)) = routing.fallback(output) {
            out.push_str(&format!("fallback {} {}\n", output.key(), place(d, c)));
        }
    }
    out
}

/// Reads the lines `write` makes into `routing`; anything not understood is passed over.
pub fn read_line(routing: &mut Routing, line: &str) {
    let line = line.trim();
    let Some((word, rest)) = line.split_once(' ') else { return };
    let Some((output, rest)) = rest.split_once(' ') else { return };
    let Some(output) = Output::from_key(output) else { return };
    let place = |rest: &str| -> Option<(DeviceRef, Channels)> {
        let rest = rest.strip_prefix("device ")?;
        let (device, rest) = if let Some(quoted) = rest.strip_prefix('"') {
            let (name, rest) = quoted.split_once('"')?;
            (DeviceRef::Named(name.to_string()), rest.trim())
        } else {
            let (d, rest) = rest.split_once(' ')?;
            (if d == "default" { DeviceRef::Default } else { DeviceRef::Named(d.to_string()) }, rest)
        };
        let (first, layout) = rest.split_once(' ')?;
        let first: u16 = first.parse().ok().filter(|f| *f >= 1)?;
        let layout = if layout == "mono" { Layout::Mono } else { Layout::Stereo };
        Some((device, Channels { first: first - 1, layout }))
    };
    match word {
        "route" => {
            let target = match rest {
                "off" => Some(Target::Off),
                "internal" => Some(Target::Internal),
                r if r.starts_with("follow ") => Output::from_key(&r[7..]).map(Target::Follow),
                r => place(r).map(|(d, c)| Target::Device(d, c)),
            };
            if let Some(t) = target {
                routing.set(output, t);
            }
        }
        "fallback" => {
            if let Some(p) = place(rest) {
                routing.fallbacks[output.index()] = Some(p);
            }
        }
        _ => {}
    }
}
