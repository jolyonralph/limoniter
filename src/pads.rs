//! Game controllers ("pads"), read by the helper, limoniter-retro, which Limoniter starts with `--pads-only`:
//! Limoniter itself reads no hardware, since the crates that do aren't pure Rust. The helper says what each pad is
//! (its name, and how many buttons, stick axes and hats it has) and every change, as JSON lines; this keeps what
//! each pad is doing, and turns it into the machines' controls as the Controls window has them put (see
//! `control_hints`).
//!
//! Nothing is assumed about a pad's layout: buttons, axes and hats are named by number, in the order the system
//! gives them (on Windows, the order joy.cpl shows), and the person presses each to say what it is to be.

use eframe::egui;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc;

/// How far a stick has to be pushed (of the whole way) to count as a digital joystick's direction.
pub const DIGITAL: f32 = 0.5;
/// How far a stick has to be pushed to be taken as pressed while the Controls window waits for one.
const CHOSEN: f32 = 0.7;
/// The middle of an analogue stick that counts as the middle, since sticks at rest are rarely quite at 0.
pub const DEAD_ZONE: f32 = 0.15;

/// A way a hat (a d-pad that reports as one) is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

/// One input of a pad: a button, an axis pushed one way (`true` for its positive end, which is down or right on a
/// stick), or a hat pressed one way. Numbers count from 0, and are shown from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Input {
    Button(u16),
    Axis(u16, bool),
    Hat(u16, Way),
}

/// An input of one pad, the pads numbered from 0 in the order the helper first saw them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Binding {
    pub pad: u8,
    pub input: Input,
}

impl Binding {
    pub fn new(pad: u8, input: Input) -> Self {
        Self { pad, input }
    }

    /// As it's shown: "Button 3", "Axis 2 +", "Hat 1 up", with "Pad 2" before it for any pad but the first.
    pub fn name(self) -> String {
        let input = match self.input {
            Input::Button(n) => crate::i18n::tf!("Button {}", n + 1),
            Input::Axis(n, true) => crate::i18n::tf!("Axis {} +", n + 1),
            Input::Axis(n, false) => crate::i18n::tf!("Axis {} \u{2212}", n + 1),
            Input::Hat(n, way) => {
                let way = match way {
                    Way::Up => crate::i18n::tr("up"),
                    Way::Down => crate::i18n::tr("down"),
                    Way::Left => crate::i18n::tr("left"),
                    Way::Right => crate::i18n::tr("right"),
                };
                crate::i18n::tf!("Hat {} {way}", n + 1)
            }
        };
        if self.pad == 0 { input } else { crate::i18n::tf!("Pad {} {input}", self.pad + 1) }
    }

    /// As it's kept in the settings: "0.b2", "0.a1-", "1.h0u".
    pub fn to_text(self) -> String {
        let input = match self.input {
            Input::Button(n) => format!("b{n}"),
            Input::Axis(n, positive) => format!("a{n}{}", if positive { '+' } else { '-' }),
            Input::Hat(n, way) => format!(
                "h{n}{}",
                match way {
                    Way::Up => 'u',
                    Way::Down => 'd',
                    Way::Left => 'l',
                    Way::Right => 'r',
                }
            ),
        };
        format!("{}.{input}", self.pad)
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let (pad, input) = text.split_once('.')?;
        let pad = pad.parse().ok()?;
        let (kind, rest) = input.split_at_checked(1)?;
        let input = match kind {
            "b" => Input::Button(rest.parse().ok()?),
            "a" => {
                let (number, sign) = rest.split_at_checked(rest.len().checked_sub(1)?)?;
                Input::Axis(number.parse().ok()?, sign == "+")
            }
            "h" => {
                let (number, way) = rest.split_at_checked(rest.len().checked_sub(1)?)?;
                let way = match way {
                    "u" => Way::Up,
                    "d" => Way::Down,
                    "l" => Way::Left,
                    "r" => Way::Right,
                    _ => return None,
                };
                Input::Hat(number.parse().ok()?, way)
            }
            _ => return None,
        };
        Some(Self { pad, input })
    }
}

/// One pad, as the helper last told of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadNow {
    pub name: String,
    pub connected: bool,
    pub buttons: Vec<bool>,
    pub axes: Vec<f32>,
    pub hats: Vec<(i8, i8)>,
}

/// Every pad, and the last input pressed (for the Controls window, which waits for one).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadState {
    pub pads: Vec<PadNow>,
    pressed: Option<Binding>,
}

impl PadState {
    /// Takes in one of the helper's events (or a pad from the reply to `pads`).
    pub fn apply(&mut self, event: &Value) {
        let Some(pad) = event["pad"].as_u64().map(|p| p as usize).filter(|p| *p < 16) else {
            return;
        };
        if self.pads.len() <= pad {
            self.pads.resize_with(pad + 1, PadNow::default);
        }
        let before: Vec<Binding> = self.held_inputs(pad);
        let now = &mut self.pads[pad];
        let count = |field: &str| event[field].as_u64().unwrap_or(0).min(256) as usize;
        let index = |field: &str| event[field].as_u64().map(|n| n as usize);
        match event["event"].as_str().unwrap_or("pad") {
            "pad" => {
                *now = PadNow { name: event["name"].as_str().unwrap_or("").to_string(), connected: true, buttons: vec![false; count("buttons")], axes: vec![0.0; count("axes")], hats: vec![(0, 0); count("hats")] };
                return;
            }
            "pad_gone" => {
                now.connected = false;
                now.buttons.fill(false);
                now.axes.fill(0.0);
                now.hats.fill((0, 0));
                return;
            }
            "pad_button" => {
                if let Some(held) = index("button").and_then(|n| now.buttons.get_mut(n)) {
                    *held = event["down"].as_bool().unwrap_or(false);
                }
            }
            "pad_axis" => {
                if let Some(value) = index("axis").and_then(|n| now.axes.get_mut(n)) {
                    *value = (event["value"].as_f64().unwrap_or(0.0) as f32).clamp(-1.0, 1.0);
                }
            }
            "pad_hat" => {
                if let Some(hat) = index("hat").and_then(|n| now.hats.get_mut(n)) {
                    let half = |field: &str| event[field].as_i64().unwrap_or(0).clamp(-1, 1) as i8;
                    *hat = (half("x"), half("y"));
                }
            }
            _ => return,
        }
        // An input newly pressed (a stick pushed well over, for this) is what the Controls window takes.
        if let Some(fresh) = self.inputs_past(pad, CHOSEN).into_iter().find(|b| !before.contains(b)) {
            self.pressed = Some(fresh);
        }
    }

    fn held_inputs(&self, pad: usize) -> Vec<Binding> {
        self.inputs_past(pad, CHOSEN)
    }

    /// Every input of a pad held now, sticks counted when pushed further than `past`.
    fn inputs_past(&self, pad: usize, past: f32) -> Vec<Binding> {
        let Some(now) = self.pads.get(pad) else { return Vec::new() };
        let pad = pad as u8;
        let mut held = Vec::new();
        held.extend(now.buttons.iter().enumerate().filter(|(_, d)| **d).map(|(n, _)| Binding::new(pad, Input::Button(n as u16))));
        for (n, value) in now.axes.iter().enumerate() {
            if value.abs() >= past {
                held.push(Binding::new(pad, Input::Axis(n as u16, *value > 0.0)));
            }
        }
        for (n, (x, y)) in now.hats.iter().enumerate() {
            let n = n as u16;
            for (on, way) in [(*y < 0, Way::Up), (*y > 0, Way::Down), (*x < 0, Way::Left), (*x > 0, Way::Right)] {
                if on {
                    held.push(Binding::new(pad, Input::Hat(n, way)));
                }
            }
        }
        held
    }

    /// Every input held now, on every pad, as a digital joystick would count them.
    pub fn all_held(&self) -> Vec<Binding> {
        (0..self.pads.len()).flat_map(|pad| self.inputs_past(pad, DIGITAL)).collect()
    }

    /// The input last pressed, taken (so it's taken once).
    pub fn take_pressed(&mut self) -> Option<Binding> {
        self.pressed.take()
    }

    /// Forgets the input last pressed, so only one pressed from now is taken.
    pub fn forget_pressed(&mut self) {
        self.pressed = None;
    }

    /// Whether an input is held: a button down, a stick pushed past half way that way, a hat pressed that way.
    pub fn held(&self, binding: Binding) -> bool {
        let Some(now) = self.pads.get(usize::from(binding.pad)).filter(|p| p.connected) else {
            return false;
        };
        match binding.input {
            Input::Button(n) => now.buttons.get(usize::from(n)).copied().unwrap_or(false),
            Input::Axis(n, positive) => now.axes.get(usize::from(n)).is_some_and(|v| if positive { *v >= DIGITAL } else { *v <= -DIGITAL }),
            Input::Hat(n, way) => now.hats.get(usize::from(n)).is_some_and(|(x, y)| match way {
                Way::Up => *y < 0,
                Way::Down => *y > 0,
                Way::Left => *x < 0,
                Way::Right => *x > 0,
            }),
        }
    }

    /// An axis's position, with the dead zone in the middle taken out: -1 to 1, 0 at rest.
    pub fn axis(&self, pad: u8, axis: u16) -> Option<f32> {
        let value = *self.pads.get(usize::from(pad)).filter(|p| p.connected)?.axes.get(usize::from(axis))?;
        let beyond = (value.abs() - DEAD_ZONE).max(0.0) / (1.0 - DEAD_ZONE);
        Some(beyond.min(1.0) * value.signum())
    }

    /// Where an analogue control is, from -1 (all the way to `less`) to 1 (all the way to `more`), when either of
    /// the controls is on an axis: the BBC Micro's joysticks and the Vectrex's take this rather than going all the
    /// way over.
    pub fn analogue(&self, less: Option<Binding>, more: Option<Binding>) -> Option<f32> {
        for (binding, toward) in [(more, 1.0), (less, -1.0)] {
            if let Some(Binding { pad, input: Input::Axis(n, positive) }) = binding {
                let value = self.axis(pad, n)?;
                return Some(value * toward * if positive { 1.0 } else { -1.0 });
            }
        }
        None
    }

    /// The pads there, as words for the Controls window.
    pub fn describe(&self) -> Vec<String> {
        self.pads
            .iter()
            .enumerate()
            .filter(|(_, p)| p.connected)
            .map(|(n, p)| {
                let name = if p.name.is_empty() { crate::i18n::tr("A pad with no name").to_string() } else { p.name.clone() };
                crate::i18n::tf!("Pad {}: {name} (buttons: {}, axes: {}, hats: {})", n + 1, p.buttons.len(), p.axes.len(), p.hats.len())
            })
            .collect()
    }
}

/// The helper reading pads.
struct PadHelper {
    child: Child,
    stdin: ChildStdin,
    heard: mpsc::Receiver<Option<Value>>,
    ready: bool,
}

impl Drop for PadHelper {
    fn drop(&mut self) {
        let _ = self.stdin.write_all(b"{\"cmd\":\"quit\"}\n");
        let _ = self.stdin.flush();
        let until = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while std::time::Instant::now() < until && matches!(self.child.try_wait(), Ok(None)) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The pads, and the helper reading them once something has wanted them.
#[derive(Default)]
pub struct Pads {
    helper: Option<PadHelper>,
    /// Whether the helper has been tried (it's started once, unless asked again).
    tried: bool,
    pub state: PadState,
    /// Why pads can't be read, if they can't.
    pub problem: Option<String>,
    /// For each machine, the inputs that were held when its events were last made, so only changes are sent.
    sent: Vec<(crate::control_hints::Pad, Vec<Binding>)>,
}

impl Pads {
    /// Starts the helper reading pads, if it hasn't been tried yet. Called whenever a machine with controls has the
    /// keyboard, and while the Controls window is open.
    pub fn want(&mut self) {
        if self.tried {
            return;
        }
        self.tried = true;
        match crate::retro::find_helper() {
            Some(helper) => self.start(&helper, &[]),
            None => self.problem = Some(crate::i18n::tr("Game controllers are read by the helper, limoniter-retro, which isn't here yet: Get an emulator, under Devices and emulators, downloads it.").into()),
        }
    }

    /// Tries again, for the Controls window's button.
    pub fn retry(&mut self) {
        self.helper = None;
        self.tried = false;
        self.problem = None;
        self.state = PadState::default();
        self.want();
    }

    /// Starts this helper, with extra things set in its environment (the tests' fake pads).
    pub fn start(&mut self, helper: &std::path::Path, env: &[(&str, &str)]) {
        self.tried = true;
        let mut command = crate::platform::command(helper);
        command.arg("--pads-only");
        command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        for (key, value) in env {
            command.env(key, value);
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                self.problem = Some(crate::i18n::tf!("The helper ({}) couldn't be started: {e}", helper.display()));
                return;
            }
        };
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return;
        };
        let (send, heard) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(value) = serde_json::from_str::<Value>(&line)
                    && send.send(Some(value)).is_err()
                {
                    return;
                }
            }
            let _ = send.send(None);
        });
        self.helper = Some(PadHelper { child, stdin, heard, ready: false });
        self.problem = None;
    }

    /// Whether the helper is reading pads.
    pub fn reading(&self) -> bool {
        self.helper.as_ref().is_some_and(|h| h.ready)
    }

    /// Takes in what the helper has said since last time.
    pub fn pump(&mut self) {
        let Some(helper) = self.helper.as_mut() else { return };
        let mut gone = false;
        while let Ok(heard) = helper.heard.try_recv() {
            match heard {
                Some(value) if value["event"] == "ready" => {
                    helper.ready = true;
                    if let Some(problem) = value["problem"].as_str() {
                        self.problem = Some(problem.to_string());
                    }
                }
                Some(value) if value["event"].is_string() => self.state.apply(&value),
                Some(_) => {}
                None => {
                    gone = true;
                    break;
                }
            }
        }
        if gone {
            // A helper older than 0.1.3 doesn't know --pads-only, and stops without ever being ready.
            self.problem = Some(if helper.ready {
                crate::i18n::tr("The helper reading game controllers stopped.").into()
            } else {
                crate::i18n::tr("The helper, limoniter-retro, is too old to read game controllers. Download the newest in Get an emulator, under Devices and emulators.").into()
            });
            self.helper = None;
        }
    }

    /// Sends the helper a command (the tests' fake pads).
    pub fn send(&mut self, command: &Value) {
        if let Some(helper) = self.helper.as_mut() {
            let _ = helper.stdin.write_all(format!("{command}\n").as_bytes()).and_then(|()| helper.stdin.flush());
        }
    }

    /// The pads' changes since last time, for one machine, as the key events its panel takes: a control on a pad
    /// input comes as the control's own stand-in key (see `control_hints::stand_in`), and an input put on one of
    /// the machine's keys as that key.
    pub fn events(&mut self, pad: crate::control_hints::Pad, keys: &crate::control_hints::ControlKeys) -> Vec<egui::Event> {
        let held = self.state.all_held();
        let at = match self.sent.iter().position(|(p, _)| *p == pad) {
            Some(at) => at,
            None => {
                self.sent.push((pad, Vec::new()));
                self.sent.len() - 1
            }
        };
        let before = std::mem::replace(&mut self.sent[at].1, held.clone());
        let mut events = Vec::new();
        for binding in before.iter().filter(|b| !held.contains(b)).chain(held.iter().filter(|b| !before.contains(b))) {
            let pressed = held.contains(binding);
            for key in keys.keys_for_binding(pad, *binding) {
                events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn a_pad() -> PadState {
        let mut state = PadState::default();
        state.apply(&json!({"event": "pad", "pad": 0, "name": "USB Gamepad", "buttons": 12, "axes": 4, "hats": 1}));
        state
    }

    #[test]
    fn bindings_are_named_and_kept_as_text() {
        for binding in [Binding::new(0, Input::Button(2)), Binding::new(1, Input::Axis(3, false)), Binding::new(0, Input::Axis(0, true)), Binding::new(2, Input::Hat(0, Way::Left))] {
            assert_eq!(Binding::from_text(&binding.to_text()), Some(binding), "{}", binding.to_text());
        }
        assert_eq!(Binding::new(0, Input::Button(2)).name(), "Button 3");
        assert_eq!(Binding::new(1, Input::Axis(1, false)).name(), "Pad 2 Axis 2 \u{2212}");
        assert_eq!(Binding::new(0, Input::Hat(0, Way::Up)).name(), "Hat 1 up");
        for nonsense in ["", "0", "x.b1", "0.q1", "0.a", "0.h1x", "0.bz"] {
            assert_eq!(Binding::from_text(nonsense), None, "{nonsense}");
        }
    }

    #[test]
    fn pressing_is_seen_and_taken_once() {
        let mut state = a_pad();
        assert_eq!(state.take_pressed(), None);
        state.apply(&json!({"event": "pad_button", "pad": 0, "button": 5, "down": true}));
        assert!(state.held(Binding::new(0, Input::Button(5))));
        assert_eq!(state.take_pressed(), Some(Binding::new(0, Input::Button(5))));
        assert_eq!(state.take_pressed(), None);
        // A stick only nudged isn't taken; pushed well over, it is, that way.
        state.apply(&json!({"event": "pad_axis", "pad": 0, "axis": 1, "value": -0.3}));
        assert_eq!(state.take_pressed(), None);
        state.apply(&json!({"event": "pad_axis", "pad": 0, "axis": 1, "value": -0.9}));
        assert_eq!(state.take_pressed(), Some(Binding::new(0, Input::Axis(1, false))));
        state.apply(&json!({"event": "pad_hat", "pad": 0, "hat": 0, "x": 1, "y": 0}));
        assert_eq!(state.take_pressed(), Some(Binding::new(0, Input::Hat(0, Way::Right))));
        assert!(state.held(Binding::new(0, Input::Hat(0, Way::Right))) && !state.held(Binding::new(0, Input::Hat(0, Way::Up))));
        // Letting go isn't pressing.
        state.apply(&json!({"event": "pad_button", "pad": 0, "button": 5, "down": false}));
        assert_eq!(state.take_pressed(), None);
        // Unplugged, nothing's held.
        state.apply(&json!({"event": "pad_gone", "pad": 0}));
        assert!(!state.held(Binding::new(0, Input::Axis(1, false))));
        assert!(state.describe().is_empty());
    }

    #[test]
    fn analogue_sticks_have_a_dead_zone_and_go_either_way() {
        let mut state = a_pad();
        state.apply(&json!({"event": "pad_axis", "pad": 0, "axis": 0, "value": 0.1}));
        assert_eq!(state.axis(0, 0), Some(0.0), "inside the dead zone");
        state.apply(&json!({"event": "pad_axis", "pad": 0, "axis": 0, "value": -1.0}));
        assert_eq!(state.axis(0, 0), Some(-1.0));
        let left = Some(Binding::new(0, Input::Axis(0, false)));
        let right = Some(Binding::new(0, Input::Axis(0, true)));
        assert_eq!(state.analogue(left, right), Some(-1.0), "all the way left");
        assert_eq!(state.analogue(left, None), Some(-1.0));
        // A stick put on the controls the other way round works the other way.
        assert_eq!(state.analogue(right, left), Some(1.0));
        assert_eq!(state.analogue(Some(Binding::new(0, Input::Button(0))), None), None, "a button isn't analogue");
        state.apply(&json!({"event": "pad_axis", "pad": 0, "axis": 0, "value": 0.575}));
        assert!((state.analogue(left, right).unwrap() - 0.5).abs() < 0.001);
        assert_eq!(state.analogue(None, None), None);
    }

    /// The real helper, when it's named (as for the retro tests), with fake pads: a pad made and pressed there
    /// reaches a machine's controls here, through the whole path.
    #[test]
    fn the_real_helper_with_fake_pads() {
        let Some(helper) = std::env::var_os("LIMONITER_RETRO_HELPER") else {
            return;
        };
        use crate::control_hints::{ControlKeys, Pad};
        let mut pads = Pads::default();
        pads.start(std::path::Path::new(&helper), &[("LIMONITER_RETRO_FAKE_PADS", "1")]);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let wait = |pads: &mut Pads, done: &dyn Fn(&Pads) -> bool| {
            while !done(pads) {
                assert!(std::time::Instant::now() < until, "the helper didn't say: {:?}", pads.problem);
                std::thread::sleep(std::time::Duration::from_millis(10));
                pads.pump();
            }
        };
        wait(&mut pads, &|p| p.reading());
        pads.send(&json!({"cmd": "fake_pad", "pad": 0, "name": "USB Gamepad", "buttons": 12, "axes": 4, "hats": 1}));
        wait(&mut pads, &|p| !p.state.describe().is_empty());
        assert_eq!(pads.state.describe(), ["Pad 1: USB Gamepad (buttons: 12, axes: 4, hats: 1)"]);
        let mut keys = ControlKeys::default();
        keys.set_pad(Pad::Spectrum, "fire", Some(Binding::new(0, Input::Button(2))));
        keys.set_pad(Pad::Spectrum, "left", Some(Binding::new(0, Input::Hat(0, Way::Left))));
        keys.set_pad_key(Pad::Spectrum, Binding::new(0, Input::Button(9)), Some(egui::Key::Enter));
        pads.send(&json!({"cmd": "fake_pad", "pad": 0, "button": 2, "down": true}));
        pads.send(&json!({"cmd": "fake_pad", "pad": 0, "hat": 0, "x": -1, "y": 0}));
        pads.send(&json!({"cmd": "fake_pad", "pad": 0, "button": 9, "down": true}));
        wait(&mut pads, &|p| p.state.held(Binding::new(0, Input::Button(9))));
        let events = pads.events(Pad::Spectrum, &keys);
        let pressed: Vec<(egui::Key, bool)> = events.iter().filter_map(|e| match e {
            egui::Event::Key { key, pressed, .. } => Some((*key, *pressed)),
            _ => None,
        }).collect();
        let fire = crate::control_hints::stand_in(Pad::Spectrum, "fire").unwrap();
        let left = crate::control_hints::stand_in(Pad::Spectrum, "left").unwrap();
        assert!(pressed.contains(&(fire, true)) && pressed.contains(&(left, true)) && pressed.contains(&(egui::Key::Enter, true)), "{pressed:?}");
        assert_eq!(keys.control_for(Pad::Spectrum, fire), Some("fire"));
        assert!(pads.events(Pad::Spectrum, &keys).is_empty(), "nothing more till something changes");
        pads.send(&json!({"cmd": "fake_pad", "pad": 0, "button": 2, "down": false}));
        wait(&mut pads, &|p| !p.state.held(Binding::new(0, Input::Button(2))));
        let events = pads.events(Pad::Spectrum, &keys);
        assert!(matches!(events.as_slice(), [egui::Event::Key { key, pressed: false, .. }] if *key == fire), "{events:?}");
    }
}
