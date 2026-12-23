//! What the debugger shows of the 8088 and 8086: the instructions from CS:IP onwards, through the x86 disassembler
//! (the vendored iced-x86 decoder), with the 8088's own readings of the opcodes later chips gave other meanings
//! to; and the registers and flags as text (`crate::pc::cpu::Registers::text`).

use iced_x86::{Decoder, DecoderOptions, Formatter, NasmFormatter};

/// One instruction of a disassembly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub cs: u16,
    pub ip: u16,
    pub bytes: Vec<u8>,
    pub text: String,
}

impl Line {
    /// The line as a debugger lists it: `CS:IP  bytes  instruction`.
    pub fn listing(&self) -> String {
        let bytes: String = self.bytes.iter().map(|b| format!("{b:02X}")).collect();
        format!("{:04X}:{:04X}  {bytes:<12}  {}", self.cs, self.ip, self.text)
    }
}

const CONDITIONS: [&str; 16] = ["jo", "jno", "jc", "jnc", "jz", "jnz", "jna", "ja", "js", "jns", "jpe", "jpo", "jl", "jnl", "jng", "jg"];

/// What the 8088 and 8086 do with an opcode that later processors read otherwise, as a length and text, or None
/// when the disassembler reads it as the 8088 does.
fn own_reading(bytes: &[u8], ip: u16) -> Option<(usize, String)> {
    let op = *bytes.first()?;
    let word = |at: usize| u16::from_le_bytes([bytes.get(at).copied().unwrap_or(0), bytes.get(at + 1).copied().unwrap_or(0)]);
    match op {
        0x0F => Some((1, "pop cs".into())),
        // The 8088 decodes 60 to 6F as the conditional jumps 70 to 7F.
        0x60..=0x6F => {
            let to = ip.wrapping_add(2).wrapping_add(bytes.get(1).copied().unwrap_or(0) as i8 as u16);
            Some((2, format!("{} {to:#06x}", CONDITIONS[(op & 15) as usize])))
        }
        0xC0 => Some((3, format!("ret {:#x}", word(1)))),
        0xC1 => Some((1, "ret".into())),
        0xC8 => Some((3, format!("retf {:#x}", word(1)))),
        0xC9 => Some((1, "retf".into())),
        0xD6 => Some((1, "salc".into())),
        0xF1 => Some((1, "lock".into())),
        _ => None,
    }
}

/// Up to `count` instructions from CS:IP, reading memory through `read` (a linear address in, a byte out).
pub fn disassemble(read: impl Fn(u32) -> u8, cs: u16, ip: u16, count: usize) -> Vec<Line> {
    let mut lines = Vec::with_capacity(count);
    let mut formatter = NasmFormatter::new();
    formatter.options_mut().set_hex_prefix("0x");
    formatter.options_mut().set_hex_suffix("");
    let mut ip = ip;
    for _ in 0..count {
        // Code wraps round within its 64K segment.
        let window: Vec<u8> = (0..16u16).map(|i| read(((cs as u32) << 4).wrapping_add(ip.wrapping_add(i) as u32) & 0xF_FFFF)).collect();
        let (length, text) = match own_reading(&window, ip) {
            Some(reading) => reading,
            None => {
                let mut decoder = Decoder::with_ip(16, &window, ip as u64, DecoderOptions::NO_INVALID_CHECK);
                let instruction = decoder.decode();
                if instruction.is_invalid() {
                    (1, format!("db {:#04x}", window[0]))
                } else {
                    let mut text = String::new();
                    formatter.format(&instruction, &mut text);
                    // D0 to D3 with reg 6 are SETMO and SETMOC on the 8088, which later chips made a copy of SHL.
                    if (0xD0..=0xD3).contains(&window[0]) && window[1] >> 3 & 7 == 6 {
                        let name = if window[0] >= 0xD2 { "setmoc" } else { "setmo" };
                        text = text.replacen("sal", name, 1).replacen("shl", name, 1);
                        // SETMO sets the operand to all ones whatever the count, so the 1 isn't shown.
                        if let Some(stripped) = text.strip_suffix(",1") {
                            text = stripped.to_string();
                        }
                    }
                    (instruction.len(), text)
                }
            }
        };
        lines.push(Line { cs, ip, bytes: window[..length].to_vec(), text });
        ip = ip.wrapping_add(length as u16);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(code: &[u8]) -> Vec<String> {
        let mut memory = vec![0u8; 0x100000];
        memory[0x1000..0x1000 + code.len()].copy_from_slice(code);
        disassemble(|a| memory[a as usize], 0x0100, 0, 4).iter().map(|l| l.text.clone()).collect()
    }

    #[test]
    fn ordinary_code_reads_as_nasm() {
        let l = lines(&[0xB8, 0x34, 0x12, 0x01, 0xC8, 0xCD, 0x21, 0x90]);
        assert_eq!(l[0], "mov ax,0x1234");
        assert_eq!(l[1], "add ax,cx");
        assert_eq!(l[2], "int 0x21");
        assert_eq!(l[3], "nop");
    }

    #[test]
    fn the_8088s_own_opcodes_read_as_it_runs_them() {
        let l = lines(&[0x0F, 0x64, 0x02, 0xD6, 0xD0, 0xF0]);
        assert_eq!(l[0], "pop cs");
        assert_eq!(l[1], "jz 0x0005");
        assert_eq!(l[2], "salc");
        assert_eq!(l[3], "setmo al");
    }

    #[test]
    fn a_line_lists_its_address_and_bytes() {
        let memory = [0x90u8; 16];
        let line = &disassemble(|a| memory[a as usize & 15], 0, 0, 1)[0];
        assert_eq!(line.listing(), "0000:0000  90            nop");
    }
}
