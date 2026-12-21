//! What the built-in Acorn machines (the BBC Micro and Master, the Electron and the Atom) share: the debugger's
//! side of a 6502 machine (breakpoints with their conditions and hit rules, watched writes, stepping), typing on
//! a keyboard matrix a key at a time, and what the panel asks of each machine.

use crate::m6502_cpu::Cpu;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What the panel needs of a machine.
pub trait Acorn: Send {
    /// The machine's name, as the panel and the debug console give it.
    fn name(&self) -> &'static str;
    /// Runs the frames due since last time, at the machine's own speed.
    fn catch_up(&mut self) -> Result<(), String>;
    /// Runs one frame (a fiftieth of a second), or until a breakpoint.
    fn frame(&mut self) -> Result<(), String>;
    /// The last whole picture: its width and height, and its pixels as RGBA.
    fn picture(&self) -> (usize, usize, &[u8]);
    /// How wide the picture is shown for its height.
    fn aspect(&self) -> f32;
    /// Keys from the computer: pressed or let go, as the machine's own keys.
    fn pc_key(&mut self, key: eframe::egui::Key, pressed: bool);
    /// The PC's Shift and Ctrl, held as the machine's.
    fn modifiers(&mut self, shift: bool, ctrl: bool);
    /// Lets go of every key, as when the screen loses the keyboard.
    fn release_all(&mut self);
    /// Text typed as the machine's keys would type it, after what's being typed already.
    fn type_text(&mut self, text: &str);
    /// Whether it's still typing something in.
    fn typing(&self) -> bool;
    /// The BREAK key (the Atom's is its own key too): a reset that keeps memory.
    fn break_key(&mut self);
    fn debug(&mut self) -> &mut Debugger;
    fn debug_ref(&self) -> &Debugger;
    fn cpu(&self) -> &Cpu;
    /// All 64K as the processor sees it now.
    fn memory(&self) -> Vec<u8>;
    /// Writes to RAM, for the trainer; anything that isn't RAM is let go.
    fn poke(&mut self, address: u16, bytes: &[u8]);
    /// Runs one instruction, or a whole JSR and what it calls, and stops again.
    fn step(&mut self) -> Result<(), String>;
    fn step_over(&mut self) -> Result<(), String>;
    /// Watched writes, from the source's watchpoints.
    fn set_watchpoints(&mut self, list: Vec<crate::watchpoints::Resolved>);
    /// RAM whose writes are stopped (the trainer's Block writes).
    fn set_blocked(&mut self, addresses: Vec<u16>);
    /// Sound: whether it can be heard, muting it, and letting a newer sound have the speakers.
    fn has_speaker(&self) -> bool;
    fn set_muted(&mut self, muted: bool);
    fn muted(&self) -> bool;
    fn hush(&self, on: bool);
    fn heard(&self) -> bool;
    /// The lines the program wrote to the debug console address since last asked.
    fn take_console(&mut self) -> Vec<String>;
    /// A second processor's registers and its 64K as it sees them, for the debugger (the BBC's Tube).
    fn second_cpu(&self) -> Option<&Cpu> {
        None
    }
    fn second_memory(&self) -> Option<Vec<u8>> {
        None
    }
    /// Something about the machine to show under its screen (the tape's place, say), if there is.
    fn status(&self) -> Option<String> {
        None
    }
    /// The tape: whether there's one, whether it loads fast, and changing that.
    fn has_tape(&self) -> bool {
        false
    }
    fn tape_fast(&self) -> bool {
        true
    }
    fn set_tape_fast(&mut self, _fast: bool) {}
    /// Whether its tape can go fast at all (the Atom's can't: its loader times the tones as they come).
    fn tape_can_be_fast(&self) -> bool {
        true
    }
    /// A tape played by hand rather than by the machine's motor (the Atom's): whether it's playing, if there is one.
    fn tape_playing(&self) -> Option<bool> {
        None
    }
    fn play_tape(&mut self, _on: bool) {}
    /// Puts in a tape chosen on the panel, from its file's name and bytes, for the machines that take one that way.
    fn insert_tape_file(&mut self, _name: &str, _bytes: &[u8]) -> Result<(), String> {
        Err(crate::i18n::tr("This machine doesn't take a tape from the panel.").into())
    }
    /// Whether a program has written to tape since the machine started.
    fn tape_written(&self) -> bool {
        false
    }
    /// What was written to tape, ready to save.
    fn written_tape(&self) -> Option<WrittenTape> {
        None
    }
    /// The disc in the drive: whether a program has changed it since it went in (or was last saved), its bytes as
    /// they are now, and noting that they've been saved.
    fn disc_changed(&self) -> bool {
        false
    }
    fn disc_bytes(&self) -> Option<Vec<u8>> {
        None
    }
    fn disc_saved(&mut self) {}
    /// One of its joysticks' controls ("left", "fire2" and so on, as `control_hints` names them) held or let go.
    fn joystick(&mut self, _control: &str, _pressed: bool) {}
    /// One of its joysticks' axes (0 left and right, 1 up and down) held where a game controller's stick is, -1 left
    /// or up to 1 right or down, or left to its keys again (None).
    fn analogue(&mut self, _stick: usize, _axis: usize, _at: Option<f32>) {}
}

/// What a program saved to tape: the whole tape as a UEF, and for the Atom each file on it as an .atm, by its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WrittenTape {
    pub uef: Vec<u8>,
    pub files: Vec<(String, Vec<u8>)>,
}

/// A 6502 machine's debugger: where it stops, why, and what it was asked.
#[derive(Default)]
pub struct Debugger {
    pub paused: bool,
    /// Where it stopped, if at a breakpoint or a step (rather than paused by hand).
    pub stopped: Option<u16>,
    pub stop_reason: Option<String>,
    pub breakpoints: BTreeSet<u16>,
    conditions: BTreeMap<u16, String>,
    labels: Option<std::sync::Arc<BTreeMap<String, i64>>>,
    /// Where a step over stops: the instruction after the JSR.
    pub once: Option<u16>,
    pub memory_before: Option<std::sync::Arc<Vec<u8>>>,
    pub watcher: crate::watchpoints::Watcher,
    hit_rules: BTreeMap<u16, crate::watchpoints::HitRule>,
    pub hit_counts: BTreeMap<u16, u64>,
    /// Instructions run since it last stopped, and frames since it started.
    pub instructions: u64,
    pub frames: u64,
}

impl Debugger {
    pub fn set_breakpoints(&mut self, addresses: impl IntoIterator<Item = u16>) {
        self.breakpoints = addresses.into_iter().collect();
    }

    pub fn set_conditions(&mut self, conditions: BTreeMap<u16, String>, labels: Option<std::sync::Arc<BTreeMap<String, i64>>>) {
        self.conditions = conditions;
        self.labels = labels;
    }

    pub fn set_hit_rules(&mut self, rules: BTreeMap<u16, crate::watchpoints::HitRule>) {
        self.hit_rules = rules;
    }

    pub fn hit_count(&self, address: u16) -> Option<u64> {
        self.hit_counts.get(&address).copied()
    }

    /// Watched writes (a 6502's reads can't be told from its dummy reads here, so only writes are watched): the
    /// ones kept, for the machine's bus to note.
    pub fn set_watchpoints(&mut self, list: Vec<crate::watchpoints::Resolved>, peek: &dyn Fn(u32) -> u8) -> Vec<crate::watchpoints::Resolved> {
        let list: Vec<_> = list.into_iter().filter(|w| w.access == crate::watchpoints::Access::Write).collect();
        self.watcher.set(list.clone(), peek);
        list
    }

    /// Before an instruction at `pc`: whether to stop there, and why (None for a plain breakpoint). `cpu` names
    /// the registers for a breakpoint's condition, `peek` reads memory.
    pub fn should_stop(&mut self, cpu: &Cpu, peek: &dyn Fn(u32) -> u8) -> Option<Option<String>> {
        let pc = cpu.pc;
        if self.once == Some(pc) {
            self.once = None;
            return Some(None);
        }
        if self.stopped.take() == Some(pc) || !self.breakpoints.contains(&pc) {
            return None;
        }
        let stop = match self.conditions.get(&pc) {
            Some(condition) => {
                let names = |name: &str| register(cpu, name);
                let wide = crate::debug_panel::Wide { names: &names, peek };
                match crate::debug_panel::eval_wide_little(condition, &wide, self.labels.as_deref()) {
                    Ok(0) => None,
                    Ok(_) => Some(Some(crate::i18n::tf!("Stopped because {condition}"))),
                    Err(problem) => Some(Some(crate::i18n::tf!("The condition {condition} couldn't be worked out: {problem}"))),
                }
            }
            None => Some(None),
        };
        match (stop, self.hit_rules.get(&pc).copied()) {
            (Some(reason), Some(rule)) => {
                let count = self.hit_counts.entry(pc).or_default();
                rule.reached(count).then(|| {
                    let count = *count;
                    reason.or_else(|| Some(crate::i18n::tf!("Stopped on its hit number {count}")))
                })
            }
            (stop, _) => stop,
        }
    }

    pub fn stop(&mut self, pc: u16, reason: Option<String>) {
        self.paused = true;
        self.stopped = Some(pc);
        self.stop_reason = reason;
    }

    pub fn carry_on(&mut self) {
        self.instructions = 0;
        self.stop_reason = None;
        self.paused = false;
    }

    /// Where it's stopped, in words, for the debugger panel.
    pub fn stop_words(&self, cpu: &Cpu, extra: Vec<String>) -> crate::remote_debug::Stop {
        let flags = cpu.status(false);
        let flag_names: String = [(7, 'N'), (6, 'V'), (3, 'D'), (2, 'I'), (1, 'Z'), (0, 'C')].iter().map(|(bit, name)| if flags & (1 << bit) != 0 { *name } else { '-' }).collect();
        let mut words = vec![format!("A {:02X}", cpu.a), format!("X {:02X}", cpu.x), format!("Y {:02X}", cpu.y), format!("SP {:02X}", cpu.s), format!("PC {:04X}", cpu.pc), format!("Flags {flag_names}")];
        words.extend(extra);
        crate::remote_debug::Stop { pc: cpu.pc, z80: None, words, reason: self.stop_reason.clone(), counts: Some((self.frames, self.instructions)), ..Default::default() }
    }
}

/// A register by name, for conditions: A, X, Y, S, P and PC.
pub fn register(cpu: &Cpu, name: &str) -> Option<i64> {
    Some(i64::from(match name.to_ascii_uppercase().as_str() {
        "A" => u16::from(cpu.a),
        "X" => u16::from(cpu.x),
        "Y" => u16::from(cpu.y),
        "S" | "SP" => u16::from(cpu.s),
        "P" => u16::from(cpu.status(false)),
        "PC" => cpu.pc,
        _ => return None,
    }))
}

/// Whether the opcode at an address calls a subroutine, for stepping over it.
pub fn is_call(opcode: u8) -> bool {
    opcode == 0x20
}

/// Typing on a keyboard matrix: each character's keys held for a few frames, then all let go for a few, so the
/// machine's keyboard scan sees every press, however quickly the next comes.
#[derive(Default)]
pub struct Typist<K: Clone> {
    queue: VecDeque<Vec<K>>,
    /// The keys down now, and the frames left of this press or of the gap after it.
    now: Option<(Vec<K>, u32, bool)>,
    pub hold_frames: u32,
    pub gap_frames: u32,
}

impl<K: Clone> Typist<K> {
    pub fn new(hold_frames: u32, gap_frames: u32) -> Typist<K> {
        Typist { queue: VecDeque::new(), now: None, hold_frames, gap_frames }
    }

    pub fn push(&mut self, keys: Vec<K>) {
        self.queue.push_back(keys);
    }

    pub fn busy(&self) -> bool {
        self.now.is_some() || !self.queue.is_empty()
    }

    pub fn clear(&mut self) {
        self.queue.clear();
        self.now = None;
    }

    /// A frame has begun: the keys to hold through it (none in a gap).
    pub fn frame(&mut self) -> Option<Vec<K>> {
        if self.now.is_none() {
            let keys = self.queue.pop_front()?;
            self.now = Some((keys, self.hold_frames, true));
        }
        let (keys, left, pressing) = self.now.as_mut()?;
        let held = pressing.then(|| keys.clone());
        *left = left.saturating_sub(1);
        if *left == 0 {
            if *pressing {
                *pressing = false;
                *left = self.gap_frames;
                if self.gap_frames == 0 {
                    self.now = None;
                }
            } else {
                self.now = None;
            }
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_holds_each_press_then_lets_go() {
        let mut typist: Typist<u8> = Typist::new(2, 1);
        typist.push(vec![1]);
        typist.push(vec![2, 3]);
        let frames: Vec<Option<Vec<u8>>> = (0..7).map(|_| typist.frame()).collect();
        assert_eq!(frames, vec![Some(vec![1]), Some(vec![1]), None, Some(vec![2, 3]), Some(vec![2, 3]), None, None]);
        assert!(!typist.busy());
    }

    #[test]
    fn breakpoints_stop_once_and_conditions_are_checked() {
        let mut debug = Debugger::default();
        debug.set_breakpoints([0x2000]);
        let mut cpu = Cpu { pc: 0x2000, a: 5, ..Cpu::default() };
        let peek = |_: u32| 0u8;
        assert_eq!(debug.should_stop(&cpu, &peek), Some(None));
        debug.stop(0x2000, None);
        debug.carry_on();
        assert_eq!(debug.should_stop(&cpu, &peek), None, "carrying on from it doesn't stop there again");
        let mut conditions = BTreeMap::new();
        conditions.insert(0x2000, "A == 6".to_string());
        debug.set_conditions(conditions, None);
        assert_eq!(debug.should_stop(&cpu, &peek), None);
        cpu.a = 6;
        assert!(debug.should_stop(&cpu, &peek).is_some_and(|r| r.is_some_and(|r| r.contains("A == 6"))));
        cpu.pc = 0x3000;
        debug.once = Some(0x3000);
        assert_eq!(debug.should_stop(&cpu, &peek), Some(None), "a step over's end");
    }
}
