//! Limoniter's own video BIOS, run on the 8088 with the card in a slot: the option ROM's start-up, then INT 10h
//! calls from small programs assembled here, checked in the card's memory, the BIOS's data area and the picture.

use crate::pc::bus::{Answer, Bus, Cycle, Width};
use crate::pc::card::{Card, Decode};
use crate::pc::cpu::{Cpu, Model as CpuModel};
use crate::pc::ega::{Model, Monitor};
use crate::pc::video_card::EgaCard;
use std::path::Path;

struct TestBus {
    ram: Vec<u8>,
    card: EgaCard,
    decode: Decode,
}

impl TestBus {
    fn read_byte(&mut self, address: u32, clock: u64) -> u8 {
        let address = address & 0xFFFFF;
        if self.decode.has_memory(address) {
            self.card.memory_read(address, clock).0
        } else {
            self.ram[address as usize]
        }
    }

    fn write_byte(&mut self, address: u32, value: u8, clock: u64) {
        let address = address & 0xFFFFF;
        if self.decode.has_memory(address) {
            self.card.memory_write(address, value, clock);
        } else if address < 0xA0000 {
            self.ram[address as usize] = value;
        }
    }
}

impl Bus for TestBus {
    fn memory_read(&mut self, cycle: Cycle) -> Answer {
        let lo = self.read_byte(cycle.address, cycle.clock);
        let hi = if cycle.width == Width::Word { self.read_byte(cycle.address + 1, cycle.clock) } else { 0 };
        Answer::data(u16::from(lo) | u16::from(hi) << 8)
    }

    fn memory_write(&mut self, cycle: Cycle, data: u16) -> u32 {
        self.write_byte(cycle.address, data as u8, cycle.clock);
        if cycle.width == Width::Word {
            self.write_byte(cycle.address + 1, (data >> 8) as u8, cycle.clock);
        }
        0
    }

    fn io_read(&mut self, cycle: Cycle) -> Answer {
        let port = cycle.address as u16;
        if self.decode.has_port(port) {
            let lo = self.card.io_read(port, cycle.clock).0;
            let hi = if cycle.width == Width::Word { self.card.io_read(port + 1, cycle.clock).0 } else { 0xFF };
            Answer::data(u16::from(lo) | u16::from(hi) << 8)
        } else {
            Answer::data(0xFFFF)
        }
    }

    fn io_write(&mut self, cycle: Cycle, data: u16) -> u32 {
        let port = cycle.address as u16;
        if self.decode.has_port(port) {
            self.card.io_write(port, data as u8, cycle.clock);
            self.decode = Decode::of(&self.card);
        }
        if cycle.width == Width::Word && self.decode.has_port(port + 1) {
            self.card.io_write(port + 1, (data >> 8) as u8, cycle.clock);
            self.decode = Decode::of(&self.card);
        }
        0
    }

    fn acknowledge(&mut self, _cycle: Cycle, _second: bool) -> Answer {
        Answer::data(8)
    }

    fn intr(&mut self, _clock: u64) -> bool {
        false
    }

    fn advance(&mut self, clock: u64) {
        self.card.run_to(clock);
    }
}

/// Starts the card's ROM as the board's BIOS would, runs `body`, and stops at its HLT.
fn run(model: Model, monitor: Monitor, body: &str) -> Cpu<TestBus> {
    let source = format!("cpu 8086\norg 0x1000\ncli\nxor ax,ax\nmov ss,ax\nmov ds,ax\nmov es,ax\nmov sp,0x8000\ncall 0xC000:0x0003\n{body}\nhlt\n");
    let assembly = crate::asm::assemble(&crate::asm::x86::X86, Path::new("test.asm"), &source, &|p| Err(format!("no {}", p.display())));
    assert!(assembly.ok(), "{:?}", assembly.problems);
    let code = assembly.image(0x1000, assembly.highest().unwrap());
    let mut ram = vec![0u8; 1 << 20];
    ram[0x1000..0x1000 + code.len()].copy_from_slice(&code);
    // The reset vector jumps to the program.
    ram[0xFFFF0..0xFFFF5].copy_from_slice(&[0xEA, 0x00, 0x10, 0x00, 0x00]);
    let card = EgaCard::new(model, monitor);
    let decode = Decode::of(&card);
    let mut cpu = Cpu::new(CpuModel::I8088, TestBus { ram, card, decode });
    cpu.reset();
    for _ in 0..20_000_000 {
        if cpu.is_halted() {
            let clock = cpu.clock();
            // A few frames more, for a picture.
            cpu.bus.card.run_to(clock + 4_772_727 / 8);
            return cpu;
        }
        cpu.step();
    }
    panic!("the program never halted");
}

fn bda(cpu: &Cpu<TestBus>, offset: usize) -> u8 {
    cpu.bus.ram[0x400 + offset]
}

fn vga(body: &str) -> Cpu<TestBus> {
    run(Model::Vga, Monitor::Enhanced, body)
}

#[test]
fn the_rom_has_the_signature_its_size_and_a_checksum_of_nought() {
    for (model, monitor) in [(Model::Vga, Monitor::Enhanced), (Model::Ega { kilobytes: 256 }, Monitor::Enhanced), (Model::Ega { kilobytes: 64 }, Monitor::Mono)] {
        let rom = crate::pc::video_rom::build(model, monitor);
        assert_eq!(&rom[..2], &[0x55, 0xAA]);
        assert_eq!(usize::from(rom[2]) * 512, rom.len());
        assert!(rom.len() <= 32768, "{} bytes", rom.len());
        assert_eq!(rom.iter().fold(0u8, |a, b| a.wrapping_add(*b)), 0);
    }
}

#[test]
fn the_vga_bios_starts_in_80_column_text_and_writes_as_a_teletype() {
    let cpu = vga("mov ax,0x0E48\nint 0x10\nmov ax,0x0E69\nint 0x10");
    let ega = &cpu.bus.card.ega;
    assert_eq!(ega.planes[0][0], b'H');
    assert_eq!(ega.planes[0][2], b'i');
    assert_eq!(ega.planes[1][0], 0x07);
    assert_eq!(ega.planes[0][4], b' ');
    assert_eq!(bda(&cpu, 0x49), 3);
    assert_eq!(bda(&cpu, 0x4A), 80);
    assert_eq!(bda(&cpu, 0x50), 2, "the cursor moved on");
    assert_eq!(bda(&cpu, 0x84), 24);
    assert_eq!(bda(&cpu, 0x85), 16);
    // INT 10h is the ROM's, the board's kept at INT 42h.
    assert_eq!(&cpu.bus.ram[0x42..0x44], &[0x00, 0xC0]);
    let (w, h, _) = ega.picture();
    assert_eq!((w, h), (720, 400));
    // The H as the font draws it, grey on black.
    let font = crate::pc::font::own_vga();
    for (row, bits) in font.glyph(b'H').iter().enumerate() {
        for x in 0..8 {
            let lit = ega.pixel(x, row) != [0, 0, 0];
            assert_eq!(lit, bits & (0x80 >> x) != 0, "dot {x},{row}");
        }
    }
    // The hardware cursor is where the BIOS says.
    assert_eq!((ega.crtc[0x0E], ega.crtc[0x0F]), (0, 2));
}

#[test]
fn mode_13h_through_the_bios_writes_and_reads_pixels() {
    let cpu = vga("mov ax,0x0013\nint 0x10\nmov ax,0x0C28\nmov cx,10\nmov dx,20\nint 0x10\nmov ah,0x0D\nmov cx,10\nmov dx,20\nint 0x10\nmov [0x500],al\nmov ah,0x0F\nint 0x10\nmov [0x502],ax");
    let ega = &cpu.bus.card.ega;
    let at = 20 * 320 + 10;
    assert_eq!(ega.planes[at & 3][at & !3], 0x28);
    assert_eq!(cpu.bus.ram[0x500], 0x28);
    assert_eq!(&cpu.bus.ram[0x502..0x504], &[0x13, 40]);
    let dac = crate::pc::video_modes::dac_256();
    assert_eq!(ega.dac[0x28].to_vec(), dac[0x28 * 3..0x28 * 3 + 3].to_vec());
    let (w, h, _) = ega.picture();
    assert_eq!((w, h), (640, 400));
    assert_ne!(ega.pixel(20, 40), [0, 0, 0]);
}

#[test]
fn mode_12h_through_the_bios_writes_and_reads_planar_pixels() {
    let cpu = vga("mov ax,0x0012\nint 0x10\nmov ax,0x0C0B\nmov cx,100\nmov dx,300\nint 0x10\nmov ah,0x0D\nint 0x10\nmov [0x500],al\nmov ax,0x0C85\nint 0x10\nmov ah,0x0D\nint 0x10\nmov [0x501],al");
    let ega = &cpu.bus.card.ega;
    let at = 300 * 80 + 12;
    let bit = 0x80 >> 4;
    assert_eq!(cpu.bus.ram[0x500], 0x0B);
    // Then colour 5 exclusive-ored in: 0Bh ^ 05h = 0Eh.
    assert_eq!(cpu.bus.ram[0x501], 0x0E);
    assert_eq!([ega.planes[0][at] & bit, ega.planes[1][at] & bit, ega.planes[2][at] & bit, ega.planes[3][at] & bit], [0, bit, bit, bit]);
    assert_eq!(ega.picture().1, 480);
}

#[test]
fn characters_are_drawn_in_planar_and_cga_graphics_modes() {
    let cpu = vga("mov ax,0x000D\nint 0x10\nmov ax,0x0E41\nmov bl,0x0E\nint 0x10");
    let ega = &cpu.bus.card.ega;
    let font = crate::pc::font::own_cga(false);
    for (r, g) in font.glyph(b'A').iter().enumerate() {
        assert_eq!(ega.planes[0][r * 40], 0, "line {r}");
        assert_eq!(ega.planes[1][r * 40], *g, "line {r}");
        assert_eq!(ega.planes[3][r * 40], *g, "line {r}");
    }
    let mut cpu = vga("mov ax,0x0004\nint 0x10\nmov ax,0x0941\nmov bx,0x0003\nmov cx,2\nint 0x10");
    for (r, g) in font.glyph(b'A').iter().enumerate() {
        let off = (r & 1) * 0x2000 + (r >> 1) * 80;
        let mut want = 0u16;
        for b in 0..8 {
            want = want << 2 | if g & (0x80 >> b) != 0 { 3 } else { 0 };
        }
        let ega = &mut cpu.bus.card.ega;
        for c in 0..2 {
            let hi = ega.read(0xB8000 + (off + c * 2) as u32).unwrap();
            let lo = ega.read(0xB8000 + (off + c * 2 + 1) as u32).unwrap();
            assert_eq!(u16::from(hi) << 8 | u16::from(lo), want, "line {r} char {c}");
        }
    }
}

#[test]
fn scrolling_and_writing_strings_in_text() {
    let cpu = vga(concat!(
        "mov ah,2\nmov bh,0\nmov dx,0x0100\nint 0x10\n",
        "mov ax,0x0958\nmov bx,0x001E\nmov cx,3\nint 0x10\n",
        "mov ax,0x0601\nmov bh,0x07\nxor cx,cx\nmov dx,0x184F\nint 0x10\n",
        "push cs\npop es\nmov bp,text\nmov ax,0x1301\nmov bx,0x001E\nmov cx,2\nmov dx,0x0205\nint 0x10\n",
        "jmp done\ntext: db 'OK'\ndone:"
    ));
    let ega = &cpu.bus.card.ega;
    assert_eq!([ega.planes[0][0], ega.planes[0][2], ega.planes[0][4], ega.planes[0][6]], [b'X', b'X', b'X', b' ']);
    assert_eq!(ega.planes[1][0], 0x1E);
    assert_eq!(ega.planes[0][160], b' ', "the line that moved up left blanks");
    assert_eq!(ega.planes[1][160], 0x07);
    let at = (2 * 80 + 5) * 2;
    assert_eq!([ega.planes[0][at], ega.planes[0][at + 2], ega.planes[1][at]], [b'O', b'K', 0x1E]);
    assert_eq!((bda(&cpu, 0x50), bda(&cpu, 0x51)), (7, 2));
}

#[test]
fn the_8x8_font_gives_50_lines_on_the_vga_and_43_on_the_ega() {
    let cpu = vga("mov ax,0x1112\nmov bl,0\nint 0x10\nmov ax,0x1130\nmov bh,3\nint 0x10\nmov [0x500],cx\nmov [0x502],dx");
    assert_eq!(bda(&cpu, 0x84), 49);
    assert_eq!(bda(&cpu, 0x85), 8);
    assert_eq!(cpu.bus.card.ega.crtc[9] & 0x1F, 7);
    assert_eq!(cpu.bus.card.ega.displayed_lines(), 400);
    assert_eq!(cpu.bus.ram[0x500], 8);
    assert_eq!(cpu.bus.ram[0x502], 49);
    let cpu = run(Model::Ega { kilobytes: 256 }, Monitor::Enhanced, "mov ax,0x1112\nmov bl,0\nint 0x10");
    assert_eq!(bda(&cpu, 0x84), 42);
}

#[test]
fn the_ega_bios_shows_350_line_text_and_answers_its_information_calls() {
    let cpu = run(Model::Ega { kilobytes: 256 }, Monitor::Enhanced, "mov ah,0x12\nmov bl,0x10\nint 0x10\nmov [0x500],bx\nmov [0x502],cx\nmov ax,0x1A00\nint 0x10\nmov [0x504],al");
    assert_eq!(cpu.bus.card.ega.picture().0, 640);
    assert_eq!(cpu.bus.card.ega.picture().1, 350);
    assert_eq!(bda(&cpu, 0x85), 14);
    assert_eq!(&cpu.bus.ram[0x500..0x502], &[3, 0], "256K, colour");
    assert_eq!(cpu.bus.ram[0x502], 9);
    assert_eq!(cpu.bus.ram[0x504], 0, "the EGA has no display combination call");
    let cpu = vga("mov ax,0x1A00\nint 0x10\nmov [0x500],ax\nmov [0x502],bx");
    assert_eq!(&cpu.bus.ram[0x500..0x504], &[0x1A, 0x1A, 0x08, 0]);
    let cpu = run(Model::Ega { kilobytes: 64 }, Monitor::Colour, "");
    assert_eq!(cpu.bus.card.ega.picture().1, 200);
    let cpu = run(Model::Ega { kilobytes: 64 }, Monitor::Mono, "");
    assert_eq!(bda(&cpu, 0x49), 7);
    assert_eq!(cpu.bus.card.ega.picture().1, 350);
}

#[test]
fn the_dac_is_set_and_read_through_the_bios() {
    let cpu = vga("mov ax,0x1010\nmov bx,0x0021\nmov dh,10\nmov cx,0x1424\nint 0x10\nmov ax,0x1015\nmov bx,0x0021\nint 0x10\nmov [0x500],dh\nmov [0x501],ch\nmov [0x502],cl");
    assert_eq!(cpu.bus.card.ega.dac[0x21], [10, 0x14, 0x24]);
    assert_eq!(&cpu.bus.ram[0x500..0x503], &[10, 0x14, 0x24]);
}

/// Pictures to look at: `LIMONITER_PC_SHOTS=folder cargo test -- --ignored pc::ega::tests::bios::pictures`.
#[test]
#[ignore]
fn pictures_to_look_at() {
    let Ok(folder) = std::env::var("LIMONITER_PC_SHOTS") else { return };
    let save = |cpu: &Cpu<TestBus>, name: &str| {
        let (w, h, rgba) = cpu.bus.card.ega.picture();
        let file = std::fs::File::create(Path::new(&folder).join(name)).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&rgba).unwrap();
    };
    let text = concat!(
        "push cs\npop es\nmov bp,msg\nmov ax,0x1301\nmov bx,0x001E\nmov cx,msg_end-msg\nmov dx,0x0101\nint 0x10\n",
        "mov ah,2\nmov bh,0\nmov dx,0x0301\nint 0x10\nmov cx,16\nmov bl,0\ncolours: push cx\nmov ax,0x09DB\nmov cx,3\nint 0x10\n",
        "mov ah,3\nint 0x10\nadd dl,4\nmov ah,2\nint 0x10\ninc bl\npop cx\nloop colours\n",
        "mov ah,2\nmov dx,0x0501\nint 0x10\nmov ax,0x09C4\nmov bx,0x000F\nmov cx,40\nint 0x10\n",
        "jmp done\nmsg: db 'Limoniter',39,'s own video BIOS: text, colours and box lines'\nmsg_end:\ndone:"
    );
    save(&vga(text), "vga-text.png");
    save(&run(Model::Ega { kilobytes: 256 }, Monitor::Enhanced, text), "ega-text.png");
    let bands = concat!(
        "mov ax,0x0013\nint 0x10\nmov ax,0xA000\nmov es,ax\nxor di,di\nxor dx,dx\nrow: mov cx,320\nmov al,dl\nrep stosb\ninc dx\ncmp dx,200\njb row\n",
        "mov ah,2\nmov bh,0\nmov dx,0x0A08\nint 0x10\nmov si,msg\nnext: lodsb\ntest al,al\njz done\nmov ah,0x0E\nmov bl,15\nint 0x10\njmp next\n",
        "msg: db 'Mode 13h',0\ndone:"
    );
    save(&vga(bands), "vga-13h.png");
    let planar = concat!(
        "mov ax,0x0012\nint 0x10\nmov cx,0\nline: push cx\nmov ax,0x0C00\nmov al,cl\nand al,15\nmov dx,cx\nint 0x10\npop cx\ninc cx\ncmp cx,480\njb line\n",
        "mov si,msg\nnext: lodsb\ntest al,al\njz done\nmov ah,0x0E\nmov bl,14\nint 0x10\njmp next\nmsg: db 'Mode 12h, 640x480 in 16 colours',13,10,'Second line',0\ndone:"
    );
    save(&vga(planar), "vga-12h.png");
}
