//! Settings, Sound, DJ routing: the preset, the matrix of outputs (device, channels, fallback), each output's
//! meter, status and test tone, the headphones' controls, the buffer and the latency it gives, and the devices
//! there are with what each can do. Also LimAmp's DJ routing menu.

use super::backend::DeviceInfo;
use super::engine::{OutputState, Shared};
use super::routing::{self, Channels, DeviceRef, Preset, Routing, Target};
use super::setup::{self, Setup};
use super::{Output, Strip};
use crate::theme;
use eframe::egui::{self, RichText, Ui};
use std::cell::RefCell;
use std::sync::{Arc, Mutex, OnceLock};

/// What the page keeps between frames.
#[derive(Default)]
pub struct Panel {
    devices: Vec<DeviceInfo>,
    listed: bool,
    /// The last change refused, and why.
    refusal: Option<String>,
    /// Each output's meter, falling back slowly from its peaks.
    meters: [f32; 10],
    /// A test tone on Master waits for a yes.
    confirm: bool,
}

thread_local! {
    static PANEL: RefCell<Panel> = RefCell::new(Panel::default());
}

/// The buses' thread now running, for the page's meters and status.
fn live_slot() -> &'static Mutex<Option<Arc<Shared>>> {
    static LIVE: OnceLock<Mutex<Option<Arc<Shared>>>> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(None))
}

/// The engine says it's running (or, with None, that it has stopped).
pub fn set_live(shared: Option<Arc<Shared>>) {
    *crate::theme_audio::lock(live_slot()) = shared;
}

fn live() -> Option<Arc<Shared>> {
    crate::theme_audio::lock(live_slot()).clone()
}

/// The devices there are, listed once when the page is first drawn and again when asked.
fn list_devices(panel: &mut Panel) {
    panel.devices = super::backend::Backend::devices(&super::cpal_backend::CpalBackend);
    panel.listed = true;
}

/// Tries a new setup: checked against the devices first, and refused (saying why) if it would put private sound on
/// a public channel; otherwise kept, and followed by the engine.
pub fn try_choose(panel_refusal: &mut Option<String>, setup: Setup, devices: &[DeviceInfo]) -> bool {
    match routing::check(&setup.routing, devices) {
        Ok(_) => {
            *panel_refusal = None;
            setup::choose(setup);
            true
        }
        Err(r) => {
            *panel_refusal = Some(r.words());
            false
        }
    }
}

/// The page.
pub fn draw(ui: &mut Ui) {
    PANEL.with_borrow_mut(|panel| draw_panel(ui, panel));
}

fn draw_panel(ui: &mut Ui, panel: &mut Panel) {
    if !panel.listed {
        list_devices(panel);
    }
    let (mut setup, _) = setup::current();
    let controls = super::controls();
    let shared = live();
    let status = shared.as_ref().map(|s| s.status());
    if let Some(s) = &shared {
        let peaks = s.take_meters();
        for (m, p) in panel.meters.iter_mut().zip(peaks) {
            *m = (*m * 0.85).max(p);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    } else {
        panel.meters = [0.0; 10];
    }
    ui.label(RichText::new(crate::i18n::tr("Where LimAmp's sound goes: Master for the audience, your headphones for cueing, and the rest. Private sound (Headphones, Preview) is never put on a channel that carries Master, Booth, Record or a deck feed.")).color(theme::text_faint()));
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Preset"));
        let mut chosen = setup.preset;
        egui::ComboBox::from_id_salt("dj-preset").width(260.0).selected_text(crate::i18n::tr(chosen.label())).show_ui(ui, |ui| {
            for p in Preset::ALL {
                ui.selectable_value(&mut chosen, p, crate::i18n::tr(p.label())).on_hover_text(crate::i18n::tr(p.tip()));
            }
        });
        if chosen != setup.preset {
            let routing = if chosen == Preset::Custom { setup.routing.clone() } else { chosen.routing(&panel.devices) };
            try_choose(&mut panel.refusal, Setup { preset: chosen, routing, ..setup.clone() }, &panel.devices);
            setup = setup::current().0;
        }
    });
    ui.label(RichText::new(crate::i18n::tr(setup.preset.tip())).color(theme::text_faint()));
    ui.add_space(4.0);
    let mut changed: Option<Routing> = None;
    // Kept to the page's width; scrolled sideways if a translation makes it wider.
    egui::ScrollArea::horizontal().id_salt("dj-matrix-scroll").show(ui, |ui| egui::Grid::new("dj-matrix").striped(true).spacing([6.0, 3.0]).show(ui, |ui| {
        for h in ["Output", "Device or source", "Channels", "Level", "Status", ""] {
            ui.label(RichText::new(crate::i18n::tr(h)).color(theme::text_dim()));
        }
        ui.end_row();
        for output in Output::ALL {
            ui.label(crate::i18n::tr(output.label())).on_hover_text(crate::i18n::tr(output.purpose()));
            if let Some(r) = matrix_row(ui, panel, &setup.routing, output, status.as_ref().map(|s| &s.outputs[output.index()]), shared.is_some()) {
                changed = Some(r);
            }
            ui.end_row();
        }
    }));
    // A fallback for each output on a device, for when it's lost: none unless the DJ sets one.
    let on_devices: Vec<Output> = Output::ALL.into_iter().filter(|o| matches!(setup.routing.get(*o), Target::Device(..))).collect();
    if !on_devices.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("If a device is lost, its outputs go silent and nothing is moved, unless you choose somewhere for them here. A choice that would mix private and public sound is never taken.")).color(theme::text_faint()));
        egui::Grid::new("dj-fallbacks").spacing([6.0, 3.0]).show(ui, |ui| {
            for output in on_devices {
                ui.label(crate::i18n::tr(output.label()));
                if let Some(r) = fallback_row(ui, panel, changed.as_ref().unwrap_or(&setup.routing), output) {
                    changed = Some(r);
                }
                ui.end_row();
            }
        });
    }
    if let Some(routing) = changed {
        try_choose(&mut panel.refusal, Setup { preset: Preset::Custom, routing, ..setup.clone() }, &panel.devices);
        setup = setup::current().0;
    }
    if panel.confirm {
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Master is live: the audience would hear the tone. Send it?")).color(theme::rainbow_mistake()));
            if ui.button(crate::i18n::tr("Send the tone")).clicked() {
                controls.set_tone(Output::Master, true);
                panel.confirm = false;
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                panel.confirm = false;
            }
        });
    }
    if let Some(why) = panel.refusal.as_ref().or(status.as_ref().and_then(|s| s.refusal.as_ref())) {
        ui.label(RichText::new(why).color(theme::rainbow_mistake()));
    }
    ui.add_space(4.0);
    egui::Grid::new("dj-levels").spacing([8.0, 3.0]).show(ui, |ui| {
        let slider = |ui: &mut Ui, label: &str, tip: &str, value: f32, set: &dyn Fn(f32)| {
            ui.label(crate::i18n::tr(label)).on_hover_text(crate::i18n::tr(tip));
            let mut v = (value * 100.0).round();
            if ui.add(egui::Slider::new(&mut v, 0.0..=100.0).suffix("%")).changed() {
                set(v / 100.0);
            }
            ui.end_row();
        };
        slider(ui, "Headphones volume", "The headphones' own level, which changes nothing else", controls.headphones(), &|v| controls.set_headphones(v));
        slider(ui, "Cue / Master blend", "0% is only the decks you cue; 100% is only Master; between is both", controls.blend(), &|v| controls.set_blend(v));
        slider(ui, "Master level", "Master's level; Record is taken before it, at the mix's own level", controls.master(), &|v| controls.set_master(v));
        slider(ui, "Booth level", "The booth monitors' level, apart from Master's", controls.booth(), &|v| controls.set_booth(v));
    });
    let mut split = controls.split.load(std::sync::atomic::Ordering::Relaxed);
    if ui.checkbox(&mut split, crate::i18n::tr("Split cue: the cue in the left ear, Master in the right")).changed() {
        controls.set_split(split);
    }
    ui.label(RichText::new(crate::i18n::tr("Cue a deck with its CUE button on the Auto DJ tab, or LimAmp's player from LimAmp's menu (DJ routing). Several can be cued at once; each is heard before its fader.")).color(theme::text_faint()));
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Buffer")).on_hover_text(crate::i18n::tr("How much sound is kept ready for each device: more rides out a busy moment, less is heard sooner"));
        let mut ms = setup.buffer_ms;
        egui::ComboBox::from_id_salt("dj-buffer").selected_text(format!("{ms} ms")).show_ui(ui, |ui| {
            for b in setup::BUFFER_CHOICES {
                ui.selectable_value(&mut ms, b, format!("{b} ms"));
            }
        });
        if ms != setup.buffer_ms {
            try_choose(&mut panel.refusal, Setup { buffer_ms: ms, ..setup.clone() }, &panel.devices);
        }
        if ui.button(crate::i18n::tr("Look for devices again")).on_hover_text(crate::i18n::tr("Lists the devices again, and tries any the DJ routing lost (a device plugged back in plays again, on the channels it had)")).clicked() {
            list_devices(panel);
            setup::retry();
        }
    });
    if controls.changes.swap(0, std::sync::atomic::Ordering::Relaxed) > 0 {
        setup::save_levels();
    }
    match &status {
        Some(s) => {
            for d in &s.devices {
                let drift = d.drift_ppm.map(|p| crate::i18n::tf!(", its clock followed ({ppm} ppm)", ppm = format!("{p:+.0}"))).unwrap_or_default();
                let period = d.period.map(|p| crate::i18n::tf!(", a buffer of {frames} frames", frames = p)).unwrap_or_default();
                ui.label(crate::i18n::tf!("{device}: {rate} Hz, {channels} channels{period}; latency {ms} ms; {underruns} underruns{drift}", device = routing::shown_name(&d.name), rate = d.rate, channels = d.channels, period = period, ms = format!("{:.0}", d.latency_ms), underruns = d.underruns, drift = drift));
            }
            if !s.line.is_empty() {
                ui.label(RichText::new(&s.line).color(theme::rainbow_mistake()));
            }
        }
        None if setup.live() => {
            ui.label(RichText::new(crate::i18n::tr("The DJ routing plays once LimAmp does.")).color(theme::text_dim()));
        }
        None => {
            ui.label(RichText::new(crate::i18n::tr("Standard playback: LimAmp plays through the system's default device, as it always has.")).color(theme::text_dim()));
        }
    }
    egui::CollapsingHeader::new(crate::i18n::tr("Sound devices")).id_salt("dj-devices").show(ui, |ui| {
        if panel.devices.is_empty() {
            ui.label(crate::i18n::tr("No sound devices were found."));
        }
        for d in &panel.devices {
            let name = if d.default { crate::i18n::tf!("{name} (the default)", name = d.name) } else { d.name.clone() };
            ui.label(RichText::new(name).strong());
            let rates: Vec<String> = d.rates.iter().map(|(a, b)| if a == b { format!("{a}") } else { format!("{a}\u{2013}{b}") }).collect();
            let buffers = d.buffers.map_or_else(|| crate::i18n::tr("not said").to_string(), |(a, b)| crate::i18n::tf!("{min} to {max} frames", min = a, max = b));
            ui.label(crate::i18n::tf!("Up to {channels} channels; rates {rates} Hz; samples as {formats}; buffers {buffers}", channels = d.channels, rates = rates.join(", "), formats = d.formats.join(", "), buffers = buffers));
            if let Some(o) = d.opens {
                ui.label(RichText::new(crate::i18n::tf!("The driver opens it at {rate} Hz, {channels} channels, {bits}-bit {kind} (WASAPI shared on Windows)", rate = o.rate, channels = o.channels, bits = o.bits, kind = if o.float { crate::i18n::tr("float") } else { crate::i18n::tr("integer") })).color(theme::text_faint()));
            }
        }
        ui.label(RichText::new(crate::i18n::tr("WASAPI exclusive and ASIO are still to come.")).color(theme::text_faint()));
    });
}

/// The device choices an output's row offers.
fn device_choices(output: Output, devices: &[DeviceInfo], current: &Target) -> Vec<(Target, String)> {
    let channels = match current {
        Target::Device(_, c) => *c,
        _ => Channels::FRONT,
    };
    let mut out = vec![(Target::Off, crate::i18n::tr("Off").to_string())];
    if output == Output::Record {
        out.push((Target::Internal, crate::i18n::tr("Internal (Master, before monitoring)").to_string()));
    }
    if output == Output::Preview {
        out.push((Target::Follow(Output::Headphones), crate::i18n::tr("Follow Headphones").to_string()));
    }
    out.push((Target::Device(DeviceRef::Default, channels), DeviceRef::Default.label()));
    for d in devices {
        out.push((Target::Device(DeviceRef::Named(d.name.clone()), channels), d.name.clone()));
    }
    if let Target::Device(DeviceRef::Named(n), _) = current
        && !devices.iter().any(|d| d.name == *n)
    {
        out.push((current.clone(), crate::i18n::tf!("{name} (not connected)", name = n)));
    }
    out
}

fn target_label(t: &Target, devices: &[DeviceInfo]) -> String {
    device_choices(Output::Preview, devices, t).into_iter().chain(device_choices(Output::Record, devices, t)).find(|(c, _)| same_place(c, t)).map(|(_, l)| l).unwrap_or_default()
}

/// Two targets naming the same device (whatever channels).
fn same_place(a: &Target, b: &Target) -> bool {
    match (a, b) {
        (Target::Device(x, _), Target::Device(y, _)) => x == y,
        _ => a == b,
    }
}

/// One output's row of the matrix; the new routing if it was changed.
fn matrix_row(ui: &mut Ui, panel: &mut Panel, routing: &Routing, output: Output, state: Option<&OutputState>, running: bool) -> Option<Routing> {
    let mut next = None;
    let current = routing.get(output).clone();
    let mut chosen = current.clone();
    egui::ComboBox::from_id_salt(("dj-device", output.index())).width(140.0).truncate().selected_text(target_label(&current, &panel.devices)).show_ui(ui, |ui| {
        for (t, label) in device_choices(output, &panel.devices, &current) {
            if ui.selectable_label(same_place(&t, &current), label).clicked() {
                chosen = t;
            }
        }
    });
    if chosen != current {
        let mut r = routing.clone();
        r.set(output, chosen.clone());
        next = Some(r);
    }
    match &current {
        Target::Device(device, channels) => {
            let count = panel.devices.iter().find(|d| d.name == device.resolve(&panel.devices)).map_or(channels.last() + 1, |d| d.channels);
            let mut c = *channels;
            egui::ComboBox::from_id_salt(("dj-channels", output.index())).width(60.0).selected_text(c.label()).show_ui(ui, |ui| {
                for choice in Channels::choices(count.max(c.last() + 1)) {
                    let unavailable = choice.last() >= count;
                    let label = if unavailable { crate::i18n::tf!("{channels} (not on this device)", channels = choice.label()) } else { choice.label() };
                    ui.selectable_value(&mut c, choice, label);
                }
            });
            if c != *channels {
                let mut r = routing.clone();
                r.set(output, Target::Device(device.clone(), c));
                next = Some(r);
            }
        }
        _ => {
            ui.label(RichText::new(if matches!(current, Target::Follow(_) | Target::Internal) { crate::i18n::tr("Inherited") } else { "" }).color(theme::text_faint()));
        }
    }
    meter(ui, panel.meters[output.index()]);
    let (words, tip, warn) = match state {
        Some(OutputState::Playing { device, latency_ms }) => (crate::i18n::tf!("{ms} ms", ms = format!("{latency_ms:.0}")), crate::i18n::tf!("Playing on {device}, heard {ms} ms after it's mixed", device = routing::shown_name(device), ms = format!("{latency_ms:.0}")), false),
        Some(OutputState::Internal) => (crate::i18n::tr("Inside").to_string(), crate::i18n::tr("Made, and kept inside for recording or streaming").to_string(), false),
        Some(OutputState::Lost { device }) => (crate::i18n::tr("Lost").to_string(), crate::i18n::tf!("{device} has gone: this output is silent until it's back (Look for devices again) or you move it", device = routing::shown_name(device)), true),
        Some(OutputState::Unavailable { device, why }) => (crate::i18n::tr("Unavailable").to_string(), crate::i18n::tf!("{device} can't be used: {why}", device = routing::shown_name(device), why = why), true),
        Some(OutputState::Off) | None => (String::new(), String::new(), false),
    };
    let label = ui.label(RichText::new(words).color(if warn { theme::rainbow_mistake() } else { theme::text_dim() }));
    if !tip.is_empty() {
        label.on_hover_text(tip);
    }
    let controls = super::controls();
    let on = controls.tone(output);
    let reaches = !matches!(current, Target::Off);
    let button = ui.add_enabled(running && reaches, egui::Button::selectable(on, crate::i18n::tr("Tone"))).on_hover_text(crate::i18n::tr("A test tone (A, 440 Hz) on this output alone; click again to stop it. Plays while the DJ routing does"));
    if button.clicked() {
        if on {
            controls.set_tone(output, false);
        } else if output == Output::Master {
            panel.confirm = true;
        } else {
            controls.set_tone(output, true);
        }
    }
    next
}

/// An output's fallback: where it goes if its device is lost (staying silent unless one is chosen).
fn fallback_row(ui: &mut Ui, panel: &Panel, routing: &Routing, output: Output) -> Option<Routing> {
    let Target::Device(device, channels) = routing.get(output) else { return None };
    let mut next = None;
    // None unless the DJ chooses one.
    let fallback = routing.fallback(output).clone();
    let shown = fallback.as_ref().map_or_else(|| crate::i18n::tr("Stay silent").to_string(), |(d, _)| d.label());
    let mut pick: Option<Option<DeviceRef>> = None;
    egui::ComboBox::from_id_salt(("dj-fallback", output.index())).width(200.0).truncate().selected_text(shown).show_ui(ui, |ui| {
        if ui.selectable_label(fallback.is_none(), crate::i18n::tr("Stay silent")).clicked() {
            pick = Some(None);
        }
        for d in panel.devices.iter().filter(|d| DeviceRef::Named(d.name.clone()) != *device) {
            if ui.selectable_label(fallback.as_ref().is_some_and(|(f, _)| *f == DeviceRef::Named(d.name.clone())), &d.name).clicked() {
                pick = Some(Some(DeviceRef::Named(d.name.clone())));
            }
        }
    })
    .response
    .on_hover_text(crate::i18n::tr("Where this output goes if its device is lost. It's never moved anywhere you haven't chosen, and never onto a channel that would mix private and public sound"));
    if let Some(p) = pick {
        let mut r = routing.clone();
        r.fallbacks[output.index()] = p.map(|d| (d, *channels));
        next = Some(r);
    }
    next
}

/// A small level meter, green to amber to red near full scale.
fn meter(ui: &mut Ui, level: f32) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(36.0, 10.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, theme::text_faint().gamma_multiply(0.3));
    let db = super::decibels(level).max(-60.0);
    let w = rect.width() * (db + 60.0) / 60.0;
    let colour = if db > -1.0 { egui::Color32::from_rgb(220, 60, 50) } else if db > -9.0 { egui::Color32::from_rgb(230, 170, 40) } else { egui::Color32::from_rgb(70, 180, 90) };
    painter.rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(w.max(0.0), rect.height())), 2.0, colour);
    response.on_hover_text(if level > 0.0 { format!("{db:.1} dBFS") } else { crate::i18n::tr("Silent").to_string() });
}

/// LimAmp's DJ routing menu: the presets, and cueing its player.
pub fn menu_items(ui: &mut Ui) {
    let (setup, _) = setup::current();
    let mut refusal = None;
    for p in Preset::ALL.into_iter().filter(|p| *p != Preset::Custom) {
        if ui.radio(setup.preset == p, crate::i18n::tr(p.label())).on_hover_text(crate::i18n::tr(p.tip())).clicked() {
            let devices = super::backend::Backend::devices(&super::cpal_backend::CpalBackend);
            try_choose(&mut refusal, Setup { preset: p, routing: p.routing(&devices), ..setup.clone() }, &devices);
            ui.close();
        }
    }
    if setup.preset == Preset::Custom {
        let _ = ui.radio(true, crate::i18n::tr(Preset::Custom.label()));
    }
    ui.separator();
    let controls = super::controls();
    let mut cued = controls.cued(Strip::Player);
    if ui.add_enabled(setup.live(), egui::Checkbox::new(&mut cued, crate::i18n::tr("Cue the player in the headphones"))).on_hover_text(crate::i18n::tr("LimAmp's sound in your headphones before its volume, as a deck's CUE button does. Needs a DJ routing with headphones (Settings, Sound, DJ routing)")).changed() {
        controls.set_cue(Strip::Player, cued);
    }
    if let Some(why) = refusal {
        ui.label(RichText::new(why).color(theme::rainbow_mistake()));
    }
}

/// A deck's CUE button, drawn in `rect` with the tab's colours (lit, faint, background, dim): lit while the deck is
/// cued. It works only with a DJ routing that has headphones; otherwise it says how to get one.
pub fn cue_button(ui: &mut Ui, rect: egui::Rect, strip: Strip, [lit, faint, back, dim]: [egui::Color32; 4]) {
    let controls = super::controls();
    let on = controls.cued(strip);
    let (setup, _) = setup::current();
    let usable = setup.live() && !matches!(setup.routing.get(Output::Headphones), Target::Off);
    let response = ui.interact(rect, egui::Id::unique(("dj-cue", strip.index())), if usable { egui::Sense::click() } else { egui::Sense::hover() });
    let painter = ui.painter_at(rect);
    painter.rect(rect, 3.0, if on { lit } else { back }, egui::Stroke::new(1.0, if on || response.hovered() { lit } else { faint }), egui::StrokeKind::Inside);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, crate::i18n::tr("CUE"), egui::FontId::proportional(10.0), if on { back } else if usable { dim } else { faint });
    let tip = if usable {
        crate::i18n::tf!("{deck} in your headphones, before its fader (so it's heard there even with its fader closed). Several decks can be cued at once", deck = crate::i18n::tr(strip.label()))
    } else {
        crate::i18n::tr("Cueing needs a DJ routing with headphones: choose one under Settings, Sound, DJ routing, or from LimAmp's menu").to_string()
    };
    if response.on_hover_text(tip).clicked() {
        controls.set_cue(strip, !on);
    }
}
