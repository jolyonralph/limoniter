//! The IBM PC and XT keyboard (the 83-key Model F): scan code set 1, sent a byte at a time over its clock and data
//! lines into the system board's shift register (see `ppi`), which raises IRQ 1. Written for Limoniter from the IBM
//! PC and XT Technical References' keyboard chapter; no emulator's code.
//!
//! What's built: a key down sends its code and a key up the code with bit 7 set; each byte takes about a
//! millisecond to send and waits while the shift register is full or held clear; the keyboard keeps up to 20 bytes
//! and sends FFh when that overflows; holding the clock line low for 20 ms or more resets it, and once the line is let
//! go it sends AAh, as the BIOS's power-on test expects. Typematic repeat is left to the host's own key repeat.

use std::collections::VecDeque;

use super::ppi::Ppi;

/// How long one byte takes to send, µs (nine bits at about 10 kHz, and the gaps).
pub const BYTE_US: f64 = 1000.0;
/// How long the clock must be held low to reset the keyboard, µs.
pub const RESET_US: f64 = 20_000.0;
/// How long after a reset the keyboard sends AAh, µs.
pub const SELF_TEST_US: f64 = 2_000.0;
const BUFFER: usize = 20;

pub const LEFT_SHIFT: u8 = 0x2A;
pub const RIGHT_SHIFT: u8 = 0x36;
pub const CTRL: u8 = 0x1D;
pub const ALT: u8 = 0x38;
pub const CAPS_LOCK: u8 = 0x3A;
pub const NUM_LOCK: u8 = 0x45;
pub const SCROLL_LOCK: u8 = 0x46;

#[derive(Clone, Debug, Default)]
pub struct Keyboard {
    buffer: VecDeque<u8>,
    /// The byte being sent and how long until it arrives.
    sending: Option<(u8, f64)>,
    held_for: f64,
    /// A reset happened; AAh goes once the clock is let go and the self-test time has passed.
    reset_wait: Option<f64>,
    pub bytes_sent: u64,
}

impl Keyboard {
    /// A key's code (set 1, without bit 7) went down or up.
    pub fn key(&mut self, code: u8, down: bool) {
        let byte = if down { code & 0x7F } else { code | 0x80 };
        if self.buffer.len() >= BUFFER {
            // The overrun code takes the last place.
            if let Some(last) = self.buffer.back_mut() {
                *last = 0xFF;
            }
            return;
        }
        self.buffer.push_back(byte);
    }

    /// Bytes waiting to be sent.
    pub fn waiting(&self) -> usize {
        self.buffer.len() + usize::from(self.sending.is_some())
    }

    /// Moves the keyboard on by `us` microseconds, talking to the board through its PPI.
    pub fn update(&mut self, ppi: &mut Ppi, us: f64) {
        if ppi.keyboard_clock_held() {
            // A byte being sent is abandoned and sent again later.
            if let Some((byte, _)) = self.sending.take() {
                self.buffer.push_front(byte);
            }
            self.held_for += us;
            if self.held_for >= RESET_US && self.reset_wait.is_none() {
                self.buffer.clear();
                self.reset_wait = Some(SELF_TEST_US);
            }
            return;
        }
        self.held_for = 0.0;
        if let Some(left) = self.reset_wait.as_mut() {
            *left -= us;
            if *left > 0.0 {
                return;
            }
            self.reset_wait = None;
            self.buffer.push_front(0xAA);
        }
        if self.sending.is_none()
            && ppi.keyboard_ready()
            && let Some(byte) = self.buffer.pop_front()
        {
            self.sending = Some((byte, BYTE_US));
        }
        if let Some((byte, left)) = self.sending.as_mut() {
            *left -= us;
            if *left <= 0.0 {
                let byte = *byte;
                self.sending = None;
                if ppi.keyboard_ready() {
                    ppi.receive(byte);
                    self.bytes_sent += 1;
                } else {
                    self.buffer.push_front(byte);
                }
            }
        }
    }
}

/// The set 1 code of the key that types a character on a US keyboard, and whether Shift is held for it.
pub fn code_for_char(ch: char) -> Option<(u8, bool)> {
    const PLAIN: &str = "\x001234567890-=\x08\tqwertyuiop[]\r\0asdfghjkl;'`\0\\zxcvbnm,./";
    const SHIFTED: &str = "\0!@#$%^&*()_+\0\0QWERTYUIOP{}\0\0ASDFGHJKL:\"~\0|ZXCVBNM<>?";
    if ch == ' ' {
        return Some((0x39, false));
    }
    if ch == '\n' {
        return Some((0x1C, false));
    }
    if ch == '\0' {
        return None;
    }
    if let Some(i) = PLAIN.chars().position(|c| c == ch) {
        return Some((i as u8 + 1, false));
    }
    SHIFTED.chars().position(|c| c == ch).map(|i| (i as u8 + 1, true))
}

/// The set 1 code of the PC key that a key on the host's keyboard stands for; the keypad's digits share the arrows'
/// and editing keys' codes on the 83-key keyboard. The modifiers come as their constants above.
pub fn set1_code(key: eframe::egui::Key) -> Option<u8> {
    use eframe::egui::Key as K;
    let letters = "QWERTYUIOP\0\0\0\0ASDFGHJKL\0\0\0\0\0ZXCVBNM";
    let name = key.name();
    if name.len() == 1 {
        let c = name.chars().next()?;
        if let Some(i) = letters.find(c) {
            return Some(0x10 + i as u8);
        }
    }
    Some(match key {
        K::Escape => 0x01,
        K::Num1 | K::Exclamationmark => 0x02,
        K::Num2 => 0x03,
        K::Num3 => 0x04,
        K::Num4 => 0x05,
        K::Num5 => 0x06,
        K::Num6 => 0x07,
        K::Num7 => 0x08,
        K::Num8 => 0x09,
        K::Num9 => 0x0A,
        K::Num0 => 0x0B,
        K::Minus => 0x0C,
        K::Equals | K::Plus => 0x0D,
        K::Backspace => 0x0E,
        K::Tab => 0x0F,
        K::OpenBracket => 0x1A,
        K::CloseBracket => 0x1B,
        K::Enter => 0x1C,
        K::Semicolon | K::Colon => 0x27,
        K::Quote => 0x28,
        K::Backtick => 0x29,
        K::Backslash | K::Pipe => 0x2B,
        K::Comma => 0x33,
        K::Period => 0x34,
        K::Slash | K::Questionmark => 0x35,
        K::Space => 0x39,
        K::F1 => 0x3B,
        K::F2 => 0x3C,
        K::F3 => 0x3D,
        K::F4 => 0x3E,
        K::F5 => 0x3F,
        K::F6 => 0x40,
        K::F7 => 0x41,
        K::F8 => 0x42,
        K::F9 => 0x43,
        K::F10 => 0x44,
        K::Home => 0x47,
        K::ArrowUp => 0x48,
        K::PageUp => 0x49,
        K::ArrowLeft => 0x4B,
        K::ArrowRight => 0x4D,
        K::End => 0x4F,
        K::ArrowDown => 0x50,
        K::PageDown => 0x51,
        K::Insert => 0x52,
        K::Delete => 0x53,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::ppi::{Board, Switches};

    fn run(kb: &mut Keyboard, ppi: &mut Ppi, us: f64) {
        let mut t = 0.0;
        while t < us {
            kb.update(ppi, 100.0);
            t += 100.0;
        }
    }

    #[test]
    fn power_on_reset_sends_aa() {
        let mut ppi = Ppi::new(Board::Xt5160, Switches::default());
        let mut kb = Keyboard::default();
        kb.key(0x1E, true);
        ppi.write(0x61, 0x08); // clock held low
        run(&mut kb, &mut ppi, 25_000.0);
        ppi.write(0x61, 0xC8); // let go, held clear
        ppi.write(0x61, 0x48);
        run(&mut kb, &mut ppi, 5_000.0);
        assert!(ppi.irq1());
        assert_eq!(ppi.read(0x60, false), 0xAA);
        assert_eq!(kb.waiting(), 0, "the reset emptied the buffer");
    }

    #[test]
    fn a_short_hold_does_not_reset() {
        let mut ppi = Ppi::new(Board::Xt5160, Switches::default());
        let mut kb = Keyboard::default();
        ppi.write(0x61, 0x08);
        run(&mut kb, &mut ppi, 5_000.0);
        ppi.write(0x61, 0x48);
        run(&mut kb, &mut ppi, 5_000.0);
        assert!(!ppi.irq1());
    }

    #[test]
    fn keys_wait_for_the_shift_register() {
        let mut ppi = Ppi::new(Board::Xt5160, Switches::default());
        ppi.write(0x61, 0x48);
        let mut kb = Keyboard::default();
        kb.key(0x1E, true);
        kb.key(0x1E, false);
        run(&mut kb, &mut ppi, 500.0);
        assert!(!ppi.irq1(), "a byte takes a millisecond");
        run(&mut kb, &mut ppi, 1_000.0);
        assert_eq!(ppi.read(0x60, false), 0x1E);
        run(&mut kb, &mut ppi, 5_000.0);
        assert_eq!(ppi.read(0x60, false), 0x1E, "the second waits until the first is cleared");
        ppi.write(0x61, 0xC8);
        ppi.write(0x61, 0x48);
        run(&mut kb, &mut ppi, 1_500.0);
        assert_eq!(ppi.read(0x60, false), 0x9E);
    }

    #[test]
    fn overflow_and_codes() {
        let mut kb = Keyboard::default();
        for _ in 0..30 {
            kb.key(0x10, true);
        }
        assert_eq!(kb.buffer.len(), BUFFER);
        assert_eq!(kb.buffer.back(), Some(&0xFF));
        use eframe::egui::Key;
        assert_eq!(set1_code(Key::A), Some(0x1E));
        assert_eq!(set1_code(Key::M), Some(0x32));
        assert_eq!(set1_code(Key::P), Some(0x19));
        assert_eq!(set1_code(Key::L), Some(0x26));
        assert_eq!(set1_code(Key::F10), Some(0x44));
        assert_eq!(set1_code(Key::Delete), Some(0x53));
        assert_eq!(set1_code(Key::F11), None);
    }
}
