//! Control hints for the built-in machines: which of the computer's keys are each machine's joystick, fire
//! buttons and console switches, said in a line under its screen and in a small box over it, and changeable in
//! a window of their own. The choices are kept in the settings file, one line for each key moved from where it
//! starts.
//!
//! The Atari 2600 and the Vectrex have joysticks of their own, which start on the arrow keys as Stella and vecx
//! have them. The Spectrum's is a Kempston joystick, and the ZX80's, ZX81's and Jupiter Ace's the keys their
//! games most often read (5, 6, 7 and 8 for the directions, 0 to fire); those start with no keys, since every key
//! types on them, and the arrows already type the cursor keys. A key given to a joystick there stops typing.
//! The BBC Micro's and Master's are their two analogue joysticks (the uPD7002's four channels, which a key moves to
//! the end and lets spring back) and their fire buttons, and start with no keys for the same reason.
//! The VZ200's are the keys its games most often read too (its cursor keys), with none to start with; the
//! Aquarius's are the Mini Expander's left hand controller, on the arrows (the Aquarius has no cursor keys) and Tab.
//! Game controllers ("pads") are read by the helper (see `pads`): any control can be put on a pad's button, stick or
//! hat as well as on a key, and a pad's buttons can be any of the machine's keys too. Consoles run by cores have a
//! RetroPad, whose buttons are put on keys and pads the same way.

use crate::pads::Binding;
use eframe::egui::{self, Key};

/// The built-in machines that have controls to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pad {
    Atari2600,
    Vectrex,
    Spectrum,
    Zx80,
    Zx81,
    JupiterAce,
    Bbc,
    Vz200,
    Aquarius,
    /// The machines run by cores in the window, whose keys are all typing until the joystick is switched on.
    Amiga,
    AtariSt,
    C64,
    /// The consoles run by cores (the Mega Drive, the Master System, the NES and the others): the RetroPad.
    Console,
}

impl Pad {
    pub const ALL: [Pad; 13] = [Pad::Atari2600, Pad::Vectrex, Pad::Spectrum, Pad::Zx80, Pad::Zx81, Pad::JupiterAce, Pad::Bbc, Pad::Vz200, Pad::Aquarius, Pad::Amiga, Pad::AtariSt, Pad::C64, Pad::Console];

    /// Whether its joystick is switched on and off, its keys typing while it's off (pads are always its joystick).
    pub fn switched(self) -> bool {
        matches!(self, Pad::Amiga | Pad::AtariSt | Pad::C64)
    }

    pub fn id(self) -> &'static str {
        match self {
            Pad::Atari2600 => "2600",
            Pad::Vectrex => "vectrex",
            Pad::Spectrum => "spectrum",
            Pad::Zx80 => "zx80",
            Pad::Zx81 => "zx81",
            Pad::JupiterAce => "ace",
            Pad::Bbc => "bbc",
            Pad::Vz200 => "vz200",
            Pad::Aquarius => "aquarius",
            Pad::Amiga => "amiga",
            Pad::AtariSt => "atarist",
            Pad::C64 => "c64",
            Pad::Console => "console",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Pad::Atari2600 => "Atari 2600",
            Pad::Vectrex => "Vectrex",
            Pad::Spectrum => "ZX Spectrum",
            Pad::Zx80 => "ZX80",
            Pad::Zx81 => "ZX81",
            Pad::JupiterAce => "Jupiter Ace",
            Pad::Bbc => "BBC Micro",
            Pad::Vz200 => "VZ200",
            Pad::Aquarius => "Aquarius",
            Pad::Amiga => "Amiga",
            Pad::AtariSt => "Atari ST",
            Pad::C64 => "Commodore 64",
            Pad::Console => "consoles",
        }
    }

    /// Each of the machine's controls: its id in the settings, what it's called, and the key it starts on.
    pub fn controls(self) -> &'static [(&'static str, &'static str, Option<Key>)] {
        match self {
            Pad::Atari2600 => &[
                ("up", "Left joystick up", Some(Key::ArrowUp)),
                ("down", "Left joystick down", Some(Key::ArrowDown)),
                ("left", "Left joystick left", Some(Key::ArrowLeft)),
                ("right", "Left joystick right", Some(Key::ArrowRight)),
                ("fire", "Left joystick fire", Some(Key::Space)),
                ("up2", "Right joystick up", Some(Key::Y)),
                ("down2", "Right joystick down", Some(Key::H)),
                ("left2", "Right joystick left", Some(Key::G)),
                ("right2", "Right joystick right", Some(Key::J)),
                ("fire2", "Right joystick fire", Some(Key::F)),
                ("reset", "Game Reset", Some(Key::Enter)),
                ("select", "Game Select", Some(Key::Backspace)),
            ],
            Pad::Vectrex => &[
                ("up", "Joystick up", Some(Key::ArrowUp)),
                ("down", "Joystick down", Some(Key::ArrowDown)),
                ("left", "Joystick left", Some(Key::ArrowLeft)),
                ("right", "Joystick right", Some(Key::ArrowRight)),
                ("button1", "Button 1", Some(Key::A)),
                ("button2", "Button 2", Some(Key::S)),
                ("button3", "Button 3", Some(Key::D)),
                ("button4", "Button 4", Some(Key::F)),
            ],
            Pad::Spectrum => &[
                ("up", "Kempston joystick up", None),
                ("down", "Kempston joystick down", None),
                ("left", "Kempston joystick left", None),
                ("right", "Kempston joystick right", None),
                ("fire", "Kempston joystick fire", None),
            ],
            Pad::Zx80 | Pad::Zx81 | Pad::JupiterAce => &[
                ("up", "Up (the 7 key)", None),
                ("down", "Down (the 6 key)", None),
                ("left", "Left (the 5 key)", None),
                ("right", "Right (the 8 key)", None),
                ("fire", "Fire (the 0 key)", None),
            ],
            Pad::Bbc => &[
                ("left", "Joystick 1 left", None),
                ("right", "Joystick 1 right", None),
                ("up", "Joystick 1 up", None),
                ("down", "Joystick 1 down", None),
                ("fire", "Joystick 1 fire button", None),
                ("left2", "Joystick 2 left", None),
                ("right2", "Joystick 2 right", None),
                ("up2", "Joystick 2 up", None),
                ("down2", "Joystick 2 down", None),
                ("fire2", "Joystick 2 fire button", None),
            ],
            Pad::Vz200 => &[
                ("up", "Up (CTRL and .)", None),
                ("down", "Down (CTRL and SPACE)", None),
                ("left", "Left (CTRL and M)", None),
                ("right", "Right (CTRL and ,)", None),
                ("fire", "Fire (SPACE)", None),
            ],
            Pad::Aquarius => &[
                ("up", "Hand controller up", Some(Key::ArrowUp)),
                ("down", "Hand controller down", Some(Key::ArrowDown)),
                ("left", "Hand controller left", Some(Key::ArrowLeft)),
                ("right", "Hand controller right", Some(Key::ArrowRight)),
                ("fire", "Hand controller's first button", Some(Key::Tab)),
                ("fire2", "Hand controller's second button", None),
            ],
            Pad::Amiga | Pad::AtariSt | Pad::C64 => &[
                ("on", "Joystick on and off (while on, these keys are the joystick, not typing)", Some(Key::F11)),
                ("up", "Joystick up", Some(Key::ArrowUp)),
                ("down", "Joystick down", Some(Key::ArrowDown)),
                ("left", "Joystick left", Some(Key::ArrowLeft)),
                ("right", "Joystick right", Some(Key::ArrowRight)),
                ("fire", "Fire", Some(Key::Space)),
                ("fire2", "Second fire button", None),
            ],
            // As the keys were before they could be chosen: Z and X B and A, A and S Y and X, Enter Start (and
            // Shift Select, always).
            Pad::Console => &[
                ("up", "D-pad up", Some(Key::ArrowUp)),
                ("down", "D-pad down", Some(Key::ArrowDown)),
                ("left", "D-pad left", Some(Key::ArrowLeft)),
                ("right", "D-pad right", Some(Key::ArrowRight)),
                ("b", "B", Some(Key::Z)),
                ("a", "A", Some(Key::X)),
                ("y", "Y", Some(Key::A)),
                ("x", "X", Some(Key::S)),
                ("l", "L", None),
                ("r", "R", None),
                ("select", "Select (Shift too)", None),
                ("start", "Start", Some(Key::Enter)),
            ],
        }
    }

    /// The machine's own keys, as the computer's keyboard types them, for the hints.
    fn own_keys(self) -> &'static str {
        match self {
            Pad::Atari2600 | Pad::Vectrex => "",
            Pad::Spectrum => "Typing goes to the Spectrum: Ctrl is Symbol Shift, Esc is Break, Backspace deletes, and the arrows are its cursor keys (and a cursor joystick).",
            Pad::Zx80 => "Typing goes to the ZX80: Shift is its SHIFT, Backspace rubs out, the arrows move the cursor, and Esc or Space is BREAK.",
            Pad::Zx81 => "Typing goes to the ZX81: Shift is its SHIFT, Backspace rubs out, the arrows move the cursor, and Esc or Space is BREAK.",
            Pad::JupiterAce => "Typing goes to the Jupiter Ace: Shift is its SHIFT, Ctrl or Alt its SYMBOL SHIFT, Backspace deletes, the arrows move the cursor and Esc is BREAK.",
            Pad::Bbc => "Typing goes to the BBC Micro: the keys are where they are on its keyboard, F12 is BREAK and End is COPY.",
            Pad::Vz200 => "Typing goes to the VZ: Shift is its SHIFT, Ctrl its CTRL, Backspace is RUBOUT, the arrows move the cursor and Esc is BREAK.",
            Pad::Aquarius => "Typing goes to the Aquarius: Shift is its SHIFT, Ctrl its CTL, Backspace rubs out and Esc is CTL and C, which stops a program.",
            Pad::Amiga | Pad::AtariSt | Pad::C64 => "Typing goes to the machine, until its joystick is switched on.",
            Pad::Console => "",
        }
    }
}

/// The keys chosen for every machine's controls: only those moved from where they start are kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ControlKeys {
    /// (machine, control id) to the key it's on now, None for none.
    moved: Vec<((Pad, &'static str), Option<Key>)>,
    /// The machines whose joystick is switched on (those that switch it: the Amiga, the ST and the C64).
    on: Vec<Pad>,
    /// (machine, control id) to the pad input it's on. Controls start on none.
    pads: Vec<((Pad, &'static str), Binding)>,
    /// Pad inputs that are one of the machine's keys.
    pad_keys: Vec<(Pad, Binding, Key)>,
}

/// The keys no keyboard has, which stand in for a machine's controls when they're pressed on a pad: F21 for its
/// first control, F22 its second and so on. The machines' panels take them as they take the controls' own keys.
const STAND_INS: [Key; 15] = [Key::F21, Key::F22, Key::F23, Key::F24, Key::F25, Key::F26, Key::F27, Key::F28, Key::F29, Key::F30, Key::F31, Key::F32, Key::F33, Key::F34, Key::F35];

/// The key standing in for a machine's control (by its place among the machine's controls).
pub fn stand_in(pad: Pad, control: &str) -> Option<Key> {
    pad.controls().iter().position(|(id, ..)| *id == control).and_then(|at| STAND_INS.get(at).copied())
}

impl ControlKeys {
    /// The key a control is on.
    pub fn key(&self, pad: Pad, control: &str) -> Option<Key> {
        if let Some((_, key)) = self.moved.iter().find(|((p, c), _)| *p == pad && *c == control) {
            return *key;
        }
        pad.controls().iter().find(|(id, ..)| *id == control).and_then(|(_, _, key)| *key)
    }

    /// The control a key is on, if any; a control's stand-in key (see `stand_in`) is always that control's.
    pub fn control_for(&self, pad: Pad, key: Key) -> Option<&'static str> {
        if let Some(at) = STAND_INS.iter().position(|k| *k == key) {
            return pad.controls().get(at).map(|(id, ..)| *id);
        }
        pad.controls().iter().map(|(id, ..)| *id).find(|id| self.key(pad, id) == Some(key))
    }

    /// Every key that is one of a machine's controls: those on the keyboard, and the stand-ins of those on a pad.
    pub fn keys_of(&self, pad: Pad) -> Vec<Key> {
        let keyboard = pad.controls().iter().filter_map(|(id, ..)| self.key(pad, id));
        keyboard.chain(self.pads.iter().filter(|((p, _), _)| *p == pad).filter_map(|((_, control), _)| stand_in(pad, control))).collect()
    }

    /// The pad input a control is on.
    pub fn pad_binding(&self, pad: Pad, control: &str) -> Option<Binding> {
        self.pads.iter().find(|((p, c), _)| *p == pad && *c == control).map(|(_, b)| *b)
    }

    /// Puts a control on a pad input (or none). An input is only one control's or key's, so it's taken off others.
    pub fn set_pad(&mut self, pad: Pad, control: &'static str, binding: Option<Binding>) {
        self.pads.retain(|((p, c), b)| *p != pad || (*c != control && Some(*b) != binding));
        if let Some(binding) = binding {
            self.pad_keys.retain(|(p, b, _)| *p != pad || *b != binding);
            self.pads.push(((pad, control), binding));
        }
    }

    /// The pad inputs that are the machine's keys, and their keys.
    pub fn pad_keys(&self, pad: Pad) -> Vec<(Binding, Key)> {
        self.pad_keys.iter().filter(|(p, ..)| *p == pad).map(|(_, b, k)| (*b, *k)).collect()
    }

    /// Makes a pad input one of the machine's keys (or no key), taking it off any control it was.
    pub fn set_pad_key(&mut self, pad: Pad, binding: Binding, key: Option<Key>) {
        self.pad_keys.retain(|(p, b, _)| *p != pad || *b != binding);
        if let Some(key) = key {
            self.pads.retain(|((p, _), b)| *p != pad || *b != binding);
            self.pad_keys.push((pad, binding, key));
        }
    }

    /// The keys a pad input presses on a machine: the stand-in of the control on it, or the key it's been made.
    pub fn keys_for_binding(&self, pad: Pad, binding: Binding) -> Vec<Key> {
        let controls = self.pads.iter().filter(|((p, _), b)| *p == pad && *b == binding).filter_map(|((_, control), _)| stand_in(pad, control));
        controls.chain(self.pad_keys.iter().filter(|(p, b, _)| *p == pad && *b == binding).map(|(.., k)| *k)).collect()
    }

    /// Where an analogue pair of controls (left and right, say) is, if either is on a pad's stick: see
    /// `PadState::analogue`.
    pub fn analogue(&self, state: &crate::pads::PadState, pad: Pad, less: &str, more: &str) -> Option<f32> {
        state.analogue(self.pad_binding(pad, less), self.pad_binding(pad, more))
    }

    /// Puts a control on a key (or on none). A key can be only one control's, so any other on it is taken off.
    pub fn set(&mut self, pad: Pad, control: &'static str, key: Option<Key>) {
        if let Some(key) = key {
            for (other, ..) in pad.controls() {
                if *other != control && self.key(pad, other) == Some(key) {
                    self.put(pad, other, None);
                }
            }
        }
        self.put(pad, control, key);
    }

    fn put(&mut self, pad: Pad, control: &'static str, key: Option<Key>) {
        self.moved.retain(|((p, c), _)| !(*p == pad && *c == control));
        let start = pad.controls().iter().find(|(id, ..)| *id == control).and_then(|(_, _, key)| *key);
        if key != start {
            self.moved.push(((pad, control), key));
        }
    }

    /// Whether a machine's joystick is switched on.
    pub fn is_on(&self, pad: Pad) -> bool {
        self.on.contains(&pad)
    }

    pub fn set_on(&mut self, pad: Pad, on: bool) {
        self.on.retain(|p| *p != pad);
        if on {
            self.on.push(pad);
        }
    }

    /// The keys that are a core's joystick, each with its RetroPad button: B to fire (as PUAE, Hatari and VICE
    /// have it), A the second button; for a console, its RetroPad's buttons. With `keyboard` false, only the
    /// stand-ins for pad inputs (a computer's joystick switched off still has its pad).
    pub fn joystick(&self, pad: Pad, keyboard: bool) -> Vec<(Key, u16)> {
        let bits: &[(&str, u16)] = if pad == Pad::Console {
            &[("b", 0), ("y", 1), ("select", 2), ("start", 3), ("up", 4), ("down", 5), ("left", 6), ("right", 7), ("a", 8), ("x", 9), ("l", 10), ("r", 11)]
        } else {
            &[("up", 4), ("down", 5), ("left", 6), ("right", 7), ("fire", 0), ("fire2", 8)]
        };
        let keys = bits.iter().filter(|_| keyboard).filter_map(|(id, bit)| self.key(pad, id).map(|key| (key, *bit)));
        let stand_ins = bits.iter().filter(|(id, _)| self.pad_binding(pad, id).is_some()).filter_map(|(id, bit)| stand_in(pad, id).map(|key| (key, *bit)));
        keys.chain(stand_ins).collect()
    }

    /// Every control of a machine back on the key it starts on, and off the pads.
    pub fn reset(&mut self, pad: Pad) {
        self.moved.retain(|((p, _), _)| *p != pad);
        self.pads.retain(|((p, _), _)| *p != pad);
        self.pad_keys.retain(|(p, ..)| *p != pad);
    }

    pub fn to_settings(&self) -> String {
        let moved: String = self.moved.iter().map(|((pad, control), key)| format!("control_key={}.{control}={}\n", pad.id(), key.map_or("none", |k| k.name()))).collect();
        let pads: String = self.pads.iter().map(|((pad, control), binding)| format!("control_pad={}.{control}={}\n", pad.id(), binding.to_text())).collect();
        let pad_keys: String = self.pad_keys.iter().map(|(pad, binding, key)| format!("pad_key={}.{}={}\n", pad.id(), binding.to_text(), key.name())).collect();
        moved + self.on.iter().map(|pad| format!("joystick_on={}\n", pad.id())).collect::<String>().as_str() + pads.as_str() + pad_keys.as_str()
    }

    pub fn from_settings(text: &str) -> Self {
        let mut keys = Self::default();
        for id in text.lines().filter_map(|line| line.strip_prefix("joystick_on=")) {
            if let Some(pad) = Pad::ALL.into_iter().find(|p| p.id() == id) {
                keys.set_on(pad, true);
            }
        }
        for value in text.lines().filter_map(|line| line.strip_prefix("control_key=")) {
            let Some((place, key)) = value.split_once('=') else { continue };
            let Some((pad, control)) = place.split_once('.') else { continue };
            let Some(pad) = Pad::ALL.into_iter().find(|p| p.id() == pad) else { continue };
            let Some((control, ..)) = pad.controls().iter().find(|(id, ..)| *id == control) else { continue };
            let key = if key == "none" {
                None
            } else {
                match Key::from_name(key) {
                    Some(key) => Some(key),
                    None => continue,
                }
            };
            keys.put(pad, control, key);
        }
        for value in text.lines().filter_map(|line| line.strip_prefix("control_pad=")) {
            let Some((place, binding)) = value.split_once('=') else { continue };
            let Some((pad, control)) = place.split_once('.') else { continue };
            let Some(pad) = Pad::ALL.into_iter().find(|p| p.id() == pad) else { continue };
            let (Some((control, ..)), Some(binding)) = (pad.controls().iter().find(|(id, ..)| *id == control), Binding::from_text(binding)) else { continue };
            keys.set_pad(pad, control, Some(binding));
        }
        for value in text.lines().filter_map(|line| line.strip_prefix("pad_key=")) {
            let Some((place, key)) = value.rsplit_once('=') else { continue };
            let Some((pad, binding)) = place.split_once('.') else { continue };
            let Some(pad) = Pad::ALL.into_iter().find(|p| p.id() == pad) else { continue };
            let (Some(binding), Some(key)) = (Binding::from_text(binding), Key::from_name(key)) else { continue };
            keys.set_pad_key(pad, binding, Some(key));
        }
        keys
    }

    /// The controls as words: each key and what it is, for the line under the screen and the box over it.
    pub fn hint(&self, pad: Pad) -> String {
        let shown: Vec<String> = pad.controls().iter().filter_map(|(id, label, _)| self.key(pad, id).map(|key| crate::i18n::tf!("{} {}", key_name(key), crate::i18n::tr(label)))).collect();
        let mut words = String::from(crate::i18n::tr(pad.own_keys()));
        if !words.is_empty() {
            words.push(' ');
        }
        let on_pad: Vec<String> = pad.controls().iter().filter_map(|(id, label, _)| self.pad_binding(pad, id).map(|b| crate::i18n::tf!("{} {}", b.name(), crate::i18n::tr(label)))).chain(self.pad_keys(pad).into_iter().map(|(b, key)| crate::i18n::tf!("{} the {} key", b.name(), key_name(key)))).collect();
        if shown.is_empty() && on_pad.is_empty() {
            words.push_str(crate::i18n::tr("No keys are its joystick: Controls\u{2026} chooses some."));
        } else if !shown.is_empty() {
            words.push_str(&crate::i18n::tf!("{}.", shown.join(", ")));
        }
        if !on_pad.is_empty() {
            if !shown.is_empty() {
                words.push(' ');
            }
            words.push_str(&crate::i18n::tf!("On the game controller: {}.", on_pad.join(", ")));
        }
        words
    }
}

/// A key's name as it's printed on the keyboard.
pub fn key_name(key: Key) -> String {
    match key {
        Key::ArrowUp => "\u{2191}".into(),
        Key::ArrowDown => "\u{2193}".into(),
        Key::ArrowLeft => "\u{2190}".into(),
        Key::ArrowRight => "\u{2192}".into(),
        other => crate::i18n::tr(other.name()).into(),
    }
}

/// What the controls window is waiting for: a key for a control, a pad input for a control, or a pad input and
/// then a key, to make the input that key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    Key(&'static str),
    Pad(&'static str),
    PadForKey,
    KeyForPad(Binding),
}

/// The controls window: which machine's, and what it's waiting for, if anything.
pub struct Editor {
    pub pad: Pad,
    waiting: Option<Waiting>,
}

impl Editor {
    pub fn new(pad: Pad) -> Self {
        Self { pad, waiting: None }
    }

    /// Takes in a key or a pad input, if one's being waited for and has been pressed. Gives back whether anything
    /// changed.
    fn take_pressed(&mut self, ctx: &egui::Context, keys: &mut ControlKeys, pads: &mut crate::pads::Pads) -> bool {
        let Some(waiting) = self.waiting else {
            pads.state.forget_pressed();
            return false;
        };
        let pad = self.pad;
        if let Waiting::Pad(_) | Waiting::PadForKey = waiting {
            let escape = ctx.input(|i| i.key_pressed(Key::Escape));
            if escape {
                self.waiting = None;
                ctx.input_mut(|i| i.events.clear());
                return false;
            }
            let Some(binding) = pads.state.take_pressed() else { return false };
            match waiting {
                Waiting::Pad(control) => {
                    keys.set_pad(pad, control, Some(binding));
                    self.waiting = None;
                    return true;
                }
                _ => {
                    self.waiting = Some(Waiting::KeyForPad(binding));
                    return false;
                }
            }
        }
        let pressed = ctx.input(|i| i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, pressed: true, repeat: false, .. } => Some(*key),
            _ => None,
        }));
        let Some(key) = pressed else { return false };
        self.waiting = None;
        ctx.input_mut(|i| i.events.clear());
        if key == Key::Escape {
            return false;
        }
        match waiting {
            Waiting::Key(control) => keys.set(pad, control, Some(key)),
            Waiting::KeyForPad(binding) => keys.set_pad_key(pad, binding, Some(key)),
            _ => {}
        }
        true
    }

    /// Draws the window. Gives back whether a key was changed, and whether it's still open.
    pub fn show(&mut self, ctx: &egui::Context, keys: &mut ControlKeys, pads: &mut crate::pads::Pads) -> (bool, bool) {
        pads.want();
        pads.pump();
        let mut changed = self.take_pressed(ctx, keys, pads);
        // Pads are watched while the window's open, so what's pressed is seen at once.
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        let mut open = true;
        let pad = self.pad;
        let waiting = self.waiting;
        crate::fit::Dialog::new(crate::i18n::tf!("Controls of the {}", crate::i18n::tr(pad.name()))).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label(crate::i18n::tr("Click a control's key, then press the key it's to be on; or click its game controller input, then press a button or push a stick or hat on the pad. Esc leaves it as it was."));
            ui.add_space(6.0);
            egui::Grid::new("control-keys").num_columns(5).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.label(egui::RichText::new(crate::i18n::tr("Key")).strong());
                ui.label("");
                ui.label(egui::RichText::new(crate::i18n::tr("Game controller")).strong());
                ui.end_row();
                for (id, label, _) in pad.controls() {
                    ui.label(crate::i18n::tr(label));
                    let shown = if waiting == Some(Waiting::Key(id)) {
                        crate::i18n::tr("Press a key\u{2026}").to_string()
                    } else {
                        keys.key(pad, id).map_or_else(|| crate::i18n::tr("None").to_string(), key_name)
                    };
                    if ui.button(shown).clicked() {
                        self.waiting = Some(Waiting::Key(id));
                    }
                    if keys.key(pad, id).is_some() {
                        if ui.small_button(crate::i18n::tr("None")).on_hover_text(crate::i18n::tr("Takes the key off this control")).clicked() {
                            keys.set(pad, id, None);
                            changed = true;
                        }
                    } else {
                        ui.label("");
                    }
                    ui.horizontal(|ui| {
                        let shown = if waiting == Some(Waiting::Pad(id)) {
                            crate::i18n::tr("Press on the pad\u{2026}").to_string()
                        } else {
                            keys.pad_binding(pad, id).map_or_else(|| crate::i18n::tr("None").to_string(), Binding::name)
                        };
                        if ui.button(shown).clicked() {
                            pads.state.forget_pressed();
                            self.waiting = Some(Waiting::Pad(id));
                        }
                        if keys.pad_binding(pad, id).is_some() && ui.small_button(crate::i18n::tr("None")).on_hover_text(crate::i18n::tr("Takes the game controller off this control")).clicked() {
                            keys.set_pad(pad, id, None);
                            changed = true;
                        }
                    });
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            ui.label(egui::RichText::new(crate::i18n::tr("Game controller buttons as the machine's keys")).strong());
            let pad_keys = keys.pad_keys(pad);
            if pad_keys.is_empty() {
                ui.label(crate::i18n::tr("None yet: any button, or a stick or hat pushed one way, can be any of the machine's keys."));
            }
            for (binding, key) in pad_keys {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tf!("{} is the {} key", binding.name(), key_name(key)));
                    if ui.small_button(crate::i18n::tr("Remove")).clicked() {
                        keys.set_pad_key(pad, binding, None);
                        changed = true;
                    }
                });
            }
            let adding = match waiting {
                Some(Waiting::PadForKey) => crate::i18n::tr("Press on the pad\u{2026}").to_string(),
                Some(Waiting::KeyForPad(binding)) => crate::i18n::tf!("{}: now press a key\u{2026}", binding.name()),
                _ => crate::i18n::tr("Add a button as a key\u{2026}").to_string(),
            };
            if ui.button(adding).clicked() {
                pads.state.forget_pressed();
                self.waiting = Some(Waiting::PadForKey);
            }
            ui.add_space(8.0);
            // What's there, and what's pressed now, so a pad can be seen working before it's used.
            if let Some(problem) = &pads.problem {
                ui.label(egui::RichText::new(problem.as_str()).color(crate::theme::text_faint()));
                if ui.small_button(crate::i18n::tr("Try again")).clicked() {
                    pads.retry();
                }
            } else if !pads.reading() {
                ui.label(egui::RichText::new(crate::i18n::tr("Looking for game controllers\u{2026}")).color(crate::theme::text_faint()));
            } else {
                let there = pads.state.describe();
                if there.is_empty() {
                    ui.label(egui::RichText::new(crate::i18n::tr("No game controller is plugged in.")).color(crate::theme::text_faint()));
                }
                for line in there {
                    ui.label(egui::RichText::new(line).color(crate::theme::text_faint()));
                }
                let held: Vec<String> = pads.state.all_held().into_iter().map(Binding::name).collect();
                if !held.is_empty() {
                    ui.label(crate::i18n::tf!("Pressed now: {}", held.join(", ")));
                }
            }
            ui.add_space(6.0);
            if ui.button(crate::i18n::tr("Keys as they started")).on_hover_text(crate::i18n::tr("Every control back on the key it started on, and nothing on the game controller")).clicked() {
                keys.reset(pad);
                changed = true;
            }
        });
        (changed, open)
    }
}

/// The small box of hints drawn over a machine's screen, in its top left corner.
pub fn overlay(ui: &egui::Ui, screen: egui::Rect, words: &str) {
    let painter = ui.painter_at(screen);
    let font = egui::FontId::proportional(12.0);
    let wrap = (screen.width() - 16.0).max(80.0);
    let galley = painter.layout(words.to_string(), font, egui::Color32::WHITE, wrap);
    let rect = egui::Rect::from_min_size(screen.min + egui::vec2(6.0, 6.0), galley.size() + egui::vec2(8.0, 6.0));
    painter.rect_filled(rect, 4.0, egui::Color32::from_black_alpha(190));
    painter.galley(rect.min + egui::vec2(4.0, 3.0), galley, egui::Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cores_joystick_is_switched_its_keys_chosen_and_both_kept() {
        let mut keys = ControlKeys::default();
        assert!(!keys.is_on(Pad::Amiga), "typing to start with");
        assert_eq!(keys.key(Pad::Amiga, "on"), Some(Key::F11));
        assert_eq!(keys.joystick(Pad::Amiga, true), vec![(Key::ArrowUp, 4), (Key::ArrowDown, 5), (Key::ArrowLeft, 6), (Key::ArrowRight, 7), (Key::Space, 0)]);
        keys.set(Pad::Amiga, "fire", Some(Key::Insert));
        keys.set(Pad::Amiga, "fire2", Some(Key::Delete));
        keys.set_on(Pad::Amiga, true);
        let kept = ControlKeys::from_settings(&keys.to_settings());
        assert_eq!(kept, keys);
        assert!(kept.is_on(Pad::Amiga) && !kept.is_on(Pad::AtariSt));
        assert!(kept.joystick(Pad::Amiga, true).contains(&(Key::Insert, 0)) && kept.joystick(Pad::Amiga, true).contains(&(Key::Delete, 8)));
    }

    #[test]
    fn controls_start_on_their_keys_and_move_to_others() {
        let mut keys = ControlKeys::default();
        assert_eq!(keys.key(Pad::Atari2600, "fire"), Some(Key::Space));
        assert_eq!(keys.control_for(Pad::Atari2600, Key::ArrowLeft), Some("left"));
        assert_eq!(keys.key(Pad::Spectrum, "fire"), None, "the Spectrum's joystick starts with no keys");
        keys.set(Pad::Atari2600, "fire", Some(Key::Z));
        assert_eq!(keys.control_for(Pad::Atari2600, Key::Z), Some("fire"));
        assert_eq!(keys.control_for(Pad::Atari2600, Key::Space), None);
        // A key already a control's moves from it.
        keys.set(Pad::Atari2600, "reset", Some(Key::Z));
        assert_eq!(keys.key(Pad::Atari2600, "fire"), None);
        assert_eq!(keys.control_for(Pad::Atari2600, Key::Z), Some("reset"));
        // Each machine's are its own.
        assert_eq!(keys.key(Pad::Vectrex, "button4"), Some(Key::F));
        keys.reset(Pad::Atari2600);
        assert_eq!(keys, ControlKeys::default());
    }

    #[test]
    fn the_keys_chosen_survive_the_settings_file() {
        let mut keys = ControlKeys::default();
        keys.set(Pad::Spectrum, "fire", Some(Key::Space));
        keys.set(Pad::Spectrum, "up", Some(Key::Q));
        keys.set(Pad::Vectrex, "button1", None);
        keys.set(Pad::Zx81, "left", Some(Key::ArrowLeft));
        let text = keys.to_settings();
        assert!(text.contains("control_key=spectrum.fire=Space\n") && text.contains("control_key=vectrex.button1=none\n"), "{text}");
        let back = ControlKeys::from_settings(&format!("theme=dark\n{text}control_key=nonsense.up=Q\ncontrol_key=2600.up=NoSuchKey\n"));
        assert_eq!(back, keys);
        assert_eq!(keys.to_settings().lines().count(), 4, "keys left where they start aren't written");
    }

    #[test]
    fn the_hint_says_every_key_and_what_it_does() {
        let mut keys = ControlKeys::default();
        let hint = keys.hint(Pad::Atari2600);
        assert!(hint.starts_with("\u{2191} Left joystick up, \u{2193} Left joystick down"), "{hint}");
        assert!(hint.contains("Space Left joystick fire") && hint.ends_with("Backspace Game Select."), "{hint}");
        let hint = keys.hint(Pad::Zx81);
        assert!(hint.starts_with("Typing goes to the ZX81") && hint.contains("No keys are its joystick"), "{hint}");
        keys.set(Pad::Zx81, "fire", Some(Key::Space));
        assert!(keys.hint(Pad::Zx81).ends_with("Space Fire (the 0 key)."));
        // The BBC's two joysticks start with no keys, every key typing on it.
        assert!(keys.hint(Pad::Bbc).contains("No keys are its joystick"));
        keys.set(Pad::Bbc, "left", Some(Key::ArrowLeft));
        keys.set(Pad::Bbc, "fire2", Some(Key::Space));
        let hint = keys.hint(Pad::Bbc);
        assert!(hint.starts_with("Typing goes to the BBC Micro") && hint.ends_with("\u{2190} Joystick 1 left, Space Joystick 2 fire button."), "{hint}");
        assert_eq!(ControlKeys::from_settings(&keys.to_settings()), keys);
    }

    #[test]
    fn controls_go_on_a_pads_inputs_and_its_buttons_can_be_keys() {
        use crate::pads::{Binding, Input, Way};
        let mut keys = ControlKeys::default();
        let fire = Binding::new(0, Input::Button(0));
        let up = Binding::new(0, Input::Axis(1, false));
        keys.set_pad(Pad::Amiga, "fire", Some(fire));
        keys.set_pad(Pad::Amiga, "up", Some(up));
        keys.set_pad(Pad::Bbc, "left", Some(Binding::new(1, Input::Hat(0, Way::Left))));
        keys.set_pad_key(Pad::Amiga, Binding::new(0, Input::Button(5)), Some(Key::F1));
        assert_eq!(keys.pad_binding(Pad::Amiga, "fire"), Some(fire));
        // The stand-ins for the pad's controls are the core's joystick even while its keys are typing.
        let fire_key = stand_in(Pad::Amiga, "fire").unwrap();
        assert_eq!(keys.joystick(Pad::Amiga, false), vec![(stand_in(Pad::Amiga, "up").unwrap(), 4), (fire_key, 0)]);
        assert!(keys.joystick(Pad::Amiga, true).contains(&(Key::Space, 0)) && keys.joystick(Pad::Amiga, true).contains(&(fire_key, 0)));
        assert_eq!(keys.control_for(Pad::Amiga, fire_key), Some("fire"));
        assert_eq!(keys.keys_for_binding(Pad::Amiga, fire), vec![fire_key]);
        assert_eq!(keys.keys_for_binding(Pad::Amiga, Binding::new(0, Input::Button(5))), vec![Key::F1]);
        assert!(keys.keys_for_binding(Pad::C64, fire).is_empty(), "each machine's are its own");
        // An input is one control's or one key's: put on another, it leaves the first.
        keys.set_pad(Pad::Amiga, "fire2", Some(fire));
        assert_eq!(keys.pad_binding(Pad::Amiga, "fire"), None);
        keys.set_pad_key(Pad::Amiga, fire, Some(Key::Enter));
        assert_eq!(keys.pad_binding(Pad::Amiga, "fire2"), None);
        assert_eq!(keys.keys_for_binding(Pad::Amiga, fire), vec![Key::Enter]);
        let text = keys.to_settings();
        assert!(text.contains("control_pad=amiga.up=0.a1-\n") && text.contains("pad_key=amiga.0.b0=Enter\n"), "{text}");
        let kept = ControlKeys::from_settings(&format!("{text}control_pad=amiga.nonsense=0.b1\ncontrol_pad=amiga.up=rubbish\npad_key=amiga.0.b1=NoSuchKey\n"));
        assert_eq!(kept, keys);
        assert!(keys.hint(Pad::Bbc).contains("On the game controller: Pad 2 Hat 1 left Joystick 1 left."), "{}", keys.hint(Pad::Bbc));
        keys.reset(Pad::Amiga);
        assert!(keys.pad_keys(Pad::Amiga).is_empty() && keys.pad_binding(Pad::Amiga, "up").is_none());
    }

    #[test]
    fn a_consoles_retropad_starts_on_the_keys_it_always_had() {
        let keys = ControlKeys::default();
        let pad = keys.joystick(Pad::Console, true);
        for (key, bit) in [(Key::Z, 0), (Key::A, 1), (Key::Enter, 3), (Key::ArrowUp, 4), (Key::ArrowDown, 5), (Key::ArrowLeft, 6), (Key::ArrowRight, 7), (Key::X, 8), (Key::S, 9)] {
            assert!(pad.contains(&(key, bit)), "{key:?}");
        }
        assert!(Pad::ALL.iter().all(|p| p.controls().len() <= STAND_INS.len()), "every control has a stand-in");
        assert!(!Pad::Console.switched() && Pad::C64.switched());
    }
}
