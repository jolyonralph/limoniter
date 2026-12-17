//! Hover help for 6502 code written for the BBC Micro and the Electron, in BeebAsm source, other 6502 source and the
//! assembler inside BBC BASIC: the operating system's calls (what each does, what goes in the registers and what
//! comes out, and for OSBYTE and OSWORD what the A value loaded just before asks for), the vectors at &200 to
//! &236, and the hardware in the I/O pages (the 6845, the video ULA, the ROM select, the two VIAs, and the
//! Electron's own ULA at &FE00 to &FE0F when the source is for the Electron).
//!
//! The facts are the machines' own, as the BBC Micro Advanced User Guide and the Electron Advanced User Guide set
//! them out; the words are Limoniter's. Only code that looks like the BBC's is explained, as the Commodore 64's is
//! only for code that looks like that machine's.

use std::collections::HashMap;
use std::sync::OnceLock;

/// What one address is, for hover.
pub struct Entry {
    pub address: u16,
    pub name: &'static str,
    pub title: String,
    pub about: String,
    /// Whether it's a routine called with JSR (or reached with JMP).
    pub call: bool,
}

fn entry(list: &mut Vec<Entry>, address: u16, name: &'static str, title: &str, about: &str, call: bool) {
    list.push(Entry { address, name, title: title.to_string(), about: about.to_string(), call });
}

fn entries() -> &'static Vec<Entry> {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        use crate::i18n::tr;
        let mut e = Vec::new();
        let call = |e: &mut Vec<Entry>, a, n, t: &str, about: &str| entry(e, a, n, t, about, true);
        call(&mut e, 0xFFB9, "OSRDRM", tr("Read a byte from a sideways ROM"), tr("Reads the byte at the address in &F6 and &F7 from the sideways ROM whose number is in Y, and returns it in A."));
        call(&mut e, 0xFFBC, "VDUCHR", tr("The VDU driver's own character routine"), tr("Sends the character in A straight to the VDU drivers, as OSWRCH does after its vector."));
        call(&mut e, 0xFFBF, "OSEVEN", tr("Generate an event"), tr("Raises event number A (with X and Y as its parameters) for a program that has enabled it."));
        call(&mut e, 0xFFC2, "GSINIT", tr("Start reading a string with GSREAD"), tr("Prepares to read a string at the address in (&F2),Y, which may be in quotes and may hold | escapes. Carry is set on entry for a string ending at a space."));
        call(&mut e, 0xFFC5, "GSREAD", tr("Read the next character of a string"), tr("Gives the next character of the string GSINIT started, with its | and quote escapes worked out. Carry is set when the string ends."));
        call(&mut e, 0xFFC8, "NVWRCH", tr("Write a character, ignoring the vector"), tr("Does what OSWRCH does but goes straight to the operating system, not through the WRCHV vector."));
        call(&mut e, 0xFFCB, "NVRDCH", tr("Read a character, ignoring the vector"), tr("Does what OSRDCH does but goes straight to the operating system, not through the RDCHV vector."));
        call(&mut e, 0xFFCE, "OSFIND", tr("Open or close a file"), tr("A=&40 opens a file for input, &80 for output and &C0 for update, with X and Y pointing at its name (ended by a carriage return); the file's number comes back in A, 0 if there's no such file. A=0 closes the file whose number is in Y, or every file if Y is 0."));
        call(&mut e, 0xFFD1, "OSGBPB", tr("Read or write a group of bytes"), tr("X and Y point at a control block: the file's number, the address in memory, how many bytes, and the file's pointer. A=1 and 2 write, 3 and 4 read (1 and 3 setting the pointer from the block, 2 and 4 carrying on from where it is); 5 to 8 read the disc's title, the directory, the library or the file names."));
        call(&mut e, 0xFFD4, "OSBPUT", tr("Write a byte to a file"), tr("Writes the byte in A to the open file whose number is in Y."));
        call(&mut e, 0xFFD7, "OSBGET", tr("Read a byte from a file"), tr("Reads the next byte of the open file whose number is in Y into A. Carry is set instead if the file has ended."));
        call(&mut e, 0xFFDA, "OSARGS", tr("Read or write a file's arguments"), tr("With Y=0: A=0 gives the number of the filing system in use, A=1 the address of the rest of the command line. With a file's number in Y: A=0 reads its pointer, A=1 sets it, A=2 reads its length; A=&FF in either makes sure the file (or every file) is written out. X points at four bytes in zero page for the value."));
        call(&mut e, 0xFFDD, "OSFILE", tr("Load, save or look at a whole file"), tr("X and Y point at a block: the address of the name, then the load and execution addresses, then the start and end of the data to save (or the length and attributes). A=0 saves, &FF loads, 1 to 4 change the catalogue entry (all, the load address, the execution address, the attributes), 5 reads it and 6 deletes the file."));
        call(&mut e, 0xFFE0, "OSRDCH", tr("Read a character"), tr("Waits for a key (or the next character of the input stream) and returns it in A. Carry is set instead if Escape was pressed, with A=27."));
        call(&mut e, 0xFFE3, "OSASCI", tr("Write a character, with a new line for a return"), tr("Writes the character in A as OSWRCH does, except that a carriage return (13) also starts a new line (writes a line feed after it)."));
        call(&mut e, 0xFFE7, "OSNEWL", tr("Write a new line"), tr("Writes a line feed and a carriage return, so the cursor goes to the start of the next line."));
        call(&mut e, 0xFFEC, "OSWRCR", tr("Write a carriage return"), tr("Writes a carriage return, moving the cursor to the start of the line."));
        call(&mut e, 0xFFEE, "OSWRCH", tr("Write a character"), tr("Sends the character in A to the screen (or wherever the output streams point), as the VDU drivers take it: 32 to 126 print, 7 beeps, 12 clears the screen, 31 moves the cursor, and so on. A, X and Y are kept."));
        call(&mut e, 0xFFF1, "OSWORD", tr("Do an operating system function with a block of data"), tr("A says which function and X and Y point at its block of bytes, which holds what goes in and gets what comes out. A=0 reads a line of text, 1 and 2 read and set the clock, 7 makes a sound, 8 sets an envelope, 9 reads a pixel, &A reads a character's shape, &B and &C read and set the palette."));
        call(&mut e, 0xFFF4, "OSBYTE", tr("Do an operating system function with a byte or two"), tr("A says which function, X and Y are what it needs (and often hold the answer: X the low byte, Y the high). The numbers below &80 mostly set things and below &7C tell what they were before; &80 and above read things."));
        call(&mut e, 0xFFF7, "OSCLI", tr("Run an operating system command"), tr("X and Y point at a command in text, ended by a carriage return, as typed after a * (the * itself is left out or allowed). It's run as *RUN, *LOAD and the rest are."));
        let vector = |e: &mut Vec<Entry>, a, n, t: &str, about: &str| entry(e, a, n, t, about, false);
        let vectors: [(u16, &'static str, &str); 27] = [
            (0x200, "USERV", tr("the user vector, called by *CALL's friend OSBYTE &98")),
            (0x202, "BRKV", tr("where the processor goes after a BRK instruction (BASIC's error handler normally)")),
            (0x204, "IRQ1V", tr("the main interrupt vector: every interrupt comes here first")),
            (0x206, "IRQ2V", tr("the second interrupt vector: interrupts nothing else dealt with")),
            (0x208, "CLIV", tr("the command line interpreter: *commands are passed here")),
            (0x20A, "BYTEV", tr("OSBYTE: calls to &FFF4 go through here")),
            (0x20C, "WORDV", tr("OSWORD: calls to &FFF1 go through here")),
            (0x20E, "WRCHV", tr("OSWRCH: characters written with &FFEE go through here")),
            (0x210, "RDCHV", tr("OSRDCH: calls to &FFE0 go through here")),
            (0x212, "FILEV", tr("OSFILE: calls to &FFDD go through here")),
            (0x214, "ARGSV", tr("OSARGS: calls to &FFDA go through here")),
            (0x216, "BGETV", tr("OSBGET: calls to &FFD7 go through here")),
            (0x218, "BPUTV", tr("OSBPUT: calls to &FFD4 go through here")),
            (0x21A, "GBPBV", tr("OSGBPB: calls to &FFD1 go through here")),
            (0x21C, "FINDV", tr("OSFIND: calls to &FFCE go through here")),
            (0x21E, "FSCV", tr("the filing system control entry (*OPT, *RUN, *CAT, and which filing system is chosen)")),
            (0x220, "EVNTV", tr("events: a program that enables an event is called here")),
            (0x222, "UPTV", tr("user print routine")),
            (0x224, "NETV", tr("the network's own entry")),
            (0x226, "VDUV", tr("the VDU driver's unrecognised-character entry")),
            (0x228, "KEYV", tr("the keyboard: reading keys and scanning goes through here")),
            (0x22A, "INSV", tr("putting a byte into a buffer")),
            (0x22C, "REMV", tr("taking a byte out of a buffer")),
            (0x22E, "CNPV", tr("counting or purging a buffer")),
            (0x230, "IND1V", tr("the first spare indirection vector")),
            (0x232, "IND2V", tr("the second spare indirection vector")),
            (0x234, "IND3V", tr("the third spare indirection vector")),
        ];
        for (address, name, about) in vectors {
            let next = format!("&{:03X}", address + 1);
            vector(&mut e, address, name, &crate::i18n::tf!("{name}: a vector"), &crate::i18n::tf!("A two-byte address, low byte first (the high byte is at {next}): {about}. A program can put its own routine here to take over, and jump on to the old one."));
        }
        vector(&mut e, 0xFFFA, "NMI", tr("The non-maskable interrupt vector"), tr("Where the processor goes for a non-maskable interrupt: the disc controller's. The address is in &FFFA and &FFFB."));
        vector(&mut e, 0xFFFC, "RESET", tr("The reset vector"), tr("Where the processor starts when Break is pressed. The address is in &FFFC and &FFFD."));
        vector(&mut e, 0xFFFE, "IRQ", tr("The interrupt vector"), tr("Where the processor goes for an interrupt or a BRK instruction, which leads to the vectors at &204 and &202. The address is in &FFFE and &FFFF."));
        e
    })
}

/// The hardware's registers in the I/O pages, as the BBC Micro has them. The Electron's differ at &FE00 to &FE0F.
fn hardware() -> &'static Vec<Entry> {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        use crate::i18n::tr;
        let mut e = Vec::new();
        let mut add = |a: u16, n: &'static str, t: &str, about: &str| entry(&mut e, a, n, t, about, false);
        add(0xFE00, "CRTC address", tr("6845 address register"), tr("Write the number (0 to 17) of the 6845 video controller register you want next, then read or write it at &FE01."));
        add(0xFE01, "CRTC data", tr("6845 data register"), tr("Reads or writes the 6845 register chosen by the last write to &FE00."));
        add(0xFE08, "ACIA control", tr("Serial and tape controller: control and status"), tr("Writing sets the 6850's speed divider, word length and interrupts; reading gives its status (a byte received, ready to send, errors)."));
        add(0xFE09, "ACIA data", tr("Serial and tape controller: data"), tr("The byte received from, or to send to, the serial port or the cassette."));
        add(0xFE10, "Serial ULA", tr("Serial ULA control"), tr("Chooses the serial and cassette speeds, and whether the cassette or the RS423 port is used."));
        add(0xFE18, "ADC status", tr("Analogue to digital converter, on a Master 128: status"), tr("Reading the joystick and other analogue inputs (see also &FEC0 on the Model B)."));
        add(0xFE20, "Video ULA control", tr("Video ULA control register"), tr("Write only. Bit 0 flashes the flashing colours, bit 1 turns on the teletext (Mode 7) hardware, bits 2 and 3 set how many characters are across the line (10, 20, 40 or 80), bit 4 the 6845's 2 MHz clock, bits 5 to 7 the cursor's width."));
        add(0xFE21, "Video ULA palette", tr("Video ULA palette"), tr("Write only. The top four bits choose a logical colour; the bottom four choose what it shows, as its actual colour number EOR 7 (so a 7 written gives black and a 0 white). Written once for each colour as the palette is changed."));
        add(0xFE30, "ROM select", tr("Sideways ROM select"), tr("Write only. The bottom four bits choose which of the sixteen sideways ROM or RAM banks appears at &8000 to &BFFF. The operating system also keeps the number in &F4 for interrupts to put back."));
        add(0xFE34, "ACCCON", tr("Master 128: access control"), tr("Master 128 only. Chooses whether the shadow screen memory is shown, the private RAM and the hidden filing system RAM are mapped in, and where the 6502 sees screen memory."));
        let via = |e: &mut Vec<Entry>, base: u16, name: &'static str, which: &str| {
            let regs: [(&str, &str); 16] = [
                (tr("port B"), tr("Reads or writes the eight lines of port B.")),
                (tr("port A"), tr("Reads or writes the eight lines of port A (with its handshake).")),
                (tr("data direction register B"), tr("Which lines of port B are outputs (a 1) and which inputs (a 0).")),
                (tr("data direction register A"), tr("Which lines of port A are outputs (a 1) and which inputs (a 0).")),
                (tr("timer 1 counter, low"), tr("Reading gives the low byte of timer 1's count and clears its interrupt; writing sets the low byte of its latch.")),
                (tr("timer 1 counter, high"), tr("Writing sets the high byte of the latch and starts timer 1 counting down.")),
                (tr("timer 1 latch, low"), tr("The low byte of the value timer 1 starts from again.")),
                (tr("timer 1 latch, high"), tr("The high byte of the value timer 1 starts from again.")),
                (tr("timer 2 counter, low"), tr("Reading gives the low byte of timer 2's count; writing sets its latch.")),
                (tr("timer 2 counter, high"), tr("Writing starts timer 2 counting down.")),
                (tr("shift register"), tr("Eight bits shifted in or out one at a time, as the control register says.")),
                (tr("auxiliary control register"), tr("Chooses how timer 1 repeats, whether timer 2 counts pulses, how the shift register is clocked and whether the ports are latched.")),
                (tr("peripheral control register"), tr("Chooses which edge of the control lines (CA1, CA2, CB1, CB2) is noticed and how they respond.")),
                (tr("interrupt flag register"), tr("Which things have asked for an interrupt: bit 6 timer 1, bit 5 timer 2, bit 4 CB1, bit 3 CB2, bit 2 the shift register, bit 1 CA1, bit 0 CA2. Bit 7 is set when any are. Writing a 1 clears a flag.")),
                (tr("interrupt enable register"), tr("Which of those may interrupt. Write with bit 7 set to turn the others on, clear to turn them off.")),
                (tr("port A, without handshake"), tr("Port A again, without the handshake the other address makes.")),
            ];
            for (i, (title, about)) in regs.iter().enumerate() {
                let heading = crate::i18n::tf!("{which} VIA: {title}");
                entry(e, base + i as u16, name, &heading, about, false);
            }
        };
        let mut v = Vec::new();
        via(&mut v, 0xFE40, "System VIA", tr("System"));
        via(&mut v, 0xFE60, "User VIA", tr("User"));
        let about_system = tr("The system VIA's port B holds the sound chip's and the keyboard's latch (addressed by bits 0 to 3 and the data in bit 3), and the joystick fire buttons; port A is the sound chip's data lines and the keyboard's. Its timer 1 gives the operating system its 100 Hz clock.");
        if let Some(system) = v.iter_mut().find(|x| x.address == 0xFE40) {
            system.about = format!("{}\n{about_system}", system.about);
        }
        e.extend(v);
        let mut add = |a: u16, n: &'static str, t: &str, about: &str| entry(&mut e, a, n, t, about, false);
        add(0xFE80, "Disc controller", tr("Disc controller"), tr("The floppy disc controller chip's registers (an 8271 on the original machines, a 1770 or 1772 on later ones): command, status, track, sector and data. Better left to the disc filing system."));
        add(0xFEC0, "ADC", tr("Analogue to digital converter: status and start"), tr("Writing the channel number starts a conversion; reading gives the status. The result is read from &FEC1 (high byte) and &FEC2 (low byte)."));
        add(0xFEC1, "ADC high", tr("Analogue to digital converter: high byte"), tr("The top eight bits of the last conversion, which is usually all a joystick needs."));
        add(0xFEC2, "ADC low", tr("Analogue to digital converter: low byte"), tr("The bottom bits of the last conversion."));
        add(0xFEE0, "Tube", tr("The Tube: second processor interface"), tr("The Tube's status and data registers (to &FEFF), through which a second processor and the I/O processor pass bytes."));
        e
    })
}

/// The Electron's own ULA, at &FE00 to &FE0F.
fn electron_ula() -> &'static Vec<Entry> {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        use crate::i18n::tr;
        let mut e = Vec::new();
        let mut add = |a: u16, n: &'static str, t: &str, about: &str| entry(&mut e, a, n, t, about, false);
        add(0xFE00, "ULA interrupt status", tr("Electron ULA: interrupt status and control"), tr("Reading gives which interrupts are waiting (bit 1 the power-on reset, bit 2 the end of the display, bit 3 the real time clock, bit 4 a byte received, bit 5 ready to send, bit 6 high tone); bit 0 is set if any is. Writing chooses which may interrupt."));
        add(0xFE02, "ULA screen start low", tr("Electron ULA: screen start address, low"), tr("With &FE03, where in memory the screen starts. Only the higher bits of the address count, so the screen can start only at certain boundaries; the operating system writes both when the mode changes."));
        add(0xFE03, "ULA screen start high", tr("Electron ULA: screen start address, high"), tr("The higher part of where the screen memory starts, taken with &FE02."));
        add(0xFE04, "ULA cassette", tr("Electron ULA: cassette data shift register"), tr("The byte of cassette data being sent or received."));
        add(0xFE05, "ULA clear and paging", tr("Electron ULA: interrupt clear and paging"), tr("Writing clears the interrupts you name in the higher bits and, in its bottom four bits, chooses which sideways ROM or RAM bank appears at &8000 to &BFFF."));
        add(0xFE06, "ULA counter", tr("Electron ULA: counter divider"), tr("Sets how fast the sound and cassette counter runs: the divider for its clock."));
        add(0xFE07, "ULA control", tr("Electron ULA: miscellaneous control"), tr("Bits 1 and 2 choose what the shift register does (cassette input, sound or cassette output), bits 3 to 5 the screen mode, bit 6 the cassette motor and bit 7 the Caps Lock light."));
        for n in 0..8u16 {
            add(0xFE08 + n, "ULA palette", &crate::i18n::tf!("Electron ULA: palette register {n}"), tr("Part of the palette: together these eight registers say which actual colour each logical colour shows (what VDU 19 sets)."));
        }
        e
    })
}

/// What an OSBYTE number does: its name, and what goes in and comes out, in short.
pub fn osbyte(a: u8) -> Option<(String, String)> {
    use crate::i18n::tr;
    let (name, about) = match a {
        0x02 => (tr("Select the input stream"), tr("X=0 for the keyboard, 1 for the serial port.")),
        0x03 => (tr("Select the output streams"), tr("X is a set of bits: bit 0 the serial port, bit 1 the screen off, bit 2 the printer, bit 3 the printer's own enable, bit 4 the spool file.")),
        0x04 => (tr("Cursor key status"), tr("X=0: the cursor keys edit; 1: they give ASCII codes; 2: they give nothing special.")),
        0x05 => (tr("Printer destination"), tr("X=0 sink, 1 parallel, 2 serial, 3 user, and so on.")),
        0x09 => (tr("Duration of the first flash colour"), tr("X is the time in 50ths of a second, 0 to make the first colour show forever.")),
        0x0A => (tr("Duration of the second flash colour"), tr("X is the time in 50ths of a second.")),
        0x0B => (tr("Auto-repeat delay"), tr("X is the time before a held key repeats, in 100ths of a second.")),
        0x0C => (tr("Auto-repeat period"), tr("X is the time between repeats of a held key, in 100ths of a second.")),
        0x0D => (tr("Disable an event"), tr("X is the event number (0 output buffer empty, 1 input buffer full, 2 character entering buffer, 3 ADC conversion finished, 4 vertical sync, 5 interval timer, 6 Escape, 7 RS423 error).")),
        0x0E => (tr("Enable an event"), tr("X is the event number, as for OSBYTE 13.")),
        0x0F => (tr("Flush the buffers"), tr("X=0 flushes every buffer; X=1 flushes only the input buffers (what was typed ahead).")),
        0x10 => (tr("Choose the analogue channels"), tr("X is the highest channel to convert (0 to 4).")),
        0x11 => (tr("Start an analogue conversion"), tr("X is the channel; the answer arrives later (an event, or OSBYTE 128).")),
        0x12 => (tr("Reset the function keys"), tr("Gives the red function keys their usual (empty) strings.")),
        0x13 => (tr("Wait for the vertical sync"), tr("Returns once the screen has finished being drawn, so changes then don't tear. The usual way to keep an animation in step with the picture.")),
        0x14 => (tr("Reset the soft characters"), tr("Puts back the usual shapes of the characters whose shapes were changed.")),
        0x15 => (tr("Flush one buffer"), tr("X is the buffer: 0 the keyboard, 1 the serial input, 2 the serial output, 3 the printer, 4 to 7 the sound channels, 8 to 9 the speech.")),
        0x7C => (tr("Clear the Escape condition"), tr("Forgets that Escape was pressed.")),
        0x7D => (tr("Set the Escape condition"), tr("Behaves as if Escape had been pressed.")),
        0x7E => (tr("Acknowledge Escape"), tr("Clears the Escape condition, flushes the buffers and closes the spool file; X is &FF if Escape had been pressed.")),
        0x7F => (tr("Check for the end of a file"), tr("X is the file's number. Comes back with X=&FF if the file's end has been reached, 0 if not.")),
        0x80 => (tr("Read an analogue channel or a buffer's space"), tr("X=0 gives the last button state in Y; X=1 to 4 the converted value; X negative a buffer's free space.")),
        0x81 => (tr("Read a key, with a time limit (INKEY)"), tr("X and Y are the time to wait in 100ths of a second (Y at most 127). Comes back with Y=0 and X the key code, or Y=&FF if nothing was pressed in time, or Y=27 if Escape was pressed. With Y=&FF, X is a negative key number from the scan list, and X=&FF on return says that key is down.")),
        0x82 => (tr("Read the machine's high order address"), tr("Gives the top 16 bits of the address space in X and Y: &0000 for the I/O processor, &FFFF for a machine with no second processor.")),
        0x83 => (tr("Read the bottom of user memory (OSHWM, PAGE)"), tr("Comes back with Y the high byte of the address and X the low.")),
        0x84 => (tr("Read the top of user memory (HIMEM)"), tr("Comes back with Y the high byte of the address and X the low: the start of the screen memory in the current mode.")),
        0x85 => (tr("Read the top of user memory for a mode"), tr("X is a mode number; comes back with where the screen memory would start in that mode, Y high and X low.")),
        0x86 => (tr("Read the text cursor's position"), tr("Comes back with X the column and Y the row, counted from 0 at the top left of the text window.")),
        0x87 => (tr("Read the character at the cursor"), tr("Comes back with X the character's code (0 if it's not recognised) and Y the screen mode.")),
        0x88 => (tr("Do *CODE"), tr("Calls the user routine at USERV with the X and Y given.")),
        0x8A => (tr("Put a byte into a buffer"), tr("X is the buffer's number and Y the byte.")),
        0x8B => (tr("Do *OPT"), tr("X is the option (1 messages, 2 errors on tape, 3 gaps, 4 the boot option of a disc) and Y its value.")),
        0x8C => (tr("Do *TAPE"), tr("Selects the cassette filing system at 1200 baud (X=0) or 300 baud (X=3).")),
        0x8D => (tr("Do *ROM"), tr("Selects the ROM filing system.")),
        0x8E => (tr("Enter a language ROM"), tr("X is the ROM's number: it's started, as the usual language is on a reset.")),
        0x8F => (tr("Issue a service call to the ROMs"), tr("X is the call's number and Y a parameter. Each sideways ROM that wants to is given the call in turn.")),
        0x90 => (tr("Do *TV"), tr("X moves the picture up or down a few lines and Y chooses interlaced (0) or not (1).")),
        0x91 => (tr("Get a byte from a buffer"), tr("X is the buffer's number; comes back with the byte in Y and carry set if the buffer was empty.")),
        0x92 => (tr("Read from FRED"), tr("Reads a byte of the page of I/O space at &FC00; X is the low byte of the address, Y comes back with the value.")),
        0x93 => (tr("Write to FRED"), tr("Writes Y to the byte of &FC00's page chosen by X.")),
        0x94 => (tr("Read from JIM"), tr("Reads a byte of the page of I/O space at &FD00; X is the low byte of the address, Y comes back with the value.")),
        0x95 => (tr("Write to JIM"), tr("Writes Y to the byte of &FD00's page chosen by X.")),
        0x96 => (tr("Read from SHEILA"), tr("Reads a byte of the page of I/O space at &FE00; X is the low byte of the address, Y comes back with the value.")),
        0x97 => (tr("Write to SHEILA"), tr("Writes Y to the byte of &FE00's page chosen by X.")),
        0x98 => (tr("Examine a buffer's state"), tr("X is the buffer's number; carry comes back set if it's empty.")),
        0x9A => (tr("Write the video ULA's control register"), tr("X is the value, as for &FE20, with a copy kept for the operating system.")),
        0x9B => (tr("Write the video ULA's palette"), tr("X is the value, as for &FE21, with a copy kept.")),
        0xA0 => (tr("Read a VDU variable"), tr("X is the variable's number (0 the left of the graphics window, and so on); comes back with the value in X and the next in Y.")),
        0xA1 => (tr("Read a byte of CMOS memory"), tr("X is its address; comes back in Y. On the Master 128 and the B+.")),
        0xA2 => (tr("Write a byte of CMOS memory"), tr("X is its address and Y the value. On the Master 128.")),
        0xDA => (tr("Clear or read the VDU queue"), tr("X=0 and Y=0 clears the queue of bytes waiting to complete a VDU command.")),
        0xDC => (tr("The Escape character"), tr("Reads or sets the code the Escape key gives.")),
        0xE5 => (tr("Escape key action"), tr("X=0 makes the Escape key work as usual; non-zero makes it give a plain character (so a program can read it with OSRDCH).")),
        0xE6 => (tr("What Escape does"), tr("X=0 makes Escape clear the escape condition and flush everything; non-zero leaves them.")),
        0xFC => (tr("The current language ROM's number"), tr("Reads (or sets) which ROM is the language.")),
        0xFD => (tr("The type of the last reset"), tr("Comes back with X=0 for a soft break (the Break key), 1 for power on, 2 for a hard break (Ctrl-Break).")),
        0xFF => (tr("The start-up options"), tr("Reads (or sets) the number of the screen mode the machine starts in, whether the disc starts at Shift-Break, and the speed of the cassette.")),
        _ => return None,
    };
    Some((name.to_string(), about.to_string()))
}

/// What an OSWORD number does.
pub fn osword(a: u8) -> Option<(String, String)> {
    use crate::i18n::tr;
    let (name, about) = match a {
        0x00 => (tr("Read a line of text"), tr("X and Y point at a block: the address of the buffer (2 bytes), its length, the lowest and highest character allowed. Comes back with carry set if Escape was pressed, and the line's length in Y.")),
        0x01 => (tr("Read the system clock"), tr("X and Y point at five bytes, which get the clock's count (in 100ths of a second), the low byte first.")),
        0x02 => (tr("Set the system clock"), tr("X and Y point at five bytes holding the new count, the low byte first.")),
        0x03 => (tr("Read the interval timer"), tr("X and Y point at five bytes, which get the count of the interval timer (which raises an event when it reaches zero).")),
        0x04 => (tr("Set the interval timer"), tr("X and Y point at five bytes holding the count.")),
        0x05 => (tr("Read a byte of the I/O processor's memory"), tr("X and Y point at a block: the address (4 bytes), then the byte comes back.")),
        0x06 => (tr("Write a byte of the I/O processor's memory"), tr("X and Y point at a block: the address (4 bytes), then the byte to write.")),
        0x07 => (tr("Make a sound (SOUND)"), tr("X and Y point at eight bytes: the channel (2 bytes), the volume or envelope (2), the pitch (2) and the duration in twentieths of a second (2).")),
        0x08 => (tr("Define an envelope (ENVELOPE)"), tr("X and Y point at fourteen bytes: the envelope's number, the step length and then the pitch and volume changes that make it.")),
        0x09 => (tr("Read the colour of a pixel (POINT)"), tr("X and Y point at a block: the pixel's x (2 bytes) and y (2 bytes); the colour comes back in the fifth byte, or 255 if it's off the screen.")),
        0x0A => (tr("Read a character's shape"), tr("X and Y point at nine bytes: the first is the character's code, the next eight get its shape, the top row first.")),
        0x0B => (tr("Read the palette"), tr("X and Y point at five bytes: the logical colour, then the actual colour and three more bytes come back.")),
        0x0C => (tr("Set the palette (as VDU 19)"), tr("X and Y point at five bytes: the logical colour, the actual colour (or 16 and the red, green and blue levels on a Master), and unused bytes.")),
        0x0D => (tr("Read the last two graphics positions"), tr("X and Y point at eight bytes, which get the x and y of the last graphics point, then of the one before it.")),
        0x0E => (tr("Read the real time clock"), tr("On the Master 128: reads the clock as text (A=0), BCD digits (1) or the date and time as numbers (2).")),
        0x0F => (tr("Set the real time clock"), tr("On the Master 128: sets the date, the time or both from a block.")),
        _ => return None,
    };
    Some((name.to_string(), about.to_string()))
}

/// What OSFILE's A value asks for.
fn osfile(a: u8) -> Option<String> {
    use crate::i18n::tr;
    Some(
        match a {
            0x00 => tr("Save: writes the memory from the start address to the end address in the block as a file, with the load and execution addresses to keep."),
            0x01 => tr("Writes the catalogue entry: the load address, execution address and attributes from the block."),
            0x02 => tr("Writes just the file's load address."),
            0x03 => tr("Writes just the file's execution address."),
            0x04 => tr("Writes just the file's attributes (locked and so on)."),
            0x05 => tr("Reads the file's catalogue entry into the block; A comes back 0 for no file, 1 for a file, 2 for a directory."),
            0x06 => tr("Deletes the file."),
            0xFF => tr("Load: reads the whole file into memory, at its own load address, or at the address in the block if the execution address's low byte there is 0."),
            _ => return None,
        }
        .to_string(),
    )
}

/// What OSGBPB's A value asks for.
fn osgbpb(a: u8) -> Option<String> {
    use crate::i18n::tr;
    Some(
        match a {
            1 => tr("Writes bytes to the file, starting at the pointer in the block."),
            2 => tr("Writes bytes to the file, from where its pointer already is."),
            3 => tr("Reads bytes from the file, starting at the pointer in the block."),
            4 => tr("Reads bytes from the file, from where its pointer already is."),
            5 => tr("Reads the title of the disc and its boot option."),
            6 => tr("Reads the name of the current directory and drive."),
            7 => tr("Reads the name of the library directory and drive."),
            8 => tr("Reads the names of the files in the current directory."),
            _ => return None,
        }
        .to_string(),
    )
}

/// The video ULA's control value read into its bits.
fn explain_video_control(value: u8) -> String {
    let chars = [10, 20, 40, 80][usize::from(value >> 2 & 3)];
    let mhz = if value & 0x10 != 0 { 2 } else { 1 };
    let mut out = crate::i18n::tf!("{chars} characters across the line, the 6845 clocked at {mhz} MHz, ");
    if value & 2 != 0 {
        out.push_str(crate::i18n::tr("teletext on (Mode 7), "));
    }
    out.push_str(&if value & 1 != 0 { crate::i18n::tr("flashing colours inverted").to_string() } else { crate::i18n::tr("flashing colours steady").to_string() });
    let mode = match value {
        0x9C => Some("0 or 3"),
        0xD8 => Some("1"),
        0xF4 => Some("2"),
        0x88 => Some("4 or 6"),
        0xC4 => Some("5"),
        0x4B => Some("7"),
        _ => None,
    };
    if let Some(mode) = mode {
        out.push_str(&crate::i18n::tf!(" (what Mode {mode} writes)"));
    }
    out
}

/// A 6845 register's number.
fn crtc_register(n: u8) -> Option<(&'static str, String)> {
    use crate::i18n::tr;
    Some(match n {
        0 => ("R0", tr("Horizontal total: the characters in a whole line, less one, the border and sync included.").to_string()),
        1 => ("R1", tr("Horizontal displayed: how many characters across are shown.").to_string()),
        2 => ("R2", tr("Horizontal sync position: where in the line the sync pulse starts, which moves the picture left and right.").to_string()),
        3 => ("R3", tr("Sync widths: the horizontal sync pulse's width in the low four bits and the vertical's in the high four.").to_string()),
        4 => ("R4", tr("Vertical total: the character rows in a whole frame, less one.").to_string()),
        5 => ("R5", tr("Vertical total adjust: extra scan lines to make the frame the right length.").to_string()),
        6 => ("R6", tr("Vertical displayed: how many character rows are shown.").to_string()),
        7 => ("R7", tr("Vertical sync position: where in the frame the vertical sync starts, which moves the picture up and down.").to_string()),
        8 => ("R8", tr("Interlace and delay: whether the picture is interlaced, and delays to the display and the cursor.").to_string()),
        9 => ("R9", tr("Scan lines per character row, less one: 7 for the usual eight-line characters, 9 for Mode 7's ten.").to_string()),
        10 => ("R10", tr("Cursor start: the first scan line of the cursor and how it blinks (bits 5 and 6).").to_string()),
        11 => ("R11", tr("Cursor end: the last scan line of the cursor.").to_string()),
        12 => ("R12", tr("Screen start address, high byte: where in memory the picture starts, in units of eight bytes (a Mode 7 screen counts words, with &2000 added).").to_string()),
        13 => ("R13", tr("Screen start address, low byte: with R12, where in memory the picture starts, in units of eight bytes.").to_string()),
        14 => ("R14", tr("Cursor position, high byte.").to_string()),
        15 => ("R15", tr("Cursor position, low byte.").to_string()),
        16 => ("R16", tr("Light pen position, high byte (read only).").to_string()),
        17 => ("R17", tr("Light pen position, low byte (read only).").to_string()),
        _ => return None,
    })
}

/// Whether text is the kind that lists 6502 for the BBC: its calls, its names or its I/O pages.
const MOS_NAMES: [&str; 14] = ["oswrch", "osasci", "osnewl", "osrdch", "osbyte", "osword", "osfile", "osargs", "osbget", "osbput", "osgbpb", "osfind", "oscli", "oswrcr"];

/// A statement of the source: an instruction (or directive) and its operand, and where each is in the line, by characters.
#[derive(Clone, Debug, Default)]
struct Stmt {
    line: usize,
    label: bool,
    mnemonic: String,
    operand: String,
    mnemonic_at: (usize, usize),
    operand_at: (usize, usize),
}

fn is_instruction(word: &str) -> bool {
    crate::asm::m6502::has(word)
}

/// The statements of a line of source, whether it's BeebAsm's, another assembler's or the inside of BBC BASIC's
/// `[ ]`: any line number is skipped, comments (\ and ;) left off, a .label or a name: marks a label, and colons
/// separate statements.
fn statements(line: usize, text: &str) -> Vec<Stmt> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    // A BASIC line number.
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    let digits = chars[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && chars.get(i + digits).is_none_or(|c| c.is_whitespace() || *c == '[' || *c == '.') {
        i += digits;
    }
    let mut quote = false;
    let mut start = i;
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    while i < chars.len() {
        match chars[i] {
            '"' => quote = !quote,
            '\\' | ';' if !quote => break,
            ':' if !quote => {
                pieces.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    pieces.push((start, i));
    for (from, to) in pieces {
        let mut at = from;
        let mut stmt = Stmt { line, ..Stmt::default() };
        loop {
            while at < to && (chars[at].is_whitespace() || chars[at] == '[' || chars[at] == ']' || chars[at] == '{' || chars[at] == '}') {
                at += 1;
            }
            // A label in front: .name, or name: in the first column.
            if at < to && chars[at] == '.' && chars.get(at + 1).is_some_and(|c| c.is_alphabetic() || *c == '_') {
                at += 1;
                while at < to && (chars[at].is_alphanumeric() || chars[at] == '_' || chars[at] == '%' || chars[at] == '$') {
                    at += 1;
                }
                stmt.label = true;
                continue;
            }
            break;
        }
        let end = (at..to).find(|j| chars[*j].is_whitespace()).unwrap_or(to);
        if end > at {
            stmt.mnemonic = chars[at..end].iter().collect::<String>().to_ascii_lowercase();
            stmt.mnemonic_at = (at, end);
            let operand_start = (end..to).find(|j| !chars[*j].is_whitespace()).unwrap_or(to);
            let operand: String = chars[operand_start..to].iter().collect();
            stmt.operand_at = (operand_start, operand_start + operand.trim_end().chars().count());
            stmt.operand = operand.trim().to_string();
        }
        if stmt.label || !stmt.mnemonic.is_empty() {
            out.push(stmt);
        }
    }
    out
}

/// What 6502 source does with the BBC Micro or the Electron, for hover.
#[derive(Clone, Debug, Default)]
pub struct Source {
    /// Whether it looks like BBC Micro code at all, so another machine's isn't explained as the BBC's.
    pub bbc: bool,
    /// Whether it's for the Electron, which has its own ULA where the BBC has the 6845 and the video ULA.
    pub electron: bool,
    stmts: Vec<Stmt>,
    symbols: HashMap<String, i64>,
}

/// A number as the BBC's assemblers write it: &hex, $hex, %binary, 0xhex or decimal.
fn number(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix(['&', '$']) {
        return i64::from_str_radix(hex, 16).ok();
    }
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return i64::from_str_radix(hex, 16).ok();
    }
    if let Some(bits) = text.strip_prefix('%') {
        return i64::from_str_radix(bits, 2).ok();
    }
    text.parse().ok()
}

impl Source {
    /// Reads a document's text, with what the assembler made of it if there is that.
    pub fn scan(text: &str, assembly: Option<&crate::asm::Assembly>) -> Source {
        let mut source = Source::default();
        if let Some(assembly) = assembly {
            source.symbols = assembly.symbols.iter().map(|(k, v)| (k.to_ascii_lowercase(), *v)).collect();
        }
        for (n, line) in text.lines().enumerate() {
            source.stmts.extend(statements(n, line));
            // name = &FFEE and name EQU &FFEE, as BASIC and the assemblers write constants, any number to a line.
            let code = line.split(['\\', ';']).next().unwrap_or("").trim_start_matches(|c: char| c.is_ascii_digit() || c.is_whitespace());
            for piece in code.split(':') {
                if let Some((name, value)) = piece.split_once('=').or_else(|| piece.split_once(" equ ")).or_else(|| piece.split_once(" EQU "))
                    && let Some(value) = number(value)
                    && !name.trim().is_empty()
                    && name.trim().chars().all(|c| c.is_alphanumeric() || c == '_' || c == '%')
                {
                    source.symbols.entry(name.trim().to_ascii_lowercase()).or_insert(value);
                }
            }
        }
        let lower = text.to_ascii_lowercase();
        source.electron = text.lines().take(40).any(|l| l.trim_start().starts_with(['\\', ';', '*']) && l.to_ascii_lowercase().contains("electron"));
        // Other machines' registers and calls make it not the BBC's: the C64's KERNAL, the NES's and the Atari's chips.
        let elsewhere = ["wsync", "colbk", "inesprg", "ppuctrl", "ppumask", "$d020", "$d018", "cout1", "basicupstart"].iter().any(|w| lower.contains(w));
        let mos = |address: i64| (0xFFB9..=0xFFF7).contains(&address) && entries().iter().any(|e| i64::from(e.address) == address && e.call);
        let mut hits = 0;
        for stmt in &source.stmts {
            if !is_instruction(&stmt.mnemonic) {
                continue;
            }
            if let Some(address) = source.target(stmt) {
                let call = matches!(stmt.mnemonic.as_str(), "jsr" | "jmp");
                // A call of the operating system, or something done with the I/O pages.
                if (call && mos(address)) || (!call && (0xFE00..=0xFEFF).contains(&address)) {
                    hits += 1;
                }
            }
        }
        let named = MOS_NAMES.iter().any(|n| lower.contains(n));
        source.bbc = (hits > 0 || named || crate::asm::beeb::looks_like_lines(text.lines())) && !elsewhere;
        source
    }

    fn lookup(&self, name: &str) -> Option<i64> {
        self.symbols.get(&name.to_ascii_lowercase()).copied()
    }

    /// An expression's value: numbers in the BBC's ways of writing them, names, and LO and HI.
    fn eval(&self, expr: &str) -> Option<i64> {
        let expr = expr.trim().replace('&', "$");
        let expr = expr.trim_end_matches(['%', '$']);
        crate::amiga_source::evaluate(expr, &|name| self.lookup(name))
    }

    /// The address an instruction's operand reaches (not an immediate value).
    fn target(&self, stmt: &Stmt) -> Option<i64> {
        let operand = stmt.operand.trim();
        if operand.is_empty() || operand.starts_with('#') {
            return None;
        }
        let lower = operand.to_ascii_lowercase().replace(' ', "");
        let mut body = operand;
        for suffix in [",x", ",y", "),y", ",x)"] {
            if lower.ends_with(suffix)
                && let Some(at) = operand.rfind(',')
            {
                body = &operand[..at];
                break;
            }
        }
        let body = body.trim();
        let body = body.strip_prefix('(').map_or(body, |b| b.trim_end_matches(')')).trim();
        let value = self.eval(body)?;
        (0..=0xFFFF).contains(&value).then_some(value)
    }

    /// The value a register (a, x or y) holds before a statement, as far as the lines just above say.
    fn held(&self, index: usize, register: char) -> Option<i64> {
        for n in (index.saturating_sub(24)..index).rev() {
            let s = &self.stmts[n];
            if s.label && s.mnemonic.is_empty() {
                return None;
            }
            let loads = format!("ld{register}");
            let accumulator = s.operand.is_empty() || s.operand.eq_ignore_ascii_case("a");
            let changes = match register {
                'a' => matches!(s.mnemonic.as_str(), "pla" | "txa" | "tya" | "adc" | "sbc" | "and" | "ora" | "eor") || (matches!(s.mnemonic.as_str(), "asl" | "lsr" | "rol" | "ror") && accumulator),
                'x' => matches!(s.mnemonic.as_str(), "tax" | "tsx" | "inx" | "dex"),
                _ => matches!(s.mnemonic.as_str(), "tay" | "iny" | "dey"),
            };
            if s.mnemonic == loads {
                return s.operand.trim().strip_prefix('#').and_then(|e| self.eval(e));
            }
            if changes || s.mnemonic == "jsr" {
                return None;
            }
            if s.label || matches!(s.mnemonic.as_str(), "rts" | "rti" | "jmp") {
                return None;
            }
        }
        None
    }

    /// The value last stored to an address, if known.
    fn last_stored(&self, address: i64, before: usize) -> Option<i64> {
        (0..before).rev().find_map(|n| {
            let s = &self.stmts[n];
            let register = match s.mnemonic.as_str() {
                "sta" => 'a',
                "stx" => 'x',
                "sty" => 'y',
                _ => return None,
            };
            (self.target(s) == Some(address)).then(|| self.held(n, register)).flatten()
        })
    }

    fn hardware_at(&self, address: i64) -> Option<&'static Entry> {
        let address = u16::try_from(address).ok()?;
        if self.electron && (0xFE00..=0xFE0F).contains(&address) {
            return electron_ula().iter().find(|e| e.address == address);
        }
        if let Some(found) = entries().iter().find(|e| e.address == address) {
            return Some(found);
        }
        if (0x200..=0x235).contains(&address) {
            return entries().iter().find(|e| e.address == address & !1 && !e.call);
        }
        let hardware = hardware();
        hardware.iter().find(|e| e.address == address).or_else(|| {
            // Mirrors and the ranges: the 6845's two addresses repeat every two bytes to &FE07, the VIAs every sixteen.
            if self.electron {
                return None;
            }
            match address {
                0xFE02..=0xFE07 => hardware.iter().find(|e| e.address == 0xFE00 + (address & 1)),
                0xFEE1..=0xFEFF => hardware.iter().find(|e| e.address == 0xFEE0),
                0xFE22..=0xFE2F => hardware.iter().find(|e| e.address == 0xFE20 + (address & 1)),
                _ => None,
            }
        })
    }

    fn heading(entry: &Entry) -> String {
        format!("{}: {}", entry.name, entry.title)
    }

    /// What the pointer resting on a line is over, said.
    pub fn describe(&self, line: usize, text: &str, col: usize) -> Option<String> {
        if !self.bbc {
            return None;
        }
        let here = statements(line, text);
        let at = |s: &&Stmt| (s.operand_at.0 <= col && col <= s.operand_at.1 && !s.operand.is_empty()) || (s.mnemonic_at.0 <= col && col <= s.mnemonic_at.1);
        let stmt = here.iter().find(at);
        if let Some(stmt) = stmt
            && is_instruction(&stmt.mnemonic)
        {
            // Its place in the whole list, so what was loaded before it can be looked for.
            let index = self.stmts.iter().position(|s| s.line == line && s.mnemonic_at == stmt.mnemonic_at).unwrap_or(self.stmts.len());
            if let Some(said) = self.describe_instruction(index, stmt) {
                return Some(said);
            }
        }
        // A name equated to an address, or a call's name.
        let (_, _, word) = crate::code_intel::word_at(text, col)?;
        let word = word.trim_end_matches(':').trim_start_matches('.').to_string();
        if let Some(value) = self.lookup(&word)
            && let Some(found) = self.hardware_at(value).filter(|e| e.call || e.address == value as u16 || value >= 0xFE00)
        {
            return Some(format!("{word} = &{value:04X}\n{}\n{}", Self::heading(found), found.about));
        }
        entries().iter().find(|e| e.name.eq_ignore_ascii_case(&word)).map(|e| format!("{}\n{}", Self::heading(e), e.about))
    }

    fn describe_instruction(&self, index: usize, stmt: &Stmt) -> Option<String> {
        let address = self.target(stmt)?;
        let found = self.hardware_at(address)?;
        let name = if stmt.operand.trim_start().starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') { format!("{} = &{address:04X}\n", stmt.operand.split([',', ')']).next().unwrap_or("").trim_start_matches('(')) } else { String::new() };
        let mnemonic = stmt.mnemonic.as_str();
        if found.call {
            if !matches!(mnemonic, "jsr" | "jmp") {
                return None;
            }
            let mut out = format!("{name}{}\n{}", Self::heading(found), found.about);
            out.push_str(&self.call_detail(index, found));
            return Some(out);
        }
        let mut out = format!("{name}{}\n{}", Self::heading(found), found.about);
        let register = match mnemonic {
            "sta" => Some('a'),
            "stx" => Some('x'),
            "sty" => Some('y'),
            _ => None,
        };
        let value = register.and_then(|r| self.held(index, r));
        if let Some(value) = value {
            let value = value as u8;
            out.push_str(&crate::i18n::tf!("\n&{value:02X} (%{value:08b}) written."));
            if !self.electron && address == 0xFE20 {
                out.push_str(&format!("\n{}", explain_video_control(value)));
            }
            if !self.electron && address == 0xFE21 {
                let (logical, actual) = (value >> 4, (value & 15) ^ 7);
                let colours = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
                out.push_str(&{
                    let (number, colour) = (actual & 7, colours[usize::from(actual & 7)]);
                    crate::i18n::tf!("\nLogical colour {logical} is given actual colour {number} ({colour}).")
                });
                if actual & 8 != 0 {
                    out.push_str(crate::i18n::tr(" (flashing)"));
                }
            }
            if address == 0xFE30 || (self.electron && address == 0xFE05) {
                out.push_str(&crate::i18n::tf!("\nSideways bank {} is paged in at &8000.", value & 15));
            }
        }
        // The 6845's data register: which register the last write to &FE00 chose.
        if !self.electron && address == 0xFE01 {
            match self.last_stored(0xFE00, index).and_then(|n| crtc_register(n as u8)) {
                Some((name, about)) => {
                    out.push_str(&format!("\n{name}: {about}"));
                    if let Some(v) = value {
                        out.push_str(&crate::i18n::tf!(" ({v} written)"));
                    }
                }
                None => out.push_str(&format!("\n{}", crate::i18n::tr("(Which register isn't known here: it's the one written to &FE00 before.)"))),
            }
        }
        // A vector holds an address, low byte first.
        if (0x200..=0x235).contains(&address) && value.is_some() {
            out.push_str(crate::i18n::tr("\nThe low byte of the address is at the even address and the high byte at the next."));
        }
        Some(out)
    }

    /// What the A value (and X and Y) loaded before a call means for it.
    fn call_detail(&self, index: usize, found: &Entry) -> String {
        let a = self.held(index, 'a');
        let register = |r: char| self.held(index, r).map_or(String::new(), |v| format!("&{v:02X}"));
        match (found.name, a) {
            ("OSBYTE", Some(a)) => {
                let a = a as u8;
                match osbyte(a) {
                    Some((name, about)) => {
                        let (x, y) = (register('x'), register('y'));
                        let given = if x.is_empty() && y.is_empty() { String::new() } else { crate::i18n::tf!(" (X={}, Y={})", if x.is_empty() { "?".to_string() } else { x }, if y.is_empty() { "?".to_string() } else { y }) };
                        crate::i18n::tf!("\n\nA=&{a:02X}: OSBYTE {a}, {name}{given}\n{about}")
                    }
                    None => crate::i18n::tf!("\n\nA=&{a:02X}: OSBYTE {a}, which has no description here."),
                }
            }
            ("OSWORD", Some(a)) => {
                let a = a as u8;
                match osword(a) {
                    Some((name, about)) => crate::i18n::tf!("\n\nA=&{a:02X}: OSWORD {a}, {name}\n{about}"),
                    None => crate::i18n::tf!("\n\nA=&{a:02X}: OSWORD {a}, which has no description here."),
                }
            }
            ("OSFILE", Some(a)) => osfile(a as u8).map_or(String::new(), |s| format!("\n\nA=&{a:02X}: {s}")),
            ("OSGBPB", Some(a)) => osgbpb(a as u8).map_or(String::new(), |s| format!("\n\nA=&{a:02X}: {s}")),
            ("OSFIND", Some(a)) => {
                let what = match a {
                    0 => crate::i18n::tr("Closes the file whose number is in Y (every file if Y is 0)."),
                    0x40 => crate::i18n::tr("Opens the named file for input."),
                    0x80 => crate::i18n::tr("Opens the named file for output."),
                    0xC0 => crate::i18n::tr("Opens the named file for input and output (update)."),
                    _ => return String::new(),
                };
                format!("\n\nA=&{a:02X}: {what}")
            }
            ("OSWRCH" | "OSASCI", Some(a)) if (32..127).contains(&a) => crate::i18n::tf!("\n\nWrites '{}' (&{a:02X}).", char::from(a as u8)),
            ("OSWRCH" | "OSASCI", Some(a)) => {
                let what = match a {
                    7 => crate::i18n::tr("a beep"),
                    8 => crate::i18n::tr("the cursor back one place"),
                    9 => crate::i18n::tr("the cursor forward one place"),
                    10 => crate::i18n::tr("the cursor down a line"),
                    11 => crate::i18n::tr("the cursor up a line"),
                    12 => crate::i18n::tr("clear the text area"),
                    13 => crate::i18n::tr("the cursor to the start of the line"),
                    16 => crate::i18n::tr("clear the graphics area"),
                    17 => crate::i18n::tr("choose a text colour (one more byte)"),
                    18 => crate::i18n::tr("choose a graphics colour (two more bytes)"),
                    19 => crate::i18n::tr("change the palette (five more bytes)"),
                    22 => crate::i18n::tr("change screen mode (one more byte)"),
                    25 => crate::i18n::tr("a PLOT (five more bytes)"),
                    31 => crate::i18n::tr("move the text cursor (two more bytes)"),
                    _ => return String::new(),
                };
                crate::i18n::tf!("\n\nWrites &{a:02X}: {what}.")
            }
            _ => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn describe(text: &str, line: usize, word: &str) -> Option<String> {
        let source = Source::scan(text, None);
        let row = text.lines().nth(line)?;
        let col = row.find(word)? + word.len() / 2;
        source.describe(line, row, col)
    }

    #[test]
    fn a_call_to_osbyte_says_what_the_a_value_asks_for() {
        let text = "  LDA #&13\n  JSR &FFF4\n";
        let said = describe(text, 1, "&FFF4").unwrap();
        assert!(said.contains("OSBYTE"), "{said}");
        assert!(said.contains("vertical sync"), "{said}");
        // A different value is a different call.
        let said = describe("osbyte = &FFF4\n  LDA #&81\n  LDX #50\n  LDY #0\n  JSR osbyte\n", 4, "osbyte").unwrap();
        assert!(said.contains("Read a key"), "{said}");
        assert!(said.contains("X=&32") && said.contains("Y=&00"), "{said}");
    }

    #[test]
    fn the_other_calls_are_told_by_their_addresses_and_their_names() {
        let said = describe("  LDA #65\n  JSR &FFEE\n", 1, "&FFEE").unwrap();
        assert!(said.contains("OSWRCH") && said.contains("'A'"), "{said}");
        for (word, name) in [("&FFE0", "OSRDCH"), ("&FFE3", "OSASCI"), ("&FFE7", "OSNEWL"), ("&FFF7", "OSCLI"), ("&FFDD", "OSFILE"), ("&FFDA", "OSARGS"), ("&FFD7", "OSBGET"), ("&FFD4", "OSBPUT"), ("&FFD1", "OSGBPB"), ("&FFCE", "OSFIND")] {
            let said = describe(&format!("  JSR {word}\n"), 0, word).unwrap();
            assert!(said.contains(name), "{word}: {said}");
        }
        let said = describe("  LDA #&FF\n  LDX #0\n  LDY #&19\n  JSR &FFDD\n", 3, "&FFDD").unwrap();
        assert!(said.contains("Load"), "OSFILE's A=&FF: {said}");
        let said = describe("  LDA #7\n  LDX #0\n  LDY #&70\n  JSR &FFF1\n", 3, "&FFF1").unwrap();
        assert!(said.contains("Make a sound"), "OSWORD 7: {said}");
        assert!(osbyte(0x13).is_some() && osword(0).is_some() && osbyte(0x42).is_none());
    }

    #[test]
    fn the_vectors_and_the_hardware_are_explained() {
        let said = describe("  LDA #<irq\n  STA &204\n  RTS\n.irq RTS\n", 1, "&204").unwrap_or_default();
        // Not BBC code on its own: no call, no I/O page.
        assert!(said.is_empty(), "{said}");
        let text = "  JSR &FFE7\n  LDA #<irq\n  STA &204\n";
        let said = describe(text, 2, "&204").unwrap();
        assert!(said.contains("IRQ1V"), "{said}");
        let said = describe("  JSR &FFE7\n  LDA #&F4\n  STA &FE20\n", 2, "&FE20").unwrap();
        assert!(said.contains("Video ULA") && said.contains("20 characters"), "Mode 2's value: {said}");
        let said = describe("  JSR &FFE7\n  LDA #12\n  STA &FE30\n", 2, "&FE30").unwrap();
        assert!(said.contains("bank 12"), "{said}");
        let said = describe("  JSR &FFE7\n  LDX #12\n  STX &FE00\n  LDA #&20\n  STA &FE01\n", 4, "&FE01").unwrap();
        assert!(said.contains("R12") && said.contains("Screen start"), "the register chosen first: {said}");
        let said = describe("  JSR &FFE7\n  LDA #&40\n  STA &FE4E\n", 2, "&FE4E").unwrap();
        assert!(said.contains("System VIA") && said.contains("interrupt enable"), "{said}");
        let said = describe("  JSR &FFE7\n  STA &FE60\n", 1, "&FE60").unwrap();
        assert!(said.contains("User VIA"), "{said}");
        let said = describe("  JSR &FFE7\n  LDA #&16\n  STA &FE21\n", 2, "&FE21").unwrap();
        assert!(said.contains("Logical colour 1") && said.contains("red"), "6 EOR 7 is 1: {said}");
    }

    #[test]
    fn the_electron_has_its_own_ula_where_the_bbc_has_the_6845() {
        let text = "\\ For the Electron\n  JSR &FFE7\n  LDA #0\n  STA &FE02\n";
        let said = describe(text, 3, "&FE02").unwrap();
        assert!(said.contains("Electron ULA") && said.contains("screen start"), "{said}");
        let bbc = describe("  JSR &FFE7\n  STA &FE02\n", 1, "&FE02").unwrap();
        assert!(!bbc.contains("Electron"), "{bbc}");
    }

    #[test]
    fn code_for_other_machines_gets_nothing() {
        // The C64's KERNAL and VIC.
        assert_eq!(describe("  .byte 1\n  LDA #1\n  STA $D020\n  JSR $FFD2\n", 3, "$FFD2"), None);
        // Nothing BBC about it at all.
        assert_eq!(describe("  LDA #1\n  STA &70\n", 1, "&70"), None);
    }

    #[test]
    fn inside_basic_s_assembler_the_same_lines_are_explained() {
        let text = "10 oswrch=&FFEE:osbyte=&FFF4\n20 [OPT 3\n30 LDA #&13:JSR osbyte \\ wait\n40 LDA #65:JSR oswrch\n50 ]\n";
        let said = describe(text, 2, "osbyte").unwrap();
        assert!(said.contains("vertical sync"), "{said}");
        let said = describe(text, 3, "oswrch").unwrap();
        assert!(said.contains("OSWRCH") && said.contains("'A'"), "{said}");
    }
}
