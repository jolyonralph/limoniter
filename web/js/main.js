// Limoniter's website: the cycling word in the heading, the machine picker, enlarged screenshots, the copy
// button and the narrow-screen menu. Everything still reads without it.

(() => {
  "use strict";

  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  // ---------- The heading's last word, typed and retyped ----------

  // The machines, processors and character sets it knows best: not all of them, but the ones people come for.
  const words = [
    "PETSCII", "Z80", "Amiga", "6502", "ZX Spectrum", "68000", "Commodore 64", "Mode 7", "Atari ST", "Game Boy",
    "BBC Micro", "ATASCII", "Mega Drive", "Atari 2600", "MSX", "Amstrad CPC", "NES", "ZX81", "Spectrum Next",
    "Vectrex", "EBCDIC", "Master System", "6809", "CP437", "Dragon 32", "PICO-8", "teletext", "8-bit",
  ];
  const speaks = document.querySelector(".speaks");
  if (speaks && !reducedMotion) {
    let index = 0;
    const type = (word, then) => {
      let shown = 0;
      const step = () => {
        speaks.textContent = word.slice(0, shown);
        if (shown++ < word.length) setTimeout(step, 70);
        else then();
      };
      step();
    };
    const erase = (then) => {
      const step = () => {
        const text = speaks.textContent;
        if (text.length) {
          speaks.textContent = text.slice(0, -1);
          setTimeout(step, 35);
        } else then();
      };
      step();
    };
    const next = () => {
      setTimeout(() => erase(() => {
        index = (index + 1) % words.length;
        type(words[index], next);
      }), 2200);
    };
    next();
  }

  // ---------- Machines ----------

  const machines = [
    {
      name: "Commodore 64",
      blurb: "Also the VIC-20, PET, C128 and the 1541, 1571 and 1581 drives.",
      text: "PETSCII and screen codes, upper and lower case sets, with control codes written as {clr} and {red} as petcat writes them.",
      media: "D64, D71 and D81 disks and T64 tapes, with file names in PETSCII.",
      basic: "BASIC V2 programs (.prg, .p00) listed, and listings turned back into programs.",
      develop: "6502 source in ACME, KickAssembler or 64tass syntax assembled to a .prg and run in VICE with F9, and debugged through VICE's monitor. Cycle counts sit beside every line, with a raster line calculator and raster interrupts built for you. SID tunes are described, packed programs made with Exomizer, TSCrunch or pucrunch, and pictures, sprites and charsets converted. Programs disassemble from their SYS. Sound effects for the SID drawn, played as they change, and given a player.",
      pictures: "Koala Painter, OCP and Advanced Art Studio, and Doodle!. PETSCII streams (.seq) are drawn with colour, reverse and cursor movement.",
      send: "A card or stick for an SD2IEC, Kung Fu Flash or Gotek. On an Ultimate 64 or 1541 Ultimate, a .prg starts running and a .d64 goes into drive A.",
    },
    {
      name: "ZX Spectrum",
      blurb: "48K, 128K, +3 and the Spectrum Next. The ZX80, ZX81 and QL character sets are here too.",
      text: "The Spectrum character set, with its colour and position controls shown as the screen would.",
      media: "TAP and TZX tapes, +3DOS DSK, TR-DOS and SCL disks, Microdrive cartridges, and Z80 and SNA snapshots.",
      basic: "48K, 128K and NextBASIC programs listed. Listings can be saved as a .tap, or as a Next .bas.",
      develop: "Z80 and Next source assembled to a tape or .nex and running on the built-in Spectrum with F9, with nothing to install. A debugger with breakpoints, watches and a profiler, Spectrum BASIC stepped line by line, a screen designer with lines, fills, ROM-font text and cell selections, a Layer 2 painter for the Next with its palette, any picture converted into a .scr or a .nex, and a UDG editor. Sound effects for the beeper and the 128's AY (AYFX banks too), heard as they're made, with players to call. Snapshots and tapes disassemble back into source.",
      pictures: ".scr screens, with or without a +3DOS header.",
      send: "To a Spectrum Next over Wi-Fi: Limoniter serves the file, and .sync on the Next fetches it (NextSync).",
    },
    {
      name: "Amiga",
      blurb: "From Workbench floppies to hard disks and Amiga Forever packages.",
      text: "Amiga text, and Amiga ANSI with the console's own sequences. Syntax colouring for AmigaGuide, the Installer language, AMOS, Blitz Basic and 680x0 assembler.",
      media: "ADF floppies (OFS and FFS), ADZ, DMS, HDF hard disks with partitions, LHA archives and RP9 packages.",
      basic: "AMOS and Blitz Basic source is coloured as you edit.",
      develop: "68000 source in vasm and Devpac syntax built into an Amiga executable and booted in FS-UAE, WinUAE or Copperline with F9, then debugged at source level, in Copperline stepping backwards too. How To Code v8, the demo coders' guide, is built in with its startup and examples. Crunched programs (PowerPacker, Imploder, StoneCracker, CrunchMania, ByteKiller) are unpacked to be disassembled. Every custom register is explained on hover, with copper lists and blitter minterms worked out. Shrinkler and Cranker pack it, and LightSpeedPlayer and The Player replay calls are written for you. Programs, boot blocks and Kickstart ROMs disassemble into source that rebuilds, and MOD, S3M, XM and IT modules play.",
      pictures: "IFF ILBM and PBM, including HAM, HAM8, Extra Half-Brite and deep pictures, with Deluxe Paint colour cycling.",
      send: "A stick for a Gotek, a CF card, or a shared folder or FTP server on a networked Amiga.",
    },
    {
      name: "Atari 8-bit",
      blurb: "The 400, 800, XL and XE.",
      text: "ATASCII and screen codes, with 0x9B line endings kept exactly as they are.",
      media: "ATR and XFD disks in single, enhanced and double density, with Atari DOS 2, MyDOS or SpartaDOS. Text inside opens as ATASCII.",
      basic: "Atari BASIC programs listed.",
      develop: "Binary load files (.xex) disassemble from their run and init addresses.",
      pictures: "Text is shown in the machine's own character set.",
      send: "A TNFS server's folder for FujiNet, or a card for an SIO2SD or SDrive.",
    },
    {
      name: "ZX81 and Jupiter Ace",
      blurb: "Sinclair's ZX81 (and the Timex 1000), and the Jupiter Ace that ran Forth.",
      text: "The ZX81's own character set, and the Ace's.",
      media: ".p and .81 programs and ZX81 TZX tapes; the Ace's .tap and .tzx dictionaries.",
      basic: "ZX81 BASIC listed, and typed in as text to be run.",
      develop: "Both built in, with your own ROM: F9 runs ZX81 BASIC, ZX81 machine code (Z80 source put in a REM) and Ace Forth, the ZX81's picture made by its Z80 as on the real one, with the debugger at your source line.",
      pictures: "The ZX81's screen as its program drew it.",
      send: "A card for a ZXpand or similar interface, or any folder or command line.",
    },
    {
      name: "Game Boy and NES",
      blurb: "Nintendo's Game Boy and Game Boy Color, and the NES and Famicom.",
      text: "Code and data, with the Game Boy's hardware registers named.",
      media: ".gb and .gbc cartridges, and iNES and NES 2.0 files, their headers read.",
      basic: "Not BASIC machines: assembly and C.",
      develop: "The Game Boy's SM83 in RGBDS's syntax, made into a cartridge as rgbfix makes them; 6502 source made into an .nes file. F9 runs them in SameBoy, mGBA, Gambatte, BGB, Mesen, FCEUX, Nestopia or MAME. Starters for both.",
      pictures: "Tiles in the Game Boy's and the NES's 2-bit layouts, in the tile map editor.",
      send: "A card for a flash cartridge, such as an EverDrive.",
    },
    {
      name: "Sega and ColecoVision",
      blurb: "The Mega Drive (Genesis), Master System, Game Gear and SG-1000, and the ColecoVision.",
      text: "Code and data, with each machine's video chip named in the starters.",
      media: "Mega Drive, Master System, Game Gear, SG-1000 and ColecoVision cartridges.",
      basic: "Not BASIC machines: assembly and C.",
      develop: "68000 and Z80 source made into cartridges with their headers and checksums written (TMR SEGA, the Mega Drive's ROM end and sum), run in BlastEm, Emulicious, Gearsystem, Gearcoleco or MAME with F9. C through SGDK and z88dk too. A starter for each machine.",
      pictures: "4-bit Master System and Mega Drive tiles in the tile map editor.",
      send: "A card for a flash cartridge, such as an EverDrive or a Mega EverDrive.",
    },
    {
      name: "Atari 2600",
      blurb: "The VCS, and its cartridges from 2K to 32K.",
      text: "Source in DASM's syntax, with the TIA's and RIOT's registers known.",
      media: "Cartridges (.a26) with their bank switching worked out: F8, F6, F4 and the Superchip's, FA, E0, E7, FE, 3F and DPC.",
      basic: "Cartridges disassemble into DASM source that rebuilds them, bank by bank, with the registers named.",
      develop: "DASM source is made into a cartridge and run with F9 on the built-in 2600 (cycle-exact, debugged at your source line), or in Stella or MAME. A starter frame (sync, timed blanking, 192 lines, overscan) runs at once. Disassembly puts each instruction's cycles beside it and points out code that runs past a scanline's 76 cycles.",
      pictures: "Player sprites and the playfield drawn in the TV's colours, sprites taken from a cartridge and a picture made into a playfield, out as DASM tables and a program that shows them. Short runs of data in a cartridge are drawn as the pixels they'd be. Sound effects for the TIA, heard as they're made, with a player for the overscan.",
      send: "A card for a Harmony or UnoCart cartridge, or a folder for an emulator.",
    },
    {
      name: "Atari ST",
      blurb: "ST, STE and the GEM desktop.",
      text: "The Atari ST character set, separate from the 8-bit one.",
      media: ".st and packed .msa floppies.",
      basic: "STOS source is coloured as you edit.",
      develop: "68000 source built into a TOS program and run in Hatari, or from a bootable floppy, with F9; debugged and profiled there. Hover shows the hardware, MFP timers, STE blitter and TOS calls. SNDH replay calls are written for you, and ZX0, LZSA, LZ4, Shrinkler and UPX pack the result. TOS programs disassemble with their GEMDOS calls named.",
      pictures: "Degas, Degas Elite and NEOchrome, with colour cycling. GEM bit images (.img) too.",
      send: "A card for an ACSI2STM or UltraSatan, or a stick for a Gotek.",
    },
    {
      name: "BBC Micro and Acorn",
      blurb: "The BBC Micro, Electron, Atom, and the Archimedes and other RISC OS machines.",
      text: "The BBC Micro character set, Mode 7 teletext with mosaics and double height, the Acorn Atom set and RISC OS's own.",
      media: "DFS (.ssd, .dsd), ADFS S, M and L, RISC OS ADFS D, E and F, and UEF tapes.",
      basic: "BBC BASIC II and IV listed, and listings turned back into programs.",
      develop: "The BBC Micro (A and B), BBC Master 128, Electron and Atom are built in, with your own ROMs: F9 runs BBC BASIC, Atom BASIC and 6502 source that calls the MOS, with mode 7, the sound chip, UEF tapes, discs through the 8271 or 1770 and the debugger at your source line; b2 runs them too. BBC BASIC (and the Z80 version on the Z88 and NC machines) is tokenised from a listing. The Acorn Archimedes (an A310) is built in too, with your own RISC OS ROMs: F9 runs RISC OS floppies, ARM source and BBC BASIC V.",
      pictures: "RISC OS sprite files, a single sprite or a whole sheet.",
      send: "A card for an MMFS or a Gotek, or a folder for an emulator.",
    },
    {
      name: "VZ200, VZ300 and Aquarius",
      blurb: "The VTech VZ200 and VZ300, and Mattel's Aquarius.",
      text: "Each machine's own text screen: the VZ's 6847 and the Aquarius's 40 by 25 colour characters.",
      media: ".vz programs and cassettes for the VZ, and .caq files and cartridges for the Aquarius.",
      basic: "Their Microsoft BASICs listed from .vz and .caq files, typed in as text and tokenised.",
      develop: "Both are built in, with your own ROMs: F9 runs a BASIC listing, a file or Z80 source in a panel beside it, or in MAME. CLOAD hears a tape played to it and CSAVE is heard back into one. The Aquarius has its cartridges, the Mini Expander's AY and the hand controller.",
      pictures: "The VZ's block graphics and four-colour mode, and the Aquarius's colour screen as the machines drew them.",
      send: "A folder for an emulator, or any card or command line of your own.",
    },
    {
      name: "Apple II",
      blurb: "The Apple II family.",
      text: "High-bit ASCII as DOS 3.3 keeps text, with CR line endings.",
      media: "DOS 3.3 and ProDOS disks (.dsk, .do, .po, .2mg, .hdv) in either sector order, and 800K and hard disk volumes with folders.",
      basic: "Applesoft programs listed.",
      pictures: "Hi-res screens, in the colours an NTSC monitor gave them.",
      send: "A card for a Floppy Emu or a CFFA3000.",
    },
    {
      name: "Macintosh",
      blurb: "The classic Mac, System 1 to Mac OS 9.",
      text: "18 classic Macintosh encodings, Mac Roman among them, with CR line endings.",
      media: "MFS and HFS floppies, hard disks and CDs, Apple partition maps and Disk Copy 4.2 images. Both forks, and the type and creator, are shown.",
      basic: "Either fork of a file can be opened or saved out.",
      develop: "The compact Macintosh is built in, with your own ROM: F9 on a floppy's or a hard disk's image runs it on a 128K, 512K, Plus, SE or Classic in a panel beside the file, with sound, drives that read, write and format, and a debugger.",
      pictures: "MacPaint, with or without a MacBinary header.",
      send: "A folder shared with an emulator, or a card for a BlueSCSI.",
    },
    {
      name: "PC and DOS",
      blurb: "DOS, early Windows, and BBS-era art.",
      text: "20 DOS code pages (CP437, CP850, CP866 and more), and Windows and ISO code pages.",
      media: "FAT12, FAT16 and FAT32 floppy and hard disk images, ISO 9660 CDs with Joliet and Rock Ridge, ZIP archives, ImageDisk and Teledisk.",
      basic: "QBasic source coloured, and MBASIC programs listed.",
      develop: "DOS .COM and .EXE files, and Windows and Linux programs, disassemble into NASM source, from the 8086 to AVX-512.",
      pictures: "PC ANSI art with iCE colours and SAUCE, BinaryText, and ZSoft PCX.",
      send: "A stick or card for an old PC, a Gotek, or any folder.",
    },
    {
      name: "CP/M and TRS-80",
      blurb: "Kaypro, Osborne, Epson, Amstrad and the Tandy machines.",
      text: "CP/M text with Ctrl-Z kept, Kaypro and Osborne sets, the TRS-80 set and Amstrad CPC's.",
      media: "82 CP/M disk formats, worked out from the directory. TRS-80 disks with TRSDOS, LDOS and NEWDOS. Amstrad DSK with AMSDOS. CoCo and Dragon disks with RS-DOS, Dragon DOS and OS-9.",
      basic: "MBASIC, Color BASIC and Dragon BASIC listed.",
      develop: "Z80 code disassembles. Color Computer and Dragon 6809 source is assembled and run in XRoar with F9.",
      pictures: "WordStar documents converted to Markdown, plain text or RTF.",
      send: "A card or a folder for an emulator, or a command line of your own.",
    },
    {
      name: "IBM mainframe",
      blurb: "z/OS data sets and EBCDIC files.",
      text: "22 EBCDIC code pages, with and without the euro. Text can have NL line endings, or be fixed 80-byte records.",
      media: "Files are opened as they came from the mainframe, byte for byte.",
      basic: "Syntax colouring for COBOL, JCL, PL/I, RPG, REXX and IBM HLASM.",
      pictures: "The hex view can show the bytes as EBCDIC.",
      send: "An SFTP or FTP server, written in the EBCDIC code page you choose on the way.",
    },
  ];

  const picker = document.querySelector(".machine-picker");
  const detail = document.querySelector(".machine-detail");
  const facts = [["text", "Text"], ["media", "Disks, tapes and archives"], ["basic", "Programs"], ["develop", "Making things for it"], ["pictures", "Pictures and documents"], ["send", "Sending it back"]];

  const show = (n) => {
    const machine = machines[n];
    picker.querySelectorAll(".chip").forEach((chip, i) => {
      chip.setAttribute("aria-selected", String(i === n));
      chip.tabIndex = i === n ? 0 : -1;
    });
    detail.replaceChildren();
    const title = document.createElement("h3");
    title.textContent = machine.name;
    const blurb = document.createElement("p");
    blurb.className = "blurb";
    blurb.textContent = machine.blurb;
    const list = document.createElement("dl");
    list.className = "machine-facts";
    for (const [key, label] of facts) {
      if (!machine[key]) continue;
      const wrap = document.createElement("div");
      const dt = document.createElement("dt");
      dt.textContent = label;
      const dd = document.createElement("dd");
      dd.textContent = machine[key];
      wrap.append(dt, dd);
      list.append(wrap);
    }
    detail.append(title, blurb, list);
  };

  if (picker && detail) {
    machines.forEach((machine, n) => {
      const chip = document.createElement("button");
      chip.className = "chip";
      chip.type = "button";
      chip.role = "tab";
      chip.textContent = machine.name;
      chip.addEventListener("click", () => show(n));
      picker.append(chip);
    });
    // Arrow keys move between machines, as tabs do.
    picker.addEventListener("keydown", (event) => {
      const chips = [...picker.querySelectorAll(".chip")];
      const at = chips.indexOf(document.activeElement);
      if (at < 0) return;
      const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
      if (!step) return;
      event.preventDefault();
      const n = (at + step + chips.length) % chips.length;
      show(n);
      chips[n].focus();
    });
    show(0);
  }

  // ---------- The front page's screenshots, taking turns ----------

  const slideshow = document.querySelector(".slideshow");
  if (slideshow) {
    const slides = [...slideshow.querySelectorAll(".slide")];
    const caption = slideshow.querySelector(".slide-caption");
    const dots = slideshow.querySelector(".slide-dots");
    let current = 0;
    let timer = null;
    const go = (n) => {
      current = (n + slides.length) % slides.length;
      slides.forEach((slide, i) => {
        const on = i === current;
        slide.classList.toggle("active", on);
        slide.tabIndex = on ? 0 : -1;
        slide.setAttribute("aria-hidden", String(!on));
        // A picture not yet shown is fetched when its turn comes near.
        if (on || i === (current + 1) % slides.length) slide.querySelector("img").loading = "eager";
      });
      caption.textContent = slides[current].dataset.caption;
      [...dots.children].forEach((dot, i) => dot.setAttribute("aria-current", String(i === current)));
    };
    slides.forEach((slide, i) => {
      const dot = document.createElement("button");
      dot.type = "button";
      dot.setAttribute("aria-label", slide.dataset.caption);
      dot.addEventListener("click", () => {
        go(i);
        start();
      });
      dots.append(dot);
    });
    const stop = () => {
      clearInterval(timer);
      timer = null;
    };
    const start = () => {
      stop();
      if (!reducedMotion) timer = setInterval(() => go(current + 1), 4500);
    };
    // Held still while it's being looked at closely, or the page isn't in view.
    slideshow.addEventListener("mouseenter", stop);
    slideshow.addEventListener("mouseleave", start);
    slideshow.addEventListener("focusin", stop);
    slideshow.addEventListener("focusout", start);
    document.addEventListener("visibilitychange", () => (document.hidden ? stop() : start()));
    go(0);
    start();
  }

  // ---------- Screenshots, enlarged ----------

  const lightbox = document.querySelector(".lightbox");
  if (lightbox && typeof lightbox.showModal === "function") {
    const big = lightbox.querySelector("img");
    document.querySelectorAll(".shot, .slide").forEach((shot) => {
      shot.addEventListener("click", () => {
        const small = shot.querySelector("img");
        big.src = shot.dataset.full || small.src;
        big.alt = small.alt;
        lightbox.showModal();
      });
    });
    // A click outside the picture closes it.
    lightbox.addEventListener("click", (event) => {
      if (event.target === lightbox) lightbox.close();
    });
  }

  // ---------- Copy buttons ----------

  document.querySelectorAll(".copy").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(button.dataset.copy);
        button.textContent = "Copied";
      } catch {
        button.textContent = "Select and copy";
      }
      setTimeout(() => (button.textContent = "Copy"), 1800);
    });
  });

  // ---------- Narrow-screen menu ----------

  const menuButton = document.querySelector(".menu-button");
  const nav = document.getElementById("nav");
  if (menuButton && nav) {
    menuButton.addEventListener("click", () => {
      const open = nav.classList.toggle("open");
      menuButton.setAttribute("aria-expanded", String(open));
    });
    nav.addEventListener("click", (event) => {
      if (event.target.closest("a")) {
        nav.classList.remove("open");
        menuButton.setAttribute("aria-expanded", "false");
      }
    });
  }
})();
