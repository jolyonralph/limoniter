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

/// A boot sector that sets mode `mode`, writes "Hi" in colour 0Ah at the cursor, and a dot of colour 3 at 50,100, reads
/// both back to 0:600h (the character, then the dot), scrolls the screen up a line, and stops.
fn draws_in(mode: u8) -> String {
    format!(
        "
        bits 16
        cpu 8086
        org 7C00h
        xor ax,ax
        mov ds,ax
        mov ax,{mode}
        int 10h
        mov ax,0E48h
        mov bx,000Ah
        int 10h
        mov ax,0E69h
        int 10h
        mov ax,0C03h
        mov cx,50
        mov dx,100
        xor bx,bx
        int 10h
        mov ah,0Dh
        int 10h
        mov [601h],al
        mov ah,2
        xor dx,dx
        int 10h
        mov ah,8
        int 10h
        mov [600h],al
        mov ax,0C04h
        mov cx,51
        mov dx,100
        int 10h
        mov byte [602h],1
        xor ah,ah
        int 16h
        mov ax,0601h
        xor bx,bx
        xor cx,cx
        mov dx,184Fh
        int 10h
        mov byte [602h],2
stop:   hlt
        jmp stop
"
    )
}

/// Runs until the program has put `stage` at 0:602h, and a few frames more for the picture.
fn until_stage(pc: &mut Pc, stage: u8) {
    for _ in 0..900 {
        pc.frame();
        if pc.board().ram[0x602] == stage {
            for _ in 0..4 {
                pc.frame();
            }
            return;
        }
    }
    let r = pc.cpu.registers();
    panic!("never got to {stage}, at {:04X}:{:04X}\n{}", r.cs, r.ip, pc.screen_text());
}

/// The dots of the picture that aren't black: how many of each colour.
fn colours(pc: &mut Pc) -> std::collections::BTreeMap<[u8; 3], usize> {
    let mut out = std::collections::BTreeMap::new();
    for p in pc.picture().rgba.as_chunks::<4>().0 {
        if p[..3] != [0, 0, 0] {
            *out.entry([p[0], p[1], p[2]]).or_default() += 1;
        }
    }
    out
}

/// The PCjr and the Tandy 1000 boot, say what memory they have and keep the picture's 16K from DOS, and their BIOS
/// draws and reads characters and dots in the three modes the PC hasn't got, and scrolls them.
#[test]
fn a_pcjr_and_a_tandy_draw_in_their_16_colour_modes() {
    for (model, whole, left) in [(Model::Pcjr, "128K", 112), (Model::Tandy1000, "640K", 624)] {
        let mut pc = machine(model);
        pc.insert_floppy(0, boot_floppy(PRINTS_AND_READS, b"SECTOR TWO\0"), true);
        run_until(&mut pc, "BOOTED SECTOR TWO", 900).unwrap();
        assert!(pc.screen_text().contains(whole), "{}", pc.screen_text());
        assert_eq!(u16::from_le_bytes([pc.board().ram[0x413], pc.board().ram[0x414]]), left);
        // How programs tell them: the PCjr's model byte, the Tandy's 21h.
        assert_eq!((pc.board().peek(0xFFFFE) == 0xFD, pc.board().peek(0xFC000) == 0x21), (model == Model::Pcjr, model == Model::Tandy1000));
        for mode in [4u8, 6, 8, 9, 10] {
            let mut pc = machine(model);
            pc.insert_floppy(0, boot_floppy(&draws_in(mode), &[]), true);
            until_stage(&mut pc, 1);
            let two = mode == 6;
            assert_eq!(pc.board().ram[0x600], b'H', "{model:?} mode {mode}");
            assert_eq!(pc.board().ram[0x601], if two { 1 } else { 3 }, "{model:?} mode {mode}");
            let seen = colours(&mut pc);
            if mode == 8 || mode == 9 {
                // Light green letters, and the cyan and red dots.
                let dot = if mode == 8 { 4 } else { 2 };
                assert_eq!((seen.len(), seen[&[0, 0xAA, 0xAA]], seen[&[0xAA, 0, 0]]), (3, dot, dot), "{model:?} mode {mode}: {seen:?}");
                assert!(seen.contains_key(&[0x55, 0xFF, 0x55]));
            } else {
                assert!(!seen.is_empty(), "{model:?} mode {mode}");
            }
            // The letters go off the top; the dots stay on the screen, eight lines up.
            pc.type_text(" ");
            until_stage(&mut pc, 2);
            let after = colours(&mut pc);
            if mode == 8 || mode == 9 {
                assert_eq!((after.len(), after[&[0, 0xAA, 0xAA]]), (2, seen[&[0, 0xAA, 0xAA]]), "{model:?} mode {mode}");
            }
        }
    }
}

/// Their sound chip is heard: a tone on its first voice.
#[test]
fn a_pcjr_and_a_tandy_play_their_sound_chip() {
    for model in [Model::Pcjr, Model::Tandy1000] {
        let mut pc = machine(model);
        for _ in 0..30 {
            pc.frame();
        }
        pc.take_sound();
        let clock = pc.clock();
        let board = pc.board_mut();
        let b = board.port_read(0x61, clock);
        board.port_write(0x61, b | 0x60, clock);
        for v in [0x8E, 0x0F, 0x90] {
            board.port_write(0xC0, v, clock);
        }
        for _ in 0..10 {
            pc.frame();
        }
        let loudest = pc.take_sound().iter().map(|s| s[0].abs()).fold(0.0, f32::max);
        assert!(loudest > 0.05, "{model:?}: {loudest}");
    }
}

/// The PC1640 starts with its Paradise EGA in the EGA's 350-line text; a program writing the CGA's mode register finds a
/// CGA, with the text still there; and a snapshot puts it all back.
#[test]
fn a_pc1640_boots_on_its_paradise_ega_and_becomes_a_cga() {
    use crate::pc::pega::Emulation;
    let mut pc = machine(Model::Pc1640);
    pc.insert_floppy(0, boot_floppy(PRINTS_AND_READS, b"SECTOR TWO\0"), true);
    // It waits for a key: the text is in the display's memory by then.
    let shown = |pc: &mut Pc| {
        let card = pc.card_mut::<super::super::video_card::PegaCard>().unwrap();
        (0..2000).map(|i| card.pega.read(0xB8000 + i * 2).unwrap_or(0) as char).collect::<String>()
    };
    let mut frames = 0;
    while !shown(&mut pc).contains("BOOTED SECTOR TWO") {
        pc.frame();
        frames += 1;
        assert!(frames < 900, "{:?}", shown(&mut pc));
    }
    assert!(shown(&mut pc).contains("640K"));
    for _ in 0..3 {
        pc.frame();
    }
    let p = pc.picture();
    assert_eq!((p.width, p.height), (640, 350));
    let before = pc.snapshot();
    // Blinking off, as a program for a CGA does it, with nothing else set.
    let clock = pc.clock();
    pc.board_mut().port_write(0x3D8, 0x09, clock);
    for _ in 0..4 {
        pc.frame();
    }
    assert!(shown(&mut pc).contains("BOOTED SECTOR TWO"));
    let p = pc.picture();
    assert_eq!((p.width, p.height), (640, 200));
    let emulation = |pc: &mut Pc| pc.card_mut::<super::super::video_card::PegaCard>().unwrap().pega.emulation;
    assert_eq!(emulation(&mut pc), Emulation::Cga);
    pc.restore(&before);
    for _ in 0..3 {
        pc.frame();
    }
    assert_eq!((emulation(&mut pc), pc.picture().height), (Emulation::Ega, 350));
}

/// Pictures of the three machines' screens, to look at.
#[test]
#[ignore = "writes pictures to the folder in LIMONITER_PC_SHOTS"]
fn pictures_of_the_machines() {
    let Some(folder) = std::env::var_os("LIMONITER_PC_SHOTS") else { return };
    for model in [Model::Pcjr, Model::Tandy1000, Model::Pc1640] {
        for mode in [3u8, 4, 9, 10, 14] {
            if (mode == 14) != (model == Model::Pc1640) && mode > 4 {
                continue;
            }
            let mut pc = machine(model);
            pc.insert_floppy(0, boot_floppy(&draws_in(mode), &[]), true);
            until_stage(&mut pc, 1);
            let p = pc.picture().clone();
            let png = crate::agent_prompt::encode_png(p.width, p.height, &p.rgba).unwrap();
            std::fs::write(Path::new(&folder).join(format!("{}-{mode}.png", model.id())), png).unwrap();
        }
    }
}

/// Runs real software and takes pictures as it goes, for looking at: LIMONITER_RUN_FLOPPY (or _DOS, a folder of files for a
/// bootable floppy, the kernel named KERNEL.SYS), _HD, _MODEL, _DISPLAY, _MEMORY, _SECONDS, _EVERY (seconds a picture), _KEYS ("12:enter 14:text")
/// and _SHOTS, the folder the pictures go to.
#[test]
#[ignore = "needs a disk in LIMONITER_RUN_FLOPPY or files in LIMONITER_RUN_DOS"]
fn run_real_software() {
    let var = |name: &str| std::env::var(format!("LIMONITER_RUN_{name}")).ok();
    let mut config = Config::new(var("MODEL").and_then(|m| Model::from_id(&m)).unwrap_or(Model::Ibm5160));
    config.sample_rate = 8000;
    config.memory_kb = var("MEMORY").and_then(|m| m.parse().ok()).unwrap_or(config.memory_kb);
    config.display = var("DISPLAY").and_then(|d| Display::from_id(&d)).unwrap_or(config.display);
    config.composite = var("COMPOSITE").map(|c| if c == "new" { crate::pc::cga::Output::CompositeNew } else { crate::pc::cga::Output::CompositeOld });
    let mut pc = Pc::new(config);
    let floppy = match var("DOS") {
        Some(folder) => {
            let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(folder).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().to_uppercase(), std::fs::read(e.path()).unwrap())).collect();
            files.push(("MOUSE.COM".into(), super::super::mouse_driver::driver().unwrap()));
            if let Some(program) = var("PROGRAM") {
                let (name, arguments) = program.split_once(',').unwrap_or((&program, ""));
                files.push(("RUN.COM".into(), super::super::dos_floppy::starter(name, arguments).unwrap()));
            }
            files.sort_by_key(|(name, _)| (name != "KERNEL.SYS", name.clone()));
            super::super::dos_floppy::make("TEST", &files.iter().map(|(n, b)| (n.as_str(), &b[..])).collect::<Vec<_>>()).unwrap()
        }
        None => std::fs::read(var("FLOPPY").expect("LIMONITER_RUN_FLOPPY")).unwrap(),
    };
    assert!(pc.insert_floppy(0, floppy, false));
    if let Some(hd) = var("HD") {
        pc.attach_hard_disk(0, super::super::hdc::HardDisk::from_image(std::fs::read(hd).unwrap(), None).unwrap());
    }
    let shots = var("SHOTS").expect("LIMONITER_RUN_SHOTS");
    let number = |name: &str, or: f64| var(name).and_then(|n| n.parse().ok()).unwrap_or(or);
    let (seconds, every) = (number("SECONDS", 20.0), number("EVERY", 5.0));
    let keys: Vec<(f64, String)> = var("KEYS").unwrap_or_default().split_whitespace().filter_map(|k| k.split_once(':').map(|(t, k)| (t.parse().unwrap(), k.replace("enter", "\r").replace("space", " ").replace("esc", "\x1B")))).collect();
    let (mut next, mut typed) = (every, 0);
    let clock = |pc: &Pc| pc.clock() as f64 / 4_772_727.0;
    while clock(&pc) < seconds {
        pc.frame();
        pc.take_sound();
        let now = clock(&pc);
        if let Some((at, text)) = keys.get(typed)
            && now >= *at
        {
            if !text.starts_with("mouse") {
                pc.type_text(text);
            }
            // `mouse-30/20/1` is the mouse moved that far, its left button as given.
            if let Some(to) = text.strip_prefix("mouse") {
                let n: Vec<i32> = to.split('/').map(|n| n.parse().unwrap()).collect();
                pc.mouse(n[0], n[1], [n[2] != 0, false]);
            }
            typed += 1;
        }
        if now >= next {
            let p = pc.picture().clone();
            let png = crate::agent_prompt::encode_png(p.width, p.height, &p.rgba).unwrap();
            std::fs::write(Path::new(&shots).join(format!("{next:06.1}.png")), png).unwrap();
            next += every;
        }
    }
    let r = pc.cpu.registers();
    println!("at {:04X}:{:04X} after {:.1}s\n{}", r.cs, r.ip, clock(&pc), pc.screen_text());
    // _HD_AFTER is where the hard disk is kept as it then was.
    if let (Some(to), Some(disk)) = (var("HD_AFTER"), pc.hard_disk(0)) {
        std::fs::write(to, &disk.data).unwrap();
    }
}

/// Eight sectors read from the hard disk in one go, by a program whose code is far from anything else: the adapter gives
/// its bytes one at a time, so the processor isn't kept off the bus (0.26; it was, for a whole sector, and gave up).
#[test]
fn the_hard_disk_is_read_with_the_processor_still_running() {
    let mut image: Vec<u8> = (0..306 * 4 * 17 * 512usize).map(|i| (i / 512 * 7 + i % 251) as u8).collect();
    image[510] = 0x55;
    let mut pc = machine(Model::Ibm5160);
    pc.attach_hard_disk(0, super::super::hdc::HardDisk::from_image(image.clone(), None).unwrap());
    let code = "
        bits 16
        cpu 8086
        org 7C00h
        xor ax,ax
        mov ds,ax
        mov ax,1000h
        mov es,ax
        xor bx,bx
        mov ax,0208h
        mov cx,0002h
        mov dx,0180h
        int 13h
        mov al,'Y'
        jnc say
        mov al,'N'
say:    mov ah,0Eh
        mov bx,7
        int 10h
stop:   jmp stop
";
    assert!(pc.insert_floppy(0, boot_floppy(code, &[]), true));
    run_until(&mut pc, "Y", 1500).unwrap();
    let from = (17 + 1) * 512;
    let read: Vec<u8> = (0x10000..0x11000).map(|a| pc.board().peek(a)).collect();
    assert!(read == image[from..from + 0x1000]);
}

/// The DOS floppy's boot sector loads a kernel that's bigger than the gap below it, whole, and starts it as FreeDOS's does.
#[test]
fn the_dos_floppy_loads_a_kernel_over_its_own_boot_sector() {
    let mut kernel = assemble(
        "
        bits 16
        cpu 8086
        org 0
        mov ax,cs
        mov ds,ax
        mov al,[0AFFFh]
        or bl,bl
        jnz stop
        mov ah,0Eh
        mov bx,7
        int 10h
stop:   jmp stop
",
        0,
    );
    kernel.resize(0xB000, b'.');
    kernel[0xAFFF] = b'K';
    let floppy = super::super::dos_floppy::make("test", &[("KERNEL.SYS", &kernel), ("A.TXT", b"hello"), ("EMPTY", b"")]).unwrap();
    assert_eq!(floppy.len(), 368_640);
    let mut pc = machine(Model::Ibm5160);
    assert!(pc.insert_floppy(0, floppy, false));
    run_until(&mut pc, "\nK", 2500).or_else(|_| if pc.screen_text().contains('K') { Ok(0) } else { Err(pc.screen_text()) }).unwrap();
    assert!(super::super::dos_floppy::make("test", &[("KERNEL.SYS", &vec![0; 800_000])]).is_err(), "too big for a floppy");
    assert!(super::super::dos_floppy::make("test", &[("NAME TOO LONG.TXT", b"x")]).is_err());
}

/// The Amstrad's mouse driver answers INT 33h with where the mouse has gone and its buttons.
#[test]
fn the_amstrad_mouse_driver_follows_the_mouse() {
    // The driver's own program is put at 2000:0100 and started with DOS's few calls answered here.
    let driver = super::super::mouse_driver::driver().unwrap();
    let code = "
        bits 16
        cpu 8086
        org 7C00h
        xor ax,ax
        mov ds,ax
        mov word [84h],dos
        mov word [86h],0
        mov ax,0201h
        mov cx,0002h
        xor dx,dx
        mov bx,2000h
        mov es,bx
        mov bx,100h
        int 13h
        mov ax,0201h
        mov cx,0003h
        mov bx,300h
        int 13h
        mov ax,2000h
        mov ds,ax
        jmp 2000h:0100h
dos:    push bp
        mov bp,sp
        cmp ah,35h
        je get
        cmp ah,25h
        je set
        cmp ah,31h
        je done
        pop bp
        iret
get:    xor bh,bh
        mov bl,al
        shl bx,1
        shl bx,1
        push ds
        xor ax,ax
        mov ds,ax
        les bx,[bx]
        pop ds
        pop bp
        iret
set:    push es
        push bx
        xor bx,bx
        mov es,bx
        mov bl,al
        shl bx,1
        shl bx,1
        mov [es:bx],dx
        mov [es:bx+2],ds
        pop bx
        pop es
        pop bp
        iret
done:   xor ax,ax
        mov ds,ax
        sti
        int 33h
again:  mov ax,3
        int 33h
        mov [600h],bx
        mov [602h],cx
        mov [604h],dx
        mov byte [606h],1
        jmp again
";
    let mut disk = boot_floppy(code, &[]);
    disk[512..512 + driver.len()].copy_from_slice(&driver);
    let mut pc = machine(Model::Pc1512);
    assert!(pc.insert_floppy(0, disk, true));
    for _ in 0..1500 {
        pc.frame();
        if pc.board().peek(0x606) == 1 {
            break;
        }
    }
    let word = |pc: &Pc, a: u32| i32::from(pc.board().peek(a)) | i32::from(pc.board().peek(a + 1)) << 8;
    let state = |pc: &Pc| (word(pc, 0x600), word(pc, 0x602), word(pc, 0x604));
    assert_eq!(state(&pc), (0, 320, 100));
    let mut go = |by: (i32, i32), buttons| {
        pc.mouse(by.0, by.1, buttons);
        (0..10).for_each(|_| pc.frame());
        state(&pc)
    };
    assert_eq!(go((30, -20), [false, false]), (0, 350, 80));
    assert_eq!(go((0, 0), [true, false]), (1, 350, 80));
    assert_eq!(go((0, 0), [true, true]), (3, 350, 80));
    assert_eq!(go((0, -110), [false, false]), (0, 350, 0), "it stops at the edge");
}

/// The PC1512 BIOS's own calls: the mouse's counts, the memory its batteries keep, the planes, and an ordinary PC without
/// them.
#[test]
fn the_amstrads_own_bios_calls_answer() {
    let code = "
        bits 16
        cpu 8086
        org 7C00h
        xor ax,ax
        mov ds,ax
        mov byte [606h],1
wait:   cmp byte [607h],0
        je wait
        xor ax,ax
        int 15h
        mov [600h],ax
        mov [602h],cx
        mov [604h],dx
        mov ax,0130h
        mov bl,5Ah
        int 15h
        mov ax,0230h
        int 15h
        mov [608h],ax
        mov ax,0305h
        int 15h
        mov dx,3DDh
        in al,dx
        mov [60Ah],al
        mov ax,0170h
        int 15h
        mov [60Bh],ah
        mov ah,6
        xor bx,bx
        int 15h
        mov [60Ch],bx
        mov byte [606h],2
stop:   jmp stop
";
    for (model, own) in [(Model::Pc1512, true), (Model::Ibm5160, false)] {
        let mut pc = machine(model);
        assert!(pc.insert_floppy(0, boot_floppy(code, &[]), true));
        let until = |pc: &mut Pc, stage: u8| {
            for _ in 0..1500 {
                if pc.board().peek(0x606) == stage {
                    return;
                }
                pc.frame();
            }
            panic!("never got to {stage}: {}", pc.screen_text());
        };
        until(&mut pc, 1);
        pc.mouse(12, -7, [false; 2]);
        pc.board_mut().poke(0x607, 1);
        until(&mut pc, 2);
        let word = |a: u32| u16::from(pc.board().peek(a)) | u16::from(pc.board().peek(a + 1)) << 8;
        if own {
            assert_eq!((word(0x600) >> 8, word(0x602) as i16, word(0x604) as i16), (0, 12, -7));
            assert_eq!((word(0x608), pc.board().peek(0x60A), pc.board().peek(0x60B), word(0x60C)), (0x5A, 5, 1, 3));
        } else {
            assert_eq!((word(0x600) >> 8, word(0x60C)), (0x86, 0));
        }
    }
}
