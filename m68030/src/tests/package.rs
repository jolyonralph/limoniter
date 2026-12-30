//! The 68040's and the 68060's FPUs with Motorola's own packages doing what the chips don't, against the 68882. The packages
//! aren't here. For the 68040, `FPSP` is a file of its one, made to run at $10000, with nine addresses first: those for the line F,
//! the unsupported data type, too large, too small, a signaling NaN, an operand error, an inexact answer, a division by zero and an
//! unordered branch. For the 68060, `SP060` is the folder of files Motorola gave out: `isp.sa`, `fpsp.sa`, `itest.sa` and `ftest.sa`.

use super::*;
use crate::float::Extended;

struct Plain(Vec<u8>);

impl Bus for Plain {
    fn read(&mut self, address: u32, width: Width, _: u8, _: u64) -> Result<(u32, u32), BusError> {
        let at = address as usize & 0x7_FFFF;
        Ok((self.0[at..at + bytes(width) as usize].iter().fold(0, |sum, byte| sum << 8 | u32::from(*byte)), 1))
    }

    fn write(&mut self, address: u32, width: Width, data: u32, _: u8, _: u64) -> Result<u32, BusError> {
        let (at, size) = (address as usize & 0x7_FFFF, bytes(width) as usize);
        self.0[at..at + size].copy_from_slice(&data.to_be_bytes()[4 - size..]);
        Ok(1)
    }

    fn cacheable(&self, _: u32) -> bool {
        false
    }

    fn interrupt_level(&mut self, _: u64) -> u8 {
        0
    }

    fn acknowledge(&mut self, _: u8, _: u64) -> u32 {
        24
    }

    fn reset_devices(&mut self, _: u64) {}
}

const CODE: u32 = 0x1000;
const DATA: u32 = 0x3000;

/// What's in memory before a program begins, and what's in its vectors.
struct Loaded {
    parts: Vec<(usize, Vec<u8>)>,
    vectors: Vec<(usize, u32)>,
}

impl Loaded {
    fn the_68040s() -> Loaded {
        let package = std::fs::read(std::env::var("FPSP").expect("FPSP=file")).unwrap();
        let addresses = package.as_chunks().0.iter().map(|long| u32::from_be_bytes(*long));
        let vectors = [11, 55, 53, 51, 54, 52, 49, 50, 48].into_iter().zip(addresses).collect();
        Loaded { parts: vec![(0x1_0000, package)], vectors }
    }

    /// The 68060's two packages, each after a table of where the routines it calls are, and those routines.
    fn the_68060s() -> Loaded {
        const FLOAT: u32 = 0x1_0000;
        const WHOLE: u32 = 0x3_0000;
        const ROUTINES: u32 = 0x8000;
        let mut code: Vec<u8> = Vec::new();
        let mut routine = |words: &[u16]| {
            let at = ROUTINES + code.len() as u32;
            code.extend(words.iter().flat_map(|word| word.to_be_bytes()));
            at
        };
        let lost = routine(&[0x4E72, 0x2700]);
        let done = routine(&[0x4E73]);
        // Bytes from (A0) to (A1), D0 of them, and D1 comes back 0.
        let copy = routine(&[0x12D8, 0x5380, 0x66FA, 0x7200, 0x4E75]);
        let [read_byte, read_word, read_long] = [0x1010, 0x3010, 0x2010].map(|read| routine(&[0x7000, read, 0x7200, 0x4E75]));
        let [write_byte, write_word, write_long] = [0x1080, 0x3080, 0x2080].map(|write| routine(&[write, 0x7200, 0x4E75]));
        // FSAVE, the frame made one with nothing to say, FRESTORE and RTE.
        let clear = routine(&[0xF327, 0x3F7C, 0x6000, 2, 0xF35F, 0x4E73]);
        // The same for an unordered branch, which goes on once there's no NAN.
        let unordered = routine(&[0xF327, 0xF227, 0xA800, 0x0217, 0xFE, 0xF21F, 0x8800, 0xDEFC, 12, 0x4E73]);
        let [cas, cas2] = [0x88, 0x90].map(|entry| routine(&[0x4EF9, (WHOLE >> 16) as u16, (WHOLE + entry) as u16]));
        let page = routine(&[0x7000, 0x4E75]);
        let access = [(0x40, copy), (0x44, copy), (0x48, copy), (0x4C, read_word), (0x50, read_long), (0x54, read_byte), (0x58, read_word), (0x5C, read_long)];
        let access = access.into_iter().chain([(0x60, write_byte), (0x64, write_word), (0x68, write_long)]);
        let traps = [unordered, clear, clear, clear, clear, clear, clear, lost, lost, lost, lost, lost, done];
        let float: Vec<_> = traps.into_iter().enumerate().map(|(n, at)| (n * 4, at)).chain(access.clone()).collect();
        let whole: Vec<_> = [lost, lost, lost, lost, done, cas, cas2, page, page].into_iter().enumerate().map(|(n, at)| (n * 4, at)).chain(access).collect();
        let parts = vec![(ROUTINES as usize, code), (FLOAT as usize, after_table(FLOAT, &float, "fpsp.sa")), (WHOLE as usize, after_table(WHOLE, &whole, "isp.sa"))];
        let entries = [(54, 0x80), (52, 0x88), (53, 0x90), (51, 0x98), (50, 0xA0), (49, 0xA8), (11, 0xB0), (55, 0xB8), (60, 0xC0)];
        let vectors = entries.into_iter().map(|(vector, entry)| (vector, FLOAT + entry)).chain([(48, unordered), (61, WHOLE + 0x80)]).collect();
        Loaded { parts, vectors }
    }

    fn place(&self, memory: &mut [u8]) {
        for (at, part) in &self.parts {
            memory[*at..*at + part.len()].copy_from_slice(part);
        }
        for (vector, address) in &self.vectors {
            memory[vector * 4..][..4].copy_from_slice(&address.to_be_bytes());
        }
    }
}

/// One of the files, which are long words in hexadecimal, after its table of 32 addresses, each from where the table is.
fn after_table(base: u32, table: &[(usize, u32)], name: &str) -> Vec<u8> {
    let folder = std::path::PathBuf::from(std::env::var("SP060").expect("SP060=folder"));
    let mut all = vec![0; 128];
    for (at, address) in table {
        all[*at..*at + 4].copy_from_slice(&address.wrapping_sub(base).to_be_bytes());
    }
    for line in std::fs::read_to_string(folder.join(name)).unwrap().lines() {
        let Some(longs) = line.trim().strip_prefix("dc.l") else { continue };
        for long in longs.split(',') {
            all.extend(u32::from_str_radix(long.trim().trim_start_matches('$'), 16).unwrap().to_be_bytes());
        }
    }
    all
}

/// Motorola's own tests of the two packages, which say what's wrong by calling for something to be written.
#[test]
#[ignore = "needs Motorola's packages: SP060=folder"]
fn motorolas_tests_of_the_68060() {
    const TEST: u32 = 0x5_0000;
    const TEXT: u32 = 0x7F00;
    const NUMBER: u32 = 0x7F02;
    // Out of the way of a test that writes at $1000.
    const CODE: u32 = 0x7E00;
    let loaded = Loaded::the_68060s();
    let mut failed = 0;
    for (name, entry) in [("itest.sa", 0), ("ftest.sa", 0), ("ftest.sa", 8), ("ftest.sa", 16)] {
        let mut bus = Plain(vec![0; 0x8_0000]);
        loaded.place(&mut bus.0);
        let test = after_table(TEST, &[(0, TEXT), (4, NUMBER)], name);
        bus.0[TEST as usize..TEST as usize + test.len()].copy_from_slice(&test);
        let call = [0x4EB9, (TEST >> 16) as u16, (TEST + 0x80 + entry) as u16, 0x4E72, 0x2700];
        for (n, word) in call.iter().enumerate() {
            bus.0[CODE as usize + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
        }
        for at in [TEXT, NUMBER] {
            bus.0[at as usize..][..2].copy_from_slice(&0x4E75u16.to_be_bytes());
        }
        let mut state = State { model: Model::M68060, pc: CODE, fpu: Some(Box::default()), ..State::default() };
        // It's a program for the user's mode: some of it looks below its stack pointer.
        state.r[15] = 0x7_7000;
        state.set_sr(0);
        state.r[15] = 0x7_F000;
        let mut cpu = Cpu::new(state);
        let mut said = String::new();
        let mut steps = 0;
        while cpu.state.pc != CODE + 6 && !cpu.state.stopped && !cpu.state.halted && steps < 2_000_000 {
            if cpu.state.pc == TEXT || cpu.state.pc == NUMBER {
                let long = |at: usize| u32::from_be_bytes(bus.0[at..at + 4].try_into().unwrap());
                let given = long(cpu.state.r[15] as usize + 4);
                if cpu.state.pc == TEXT {
                    said.extend(bus.0[given as usize..].iter().take_while(|&&c| c != 0).map(|&c| char::from(c)));
                } else {
                    said += &given.to_string();
                }
            }
            cpu.step(&mut bus);
            steps += 1;
        }
        println!("{name}+{entry}: {said}\nended at {:X} after {steps} instructions and {} clocks", cpu.state.pc, cpu.state.clock);
        failed += usize::from(said.to_lowercase().contains("failed") || cpu.state.pc != CODE + 6);
    }
    assert_eq!(failed, 0);
}

struct Outcome {
    r: [Extended; 8],
    status: u32,
    data: Vec<u8>,
    d: Vec<u32>,
    steps: u32,
}

fn go(model: Model, loaded: &Loaded, words: &[u16], r: [Extended; 8], control: u32, data: &[u8]) -> Result<Outcome, String> {
    let mut bus = Plain(vec![0; 0x8_0000]);
    loaded.place(&mut bus.0);
    // An FNOP, so that what's waiting is taken.
    let end = CODE + words.len() as u32 * 2 + 4;
    for (n, word) in words.iter().chain(&[0xF280, 0, 0x4E71]).enumerate() {
        bus.0[CODE as usize + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
    }
    bus.0[DATA as usize..DATA as usize + data.len()].copy_from_slice(data);
    let mut state = State { model, pc: CODE, ..State::default() };
    state.set_sr(0x2700);
    state.r[15] = 0x7_0000;
    for (n, r) in state.r[..8].iter_mut().enumerate() {
        *r = 0x1111_1111 * n as u32;
    }
    state.r[8] = DATA;
    state.fpu = Some(Box::new(Fpu { r, control, ..Fpu::default() }));
    let mut cpu = Cpu::new(state);
    let mut steps = 0;
    while cpu.state.pc != end {
        cpu.step(&mut bus);
        steps += 1;
        if steps > 3_000_000 || cpu.state.pc < 0x1000 {
            return Err(format!("lost at {:X} after {steps}", cpu.state.pc));
        }
    }
    let state = cpu.state;
    if state.r[15] != 0x7_0000 || state.r[8] != DATA {
        return Err(format!("the stack's at {:X}", state.r[15]));
    }
    let fpu = state.fpu.as_ref().unwrap();
    Ok(Outcome { r: fpu.r, status: fpu.status, data: bus.0[DATA as usize..DATA as usize + 32].to_vec(), d: state.r[..8].to_vec(), steps })
}

/// Any kind of number, with the awkward ones often.
fn some(chance: &mut impl FnMut() -> u64) -> Extended {
    let head = |c: u64, low: u16, span: u64| (c >> 40) as u16 & 0x8000 | (low + (c % span) as u16);
    let (c, bits) = (chance(), chance() | 1 << 63);
    match c >> 56 & 31 {
        0 => Extended::zero(c & 1 != 0),
        1 => Extended::infinity(c & 1 != 0),
        2 => Extended { head: head(c, 0x7FFF, 1), bits: bits | 1 << 62 },
        3 => Extended { head: head(c, 0x7FFF, 1), bits: bits & !(1 << 62) },
        4 | 5 => Extended { head: head(c, 0, 1), bits: bits >> 1 >> (c >> 20 & 31) },
        6 => Extended { head: head(c, 1, 0x7F00), bits: bits >> 1 >> (c >> 20 & 7) },
        7 => Extended { head: head(c, 1, 200), bits },
        8 => Extended { head: head(c, 0x7F00, 255), bits },
        9..=11 => Extended { head: head(c, 0x3FFF - 160, 320), bits },
        12 => Extended { head: head(c, 0x3FFF - 1100, 2200), bits },
        13..=16 => Extended { head: head(c, 0x3FFF, 12), bits: bits & !0 << (52 + (c >> 20) % 12) },
        _ => Extended { head: head(c, 0x3FFF - 20, 40), bits },
    }
}

#[test]
#[ignore = "needs Motorola's package: FPSP=file"]
fn the_package_makes_it_a_68882() {
    compare(Model::M68040, &Loaded::the_68040s());
}

#[test]
#[ignore = "needs Motorola's packages: SP060=folder"]
fn the_other_makes_a_68060_a_68882() {
    compare(Model::M68060, &Loaded::the_68060s());
}

fn compare(model: Model, package: &Loaded) {
    let count: u32 = std::env::var("COUNT").map_or(200_000, |n| n.parse().unwrap());
    // SEED for others, so that several can go at once.
    let mut seed = 0x9E37_79B9_7F4A_7C15u64 ^ std::env::var("SEED").map_or(0, |n| n.parse::<u64>().unwrap() << 32);
    let mut chance = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let mut wrong: std::collections::BTreeMap<String, (u32, String)> = Default::default();
    let (mut most, mut longest) = (0, 0);
    for _ in 0..count {
        let mut r = [Extended::zero(false); 8];
        r.iter_mut().for_each(|r| *r = some(&mut chance));
        let c = chance();
        let control = [0, 0x40, 0x80][c as usize % 3] | ((c >> 8 & 3) as u32) << 4;
        let exact = [0x00, 0x04, 0x18, 0x1A, 0x20, 0x22, 0x23, 0x24, 0x27, 0x28, 0x38, 0x3A, 0x01, 0x03, 0x1E, 0x1F, 0x21, 0x25, 0x26];
        let near = [0x02, 0x06, 0x08, 0x09, 0x0A, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x14, 0x15, 0x16, 0x19, 0x1C, 0x1D, 0x30];
        let kind = c >> 16 & 7;
        let rough = kind == 0;
        let what: u16 = if rough { near[(c >> 24) as usize % near.len()] } else { exact[(c >> 24) as usize % exact.len()] };
        let (from, to) = ((c >> 32 & 7) as u16, (c >> 36 & 7) as u16);
        let mut data = [0u8; 32];
        let number = some(&mut chance);
        let mut e = 0;
        let format = (c >> 40 & 7) as u16;
        let words: Vec<u16> = match kind {
            0..=3 => vec![0xF200, from << 10 | to << 7 | what],
            4 | 5 if format != 7 => {
                match format {
                    1 => data[..4].copy_from_slice(&number.to_single(crate::float::Mode::ToZero, &mut e).to_be_bytes()),
                    5 => data[..8].copy_from_slice(&number.to_double(crate::float::Mode::ToZero, &mut e).to_be_bytes()),
                    2 => {
                        data[..2].copy_from_slice(&number.head.to_be_bytes());
                        data[4..12].copy_from_slice(&number.bits.to_be_bytes());
                    }
                    3 => {
                        let mut digits = chance();
                        for byte in data.iter_mut().take(12) {
                            *byte = (digits % 10) as u8 * 16 + (digits / 10 % 10) as u8;
                            digits = (digits / 100) ^ (chance() << 40);
                        }
                        data[0] = data[0] & 0xC0 | ((c >> 50) as u8 % 10);
                        data[2] = 0;
                        data[3] &= 0x0F;
                    }
                    _ => data[..8].copy_from_slice(&chance().to_be_bytes()),
                }
                vec![0xF210, 0x4000 | format << 10 | to << 7 | what]
            }
            6 => {
                let k = if format == 3 || format == 7 { (c >> 44 & 0x7F) as u16 } else { 0 };
                vec![0xF210, 0x6000 | format << 10 | to << 7 | k]
            }
            7 if !matches!(format, 2 | 3 | 5 | 7) => vec![0xF200, 0x6000 | format << 10 | to << 7],
            _ => vec![0xF200, 0x5C00 | to << 7 | [0, 0xB, 0xC, 0xD, 0xE, 0xF, 0x30, 0x32, 0x33, 0x3B, 0x3F][(c >> 44) as usize % 11]],
        };
        // With everything asked for, it only has to come through.
        let all = (c >> 52) as u32 & 0xFF00;
        if let Err(why) = go(model, package, &words, r, control | all, &data) {
            panic!("{why}: {words:X?} {:X} {r:X?} {data:X?}", control | all);
        }
        let old = go(Model::M68030, package, &words, r, control, &data).unwrap();
        let name = format!("{} {:02X} of {}", ["reg", "reg", "reg", "reg", "mem", "mem", "store", "storeD"][kind as usize], words[1] & 0x7F, if kind > 3 { format } else { 9 });
        let new = match go(model, package, &words, r, control, &data) {
            Ok(new) => new,
            Err(why) => {
                let entry = wrong.entry(format!("{name} LOST")).or_insert((0, format!("{why}: {words:X?} {control:X} {:X?} {:X?} {:X?}", r[from as usize], r[to as usize], &data[..12])));
                entry.0 += 1;
                continue;
            }
        };
        if new.steps > most {
            (most, longest) = (new.steps, words[1]);
        }
        let mut say = |what: &str, a: String, b: String| {
            let entry = wrong.entry(format!("{name} {what}")).or_insert_with(|| {
                (0, format!("68882 {a}, this {b}: {words:X?} control {control:X} from {:X?} to {:X?} data {:X?}", r[from as usize], r[to as usize], &data[..12]))
            });
            entry.0 += 1;
        };
        // What the package does its own way: FSQRT of what isn't normalized comes out as an FMOVE, some instructions
        // aren't rounded to the FPCR's precision, and packed decimals are a few of the last bits out.
        let odd = |n: Extended| n.head & 0x7FFF != 0x7FFF && n.bits != 0 && n.bits >> 63 == 0;
        let in_register = r[from as usize];
        let strange = if kind < 4 { odd(in_register) } else { kind < 6 };
        let packed = matches!(kind, 4 | 5) && format == 3;
        let kept = control & 0xC0 != 0 && (matches!(what, 1 | 3 | 0x1E | 0x1F | 0x21 | 0x25 | 0x26) || words[1] & 0xFC00 == 0x5C00);
        // Its sines and tangents lose all sense for angles of hundreds; it takes a remainder of a decimal that isn't quite
        // the same; and FSCALE, a denormal and one that overflows because of one don't say they're inexact.
        let angle = matches!(what, 0x0E | 0x0F | 0x1D | 0x30) && rough && in_register.head & 0x7FFF > 0x3FFF + 5;
        let small = |n: Extended| n.head & 0x7FFF < 0x4000 && odd(n) || n.head & 0x7FFF == 0;
        if angle || packed && matches!(what, 0x21 | 0x25) || what == 0x26 || matches!(what, 0x20 | 0x23) && kind < 6 && (small(in_register) || small(r[to as usize])) || kind < 6 && matches!(what, 0x24 | 0x27) {
            continue;
        }
        if kind < 6 && what == 4 && strange || kept || kind == 6 && matches!(format, 2 | 3 | 7) {
            continue;
        }
        // The 68060's has more of its own: a power of two too small for a precision that was asked for, FGETEXP not saying
        // that it's zero, a NAN's sign lost by FCMP, and an answer that's too large being exact.
        let later = model == Model::M68060;
        if later && what == 0x11 && control & 0xC0 != 0 {
            continue;
        }
        let aside = match what {
            0x1E if later && kind < 6 => 4 << 24,
            0x38 if later && kind < 6 => 8 << 24,
            _ if later && new.status & 0x1000 != 0 => 0x200,
            _ => 0,
        };
        let rough = rough || packed || kind == 7;
        let to = usize::from(to);
        for n in 0..8 {
            let (a, b) = (old.r[n], new.r[n]);
            let far = if a.head == b.head { a.bits.abs_diff(b.bits) } else { u64::MAX };
            let unit = match control & 0xC0 { 0 => 1, 0x40 => 1 << 40, _ => 1 << 11 };
            if a != b && a.value() != b.value() && !(a.is_nan() && b.is_nan() && a.bits == b.bits) && !(rough && (far <= if what == 8 { 16384 } else { 4096 } * unit || a.head.abs_diff(b.head) == 1)) {
                say(if n == to { "answer" } else { "another register" }, format!("{a:X?}"), format!("{b:X?}"));
            }
        }
        if (old.status ^ new.status) & !aside & if rough { 0x0F00_0000 } else { 0x0FFF_FFFF } != 0 {
            say("status", format!("{:X}", old.status), format!("{:X}", new.status));
        }
        if old.data != new.data {
            say("memory", format!("{:X?}", &old.data[..12]), format!("{:X?}", &new.data[..12]));
        }
        if old.d != new.d {
            say("D registers", format!("{:X?}", old.d), format!("{:X?}", new.d));
        }
    }
    println!("the longest took {most} instructions ({longest:X})");
    let all: u32 = wrong.values().map(|(n, _)| n).sum();
    for (name, (n, first)) in &wrong {
        println!("{n:6} {name}: {first}");
    }
    assert!(all == 0, "{all} of {count}");
}
