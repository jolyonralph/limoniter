//! A state put back in another machine of the same kind goes on as the first one did, to the last bit.

use crate::accelerator::Accelerator;
use crate::chip::Set;
use crate::state::{self, Wrong};
use crate::{aa, aaa, machine};
use limoniter_kept::Kept;

/// A ROM whose program sets the picture, the sound, the blitter and an interrupt going, and counts in memory.
fn rom() -> Vec<u8> {
    let program: &[u16] = &[
        0x13FC, 0x0003, 0x00BF, 0xE201, 0x13FC, 0x0002, 0x00BF, 0xE001, // the ROM away from address 0
        0x41F9, 0x00DF, 0xF000, // lea $DFF000,a0
        0x317C, 0x4200, 0x0100, // move.w #$4200,$100(a0): four planes
        0x317C, 0x0040, 0x00A4, // move.w #$40,$A4(a0): a sample's length, period and loudness
        0x317C, 0x0123, 0x00A6, 0x317C, 0x0040, 0x00A8, //
        0x317C, 0x83FF, 0x0096, // move.w #$83FF,$96(a0): all the DMA
        0x43F8, 0x3000, // lea $3000,a1
        0x7000, // moveq #0,d0
        0x5280, // back: addq.l #1,d0
        0x22C0, // move.l d0,(a1)+
        0x3140, 0x0180, // move.w d0,$180(a0)
        0x317C, 0x09F0, 0x0040, // move.w #$9F0,$40(a0): a blit
        0x317C, 0x0108, 0x0058, // move.w #$108,$58(a0)
        0xB3FC, 0x0000, 0x7000, // cmpa.l #$7000,a1
        0x65E4, // bcs.s back
        0x60DC, // bra.s to begin again at $3000
        0x4E71, 0x4E71,
    ];
    let mut rom = vec![0u8; 0x8_0000];
    rom[..8].copy_from_slice(&[0, 0, 0x40, 0, 0, 0xF8, 1, 0]);
    for (n, word) in program.iter().enumerate() {
        rom[0x100 + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
    }
    rom
}

fn goes_on<M: Kept>(name: &str, make: impl Fn() -> M, frame: impl Fn(&mut M)) {
    let mut first = make();
    (0..3).for_each(|_| frame(&mut first));
    let kept = state::keep(&first);
    (0..3).for_each(|_| frame(&mut first));
    let mut second = make();
    // It's been doing something else.
    frame(&mut second);
    state::back(&mut second, &kept).unwrap();
    assert!(state::keep(&second) == kept, "{name}: what goes back is what was kept");
    (0..3).for_each(|_| frame(&mut second));
    let (one, other) = (state::keep(&first), state::keep(&second));
    assert!(one != kept, "{name} does something");
    let unlike = one.iter().zip(&other).position(|(a, b)| a != b);
    assert!(one == other, "{name}: from byte {unlike:?} of {}", one.len());
    // A state that's no good leaves it as it was.
    assert_eq!(state::back(&mut second, &kept[..kept.len() - 1]), Err(Wrong::Broken));
    assert_eq!(state::back(&mut second, &[0; 100]), Err(Wrong::Other));
    assert!(state::keep(&second) == other, "{name}");
}

#[test]
fn an_older_machine_goes_on_from_its_state() {
    for (name, chips, slow, fast, accelerator) in [
        ("A500", Set::Ocs, 512, 0, None),
        ("A600", Set::Ecs, 0, 2, None),
        ("68030 card", Set::Ecs, 0, 2, Some(Accelerator::m68030(50))),
        ("68060 card", Set::Ecs, 0, 0, Some(Accelerator::m68060(50))),
    ] {
        let setup = machine::Setup { chips, ntsc: false, chip: 512, slow, fast, rom: rom(), accelerator };
        let make = || {
            let mut machine = machine::Machine::new(&setup).unwrap();
            machine.hardware.drives.all[0] = Some(Default::default());
            machine.insert(0, &vec![7; 901_120]).unwrap();
            machine.set_clock(Some(crate::rtc::Clock::new(|| 1_798_385_999)));
            machine
        };
        goes_on(name, make, machine::Machine::frame);
    }
}

#[test]
fn an_aa_machine_goes_on_from_its_state() {
    use aa::machine::Kind;
    for (kind, chip, fast, accelerator) in [(Kind::A1200, 2, 0, None), (Kind::A3000, 1, 1, None), (Kind::A3000Plus, 2, 1, None), (Kind::A4000, 2, 1, Some(Accelerator::m68040(25)))] {
        let setup = aa::machine::Setup { ntsc: false, rom: rom(), chip, fast, accelerator, kind };
        let make = || {
            let mut machine = aa::machine::Machine::new(&setup).unwrap();
            let disk = Box::new(vec![0u8; 512 * 64]);
            if kind.has_scsi() {
                machine.hardware.scsi.drives[6] = Some(aa::scsi::Drive::new(disk));
            } else {
                machine.hardware.gayle.drive = Some(aa::gayle::Drive::new(disk));
            }
            machine
        };
        goes_on(&format!("{kind:?}"), make, aa::machine::Machine::frame);
    }
}

#[test]
fn an_aaa_machine_goes_on_from_its_state() {
    for (dsp, accelerator) in [(false, None), (true, Some(Accelerator::m68040(33)))] {
        let setup = aaa::machine::Setup { ntsc: false, rom: rom(), extension: Vec::new(), fast: 4, accelerator, dsp };
        goes_on(&format!("AAA, {dsp}"), || aaa::machine::Machine::new(&setup).unwrap(), aaa::machine::Machine::frame);
    }
}

/// The same with a real system: `STATE_ROM=file [STATE_ADF=file] [STATE_FRAMES=n]`, on an A500 with a 256K ROM and an
/// A1200 with any other.
#[test]
#[ignore]
fn a_systems_state_goes_on() {
    let env = |name: &str| std::env::var(name).ok();
    let rom = std::fs::read(env("STATE_ROM").expect("STATE_ROM names a Kickstart")).unwrap();
    let adf = env("STATE_ADF").map(|file| std::fs::read(file).unwrap());
    let frames: usize = env("STATE_FRAMES").map_or(400, |n| n.parse().unwrap());
    if rom.len() == 0x4_0000 {
        let setup = machine::Setup { chips: Set::Ocs, ntsc: false, chip: 512, slow: 512, fast: 0, rom, accelerator: None };
        let make = || {
            let mut machine = machine::Machine::new(&setup).unwrap();
            machine.hardware.drives.all[0] = Some(Default::default());
            adf.iter().for_each(|adf| machine.insert(0, adf).unwrap());
            machine
        };
        goes_on("A500", make, |machine| (0..frames / 3).for_each(|_| machine.frame()));
    } else {
        let setup = aa::machine::Setup { ntsc: false, rom, chip: 2, fast: 0, accelerator: None, kind: aa::machine::Kind::A1200 };
        let make = || {
            let mut machine = aa::machine::Machine::new(&setup).unwrap();
            machine.hardware.drives.all[0] = Some(Default::default());
            adf.iter().for_each(|adf| machine.insert(0, adf).unwrap());
            machine
        };
        goes_on("A1200", make, |machine| (0..frames / 3).for_each(|_| machine.frame()));
    }
}
