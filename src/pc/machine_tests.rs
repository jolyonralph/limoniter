//! The whole PC, with Limoniter's own BIOS: booting from a floppy, the keyboard, a .COM program, the PC1512's
//! 16-colour mode, and (ignored, with the person's own disk) Compaq DOS 2.11.

use super::*;
use std::path::Path;

/// Assembles a program at an address.
fn assemble(source: &str, org: i64) -> Vec<u8> {
    let isa = crate::asm::x86::X86;
    let made = crate::asm::assemble(&isa, Path::new("test.asm"), source, &|_| Err(String::new()));
    assert!(made.ok(), "{:?}", made.problems);
    made.image(org, made.highest().unwrap())
}

/// A 360K floppy whose boot sector is `code` (assembled at 7C00h), and whose second sector holds `second`.
fn boot_floppy(code: &str, second: &[u8]) -> Vec<u8> {
    let mut disk = vec![0xF6u8; 368_640];
    let boot = assemble(code, 0x7C00);
    assert!(boot.len() <= 510);
    disk[..boot.len()].copy_from_slice(&boot);
    disk[510] = 0x55;
    disk[511] = 0xAA;
    disk[512..512 + second.len()].copy_from_slice(second);
    disk
}

fn machine(model: Model) -> Pc {
    let mut config = Config::new(model);
    config.sample_rate = 8000;
    Pc::new(config)
}

/// Runs frames until the screen shows `text`, up to `frames`; the screen, if it never does.
fn run_until(pc: &mut Pc, text: &str, frames: usize) -> Result<usize, String> {
    for n in 0..frames {
        pc.frame();
        if n % 10 == 0 && pc.screen_text().contains(text) {
            return Ok(n);
        }
    }
    if pc.screen_text().contains(text) {
        return Ok(frames);
    }
    let r = pc.cpu.registers();
    Err(format!("never showed {text:?} at {:04X}:{:04X}\n{}", r.cs, r.ip, pc.screen_text()))
}

const PRINTS_AND_READS: &str = "
        bits 16
        cpu 8086
        org 7C00h
        xor ax,ax
        mov ds,ax
        mov es,ax
        mov si,hello
        call print
        mov ax,0201h
        mov bx,8000h
        mov cx,0002h
        xor dx,dx
        int 13h
        jc failed
        mov si,8000h
        call print
        xor ah,ah
        int 16h
        mov ah,0Eh
        mov bx,7
        int 10h
        mov si,done
        call print
stop:   hlt
        jmp stop
failed: mov si,bad
        call print
        jmp stop
print:  lodsb
        test al,al
        jz .x
        mov ah,0Eh
        mov bx,7
        int 10h
        jmp print
.x:     ret
hello:  db 'BOOTED ',0
bad:    db 'READ FAILED',0
done:   db ' TYPED',0
";

/// The BIOS starts the boot sector, which prints through INT 10h, reads the next sector through INT 13h (the 765
/// and DMA), and waits for a key through INT 16h (the keyboard, the 8255 and INT 09h).
#[test]
fn the_bios_boots_a_floppy_that_prints_reads_and_reads_a_key() {
    let mut pc = machine(Model::Ibm5160);
    assert!(pc.insert_floppy(0, boot_floppy(PRINTS_AND_READS, b"SECTOR TWO\0"), true));
    run_until(&mut pc, "Limoniter PC BIOS", 300).unwrap();
    assert!(pc.screen_text().contains("640K"), "{}", pc.screen_text());
    run_until(&mut pc, "BOOTED SECTOR TWO", 600).unwrap();
    pc.type_text("q");
    run_until(&mut pc, "SECTOR TWOq TYPED", 200).unwrap();
}

/// The same on the 5150, whose switches are read another way, with 256K and MDA.
#[test]
fn a_5150_with_mda_boots_too() {
    let mut config = Config::new(Model::Ibm5150);
    config.memory_kb = 256;
    config.display = Display::Mda;
    let mut pc = Pc::new(config);
    pc.insert_floppy(0, boot_floppy(PRINTS_AND_READS, b"SECTOR TWO\0"), true);
    run_until(&mut pc, "BOOTED SECTOR TWO", 900).unwrap();
    assert!(pc.screen_text().contains("256K"), "{}", pc.screen_text());
}

/// A .COM program on a floppy with Limoniter's loader: no DOS, only the few DOS calls the loader answers.
#[test]
fn a_com_program_runs_from_the_loaders_floppy() {
    let program = assemble(
        "
        bits 16
        cpu 8086
        org 100h
        mov ah,9
        mov dx,msg
        int 21h
        mov ah,1
        int 21h
        mov dl,al
        inc dl
        mov ah,2
        int 21h
        mov ax,4C00h
        int 21h
msg:    db 'HELLO FROM A COM$'
",
        0x100,
    );
    let disk = crate::pc::loader::com_floppy("HELLO.COM", &program).unwrap();
    let mut pc = machine(Model::Ibm5160);
    pc.insert_floppy(0, disk, false);
    run_until(&mut pc, "HELLO FROM A COM", 900).unwrap();
    pc.type_text("a");
    run_until(&mut pc, "(The program has ended.)", 300).unwrap();
    assert!(pc.screen_text().contains("HELLO FROM A COMab"), "{}", pc.screen_text());
}

/// The PC1512's 640x200 mode in 16 colours: each plane written alone through 3DDh, and the dots' colours made from
/// all four.
#[test]
fn the_pc1512_draws_its_sixteen_colour_mode() {
    let code = "
        bits 16
        cpu 8086
        org 7C00h
        mov ax,6
        int 10h
        mov ax,0B800h
        mov es,ax
        mov dx,3DDh
        mov al,1
        out dx,al
        mov byte [es:0],0F0h
        mov al,2
        out dx,al
        mov byte [es:0],0CCh
        mov al,4
        out dx,al
        mov byte [es:0],0AAh
        mov al,8
        out dx,al
        mov byte [es:0],0FFh
        mov dx,3DEh
        mov al,2
        out dx,al
        mov bl,[es:0]
        mov dx,3DDh
        mov al,0Fh
        out dx,al
        mov [es:2000h],bl
        mov dx,3DEh
        xor al,al
        out dx,al
stop:   hlt
        jmp stop
";
    let mut pc = machine(Model::Pc1512);
    pc.insert_floppy(0, boot_floppy(code, &[]), true);
    for _ in 0..400 {
        pc.frame();
    }
    let p = pc.picture().clone();
    assert_eq!((p.width, p.height), (704, 240));
    let dot = |x: usize, y: usize| -> [u8; 3] {
        let o = ((y + 20) * p.width + 32 + x) * 4;
        [p.rgba[o], p.rgba[o + 1], p.rgba[o + 2]]
    };
    // Planes 0 to 3 are blue, green, red and intensity: F0, CC, AA, FF give 15, 15, 13, 13 (bright magenta),
    // 11, 11, 9, 9 across the first eight dots.
    let colours: Vec<[u8; 3]> = (0..8).map(|x| dot(x, 0)).collect();
    let expect = [15, 11, 13, 9, 14, 10, 12, 8].map(|c| cga::RGBI[c]);
    assert_eq!(colours, expect.to_vec());
    // The plane read back through 3DEh (plane 2, AAh) went to the next line's planes 0 to 3.
    assert_eq!(dot(0, 1), cga::RGBI[15]);
    assert_eq!(dot(1, 1), cga::RGBI[0]);
}

/// The person's own COMPAQ-DOS211.img (LIMONITER_COMPAQ_DISK): Compaq DOS 2.11 boots to its prompt, and its BASIC
/// loads and runs INTEREST.BAS, which DOSBox couldn't ("Syntax error" with no line number).
#[test]
#[ignore = "needs the person's own Compaq DOS 2.11 disk in LIMONITER_COMPAQ_DISK"]
fn compaq_dos_211_boots_and_runs_interest_bas() {
    let path = std::env::var("LIMONITER_COMPAQ_DISK").expect("LIMONITER_COMPAQ_DISK");
    let disk = std::fs::read(path).unwrap();
    let mut pc = machine(Model::CompaqPortable);
    assert!(pc.insert_floppy(0, disk, true));
    // DOS asks the date and time, as it does with no AUTOEXEC.BAT.
    let mut seen = String::new();
    for _ in 0..60 {
        for _ in 0..30 {
            pc.frame();
        }
        let screen = pc.screen_text();
        if screen.contains("new date") || screen.contains("new time") {
            pc.type_text("\n");
            for _ in 0..30 {
                pc.frame();
            }
        }
        if screen.contains("A>") {
            seen = screen;
            break;
        }
    }
    assert!(seen.contains("A>"), "no prompt:\n{}", pc.screen_text());
    pc.type_text("BASIC\n");
    run_until(&mut pc, "Ok", 1800).unwrap();
    pc.type_text("LOAD \"INTEREST\"\n");
    for _ in 0..300 {
        pc.frame();
    }
    // What it loaded, and that BASIC takes a statement typed, before it runs.
    for line in ["LIST\n", "PRINT 2+2\n"] {
        pc.type_text(line);
        for _ in 0..200 {
            pc.frame();
        }
    }
    eprintln!("{}", pc.screen_text());
    pc.type_text("RUN\n");
    for _ in 0..600 {
        pc.frame();
    }
    let screen = pc.screen_text();
    eprintln!("{screen}");
    if screen.contains("Syntax error") {
        // As in DOSBox. Does the program run when it's started without RUN's clearing?
        for line in ["CLS\n", "GOTO 10\n", "1000\n", "12\n", "3\n"] {
            pc.type_text(line);
            for _ in 0..300 {
                pc.frame();
            }
        }
        eprintln!("GOTO 10:\n{}", pc.screen_text());
    }
    assert!(!screen.contains("Syntax error"), "{screen}");
}

/// For finding out why a disk doesn't boot: every INT 13h the boot sector makes, and what it gave back.
#[test]
#[ignore = "needs a disk in LIMONITER_TRACE_DISK"]
fn trace_a_boot() {
    let disk = std::fs::read(std::env::var("LIMONITER_TRACE_DISK").expect("LIMONITER_TRACE_DISK")).unwrap();
    let model = std::env::var("LIMONITER_TRACE_MODEL").ok().and_then(|m| Model::from_id(&m)).unwrap_or(Model::Ibm5160);
    let mut pc = machine(model);
    assert!(pc.insert_floppy(0, disk, true));
    pc.board_mut().breakpoints.insert(0x7C00);
    while !pc.paused {
        pc.frame();
    }
    pc.board_mut().breakpoints.clear();
    pc.board_mut().io_log = Some(Default::default());
    pc.go();
    let at = |pc: &Pc, a: u32| u32::from(pc.board().peek(a)) | u32::from(pc.board().peek(a + 1)) << 8;
    let int13 = (at(&pc, 0x4E) << 4) + at(&pc, 0x4C);
    pc.board_mut().breakpoints.insert(int13);
    let mut returns = 0;
    let frames = std::env::var("LIMONITER_TRACE_FRAMES").ok().and_then(|f| f.parse().ok()).unwrap_or(60);
    let mut last = String::new();
    for _ in 0..frames {
        pc.frame();
        if pc.paused {
            let r = pc.cpu.registers();
            let here = (u32::from(r.cs) << 4) + u32::from(r.ip);
            let failed = here != int13 && r.flags & 1 != 0;
            if here == int13 {
                last = format!("at {here:05X}\n{}", r.text());
            } else if failed {
                eprintln!("{last}\nFAILED at {here:05X}\n{}", r.text());
            }
            if here == int13 {
                // Where it goes back to.
                let ss = u32::from(r.ss) << 4;
                let ip = at(&pc, ss + u32::from(r.sp));
                let cs = at(&pc, ss + u32::from(r.sp) + 2);
                returns = (cs << 4) + ip;
                pc.board_mut().breakpoints.insert(returns);
            } else {
                pc.board_mut().breakpoints.remove(&returns);
                let log = pc.board_mut().io_log.replace(Default::default()).unwrap_or_default();
                for e in log.iter().filter(|_| failed).filter(|e| (0x3F0..=0x3F7).contains(&e.port) && e.port != 0x3F4 || matches!(e.port, 0x04 | 0x05 | 0x0A | 0x0B | 0x81)) {
                    eprintln!("  {:>10} {:05X} {} {:03X} {:02X}", e.clock, e.at, if e.write { "OUT" } else { "IN " }, e.port, e.value);
                }
            }
            pc.go();
        }
    }
    eprintln!("{}", pc.screen_text());
    let root: Vec<u8> = (0x500..0x520).map(|a| pc.board().peek(a)).collect();
    eprintln!("0:0500 {root:02X?}");
}

/// With the EGA/VGA display, our VGA card's BIOS at C0000h is called by ours and sets its text mode.
#[test]
fn a_vga_card_is_found_by_the_rom_scan() {
    let mut config = Config::new(Model::Ibm5160);
    config.sample_rate = 8000;
    config.display = Display::Card;
    let mut pc = Pc::new(config);
    for _ in 0..200 {
        pc.frame();
    }
    // The VGA's BIOS moved the board's INT 10h to INT 42h and put its own in.
    let vector = |pc: &Pc, n: u32| u32::from(pc.board().peek(n * 4 + 2)) | u32::from(pc.board().peek(n * 4 + 3)) << 8;
    assert_eq!(vector(&pc, 0x10), 0xC000);
    assert_eq!(vector(&pc, 0x42), 0xF000);
    let p = pc.picture();
    assert_eq!((p.width, p.height), (720, 400));
}
