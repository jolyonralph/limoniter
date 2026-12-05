//! Raster gradients: a colour for each line of the screen, made into the code that changes a colour register as the
//! beam goes down, for each machine that can: the Amiga's copper, the C64's raster interrupts, the ST's Timer B, the
//! SNES's HDMA, the Mega Drive's horizontal interrupt, the Atari 8-bit's display list interrupt, the VGA's DAC and
//! the Spectrum Next's copper. The colours come from `gradient::on_machine`; the Gradient maker shows them.
//!
//! Each machine's code is made as text, in the assembler people use for it (ca65 for the SNES, vasm for the Mega
//! Drive, MADS or Limoniter's own for the Atari 8-bit, NASM for the VGA, sjasmplus for the Next); the C64, ST and
//! Amiga programs come from the raster designer's own code.

use crate::colour_picker::{Machine, Snapped};
use std::fmt::Write as _;

/// What a raster gradient is written for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The line of the frame the first colour is on, counting as the machine counts (the Amiga's $2C is the first
    /// line of a usual PAL display).
    pub first_line: u16,
    /// Which colour register changes, by the machine's own number (see `registers`).
    pub register: u16,
    /// A new colour every so many lines.
    pub every: u16,
}

/// A raster gradient as source, and a whole program to try it in if the machine has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// What goes in at the cursor: the table, list or code that does the gradient.
    pub source: String,
    /// A program that shows the gradient on its own (for a new file), if there's one for this machine.
    pub program: Option<String>,
    /// What to know: where it has to go, what it takes over, what it was checked with.
    pub notes: Vec<String>,
}

/// The machines a raster gradient can be written for.
pub fn machines() -> Vec<Machine> {
    vec![Machine::Amiga, Machine::AmigaAga, Machine::C64, Machine::AtariSt, Machine::AtariSte, Machine::Atari8, Machine::Snes, Machine::MegaDrive, Machine::Vga, Machine::Next]
}

/// The Atari 8-bit's colour registers a display list interrupt can change: low byte of the address in $D0xx, name.
const ATARI8_REGISTERS: [(u16, &str); 9] = [
    (0x1A, "COLBK ($D01A, background)"),
    (0x16, "COLPF0 ($D016)"),
    (0x17, "COLPF1 ($D017)"),
    (0x18, "COLPF2 ($D018)"),
    (0x19, "COLPF3 ($D019)"),
    (0x12, "COLPM0 ($D012)"),
    (0x13, "COLPM1 ($D013)"),
    (0x14, "COLPM2 ($D014)"),
    (0x15, "COLPM3 ($D015)"),
];

/// The Next's registers the copper changes: the fallback colour, or one of the ULA palette's entries 16 to 23 (the
/// paper and border colours 0 to 7), numbered $100 and the entry.
const NEXT_FALLBACK: u16 = 0x4A;
const NEXT_PALETTE: u16 = 0x100;

/// The colour registers a machine's raster gradient can change, with their names (the first is the usual one).
pub fn registers(machine: Machine) -> Vec<(u16, String)> {
    use crate::i18n::{tf, tr};
    match machine {
        Machine::Amiga | Machine::AmigaAga => (0..32).map(|n| (n, format!("COLOR{n:02}"))).collect(),
        Machine::C64 | Machine::AtariSt | Machine::AtariSte => design_machine(machine).map_or_else(Vec::new, |m| m.colours()),
        Machine::Snes => vec![(0, tr("Fixed colour (COLDATA, $2132)").to_string()), (1, tr("CGRAM colour 0 ($2121, $2122)").to_string())],
        Machine::MegaDrive => (0..64).map(|n| (n, tf!("CRAM colour {n} (palette line {}, colour {})", n / 16, n % 16))).collect(),
        Machine::Atari8 => ATARI8_REGISTERS.iter().map(|(n, name)| (*n, (*name).to_string())).collect(),
        Machine::Vga => (0..256).map(|n| (n, tf!("DAC entry {n}"))).collect(),
        Machine::Next => {
            let mut list = vec![(NEXT_FALLBACK, tr("Fallback colour (NextReg $4A)").to_string())];
            list.extend((0..8).map(|n| (NEXT_PALETTE + 16 + n, tf!("ULA palette entry {} (paper or border colour {n})", 16 + n))));
            list
        }
        _ => Vec::new(),
    }
}

/// The lines a frame has that can be coloured, first and last, as `Options::first_line` counts them (PAL for the
/// Amiga and C64). The C64's are the display window's, the ST's the display's from 1, the SNES's, Mega Drive's and
/// Atari's from the first line of the picture, the VGA's the scan lines of mode 13h's 400, the Next's the copper's.
pub fn lines(machine: Machine) -> (u16, u16) {
    match machine {
        Machine::Amiga | Machine::AmigaAga => (0x2C, 0x12B),
        Machine::C64 => (51, 250),
        Machine::AtariSt | Machine::AtariSte => (1, 199),
        Machine::Snes | Machine::MegaDrive => (0, 223),
        Machine::Atari8 => (0, 231),
        Machine::Vga => (0, 399),
        Machine::Next => (0, 255),
        _ => (0, 0),
    }
}

fn design_machine(machine: Machine) -> Option<crate::raster_designer::Machine> {
    use crate::raster_designer::Machine as D;
    match machine {
        Machine::Amiga => Some(D::Amiga),
        Machine::AmigaAga => Some(D::AmigaAga),
        Machine::C64 => Some(D::C64),
        Machine::AtariSt => Some(D::St),
        Machine::AtariSte => Some(D::Ste),
        _ => None,
    }
}

/// The colours as runs: how many lines each lasts, from the first line of the machine's range (`lead` lines of
/// `before` first if the gradient doesn't start there), merging neighbours that are the same colour.
fn runs(colours: &[Snapped], options: &Options, first: u16, before: u32, after: bool) -> Vec<(u32, u32)> {
    let every = u32::from(options.every.max(1));
    let mut out: Vec<(u32, u32)> = Vec::new();
    let mut add = |lines: u32, value: u32| {
        if lines == 0 {
            return;
        }
        match out.last_mut() {
            Some(last) if last.1 == value => last.0 += lines,
            _ => out.push((lines, value)),
        }
    };
    add(u32::from(options.first_line.saturating_sub(first)), before);
    for c in colours {
        add(every, c.value);
    }
    if after {
        add(1, before);
    }
    out
}

/// A line of `.byte` or `dc.w` data, so many to a line.
fn data_lines(prefix: &str, values: &[String], per_line: usize) -> String {
    values.chunks(per_line.max(1)).map(|chunk| format!("    {prefix} {}\n", chunk.join(","))).collect()
}

/// The gradient, a colour a line from `options.first_line` on, written for the machine; None if it can't do raster
/// gradients.
pub fn write(machine: Machine, colours: &[Snapped], options: &Options) -> Option<Written> {
    match machine {
        Machine::Amiga | Machine::AmigaAga => Some(amiga(machine, colours, options)),
        Machine::C64 | Machine::AtariSt | Machine::AtariSte => Some(designed(machine, colours, options)),
        Machine::Snes => Some(snes(colours, options)),
        Machine::MegaDrive => Some(mega_drive(colours, options)),
        Machine::Atari8 => Some(atari8(colours, options)),
        Machine::Vga => Some(vga(colours, options)),
        Machine::Next => Some(next(colours, options)),
        _ => None,
    }
}

// The Amiga, the C64 and the ST.

fn amiga(machine: Machine, colours: &[Snapped], options: &Options) -> Written {
    use crate::i18n::tr;
    let every = options.every.max(1);
    let stops = colours.iter().enumerate().map(|(i, c)| crate::amiga_copper::Stop { line: options.first_line + i as u16 * every, rgb: c.rgb }).collect();
    let gradient = crate::amiga_copper::Gradient { stops, register: options.register, aga: machine == Machine::AmigaAga, every, ..crate::amiga_copper::Gradient::default() };
    let program = designed(machine, colours, options).program;
    let mut notes = vec![
        tr("A copper list: a WAIT and a MOVE for each colour. It goes in chip memory and COP1LC points at it.").to_string(),
        tr("Past line 255 the copper needs a WAIT for $FFDF,$FFFE first; the list has it where the lines cross.").to_string(),
    ];
    if machine == Machine::AmigaAga {
        notes.push(tr("AGA colours are written as two words, the high nibbles then (after LOCT in BPLCON3) the low ones.").to_string());
    }
    Written { source: gradient.source(), program, notes }
}

/// The raster designer's design for the colours: a bar of one colour for each step, on the register.
fn design_of(machine: Machine, colours: &[Snapped], options: &Options) -> Option<crate::raster_designer::Design> {
    use crate::raster_designer::{Bar, Design};
    let dm = design_machine(machine)?;
    let every = options.every.max(1);
    let bars = colours.iter().enumerate().map(|(i, c)| Bar { top: options.first_line + i as u16 * every, height: every, colours: vec![c.rgb], targets: vec![options.register] }).collect();
    Some(Design { bars, splits: Vec::new(), base: Default::default(), ..Design::new(dm) })
}

fn designed(machine: Machine, colours: &[Snapped], options: &Options) -> Written {
    use crate::i18n::{tf, tr};
    use crate::raster_designer::Machine as D;
    let Some(design) = design_of(machine, colours, options) else {
        return Written { source: String::new(), program: None, notes: Vec::new() };
    };
    match design.machine {
        D::Amiga | D::AmigaAga => Written { source: String::new(), program: Some(design.amiga_program()), notes: Vec::new() },
        D::C64 => {
            let source = design.source().unwrap_or_default();
            let program = format!("* = $0801\n !word +, 10\n !byte $9e\n !text \"2061\"\n !byte 0\n+ !word 0\nstart\n jsr {}_setup\nmain\n jmp main\n{source}", design.prefix);
            let notes = vec![
                tr("Raster interrupts from the raster designer's code: one every few lines, each waiting for $D012 to reach its line and then storing, so the change comes in the first cycles of the line.").to_string(),
                tf!("Call {}_setup once; it takes over the raster interrupt (the KERNAL stays out unless the designer is told otherwise).", design.prefix),
                tr("Checked in VICE (x64sc).").to_string(),
            ];
            Written { source, program: Some(program), notes }
        }
        D::St | D::Ste => {
            let source = design.source().unwrap_or_default();
            let starter = crate::st_starters::ST_DEMO;
            let vbl = "        clr.b   TBCR.w                  ; stop Timer B\n        move.b  #BAR_LINES,TBDR.w       ; an interrupt every BAR_LINES lines\n        move.b  #8,TBCR.w               ; event count mode: it counts display lines\n";
            let colour = "        move.w  (a0)+,COLOR0.w          ; the colour above the first change\n";
            let program = (starter.contains(vbl) && starter.contains(colour)).then(|| starter.replace(vbl, "        bsr     raster_vbl\n").replace(colour, "").replace("draw_screen:\n", &format!("{source}\ndraw_screen:\n")));
            let notes = vec![
                tr("Timer B counts display lines and interrupts at the end of the line before each change; the handlers are the raster designer's.").to_string(),
                tr("Call raster_setup once in supervisor mode, and raster_vbl from your VBL handler every frame. Lines count from 1, the first line of the display.").to_string(),
                tr("Checked in Hatari.").to_string(),
            ];
            Written { source, program, notes }
        }
    }
}

// The Super Nintendo.

fn snes(colours: &[Snapped], options: &Options) -> Written {
    use crate::i18n::tr;
    let cgram = options.register == 1;
    let mut runs = runs(colours, options, 0, 0, true);
    // HDMA does a line's transfer in the blanking before it, so a change shows from the line one before its entry's start:
    // everything after the first line comes a line later in the table.
    if options.first_line > 0 {
        runs[0].0 += 1;
    }
    // An HDMA entry's line count is 1 to 127 (a count of 0 ends the table), so a longer run is cut.
    let entries: Vec<(u8, u32)> = runs.iter().flat_map(|(lines, value)| (0..*lines).step_by(127).map(move |at| ((*lines - at).min(127) as u8, *value))).collect();
    let (red, green, blue) = (|v: u32| v & 31, |v: u32| v >> 5 & 31, |v: u32| v >> 10 & 31);
    let mut s = String::new();
    if cgram {
        s.push_str("; HDMA gradient on CGRAM colour 0, the backdrop. One channel in transfer mode 3 writes $2121 twice and $2122\n; twice a line: the colour's address (0, as the colour just written moved it on) then its low and high bytes.\n; Each entry is a line count, then the four bytes. BGR555 colours: %0bbbbbgggggrrrrr.\nhdma_colour:\n");
        for (n, v) in &entries {
            let _ = writeln!(s, "    .byte ${n:02X},$00,$00,${:02X},${:02X}    ; {n} lines of ${v:04X}", v & 0xFF, v >> 8);
        }
        s.push_str("    .byte 0                         ; the end of the table\n\n");
        s.push_str("; Call once, with the accumulator 8 bits (sep #$20) and the display on. Channel 1 does the rest, every frame.\nhdma_gradient_start:\n    .a8\n    lda #$03                ; DMAP1: mode 3, A bus to B bus, direct table\n    sta $4310\n    lda #$21                ; BBAD1: from $2121 on (CGADD, then CGDATA)\n    sta $4311\n    lda #<hdma_colour\n    sta $4312\n    lda #>hdma_colour\n    sta $4313\n    lda #^hdma_colour\n    sta $4314\n    lda #%00000010          ; HDMAEN: channel 1\n    sta $420C\n    rts\n");
    } else {
        s.push_str("; HDMA gradient on the fixed colour (COLDATA, $2132) added to the backdrop by colour math. Every write to\n; $2132 is one channel's five bits: bit 5 red, bit 6 green, bit 7 blue. Channel 1 (transfer mode 2, two writes\n; a line) sends red and green, channel 2 (mode 0, one write) blue. Each entry is a line count, then the bytes.\nhdma_red_green:\n");
        for (n, v) in &entries {
            let _ = writeln!(s, "    .byte ${n:02X},${:02X},${:02X}        ; {n} lines of ${v:04X}", 0x20 | red(*v), 0x40 | green(*v));
        }
        s.push_str("    .byte 0                         ; the end of the table\nhdma_blue:\n");
        for (n, v) in &entries {
            let _ = writeln!(s, "    .byte ${n:02X},${:02X}", 0x80 | blue(*v));
        }
        s.push_str("    .byte 0\n\n");
        s.push_str("; Call once, with the accumulator 8 bits (sep #$20) and the display on. Channels 1 and 2 do the rest, every frame.\nhdma_gradient_start:\n    .a8\n    lda #$00                ; CGWSEL: the fixed colour is what's added, with no clipping\n    sta $2130\n    lda #$20                ; CGADSUB: add it to the backdrop only\n    sta $2131\n    lda #$02                ; DMAP1: mode 2, A bus to B bus, direct table\n    sta $4310\n    lda #$32                ; BBAD1: $2132, COLDATA\n    sta $4311\n    lda #<hdma_red_green\n    sta $4312\n    lda #>hdma_red_green\n    sta $4313\n    lda #^hdma_red_green\n    sta $4314\n    lda #$00                ; DMAP2: mode 0\n    sta $4320\n    lda #$32\n    sta $4321\n    lda #<hdma_blue\n    sta $4322\n    lda #>hdma_blue\n    sta $4323\n    lda #^hdma_blue\n    sta $4324\n    lda #%00000110          ; HDMAEN: channels 1 and 2\n    sta $420C\n    rts\n");
    }
    let program = format!(
        "; A whole SNES program (LoROM) showing the gradient with nothing else on the screen. Build:\n;   ca65 --cpu 65816 gradient.s -o gradient.o\n;   ld65 -C lorom.cfg gradient.o -o gradient.sfc\n; with lorom.cfg:\n;   MEMORY {{ ROM: start = $8000, size = $8000, fill = yes, fillval = $00; }}\n;   SEGMENTS {{ CODE: load = ROM, type = ro; HEADER: load = ROM, type = ro, start = $FFC0; VECTORS: load = ROM, type = ro, start = $FFE0; }}\n\n    .p816\n    .smart\n\n    .segment \"HEADER\"\n    .byte \"RASTER GRADIENT\",0,0,0,0,0,0   ; the title, 21 bytes\n    .byte $20,$00,$08,$00,$00,$00,$00   ; LoROM, no extra chips, 256 kbit, no RAM, Japan, no licence, version 0\n    .word $FFFF,$0000               ; checksum's complement and checksum (emulators don't check)\n\n    .segment \"VECTORS\"\n    .word 0,0                       ; $FFE0 to $FFE3: unused\n    .word 0,0,0,nmi,0,0             ; native mode: COP, BRK, ABORT, NMI, unused, IRQ\n    .word 0,0                       ; unused\n    .word 0,0,0,nmi,reset,0         ; emulation mode: COP, unused, ABORT, NMI, RESET, IRQ\n\n    .segment \"CODE\"\nnmi:\n    rti\n\nreset:\n    sei\n    clc\n    xce                     ; out of 6502 emulation mode\n    rep #$38                ; 16-bit index, binary arithmetic\n    ldx #$1FFF\n    txs\n    sep #$30                ; 8-bit accumulator and index\n    .a8\n    .i8\n    lda #$8F\n    sta $2100               ; the screen off while the registers are set\n    stz $4200               ; no interrupts\n    stz $420B               ; no DMA\n    stz $420C               ; no HDMA\n    stz $212C               ; no layers: only the backdrop\n    stz $212D\n    stz $2121               ; CGRAM colour 0: black\n    stz $2122\n    stz $2122\n    jsr hdma_gradient_start\n    lda #$0F\n    sta $2100               ; the screen on, full brightness\nforever:\n    bra forever\n\n{s}"
    );
    let notes = vec![
        tr("HDMA runs by itself once the channels are set: the table is read a line at a time with no CPU time spent. Written for ca65 (.p816, accumulator 8 bits).").to_string(),
        if cgram {
            tr("CGRAM colour 0 is the backdrop (the colour behind every layer). Transfer mode 3 writes CGADD twice so the colour goes to 0 on every line.").to_string()
        } else {
            tr("The fixed colour is added to the backdrop, so CGRAM colour 0 should be black. Layers that cover the backdrop need colour math turned on for them in CGADSUB ($2131) to show it.").to_string()
        },
        tr("Lines count from the first picture line (0). The first run is one line longer than the lines above the gradient, since the transfer for a line is made in the blanking before it. A line count over 127 is split into entries, and the last entry puts the colour back to black.").to_string(),
        tr("Colours are BGR555 words, %0bbbbbgggggrrrrr. HDMA channels 1 and 2 are used; HDMAEN ($420C) is set, so other HDMA channels you use need their bits set too.").to_string(),
    ];
    Written { source: s, program: Some(program), notes }
}

// The Mega Drive.

fn mega_drive(colours: &[Snapped], options: &Options) -> Written {
    use crate::i18n::{tf, tr};
    let every = u32::from(options.every.max(1));
    let entry = u32::from(options.register.min(63));
    // The horizontal interrupt counts from line 0, so the lines before the first colour are whole steps of black.
    let lead = u32::from(options.first_line) / every;
    let mut values: Vec<String> = Vec::new();
    values.extend((0..lead).map(|_| "$0000".to_string()));
    values.extend(colours.iter().map(|c| format!("${:04X}", c.value)));
    values.push("$0000".into());
    let command = 0xC000_0000u32 | (entry * 2) << 16;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "; Raster gradient on CRAM colour {entry}: the horizontal interrupt (VDP register 10) comes every {every} line{} and\n; writes the next colour of the table, $0BGR with each channel in its even bit (three bits, 9-bit colour).\n; The vertical interrupt starts the table again and sets the first colour; each interrupt after sets the next.\ngrad_pos   equ $FFFFF0      ; a long in RAM: where in the table the next colour is\ngrad_data  equ $C00000      ; the VDP's data port\ngrad_ctrl  equ $C00004      ; and its control port\n",
        if every == 1 { "" } else { "s" }
    );
    s.push_str("grad_table:\n");
    s.push_str(&data_lines("dc.w", &values, 8));
    s.push_str("grad_end:\n\n");
    let _ = write!(
        s,
        "; Call once after the VDP is set up: the horizontal interrupt every {every} lines, and switched on in register 0.\ngrad_setup:\n        move.w  #$8A00+{every}-1,grad_ctrl      ; register 10: a horizontal interrupt every {every} lines\n        move.w  #$8014,grad_ctrl                ; register 0: horizontal interrupt on (and the bit that has to be 1)\n        rts\n\n; Call from the vertical interrupt (VBlank) every frame, with a0 free: the table's first colour, ready for line 0.\ngrad_vint:\n        lea     grad_table,a0\n        move.l  #${command:08X},grad_ctrl      ; CRAM write, colour {entry}\n        move.w  (a0)+,grad_data\n        move.l  a0,grad_pos\n        rts\n\n; The horizontal interrupt's handler (point vector 28, at $70, at it): the next colour, written in the blanking\n; so it doesn't flicker in the picture.\ngrad_hint:\n        move.l  a0,-(sp)\n        movea.l grad_pos,a0\n        cmpa.l  #grad_end,a0\n        bhs.s   .done\n.hblank:\n        btst    #2,grad_ctrl+1                  ; the status register's horizontal blank bit\n        beq.s   .hblank\n        move.l  #${command:08X},grad_ctrl\n        move.w  (a0)+,grad_data\n        move.l  a0,grad_pos\n.done:\n        movea.l (sp)+,a0\n        rte\n"
    );
    let pad = |text: &str, n: usize| format!("{text:<n$}");
    let mut program = String::new();
    let _ = write!(
        program,
        "; A whole Mega Drive ROM (vasm Motorola syntax, vasmm68k_mot -Fbin) showing the gradient on the backdrop, with\n; no pictures. The VDP's register 7 makes CRAM colour {entry} the backdrop.\n        org     $000000\n        dc.l    $00FFFE00,start,int,int,int,int,int,int          ; the vectors: stack, reset, errors\n        dc.l    int,int,int,int\n        dcb.l   12,int\n        dc.l    int,int,int,int,grad_hint,int,vint,int          ; the autovectors: level 4 is the horizontal interrupt, 6 the vertical\n        dcb.l   32,int                                          ; the traps and reserved vectors\n        dc.b    \"{}\"\n        dc.b    \"{}\"\n        dc.b    \"{}\"\n        dc.b    \"{}\"\n        dc.b    \"{}\"\n        dc.w    $0000\n        dc.b    \"{}\"\n        dc.l    $000000,$0003FF,$FF0000,$FFFFFF\n        dc.b    \"{}\"\n        dc.b    \"{}\"\n        dc.b    \"{}\"\n        dc.b    \"{}\"\n\n        org     $200\nstart:\n        move.w  #$2700,sr\n        move.b  $A10001,d0\n        andi.b  #$0F,d0\n        beq.s   .tmss\n        move.l  #$53454741,$A14000                      ; 'SEGA' for the TMSS of later consoles\n.tmss:\n        move.w  grad_ctrl,d0\n        lea     vdp_regs(pc),a0\n        moveq   #(vdp_end-vdp_regs)/2-1,d1\n.regs:\n        move.w  (a0)+,grad_ctrl\n        dbra    d1,.regs\n        move.l  #$C0000000,grad_ctrl                    ; CRAM from the start: all black\n        moveq   #63,d1\n.cram:\n        move.w  #0,grad_data\n        dbra    d1,.cram\n        bsr     grad_setup\n        bsr     grad_vint\n        move.w  #$2000,sr                               ; interrupts on\n.forever:\n        bra.s   .forever\n\nvint:\n        move.l  a0,-(sp)\n        bsr     grad_vint\n        movea.l (sp)+,a0\nint:\n        rte\n\nvdp_regs:\n        dc.w    $8004,$8164                             ; 0: no interrupt yet; 1: display and vertical interrupt on, mode 5\n        dc.w    $8230,$8338,$8407,$8578,$8600           ; the picture's tables, unused\n        dc.w    ${:04X}                                 ; 7: the backdrop is CRAM colour {entry}\n        dc.w    $8B00,$8C81,$8D3F,$8F02,$9001,$9100,$9200\nvdp_end:\n\n{s}",
        pad("SEGA MEGA DRIVE ", 16),
        pad("(C)LMNT 2026.DEC", 16),
        pad("RASTER GRADIENT", 48),
        pad("RASTER GRADIENT", 48),
        pad("GM 00000000-00", 14),
        pad("J", 16),
        pad("", 12),
        pad("", 12),
        pad("", 40),
        pad("JUE", 16),
        0x8700 + entry,
    );
    let notes = vec![
        tr("The horizontal interrupt is the VDP's: register 10 counts lines and an interrupt comes when it runs out. Written for vasm (Motorola syntax) or asm68k.").to_string(),
        tf!("The interrupt comes every {every} lines from line 0, so the first colour is set in the vertical interrupt and {lead} step(s) of black come first if the gradient starts below the top.").to_string(),
        tr("The colour is written once the status register says it's horizontal blank, so it doesn't leave dots in the picture; CRAM is written through the control port as a command, $C000 0000 plus the address.").to_string(),
        tr("Colours are 9-bit, $0BGR with each channel 0 to 14 (even); the VDP's levels aren't linear. Your own vertical interrupt calls grad_vint; the horizontal interrupt's vector is grad_hint.").to_string(),
    ];
    Written { source: s, program: Some(program), notes }
}

// The Atari 8-bit.

fn atari8(colours: &[Snapped], options: &Options) -> Written {
    use crate::i18n::{tf, tr};
    let every = options.every.clamp(1, 255);
    let count = colours.len().min(255);
    let first = options.first_line.min(231);
    let register = 0xD000 + (options.register & 0xFF);
    let name = ATARI8_REGISTERS.iter().find(|(n, _)| *n == options.register & 0xFF).map_or("the colour register", |(_, name)| name.split(' ').next().unwrap_or(""));
    let values: Vec<String> = colours.iter().take(count).map(|c| format!("${:02X}", c.value)).collect();
    let mut s = String::new();
    let _ = writeln!(s, "; Raster gradient on {name} (${register:04X}) with a display list interrupt: it holds the processor for the lines of\n; the gradient, a colour every {every} line{}, each store coming right after a WSYNC, in the blanking before the line.\n; Put the interrupt's bit ($80) on the display list instruction on the line before the gradient's first line.", if every == 1 { "" } else { "s" });
    let _ = writeln!(s, "WSYNC   = $D40A\nNMIEN   = $D40E\nVDSLST  = $0200\n");
    s.push_str("grad_table:\n");
    s.push_str(&data_lines(".byte", &values, 8));
    let _ = write!(s, "\n; Call once: the display list interrupt's handler, and the interrupt on.\ngrad_setup:\n        lda #<grad_dli\n        sta VDSLST\n        lda #>grad_dli\n        sta VDSLST+1\n        lda #$C0\n        sta NMIEN               ; the vertical blank and display list interrupts\n        rts\n\ngrad_dli:\n        pha\n        txa\n        pha\n        tya\n        pha\n");
    if first > 0 {
        let _ = write!(s, "        ldy #{first}                ; lines before the first colour\ngrad_skip:\n        sta WSYNC\n        dey\n        bne grad_skip\n");
    }
    let _ = write!(
        s,
        "        ldx #0\ngrad_next:\n        lda grad_table,x\n        ldy #{every}                ; lines to hold the colour\ngrad_hold:\n        sta WSYNC\n        sta ${register:04X}\n        dey\n        bne grad_hold\n        inx\n        cpx #{count}\n        bne grad_next\n        lda #0                  ; and the colour back to black\n        sta WSYNC\n        sta ${register:04X}\n        pla\n        tay\n        pla\n        tax\n        pla\n        rti\n"
    );
    let program = format!(
        "; A whole Atari 8-bit program showing the gradient. F9 makes the .xex and runs it. The display list is blank\n; lines with the interrupt on the first, so the gradient runs down the screen from its top.\n        org $2000\ndlist:\n        .byte $F0               ; 8 blank lines and the display list interrupt\n        .byte $70,$70,$70,$70,$70,$70,$70,$70,$70,$70\n        .byte $70,$70,$70,$70,$70,$70,$70,$70,$70,$70\n        .byte $70,$70,$70,$70,$70,$70,$70,$70,$70   ; to 240 lines in all\n        .byte $41,<dlist,>dlist ; jump and wait for the vertical blank\n\nstart:\n        lda #<dlist\n        sta $0230               ; SDLSTL: the OS gives ANTIC this list at the next vertical blank\n        lda #>dlist\n        sta $0231\n        jsr grad_setup\nforever:\n        jmp forever\n\n{s}\n        end start\n"
    );
    let notes = vec![
        tr("A display list interrupt's handler spends the frame's lines in a loop: each pass waits for the end of the line with WSYNC and then stores the colour, so it lands in the horizontal blank.").to_string(),
        tf!("The processor is busy for the {} lines of the gradient, so nothing else runs then; the vertical blank interrupt still does.", count as u32 * u32::from(every)),
        tr("Line 0 is the first line of the normal playfield. The table has one byte for each colour (the machine's 256 colours, hue in the high nibble, luminance in the low).").to_string(),
        tr("Written for MADS, ca65 or Limoniter's own 6502 assembler; the last line, end start, says where the program starts (MADS and the own assembler read it).").to_string(),
    ];
    Written { source: s, program: Some(program), notes }
}

// The VGA.

fn vga(colours: &[Snapped], options: &Options) -> Written {
    use crate::i18n::{tf, tr};
    let every = options.every.max(1);
    let entry = options.register.min(255);
    let first = options.first_line.min(399);
    let mut rows: Vec<String> = Vec::new();
    let dac = |v: u32| format!("{},{},{}", v >> 12 & 63, v >> 6 & 63, v & 63);
    if first > 0 {
        rows.push("0,0,0".into());
    }
    rows.extend(colours.iter().map(|c| dac(c.value)));
    rows.push("0,0,0".into());
    let steps = rows.len() - 1;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "; Raster bars on VGA DAC entry {entry}: the colour is changed at the start of each horizontal retrace, found by\n; polling bit 0 of the input status register (port 3DAh), a colour every {every} scan line{}. Mode 13h has 400 scan\n; lines, each pixel row two of them. Written for NASM, 16-bit; call grad_frame for every frame.\ngrad_entry equ {entry}\n",
        if every == 1 { "" } else { "s" }
    );
    s.push_str("grad_table:                         ; red, green and blue, 6 bits each\n");
    s.push_str(&data_lines("db", &rows, 4));
    let wait_first = if first > 0 { first } else { every };
    let write_first = format!("        mov si,grad_table\n        mov bx,{steps}\n        call grad_write         ; the first colour, while the picture isn't drawn\n");
    let _ = write!(
        s,
        "\n; Wait for the next horizontal retrace to start (al is used).\ngrad_hblank:\n.leave:\n        in al,dx\n        test al,1\n        jnz .leave              ; out of the one we may be in\n.enter:\n        in al,dx\n        test al,1\n        jz .enter               ; and into the next\n        ret\n\n; DAC entry grad_entry set to the colour at ds:si, which goes on to the next. dx is left at 3DAh.\ngrad_write:\n        mov dx,3C8h\n        mov al,grad_entry\n        out dx,al\n        inc dx\n        lodsb\n        out dx,al\n        lodsb\n        out dx,al\n        lodsb\n        out dx,al\n        mov dx,3DAh\n        ret\n\n; One frame of the gradient: wait for the vertical retrace to end, then step down the picture.\ngrad_frame:\n        mov dx,3DAh\n.vend:\n        in al,dx\n        test al,8\n        jnz .vend               ; a retrace going on has to finish\n.vstart:\n        in al,dx\n        test al,8\n        jz .vstart              ; and the next to start\n.vover:\n        in al,dx\n        test al,8\n        jnz .vover              ; and end: the picture comes next\n{write_first}.top:\n        in al,dx\n        test al,1\n        jnz .top                ; the first line is being drawn\n        mov cx,{wait_first}              ; lines to the next colour\n.step:\n.wait:\n        call grad_hblank\n        loop .wait\n        call grad_write\n        mov cx,{every}\n        dec bx\n        jnz .step\n        ret\n"
    );
    let program = format!(
        "; A whole VGA program (NASM: nasm -f bin gradient.com -o gradient.com): mode 13h filled with DAC entry {entry}, the\n; gradient run on it every frame until a key is pressed.\n        org 100h\n        mov ax,13h\n        int 10h\n        mov ax,0A000h\n        mov es,ax\n        xor di,di\n        mov al,grad_entry\n        mov ah,al\n        mov cx,32000\n        rep stosw               ; every pixel the one colour\nframe:\n        call grad_frame\n        mov ah,1\n        int 16h                 ; a key waiting?\n        jz frame\n        mov ax,3\n        int 10h                 ; back to text mode\n        ret\n\n{s}"
    );
    let notes = vec![
        tr("The DAC takes six bits a colour; the colour is changed in the horizontal retrace, a few microseconds long, so the three OUTs have to be fast: on a slow PC the first pixels of the next line can show the old colour.").to_string(),
        tr("Lines are scan lines of the 400-line frame: mode 13h's pixel rows are two scan lines each, so 2 lines make one pixel row. Line 0 is the first line drawn after the vertical retrace.").to_string(),
        tf!("Everything on screen drawn in colour {entry} changes, so the picture is drawn in that colour only; others stay as they are."),
        tr("Written for NASM as a .COM file; it doesn't use the BIOS between frames, and it works on any VGA that sets the retrace bits of port 3DAh (DOSBox does).").to_string(),
    ];
    Written { source: s, program: Some(program), notes }
}

// The Spectrum Next.

/// A copper instruction: WAIT for a line (the horizontal position 0), or MOVE a value to a NextReg.
fn copper_wait(line: u16) -> [u8; 2] {
    [0x80 | (line >> 8 & 1) as u8, line as u8]
}

fn next(colours: &[Snapped], options: &Options) -> Written {
    use crate::i18n::{tf, tr};
    let fallback = options.register == NEXT_FALLBACK;
    let entry = (options.register.saturating_sub(NEXT_PALETTE) & 31) as u8;
    let steps = runs(colours, options, 0, 0, true);
    // The copper's list: each instruction's two bytes, with a comment for its line of source.
    let mut list: Vec<(Vec<u8>, String)> = Vec::new();
    let mut position = 0u32;
    for (lines, value) in &steps {
        let l = position.min(511) as u16;
        list.push((copper_wait(l).to_vec(), format!("wait for line {l}")));
        list.extend(set_next(fallback, entry, *value));
        position += lines;
    }
    list.push((vec![0xFF, 0xFF], "halt: wait for a line that never comes".to_string()));
    let total: usize = list.iter().map(|(b, _)| b.len()).sum();
    let mut s = String::new();
    let _ = writeln!(
        s,
        "; Copper list for the ZX Spectrum Next: a WAIT for each line where the colour changes and a MOVE to {}.\n; A WAIT is %1hhhhhhV, VVVVVVVV (horizontal position 0, vertical line V, 9 bits); a MOVE is %0rrrrrrr, value.\ncopper_list:",
        if fallback { "NextReg $4A, the fallback colour".to_string() } else { format!("the ULA palette's entry {entry} through NextRegs $40 and $44") }
    );
    for (bytes, text) in &list {
        let hex: Vec<String> = bytes.iter().map(|b| format!("${b:02X}")).collect();
        let _ = writeln!(s, "    db {:<11}; {text}", hex.join(","));
    }
    s.push_str("copper_end:\n\n");
    let _ = write!(
        s,
        "; Load the list into the copper and start it: it then runs from the top of every frame.\ncopper_start:\n        nextreg $62,%00000000   ; stopped, its index to 0\n        nextreg $61,0\n        ld hl,copper_list\n        ld bc,copper_end-copper_list\n.load:\n        ld a,(hl)\n        nextreg $60,a           ; the next byte of the copper's memory\n        inc hl\n        dec bc\n        ld a,b\n        or c\n        jr nz,.load\n        nextreg $61,0\n        nextreg $62,%11000000   ; run, starting over at each frame\n        ret\n"
    );
    let setup = if fallback { "        nextreg $68,$80         ; the ULA off, so every line shows the fallback colour".to_string() } else { format!("        ld a,{}                  ; the border is the ULA's palette entry {}\n        out ($FE),a", entry & 7, 16 + u32::from(entry & 7)) };
    let program = format!("; A whole Spectrum Next program (sjasmplus, --zxnext) showing the gradient. Run it as a .nex.\n        DEVICE ZXSPECTRUMNEXT\n        ORG $8000\nstart:\n{setup}\n        call copper_start\n.forever:\n        jr .forever\n\n{s}\n        SAVENEX OPEN \"gradient.nex\", start, $BFE0\n        SAVENEX CORE 3,0,0\n        SAVENEX CFG 0\n        SAVENEX AUTO\n        SAVENEX CLOSE\n");
    let mut notes = vec![
        tr("The copper is the Next's list machine: it waits for a line and moves a value into a NextReg, with no CPU time spent. NextRegs $60 to $62 load it and start it; the list is 2 bytes an instruction.").to_string(),
        tf!("This list is {total} bytes of the copper's 2048; palette entries take four instructions a colour, the fallback colour two."),
        tr("Colours are 9-bit RGB333 (the second write to $44 holds blue's lowest bit); the fallback colour, $4A, is the 8-bit RRRGGGBB byte, so blue's lowest bit is left off.").to_string(),
        tr("Lines are the copper's, from the first line of the display; the list does its WAITs at horizontal position 0, so a change lands at the start of the line. Not run in any emulator here, only assembled.").to_string(),
    ];
    if total > 2048 {
        notes.push(tf!("The list is {total} bytes, more than the copper's 2048: use fewer colours or a longer step."));
    }
    Written { source: s, program: Some(program), notes }
}

/// The copper MOVEs that put a 9-bit colour in the fallback colour register or a palette entry.
fn set_next(fallback: bool, entry: u8, value: u32) -> Vec<(Vec<u8>, String)> {
    let eight = (value >> 1) as u8;
    if fallback {
        vec![(vec![0x4A, eight], "move to the fallback colour".to_string())]
    } else {
        vec![
            (vec![0x40, entry], "move to the palette index".to_string()),
            (vec![0x44, eight], "RRRGGGBB".to_string()),
            (vec![0x44, (value & 1) as u8], "blue's lowest bit".to_string()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amiga_gradient_is_a_copper_list() {
        let colours: Vec<Snapped> = [[0, 0, 0], [255, 255, 255]].iter().map(|rgb| crate::colour_picker::snap(Machine::Amiga, *rgb)).collect();
        let written = write(Machine::Amiga, &colours, &Options { first_line: 0x2C, register: 0, every: 1 }).unwrap();
        assert_eq!(written.source.lines().count(), 4, "a WAIT and a MOVE on each of two lines");
        assert!(write(Machine::Nes, &colours, &Options { first_line: 0, register: 0, every: 1 }).is_none());
    }

    use crate::assemblers::{Cpu, assemble_own};
    use std::path::Path;

    /// A gradient from black through blue to white, as `n` colours the machine can show.
    fn ramp(machine: Machine, n: usize) -> Vec<Snapped> {
        (0..n)
            .map(|i| {
                let t = i as f32 / (n - 1).max(1) as f32;
                let rgb = if t < 0.5 { [0, 0, (t * 2.0 * 255.0) as u8] } else { [((t - 0.5) * 2.0 * 255.0) as u8, ((t - 0.5) * 2.0 * 255.0) as u8, 255] };
                crate::colour_picker::snap(machine, rgb)
            })
            .collect()
    }

    fn written(machine: Machine, n: usize, first_line: u16, register: u16, every: u16) -> Written {
        write(machine, &ramp(machine, n), &Options { first_line, register, every }).unwrap()
    }

    #[test]
    fn every_machine_has_registers_and_lines() {
        for m in machines() {
            assert!(!registers(m).is_empty(), "{m:?}");
            let (first, last) = lines(m);
            assert!(last > first, "{m:?}");
            let w = written(m, 8, first, registers(m)[0].0, 2);
            assert!(!w.notes.is_empty() && w.program.is_some(), "{m:?}");
        }
        assert!(write(Machine::Nes, &ramp(Machine::Nes, 4), &Options { first_line: 0, register: 0, every: 1 }).is_none());
    }

    #[test]
    fn the_c64_and_st_come_from_the_raster_designer() {
        let c64 = written(Machine::C64, 12, 80, 1, 2);
        assert!(c64.source.contains("raster_setup") && c64.source.contains("$d012"));
        let program = c64.program.unwrap();
        assert!(assemble_own(Cpu::M6502, Path::new("g.a"), &program).assembly.ok());
        let st = written(Machine::AtariSt, 12, 20, 0, 3);
        assert!(st.source.contains("$fffffa21") && st.source.contains("move.w  #$"));
        let program = st.program.unwrap();
        let no_files = |p: &Path| Err(format!("{} isn't there", p.display()));
        let made = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("g.s"), &program, &no_files);
        assert!(made.ok(), "{:?}", made.problems);
        // An STE colour has its own word.
        assert!(written(Machine::AtariSte, 4, 10, 0, 1).source.contains("$ffff8240.w"));
    }

    #[test]
    fn the_amiga_crosses_line_255() {
        let w = written(Machine::Amiga, 40, 0xE0, 0, 2);
        assert!(w.source.to_lowercase().contains("$ffdf"), "{}", w.source);
        let program = w.program.unwrap();
        assert!(crate::assemblers::assemble_own_to_run(Cpu::M68k, Path::new("g.s"), &program).assembly.ok());
    }

    /// The bytes of the `.byte` lines of a table that starts at `label` and ends at a line saying `0`.
    fn table(source: &str, label: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let mut inside = false;
        for line in source.lines() {
            let code = line.split(';').next().unwrap().trim();
            if code == format!("{label}:") {
                inside = true;
            } else if inside {
                let Some(list) = code.strip_prefix(".byte") else {
                    break;
                };
                for v in list.split(',') {
                    out.push(u8::from_str_radix(v.trim().trim_start_matches('$'), 16).unwrap());
                }
                if out.last() == Some(&0) && list.trim() == "0" {
                    break;
                }
            }
        }
        out
    }

    #[test]
    fn the_snes_hdma_tables_cover_the_lines_and_end() {
        // A run longer than 127 lines is cut, and every table ends in 0.
        let colours = vec![crate::colour_picker::snap(Machine::Snes, [255, 0, 0]); 1];
        let w = write(Machine::Snes, &colours, &Options { first_line: 30, register: 0, every: 200 }).unwrap();
        let red_green = table(&w.source, "hdma_red_green");
        let blue = table(&w.source, "hdma_blue");
        // 31 table lines of black (30 and the one for HDMA's timing), then 200 of red as 127 and 73, then the black again: five entries of two bytes, and the end.
        assert_eq!(red_green, [31, 0x20, 0x40, 127, 0x3F, 0x40, 73, 0x3F, 0x40, 1, 0x20, 0x40, 0]);
        assert_eq!(blue, [31, 0x80, 127, 0x80, 73, 0x80, 1, 0x80, 0]);
        assert!(w.source.contains("sta $2132") || w.source.contains("lda #$32"));
        assert!(w.source.contains("sta $420C"));
        // The CGRAM choice: mode 3 writes of $2121 twice, then $2122 twice.
        let c = write(Machine::Snes, &ramp(Machine::Snes, 3), &Options { first_line: 0, register: 1, every: 4 }).unwrap();
        let t = table(&c.source, "hdma_colour");
        assert_eq!(t.len(), 4 * 5 + 1, "{t:?}");
        assert_eq!(&t[..5], &[4, 0, 0, 0, 0]);
        assert!(c.source.contains("lda #$03") && c.source.contains("lda #$21"));
        assert!(c.program.unwrap().contains(".p816"));
    }

    /// The program through ca65 and ld65, if they're installed: it makes a 32K LoROM with its vectors in place.
    #[test]
    fn the_snes_program_builds_with_ca65() {
        let (Some(ca65), Some(ld65)) = (on_path("ca65"), on_path("ld65")) else {
            return;
        };
        let folder = std::env::temp_dir().join(format!("limoniter-snes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for register in [0, 1] {
            let program = written(Machine::Snes, 24, 20, register, 5).program.unwrap();
            std::fs::write(folder.join("g.s"), &program).unwrap();
            std::fs::write(folder.join("lorom.cfg"), snes_config()).unwrap();
            let run = |program: &std::path::Path, args: &[&str]| crate::platform::command(program).args(args).current_dir(&folder).output().unwrap();
            let out = run(&ca65, &["--cpu", "65816", "g.s", "-o", "g.o"]);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let out = run(&ld65, &["-C", "lorom.cfg", "g.o", "-o", "g.sfc"]);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let rom = std::fs::read(folder.join("g.sfc")).unwrap();
            assert_eq!(rom.len(), 0x8000);
            assert_eq!(&rom[0x7FC0..0x7FC6], b"RASTER");
            let reset = u16::from_le_bytes([rom[0x7FFC], rom[0x7FFD]]);
            assert!(reset >= 0x8000 && rom[usize::from(reset - 0x8000)] == 0x78, "reset starts with SEI");
            if let Some(out) = std::env::var_os("LIMONITER_RASTER_OUT") {
                std::fs::write(Path::new(&out).join(format!("snes{register}.sfc")), &rom).unwrap();
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The linker file the SNES program's comment gives.
    fn snes_config() -> &'static str {
        "MEMORY { ROM: start = $8000, size = $8000, fill = yes, fillval = $00; }\nSEGMENTS { CODE: load = ROM, type = ro; HEADER: load = ROM, type = ro, start = $FFC0; VECTORS: load = ROM, type = ro, start = $FFE0; }\n"
    }

    fn on_path(name: &str) -> Option<std::path::PathBuf> {
        std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|p| p.is_file()))
    }

    #[test]
    fn the_mega_drive_rom_has_its_header_and_vectors() {
        let w = written(Machine::MegaDrive, 30, 40, 0, 2);
        let program = w.program.unwrap();
        let made = assemble_own(Cpu::M68k, Path::new("g.s"), &program).assembly;
        assert!(made.ok(), "{:?}", made.problems);
        let rom = made.image(0, 0x400);
        assert_eq!(&rom[0x100..0x110], b"SEGA MEGA DRIVE ");
        assert_eq!(u32::from_be_bytes(rom[0..4].try_into().unwrap()), 0x00FF_FE00);
        let long = |at: usize| u32::from_be_bytes(rom[at..at + 4].try_into().unwrap());
        assert_eq!(long(4), 0x200, "reset is at $200");
        assert_ne!(long(0x70), long(0x78), "the horizontal and vertical interrupts have handlers of their own");
        assert_ne!(long(0x70), long(0x68), "and the horizontal one isn't the empty handler");
        // The table: 20 steps of black ($0000), the ramp, then black; the first colour after the lines before it.
        assert!(w.source.contains("move.l  #$C0000000,grad_ctrl"), "{}", w.source);
        assert_eq!(w.source.matches("dc.w").count(), 7, "{}", w.source);
        // Entry 5 is written to CRAM address 10.
        let e = written(Machine::MegaDrive, 4, 0, 5, 1);
        assert!(e.source.contains("#$000A0000") || e.source.contains("$C00A0000"), "{}", e.source);
    }

    #[test]
    fn the_atari_8_bit_interrupt_stores_the_colour_each_line() {
        use crate::m6502_cpu::{Bus, Cpu as Chip};
        struct Antic {
            memory: Vec<u8>,
            cycles: u64,
            /// Each store to the colour register: the line it was in and the value.
            stores: Vec<(u64, u8)>,
            wsyncs: u64,
            watch: u16,
        }
        impl Bus for Antic {
            fn read(&mut self, address: u16) -> u8 {
                self.cycles += 1;
                self.memory[usize::from(address)]
            }
            fn write(&mut self, address: u16, value: u8) {
                self.cycles += 1;
                if address == 0xD40A {
                    // WSYNC: the processor waits until cycle 104 of the line.
                    self.wsyncs += 1;
                    let target = self.cycles / 114 * 114 + 104;
                    self.cycles = if self.cycles <= target { target } else { target + 114 };
                } else if address == self.watch {
                    self.stores.push((self.cycles / 114, value));
                }
                self.memory[usize::from(address)] = value;
            }
        }
        for (first, every, n, register) in [(0u16, 1u16, 20usize, 0x1Au16), (13, 3, 25, 0x18), (100, 7, 30, 0x1A)] {
            let colours = ramp(Machine::Atari8, n);
            let w = write(Machine::Atari8, &colours, &Options { first_line: first, register, every }).unwrap();
            let program = w.program.unwrap();
            let made = assemble_own(Cpu::M6502, Path::new("g.a"), &program).assembly;
            assert!(made.ok(), "{:?}\n{program}", made.problems);
            let handler = made.symbols["grad_dli"] as u16;
            let mut bus = Antic { memory: made.image(0, 0x10000), cycles: 7 * 114 + 9, stores: Vec::new(), wsyncs: 0, watch: 0xD000 + register };
            let mut cpu = Chip { s: 0xFF, pc: handler, ..Default::default() };
            let mut steps = 0;
            while bus.memory[usize::from(cpu.pc)] != 0x40 {
                cpu.step(&mut bus);
                steps += 1;
                assert!(steps < 100_000);
            }
            // A store at the end of line L (cycle 104 on) is the colour of line L + 1: line 8 is the picture's first.
            let shown = |line: u64| bus.stores.iter().rev().find(|(l, _)| *l < line).map(|(_, v)| *v);
            for g in 0..first + n as u16 * every + 3 {
                let want = if g < first { None } else { colours.get(usize::from((g - first) / every)).map(|c| c.value as u8) };
                let got = shown(8 + u64::from(g));
                match want {
                    Some(v) => assert_eq!(got, Some(v), "line {g} (first {first}, every {every})"),
                    None if g >= first => assert_eq!(got, Some(0), "back to black after the gradient, line {g}"),
                    None => assert!(got.is_none_or(|v| v == 0), "before the gradient, line {g}: {got:?} (first {first}, every {every}) {:?}", &bus.stores[..bus.stores.len().min(6)]),
                }
            }
        }
    }

    #[test]
    fn the_vga_program_assembles_and_its_table_is_six_bits() {
        let w = written(Machine::Vga, 40, 100, 7, 3);
        let program = w.program.clone().unwrap();
        let made = assemble_own(Cpu::X86, Path::new("g.asm"), &program).assembly;
        assert!(made.ok(), "{:?}\n{program}", made.problems);
        assert_eq!(made.start().unwrap_or(0x100), 0x100);
        // Every value of the table is a DAC value: 0 to 63; 40 colours, one of black before and one after.
        let values: Vec<u32> = w.source.lines().filter(|l| l.trim_start().starts_with("db ") && l.contains(',') && !l.contains(';')).flat_map(|l| l.trim_start()[3..].split(',').map(|v| v.trim().parse::<u32>().unwrap()).collect::<Vec<_>>()).collect();
        assert_eq!(values.len(), (40 + 2) * 3);
        assert!(values.iter().all(|v| *v < 64));
        assert!(w.source.contains("mov cx,100") && w.source.contains("mov cx,3"));
        assert!(w.source.contains("grad_entry equ 7"));
        // Past 255 lines is fine for the VGA: counts are 16 bits.
        let long = written(Machine::Vga, 120, 300, 0, 1);
        assert!(assemble_own(Cpu::X86, Path::new("g.asm"), &long.program.unwrap()).assembly.ok());
    }

    /// The copper's instructions out of the `db` lines of a Next list.
    fn copper(source: &str) -> Vec<[u8; 2]> {
        source
            .lines()
            .filter(|l| l.trim_start().starts_with("db $"))
            .map(|l| {
                let list = l.trim_start()[3..].split(';').next().unwrap().trim().to_string();
                let v: Vec<u8> = list.split(',').map(|v| u8::from_str_radix(v.trim().trim_start_matches('$'), 16).unwrap()).collect();
                [v[0], v[1]]
            })
            .collect()
    }

    #[test]
    fn the_next_copper_list_waits_for_lines_and_moves_colours() {
        let colours = ramp(Machine::Next, 7)[1..].to_vec();
        let w = write(Machine::Next, &colours, &Options { first_line: 40, register: NEXT_FALLBACK, every: 4 }).unwrap();
        let list = copper(&w.source);
        // Black from line 0, six colours from line 40 each four lines on, black again, then the halt.
        assert_eq!(list[0], [0x80, 0]);
        assert_eq!(list[1], [0x4A, 0]);
        assert_eq!(list[2], [0x80, 40]);
        assert_eq!(list[3], [0x4A, (colours[0].value >> 1) as u8]);
        assert_eq!(list[4], [0x80, 44]);
        assert_eq!(list[list.len() - 3], [0x80, 40 + 24]);
        assert_eq!(list[list.len() - 1], [0xFF, 0xFF]);
        // A line past 255 has the ninth bit in the WAIT's first byte.
        let late = write(Machine::Next, &colours, &Options { first_line: 250, register: NEXT_FALLBACK, every: 4 }).unwrap();
        assert!(copper(&late.source).contains(&[0x81, 2]), "line 258 is $102");
        // A palette entry takes the index, then the two writes of its nine bits.
        let p = write(Machine::Next, &colours, &Options { first_line: 0, register: NEXT_PALETTE + 17, every: 2 }).unwrap();
        let list = copper(&p.source);
        assert_eq!(&list[..4], &[[0x80, 0], [0x40, 17], [0x44, (colours[0].value >> 1) as u8], [0x44, (colours[0].value & 1) as u8]]);
        // Whole programs go through the assembler.
        for register in [NEXT_FALLBACK, NEXT_PALETTE + 18] {
            let program = write(Machine::Next, &colours, &Options { first_line: 40, register, every: 4 }).unwrap().program.unwrap();
            let made = assemble_own(Cpu::Z80, Path::new("g.asm"), &program).assembly;
            assert!(made.ok(), "{:?}\n{program}", made.problems);
        }
    }

    /// With LIMONITER_RASTER_OUT set to a folder: each machine's program written there, assembled where Limoniter
    /// has the assembler (Amiga executable, C64 .prg, ST .PRG, Atari .xex, Mega Drive .bin, VGA .com; the SNES's
    /// is made by the ca65 test), to run headless in an emulator and look at.
    #[test]
    fn programs_to_run_in_emulators() {
        let Some(folder) = std::env::var_os("LIMONITER_RASTER_OUT") else {
            return;
        };
        let folder = std::path::PathBuf::from(folder);
        let no_files = |p: &Path| Err(format!("{} isn't there", p.display()));
        // Amiga: a gradient across line 255.
        let program = written(Machine::Amiga, 60, 0xD0, 0, 2).program.unwrap();
        let made = crate::assemblers::assemble_own_to_run(Cpu::M68k, Path::new("g.s"), &program);
        assert!(made.assembly.ok(), "{:?}", made.assembly.problems);
        std::fs::write(folder.join("amiga_lines"), made.tape.unwrap().1).unwrap();
        // C64.
        let program = written(Machine::C64, 100, 60, 0, 2).program.unwrap();
        let assembly = assemble_own(Cpu::M6502, Path::new("g.a"), &program).assembly;
        assert!(assembly.ok());
        std::fs::write(folder.join("c64_lines.prg"), crate::asm::output::commodore_program(&assembly).unwrap()).unwrap();
        // ST.
        let program = written(Machine::AtariSt, 100, 20, 0, 2).program.unwrap();
        let here = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("st.s"), &program, &no_files);
        let moved = crate::asm::assemble_at(&crate::asm::m68k::M68k, Path::new("st.s"), &program, &no_files, 0x10000);
        std::fs::write(folder.join("ST_LINES.PRG"), crate::asm::output::atari_program(&here, &moved, 0x10000).unwrap()).unwrap();
        // Atari 8-bit.
        let program = written(Machine::Atari8, 100, 10, 0x1A, 2).program.unwrap();
        let assembly = assemble_own(Cpu::M6502, Path::new("a.a"), &program).assembly;
        assert!(assembly.ok());
        std::fs::write(folder.join("atari_lines.a"), &program).unwrap();
        std::fs::write(folder.join("atari_lines.xex"), crate::atari8_run::xex(&assembly).unwrap()).unwrap();
        // Mega Drive: a 128K ROM, as the VDP and emulators like.
        let program = written(Machine::MegaDrive, 100, 10, 0, 2).program.unwrap();
        let assembly = assemble_own(Cpu::M68k, Path::new("m.s"), &program).assembly;
        assert!(assembly.ok());
        std::fs::write(folder.join("mega_lines.bin"), assembly.image(0, 0x20000)).unwrap();
        // VGA.
        let program = written(Machine::Vga, 100, 40, 3, 2).program.unwrap();
        let assembly = assemble_own(Cpu::X86, Path::new("v.asm"), &program).assembly;
        assert!(assembly.ok());
        std::fs::write(folder.join("vga_lines.asm"), &program).unwrap();
        let end = assembly.highest().unwrap();
        std::fs::write(folder.join("vga_lines.com"), assembly.image(0x100, end)).unwrap();
        // The Next: the .nex the program's own SAVENEX lines make, if the assembler writes it.
        let program = written(Machine::Next, 100, 20, NEXT_FALLBACK, 2).program.unwrap();
        let assembly = assemble_own(Cpu::Z80, Path::new("n.asm"), &program).assembly;
        assert!(assembly.ok());
        std::fs::write(folder.join("next_lines.asm"), program).unwrap();
    }

    /// MAME (when it's installed, and has what the machine needs) run on a cartridge for a few seconds with no
    /// window, and the picture it ends on. LIMONITER_MAME_ROMS can name a folder of ROMs (the SNES's `spc700.rom`
    /// in `snes`).
    fn mame_shows(system: &str, cart: &[u8]) -> Option<crate::quantise::Image> {
        let program = on_path("mame")?;
        let folder = std::env::temp_dir().join(format!("limoniter-raster-{system}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("cart.bin"), cart).unwrap();
        let mut command = crate::platform::headless(program);
        if let Some(roms) = std::env::var_os("LIMONITER_MAME_ROMS") {
            command.arg("-rompath").arg(roms);
        }
        let output = command
            .args([system, "-cart", "cart.bin", "-video", "none", "-sound", "none", "-seconds_to_run", "4", "-nothrottle", "-skip_gameinfo", "-snapshot_directory", "snap", "-nvram_directory", "nv", "-cfg_directory", "cfg"])
            .current_dir(&folder)
            .output()
            .unwrap();
        let shot = std::fs::read(folder.join("snap").join(system).join("0000.png"));
        let _ = std::fs::remove_dir_all(&folder);
        if !output.status.success() {
            return None;
        }
        crate::quantise::read_picture("shot.png", &shot.ok()?).ok()
    }

    /// The colour of a row of a picture (its middle pixel).
    fn row_colour(shot: &crate::quantise::Image, row: usize) -> [u8; 3] {
        let i = (row * shot.width + shot.width / 2) * 4;
        [shot.rgba[i], shot.rgba[i + 1], shot.rgba[i + 2]]
    }

    /// The Mega Drive's ROM and the SNES's, run in MAME: black above the gradient, a new colour every `every` lines
    /// (and the same one in between), and black again below it.
    #[test]
    fn mame_shows_the_mega_drive_and_snes_gradients() {
        let (first, every, n) = (20usize, 4usize, 30usize);
        let greys = |machine: Machine, n: usize| -> Vec<Snapped> { (0..n).map(|i| crate::colour_picker::snap(machine, [(i * 255 / (n - 1)) as u8; 3])).collect() };
        let md = write(Machine::MegaDrive, &greys(Machine::MegaDrive, 8), &Options { first_line: first as u16, register: 0, every: every as u16 }).unwrap();
        let rom = assemble_own(Cpu::M68k, Path::new("m.s"), &md.program.unwrap()).assembly.image(0, 0x20000);
        if let Some(shot) = mame_shows("genesis", &rom) {
            // A picture is 224 lines or 240, scaled by whatever the snapshot's height says.
            let scale = shot.height / 224;
            let at = |line: usize| row_colour(&shot, line * scale + scale / 2);
            assert_eq!(at(first - 1), [0, 0, 0]);
            for k in 0..8 {
                let colours: Vec<_> = (0..every).map(|j| at(first + k * every + j)).collect();
                assert!(colours.iter().all(|c| *c == colours[0]), "step {k} is one colour: {colours:?}");
                if k > 0 {
                    assert_ne!(at(first + k * every), at(first + (k - 1) * every), "step {k} differs from the one before");
                }
            }
            assert_eq!(at(first + 8 * every + 2), [0, 0, 0]);
        }
        for register in [0, 1] {
            let snes = write(Machine::Snes, &greys(Machine::Snes, n), &Options { first_line: first as u16, register, every: every as u16 }).unwrap();
            let Some(ca65) = on_path("ca65") else { continue };
            let Some(ld65) = on_path("ld65") else { continue };
            let folder = std::env::temp_dir().join(format!("limoniter-raster-snes-{register}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("g.s"), snes.program.unwrap()).unwrap();
            std::fs::write(folder.join("lorom.cfg"), snes_config()).unwrap();
            for (program, args) in [(&ca65, vec!["--cpu", "65816", "g.s", "-o", "g.o"]), (&ld65, vec!["-C", "lorom.cfg", "g.o", "-o", "g.sfc"])] {
                assert!(crate::platform::command(program).args(args).current_dir(&folder).output().unwrap().status.success());
            }
            let rom = std::fs::read(folder.join("g.sfc")).unwrap();
            let _ = std::fs::remove_dir_all(&folder);
            if let Some(shot) = mame_shows("snes", &rom) {
                let scale = shot.height / 224;
                let at = |line: usize| row_colour(&shot, line * scale + scale / 2);
                assert_eq!(at(first - 2), [0, 0, 0], "register {register}");
                for k in 1..n - 1 {
                    let colours: Vec<_> = (0..every).map(|j| at(first + k * every + j)).collect();
                    assert!(colours.iter().all(|c| *c == colours[0]), "step {k} is one colour: {colours:?}");
                    assert_ne!(at(first + k * every), at(first + (k - 1) * every), "step {k} differs from the one before");
                }
                assert_eq!(at(first + n * every + 2), [0, 0, 0]);
            }
        }
    }

    /// The VGA program through NASM, when it's installed: the same bytes as Limoniter's own assembler makes.
    #[test]
    fn nasm_makes_the_vga_program_the_same_bytes() {
        let Some(nasm) = on_path("nasm") else {
            return;
        };
        for (first, every, register) in [(0u16, 1u16, 0u16), (40, 2, 3), (300, 3, 255)] {
            let program = written(Machine::Vga, 60, first, register, every).program.unwrap();
            let own = assemble_own(Cpu::X86, Path::new("v.asm"), &program).assembly;
            assert!(own.ok());
            let folder = std::env::temp_dir().join(format!("limoniter-nasm-{first}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("v.asm"), &program).unwrap();
            let out = crate::platform::command(&nasm).args(["-f", "bin", "v.asm", "-o", "v.com"]).current_dir(&folder).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let made = std::fs::read(folder.join("v.com")).unwrap();
            let _ = std::fs::remove_dir_all(&folder);
            assert_eq!(made, own.image(0x100, own.highest().unwrap()), "first {first}");
        }
    }

    #[test]
    fn registers_are_named_for_each_machine() {
        assert_eq!(registers(Machine::Snes).len(), 2);
        assert_eq!(registers(Machine::MegaDrive).len(), 64);
        assert_eq!(registers(Machine::Vga).len(), 256);
        assert_eq!(registers(Machine::C64).len(), 5);
        assert_eq!(registers(Machine::AtariSt).len(), 16);
        assert_eq!(registers(Machine::Atari8)[0].0, 0x1A);
    }
}
