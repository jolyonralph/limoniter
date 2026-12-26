//! The buses, the routing and the engine, with fake devices (there's no sound device under test).

use super::backend::DeviceInfo;
use super::engine::{Core, OutputState, Shared};
use super::fake::{self, FakeBackend};
use super::mix::BusMixer;
use super::ring::{Feed, SampleRing};
use super::routing::{self, Channels, DeviceRef, Preset, Refusal, Routing, Target};
use super::{Block, Controls, Output, Program, Strip};
use std::sync::Arc;
use std::sync::atomic::Ordering;

const RATE: u32 = 48_000;

/// A program of steady levels: the mix is Deck A's sound alone (its fader open, Deck B's closed), and each deck's own
/// sound is a level of its own, so where each is heard can be told exactly.
struct Steady {
    a: f32,
    b: f32,
    /// What Deck A's fader lets into the mix.
    fader_a: f32,
    rate: u32,
}

impl Program for Steady {
    fn render(&mut self, block: &mut Block) {
        for i in 0..block.frames {
            block.mix[i] = [self.a * self.fader_a; 2];
            block.strips[Strip::DeckA.index()][i] = [self.a; 2];
            block.strips[Strip::DeckB.index()][i] = [self.b; 2];
        }
    }

    fn set_rate(&mut self, rate: u32) {
        self.rate = rate;
    }
}

fn steady(a: f32, b: f32) -> Box<Steady> {
    Box::new(Steady { a, b, fader_a: 1.0, rate: 0 })
}

/// Controls with Deck B cued, the headphones at full volume, and the blend at the cue alone.
fn cue_b() -> Arc<Controls> {
    let c = Arc::new(Controls::default());
    c.set_headphones(1.0);
    c.set_blend(0.0);
    c.set_cue(Strip::DeckB, true);
    c
}

fn core(world: &fake::Shared, program: Box<dyn Program>, controls: Arc<Controls>, routing: Routing) -> Result<Core, String> {
    Core::start(Box::new(FakeBackend(world.clone())), program, controls, Arc::new(Shared::default()), routing, 40)
}

/// Fills the queues until there's nothing more to do.
fn settle(core: &mut Core) {
    for _ in 0..1000 {
        if !core.tick() {
            break;
        }
    }
}

/// Plays `seconds` of every open device, the clock device first, filling as the thread would; gives each device's
/// samples (interleaved).
fn play(core: &mut Core, world: &fake::Shared, names: &[&str], seconds: f32) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::new(); names.len()];
    let step = 240;
    let steps = (seconds * RATE as f32 / step as f32) as usize;
    for _ in 0..steps {
        settle(core);
        for (k, n) in names.iter().enumerate() {
            out[k].extend(fake::pull(world, n, step));
        }
    }
    out
}

/// The samples of a channel.
fn channel(samples: &[f32], channels: usize, which: usize) -> Vec<f32> {
    samples.chunks_exact(channels).map(|f| f[which]).collect()
}

fn loudest(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn named(name: &str) -> DeviceRef {
    DeviceRef::Named(name.into())
}

fn laptop() -> Vec<DeviceInfo> {
    vec![fake::device("Speakers", 2, RATE, true), fake::device("USB Headphones", 2, RATE, false)]
}

fn interface() -> Vec<DeviceInfo> {
    vec![fake::device("Speakers", 2, RATE, true), fake::device("Interface", 4, RATE, false)]
}

#[test]
fn the_ring_hands_on_samples_in_order_round_its_end_and_never_more_than_it_holds() {
    let ring = SampleRing::new(8);
    assert_eq!(ring.push(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]), 6);
    let mut out = [0.0; 4];
    assert_eq!(ring.pop(&mut out), 4);
    assert_eq!(out, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(ring.push(&[7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0]), 6, "only what there's room for");
    let mut out = [0.0; 10];
    assert_eq!(ring.pop(&mut out), 8);
    assert_eq!(&out[..8], &[5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]);
    // A callback that finds too little plays silence for the rest, and counts it once the feed was filled.
    let feed = Feed::new(2, 4);
    feed.ring.push(&[0.5, 0.5]);
    let mut out = [9.0; 4];
    feed.fill(&mut out);
    assert_eq!(out, [0.5, 0.5, 0.0, 0.0]);
    assert_eq!(feed.underruns.load(Ordering::Relaxed), 0, "not counted before it was ever filled");
    feed.primed.store(true, Ordering::Relaxed);
    feed.fill(&mut out);
    assert_eq!(feed.underruns.load(Ordering::Relaxed), 1);
}

#[test]
fn every_preset_passes_the_check_and_standard_is_ordinary_playback() {
    for devices in [laptop(), interface(), vec![]] {
        for p in Preset::ALL {
            let r = p.routing(&devices);
            routing::check(&r, &devices).unwrap_or_else(|e| panic!("{p:?}: {e:?}"));
        }
    }
    assert!(Preset::Standard.routing(&laptop()).is_standard());
    assert!(!Preset::LaptopDj.routing(&laptop()).is_standard());
    // Laptop DJ names both devices: the system may make the headphones its default later, and Master stays put.
    let r = Preset::LaptopDj.routing(&laptop());
    assert_eq!(r.get(Output::Master), &Target::Device(named("Speakers"), Channels::FRONT));
    assert_eq!(r.get(Output::Headphones), &Target::Device(named("USB Headphones"), Channels::FRONT));
    let r = Preset::ProfessionalDj.routing(&interface());
    assert_eq!(r.get(Output::Headphones), &Target::Device(named("Interface"), Channels::stereo(2)));
    let r = Preset::SplitMono.routing(&laptop());
    assert_eq!((r.get(Output::Master), r.get(Output::Headphones)), (&Target::Device(named("Speakers"), Channels::mono(0)), &Target::Device(named("Speakers"), Channels::mono(1))));
}

#[test]
fn private_sound_is_refused_on_any_channel_that_carries_public_sound() {
    let devices = interface();
    let mut r = Preset::ProfessionalDj.routing(&devices);
    // Headphones on Master's own pair, or half of it.
    for c in [Channels::FRONT, Channels::stereo(1), Channels::mono(1), Channels::mono(0)] {
        r.set(Output::Headphones, Target::Device(named("Interface"), c));
        assert!(matches!(routing::check(&r, &devices), Err(Refusal::Leak { private: Output::Headphones, public: Output::Master, .. })), "{c:?}");
    }
    // On the booth's pair, or a deck feed's.
    r.set(Output::Headphones, Target::Device(named("Interface"), Channels::stereo(2)));
    r.set(Output::Booth, Target::Device(named("Interface"), Channels::mono(3)));
    assert!(matches!(routing::check(&r, &devices), Err(Refusal::Leak { public: Output::Booth, .. })));
    r.set(Output::Booth, Target::Off);
    r.set(Output::DeckA, Target::Device(named("Interface"), Channels::stereo(2)));
    assert!(matches!(routing::check(&r, &devices), Err(Refusal::Leak { public: Output::DeckA, .. })));
    r.set(Output::DeckA, Target::Off);
    // Preview may follow Headphones (private with private), never Master or Record.
    assert!(routing::check(&r, &devices).is_ok());
    r.set(Output::Preview, Target::Follow(Output::Master));
    assert!(matches!(routing::check(&r, &devices), Err(Refusal::Leak { private: Output::Preview, .. })));
    r.set(Output::Preview, Target::Follow(Output::Preview));
    assert_eq!(routing::check(&r, &devices), Err(Refusal::FollowsAFollower(Output::Preview)));
    // The same device named two ways (as the default, and by its name) is one device.
    let mut r = Preset::Standard.routing(&devices);
    r.set(Output::Headphones, Target::Device(named("Speakers"), Channels::FRONT));
    assert!(matches!(routing::check(&r, &devices), Err(Refusal::Leak { .. })), "Default is Speakers here");
    // Channels the device hasn't.
    r.set(Output::Headphones, Target::Device(named("Speakers"), Channels::stereo(2)));
    assert!(matches!(routing::check(&r, &devices), Err(Refusal::NoSuchChannels { has: 2, .. })));
    // A device that isn't there isn't refused (a venue's setup waits for its hardware), but is still checked by name.
    let mut r = Preset::Standard.routing(&[]);
    r.set(Output::Master, Target::Device(named("Club desk"), Channels::FRONT));
    r.set(Output::Headphones, Target::Device(named("Club desk"), Channels::stereo(2)));
    assert!(routing::check(&r, &devices).is_ok());
    r.set(Output::Headphones, Target::Device(named("Club desk"), Channels::stereo(1)));
    assert!(routing::check(&r, &devices).is_err());
}

#[test]
fn a_routing_is_written_and_read_back_whole() {
    let mut r = Preset::ProfessionalDj.routing(&interface());
    r.set(Output::Booth, Target::Device(named("Booth \"amp\""), Channels::mono(4)));
    r.fallbacks[Output::Headphones.index()] = Some((named("USB Headphones"), Channels::FRONT));
    r.fallbacks[Output::Master.index()] = Some((DeviceRef::Default, Channels::stereo(2)));
    let text = routing::write(&r);
    let mut back = Routing::default();
    for line in text.lines() {
        routing::read_line(&mut back, line);
    }
    r.set(Output::Booth, Target::Device(named("Booth 'amp'"), Channels::mono(4)));
    assert_eq!(back, r, "{text}");
    let controls = Controls::default();
    controls.set_blend(0.25);
    controls.set_split(true);
    let setup = super::setup::Setup { preset: Preset::ProfessionalDj, routing: r, buffer_ms: 80 };
    let again = Controls::default();
    assert_eq!(super::setup::Setup::read(&setup.write(&controls), &again), setup);
    assert!((again.blend() - 0.25).abs() < 1e-6 && again.split.load(Ordering::Relaxed));
}

/// Mixes one block of the steady program on the buses.
fn bus_block(controls: &Controls, a: f32, b: f32) -> [Vec<[f32; 2]>; 10] {
    let mut mixer = BusMixer::new(RATE);
    let mut block = Block::with_room(4800);
    block.clear(4800);
    steady(a, b).render(&mut block);
    let mut outputs: [Vec<[f32; 2]>; 10] = std::array::from_fn(|_| vec![[0.0; 2]; 4800]);
    mixer.process(&block, controls, &mut outputs);
    outputs
}

#[test]
fn a_deck_cued_with_its_fader_closed_is_heard_in_the_headphones_alone() {
    let controls = cue_b();
    let out = bus_block(&controls, 0.4, 0.3);
    // After the ramps (ten milliseconds), every output is exactly what it should be.
    let last = |o: Output| out[o.index()][4799];
    assert_eq!(last(Output::Master), [0.4, 0.4], "Master is the mix: A only");
    assert_eq!(last(Output::Record), [0.4, 0.4], "Record is the mix before monitoring");
    assert_eq!(last(Output::Booth), [0.4, 0.4]);
    assert_eq!(last(Output::Headphones), [0.3, 0.3], "B, before its closed fader");
    assert_eq!((last(Output::DeckA), last(Output::DeckB)), ([0.4, 0.4], [0.3, 0.3]), "the deck feeds are each deck's own");
    // B is in no public output at any frame, ramps and all.
    for o in [Output::Master, Output::Record, Output::Booth, Output::DeckA] {
        assert!(out[o.index()].iter().all(|f| (f[0] - 0.4).abs() < 1e-6), "{o:?}");
    }
    // Two decks cued at once, the blend half way, then split cue.
    controls.set_cue(Strip::DeckA, true);
    controls.set_blend(0.5);
    let out = bus_block(&controls, 0.4, 0.3);
    let h = out[Output::Headphones.index()][4799];
    assert!((h[0] - (0.7 * 0.5 + 0.4 * 0.5)).abs() < 1e-5, "{h:?}");
    controls.set_split(true);
    controls.set_cue(Strip::DeckA, false);
    let out = bus_block(&controls, 0.4, 0.3);
    let h = out[Output::Headphones.index()][4799];
    assert!((h[0] - 0.3).abs() < 1e-5 && (h[1] - 0.4).abs() < 1e-5, "the cue in the left ear, Master in the right: {h:?}");
    // The headphones' volume is the headphones' alone.
    controls.set_headphones(0.5);
    controls.set_master(0.25);
    let out = bus_block(&controls, 0.4, 0.3);
    assert!((out[Output::Headphones.index()][4799][0] - 0.15).abs() < 1e-5);
    assert!((out[Output::Master.index()][4799][0] - 0.1).abs() < 1e-5);
    assert_eq!(out[Output::Record.index()][4799], [0.4, 0.4], "Record isn't moved by the master level");
}

#[test]
fn levels_and_cues_move_in_short_ramps_without_a_jump() {
    let controls = Controls::default();
    controls.set_headphones(1.0);
    let mut mixer = BusMixer::new(RATE);
    let mut block = Block::with_room(1024);
    let mut outputs: [Vec<[f32; 2]>; 10] = std::array::from_fn(|_| vec![[0.0; 2]; 1024]);
    let (mut phones, mut master) = (Vec::new(), Vec::new());
    for k in 0..20 {
        // The cue goes on, then the master level jumps, then the cue goes off again.
        controls.set_cue(Strip::DeckB, (2..12).contains(&k));
        controls.set_master(if k < 6 { 1.0 } else { 0.2 });
        block.clear(1024);
        steady(0.5, 0.5).render(&mut block);
        mixer.process(&block, &controls, &mut outputs);
        phones.extend(outputs[Output::Headphones.index()].iter().map(|f| f[0]));
        master.extend(outputs[Output::Master.index()].iter().map(|f| f[0]));
    }
    // The steps of a ramp: full scale over ten milliseconds is 1/480 a frame.
    for heard in [&phones, &master] {
        let biggest = heard.windows(2).map(|w| (w[0] - w[1]).abs()).fold(0.0, f32::max);
        assert!(biggest <= 0.5 / 480.0 + 1e-6, "{biggest}");
    }
    assert!(phones.contains(&0.5) && master.iter().any(|v| (*v - 0.1).abs() < 1e-6), "they got there");
    let ramp_frames = phones[1024 * 2..].iter().take_while(|v| **v < 0.5 - 1e-6).count();
    assert!((470..=490).contains(&ramp_frames), "the cue comes in over ten milliseconds: {ramp_frames}");
}

#[test]
fn a_test_tone_sounds_on_its_output_alone() {
    let controls = Controls::default();
    controls.set_tone(Output::Booth, true);
    let out = bus_block(&controls, 0.0, 0.0);
    assert!(loudest(&out[Output::Booth.index()].iter().map(|f| f[0]).collect::<Vec<_>>()) > 0.1);
    for o in Output::ALL.into_iter().filter(|o| *o != Output::Booth) {
        assert!(out[o.index()].iter().all(|f| *f == [0.0, 0.0]), "{o:?}");
    }
}

#[test]
fn on_one_interface_master_and_the_headphones_each_have_their_own_channels() {
    let world = fake::world(interface());
    let mut core = core(&world, steady(0.4, 0.3), cue_b(), Preset::ProfessionalDj.routing(&interface())).unwrap();
    let out = play(&mut core, &world, &["Interface"], 0.5);
    let s = &out[0];
    let tail = s.len() / 2;
    for ch in 0..2 {
        assert!(channel(&s[tail..], 4, ch).iter().all(|v| (*v - 0.4).abs() < 1e-6), "Master is A alone on {}", ch + 1);
    }
    for ch in 2..4 {
        assert!(channel(&s[tail..], 4, ch).iter().all(|v| (*v - 0.3).abs() < 1e-6), "B in the headphones on {}", ch + 1);
    }
    // Before the cue's ramp has risen, Master never had any of B either.
    assert!(channel(s, 4, 0).iter().all(|v| *v == 0.0 || (*v - 0.4).abs() < 1e-6));
    let status = core.shared.status();
    assert_eq!(status.outputs[Output::Master.index()], OutputState::Playing { device: "Interface".into(), latency_ms: status.devices[0].latency_ms });
    assert_eq!(status.outputs[Output::Record.index()], OutputState::Internal);
    // The latency is the queue (40 ms) and the device's own buffer (as it ran: 240 frames at a time).
    assert_eq!(status.devices[0].period, Some(240));
    assert!((status.devices[0].latency_ms - (1920.0 + 240.0) / 48.0).abs() < 0.01, "{:?}", status.devices[0]);
}

#[test]
fn split_mono_puts_master_on_the_left_and_the_cue_on_the_right() {
    let devices = vec![fake::device("Headphone socket", 2, RATE, true)];
    let world = fake::world(devices.clone());
    let mut core = core(&world, steady(0.4, 0.3), cue_b(), Preset::SplitMono.routing(&devices)).unwrap();
    let out = play(&mut core, &world, &["Headphone socket"], 0.3);
    let tail = &out[0][out[0].len() / 2..];
    assert!(channel(tail, 2, 0).iter().all(|v| (*v - 0.4).abs() < 1e-6), "mono Master on the left");
    assert!(channel(tail, 2, 1).iter().all(|v| (*v - 0.3).abs() < 1e-6), "mono cue on the right");
    assert!(channel(&out[0], 2, 0).iter().all(|v| *v == 0.0 || (*v - 0.4).abs() < 1e-6), "never any cue on the left");
}

#[test]
fn losing_the_cue_device_leaves_master_playing_and_never_moves_private_sound_onto_it() {
    let mut devices = laptop();
    devices.push(fake::device("Spare", 2, RATE, false));
    let world = fake::world(devices.clone());
    let mut r = Preset::LaptopDj.routing(&devices);
    // A fallback onto Master's own channels can be set, but is refused when it would be taken.
    r.fallbacks[Output::Headphones.index()] = Some((named("Speakers"), Channels::FRONT));
    let mut core = core(&world, steady(0.4, 0.3), cue_b(), r.clone()).unwrap();
    play(&mut core, &world, &["Speakers", "USB Headphones"], 0.3);
    fake::unplug(&world, "USB Headphones");
    let out = play(&mut core, &world, &["Speakers"], 0.5);
    assert!(channel(&out[0], 2, 0).iter().all(|v| (*v - 0.4).abs() < 1e-6), "Master plays on, A alone, without a break");
    let status = core.shared.status();
    assert_eq!(status.outputs[Output::Headphones.index()], OutputState::Lost { device: "USB Headphones".into() });
    assert!(matches!(status.outputs[Output::Master.index()], OutputState::Playing { .. }));
    assert!(status.line.contains("USB Headphones") && status.line.contains("Master plays on"), "{}", status.line);
    // With a fallback that keeps to the rule, the headphones move there, and only there.
    let world = fake::world(devices.clone());
    r.fallbacks[Output::Headphones.index()] = Some((named("Spare"), Channels::FRONT));
    let mut core = self::core(&world, steady(0.4, 0.3), cue_b(), r).unwrap();
    play(&mut core, &world, &["Speakers", "USB Headphones"], 0.3);
    fake::unplug(&world, "USB Headphones");
    let out = play(&mut core, &world, &["Speakers", "Spare"], 0.5);
    assert!(channel(&out[0], 2, 0).iter().all(|v| (*v - 0.4).abs() < 1e-6));
    let spare = &out[1][out[1].len() / 2..];
    assert!(channel(spare, 2, 0).iter().all(|v| (*v - 0.3).abs() < 1e-3), "the cue on the fallback");
    assert!(core.shared.status().line.contains("fallback"));
    // Master's device lost, with no fallback: nothing is moved, the headphones play on.
    fake::unplug(&world, "Speakers");
    let out = play(&mut core, &world, &["Spare"], 0.3);
    assert!(channel(&out[0], 2, 0).iter().all(|v| (*v - 0.3).abs() < 1e-3), "the headphones play on, and never get Master");
    assert_eq!(core.shared.status().outputs[Output::Master.index()], OutputState::Lost { device: "Speakers".into() });
}

#[test]
fn switching_presets_and_devices_never_lets_the_cue_reach_master() {
    let mut devices = interface();
    devices.push(fake::device("USB Headphones", 2, RATE, false));
    let world = fake::world(devices.clone());
    // Master's mix is silent: any sound at all on a Master channel would be the cue leaking.
    let mut core = core(&world, steady(0.0, 0.3), cue_b(), Preset::ProfessionalDj.routing(&devices)).unwrap();
    let master_channels = |r: &Routing| -> Vec<(String, usize)> {
        let c = routing::check(r, &devices).unwrap();
        c.placed.iter().filter(|p| !p.output.private()).flat_map(|p| (p.channels.first..=p.channels.last()).map(move |ch| (p.device.clone(), usize::from(ch)))).collect()
    };
    let mut routings = vec![Preset::ProfessionalDj.routing(&devices), Preset::LaptopDj.routing(&devices), Preset::SplitMono.routing(&devices)];
    let mut custom = Preset::ProfessionalDj.routing(&devices);
    custom.set(Output::Headphones, Target::Device(named("Interface"), Channels::mono(3)));
    custom.set(Output::Booth, Target::Device(named("Interface"), Channels::mono(2)));
    routings.push(custom);
    routings.push(Preset::ProfessionalDj.routing(&devices));
    for r in routings {
        core.route(r.clone(), 40).unwrap();
        // A routing that would leak is refused, and the one before stays.
        let mut bad = r.clone();
        bad.set(Output::Headphones, r.get(Output::Master).clone());
        if !matches!(r.get(Output::Master), Target::Off) {
            assert!(core.route(bad, 40).is_err());
            assert_eq!(core.routing(), &r);
        }
        let names: Vec<String> = routing::check(&r, &devices).unwrap().devices();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let out = play(&mut core, &world, &refs, 0.2);
        for (device, ch) in master_channels(&r) {
            let k = names.iter().position(|n| *n == device).unwrap();
            let channels = devices.iter().find(|d| d.name == device).unwrap().channels as usize;
            assert_eq!(loudest(&channel(&out[k], channels, ch)), 0.0, "{device} channel {} in {r:?}", ch + 1);
        }
    }
}

#[test]
fn the_default_device_resolved_to_the_headphones_device_is_refused() {
    // The system has made the USB headphones its default: Master "on the default" would now share their channels.
    let devices = vec![fake::device("Speakers", 2, RATE, false), fake::device("USB Headphones", 2, RATE, true)];
    let mut r = Preset::Standard.routing(&[]);
    r.set(Output::Headphones, Target::Device(named("USB Headphones"), Channels::FRONT));
    let world = fake::world(devices);
    assert!(core(&world, steady(0.4, 0.3), cue_b(), r).err().unwrap().contains("Refused"));
}

#[test]
fn a_venue_with_its_hardware_missing_says_which_outputs_are_unavailable() {
    let world = fake::world(laptop());
    let mut r = Preset::LaptopDj.routing(&laptop());
    r.set(Output::Booth, Target::Device(named("Booth amp"), Channels::FRONT));
    let mut core = core(&world, steady(0.4, 0.3), cue_b(), r).unwrap();
    settle(&mut core);
    let status = core.shared.status();
    assert!(matches!(&status.outputs[Output::Booth.index()], OutputState::Unavailable { device, .. } if device == "Booth amp"));
    assert!(matches!(status.outputs[Output::Master.index()], OutputState::Playing { .. }));
    // Plugged in later, and looked for again: it plays.
    crate::theme_audio::lock(&world).devices.push(fake::device("Booth amp", 2, RATE, false));
    core.retry();
    play(&mut core, &world, &["Speakers", "USB Headphones", "Booth amp"], 0.2);
    assert!(matches!(core.shared.status().outputs[Output::Booth.index()], OutputState::Playing { .. }));
}

#[test]
fn nothing_opening_at_all_is_said() {
    let world = fake::world(laptop());
    crate::theme_audio::lock(&world).refuse = vec!["Speakers".into(), "USB Headphones".into()];
    let err = core(&world, steady(0.4, 0.3), cue_b(), Preset::LaptopDj.routing(&laptop())).err().unwrap();
    assert!(err.contains("refused"), "{err}");
}

/// Plays two devices for `seconds`, the second's clock `ppm` parts per million fast; gives the second's fill at each
/// step after the first ten seconds, its underruns, and the steering's correction at the end.
fn two_clocks(second_rate: u32, ppm: f64, seconds: f64) -> (Vec<usize>, u64, f64) {
    let devices = vec![fake::device("Speakers", 2, RATE, true), fake::device("USB Headphones", 2, second_rate, false)];
    let world = fake::world(devices.clone());
    let mut core = core(&world, steady(0.4, 0.3), cue_b(), Preset::LaptopDj.routing(&devices)).unwrap();
    assert_eq!(core.rate(), RATE, "the first device sets the pace");
    let step = 240;
    let second_step = step as f64 * f64::from(second_rate) / f64::from(RATE) * (1.0 + ppm * 1e-6);
    let mut owed = 0.0;
    let mut fills = Vec::new();
    let steps = (seconds * f64::from(RATE) / step as f64) as usize;
    let mut last = Vec::new();
    for k in 0..steps {
        settle(&mut core);
        fake::pull(&world, "Speakers", step);
        owed += second_step;
        let n = owed.floor() as usize;
        owed -= n as f64;
        last = fake::pull(&world, "USB Headphones", n);
        if k as f64 * step as f64 / f64::from(RATE) > 10.0 {
            fills.push(fake::feed(&world, "USB Headphones").unwrap().frames());
        }
    }
    let feed = fake::feed(&world, "USB Headphones").unwrap();
    let ppm_now = core.shared.status().devices.get(1).and_then(|d| d.drift_ppm).unwrap_or(0.0);
    assert!(channel(&last, 2, 0).iter().all(|v| (*v - 0.3).abs() < 1e-3), "the cue still clean at the end");
    (fills, feed.underruns.load(Ordering::Relaxed), ppm_now)
}

#[test]
fn a_second_device_with_a_fast_or_slow_clock_is_followed_without_running_dry_or_over() {
    for ppm in [300.0, -300.0, 50.0] {
        let (fills, underruns, correction) = two_clocks(RATE, ppm, 600.0);
        let target = 1920.0;
        assert_eq!(underruns, 0, "{ppm} ppm");
        let (lo, hi) = (*fills.iter().min().unwrap() as f64, *fills.iter().max().unwrap() as f64);
        assert!(lo > target * 0.5 && hi < target * 1.5 + 256.0, "{ppm} ppm: the queue kept between {lo} and {hi}");
        assert!((correction - ppm).abs() < ppm.abs() * 0.2 + 10.0, "steered to the clock's own error: {correction} for {ppm}");
    }
}

#[test]
fn headphones_at_another_rate_are_resampled_and_followed() {
    let (fills, underruns, correction) = two_clocks(44_100, 100.0, 300.0);
    assert_eq!(underruns, 0);
    let target = 44_100.0 * 0.04;
    assert!(fills.iter().all(|f| (*f as f64) > target * 0.5 && (*f as f64) < target * 1.5 + 256.0));
    assert!((correction - 100.0).abs() < 30.0, "{correction}");
}

#[test]
fn a_device_short_of_sound_counts_its_underruns() {
    let world = fake::world(laptop());
    let mut core = core(&world, steady(0.4, 0.3), cue_b(), Preset::LaptopDj.routing(&laptop())).unwrap();
    settle(&mut core);
    // The callback asks for more than is queued without the thread filling in between.
    fake::pull(&world, "Speakers", 4000);
    assert!(fake::feed(&world, "Speakers").unwrap().underruns.load(Ordering::Relaxed) >= 1);
    play(&mut core, &world, &["Speakers", "USB Headphones"], 0.3);
    assert!(core.shared.underruns.load(Ordering::Relaxed) >= 1, "the total is published");
}
