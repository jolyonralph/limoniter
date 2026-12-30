# What's new in Limoniter

Every release since 0.5.0, newest first. The latest five are described in full; older ones in short, each with a link to its full notes.

## 0.27.1

Released 30 December 2026.

Limoniter 0.27.1 names the Amiga 1600, puts the AAA demo disk a click away, and runs high-density floppies at their full speed.

- **The Amiga 1600** is the name of the basic AAA Amiga now, beside the AAA Amiga 5000: in the built-in Amiga's models, among your saved machines and in the AAA Programming Manual. Machines saved as an Amiga AAA open as before.
- **AAA demo disk** (a button on the panel of an Amiga 1600 or 5000 with Kickstart 3.3): starts the Amiga with our disk of demos and tests in DF0:, the boing ball and OS Bench among them. There's nothing to download.
- **High-density floppies at full speed** on the AAA Amigas: Kickstart 3.3 reads and writes 1.76 MB disks at five turns a second, twice what it did and what an A4000 can. The chips always could; the system hadn't been told. The manual, which said they ran at half speed, is corrected.

## 0.27.0

Released 30 December 2026.

Limoniter 0.27.0 is about the Amiga: one of our own, built in.

**The Amiga**
- **The Amiga built in** (Run on, **Built-in Amiga**, for an `.adf` floppy or an Amiga program): our own Amiga, with the first chipset (OCS) as an A500 or the enhanced one (ECS) as an A500 Plus or A600, PAL or NTSC. Its 68000, copper, blitter, sprites, sound and floppy drives are worked out a clock at a time. It needs your own Kickstart, which Set up the Amiga finds. Click its screen to give it the keyboard and mouse, F12 to have them back; the arrow keys can be a joystick. A program is put on a floppy that starts it. Its drives go at **actual speed** or **as fast as possible**, with the rest of the Amiga at its own speed either way. Its sound goes through the A500's own filters, the power light's too. Protected disks read as **extended ADFs** go in its drives, sprites tell what they run into, and F9 goes on using what it used before until you choose this.
- **An A500 that needs no ROM** (the built-in Amiga's panel, model A500, **LimStart 1.3 (test)**): a system ROM of our own in place of Commodore's Kickstart 1.3, with its Shell and Workbench, written from the published documentation with none of Commodore's code. It's still being tested, so not every disk runs on it; your own Kickstart is used unless you choose this.
- **An Amiga 1200 built in** (Run on, **Built-in Amiga**, model **Amiga 1200**): the AA chips, Alice and Lisa, with a 68EC020 at 14 MHz and 2 MB of chip RAM, on your own Kickstart 3.0 or 3.1. It has 256 colours out of 16.7 million in any mode, HAM8, wide sprites and the doubled and 31 kHz screens, up to 8 MB of fast RAM, and a hard disk: an `.hdf` image, of a whole disk or of one partition, which its Kickstart starts from and writes to. **Its changes are written to the image itself.** It can be a saved machine too, whose model is **A1200 (built-in)**.
- **An AAA Amiga, the one that never was** (Run on, **Built-in Amiga**, model **Amiga AAA**): the chipset Commodore designed to follow the Amiga's and never released, built from its own document of 1992: Andrea, Linda, Monica and Mary, with a 68EC030 at 25 MHz, 4 MB of video RAM and 4 MB of its own. It has chunky screens of 8 and 16 bits to a pixel, 24-bit screens whose red, green and blue come from different places, a VGA monitor's 640×480, a plane laid over them for words, a 32-bit blitter that adds, blends and works on whole pixels, and eight 16-bit sound channels. It keeps the old chips' registers, so Kickstart 1.3, 2.05 and 3.1 start on it unchanged and old disks run; they don't know of the new screens or the memory beyond theirs. No AAA machine is at hand to compare it with: where the document is silent, the choice is ours and marked as such in the source.
- **An AAA Amiga 5000** (model **AAA Amiga 5000**, and in Retro, Machines): the large one there might have been beside it, with a 68040 at 33 MHz and its FPU, 4 MB of video RAM and 8 MB of fast RAM. It has the same chips and Kickstart 3.3, and takes the other accelerators too. Beside the 68040 it has **AT&T's DSP3210** at 50 MHz, the signal processor Commodore had on its AA3000's board, and the two share all the memory: our own MP3 player for it decodes a stereo song on the DSP alone, in under four fifths of its time.
- **The Amiga 3000+ built in** (Run on, **Built-in Amiga**, model **Amiga 3000+**, and in Retro, Machines): Commodore's own prototype of 1991, which was never sold. It's an Amiga 3000 with the AA chips, a 68030 and 68882 at 25 MHz, 2 MB of chip RAM and 8 MB of fast RAM, its hard disk on SCSI, and **AT&T's DSP3210** at 50 MHz with 16-bit stereo sound of its own. It needs a Kickstart 3.1 made for the A3000, which **Set up the Amiga** now knows: the A1200's can't find its hard disk. DSPlayer, our MP3 player, decodes a stereo song on the DSP and plays it through the new sound.
- **The Amiga 3000, Amiga 4000/030 and Amiga 4000/040 built in** (Run on, **Built-in Amiga**, and in Retro, Machines): the A3000 with the enhanced chips, a 68030 and 68882 at 25 MHz and its hard disk on SCSI; the A4000 with the AA chips, a 68EC030 or a 68040 at 25 MHz, a hard disk on IDE and a high-density drive. Each needs a Kickstart made for it, which **Set up the Amiga** looks for: they aren't the A1200's.
- **More memory in every built-in Amiga** (its panel, and a saved machine's settings): **chip RAM** up to 1 MB in the A500, 2 MB in the others and 4 MB in the AAA Amigas; **fast RAM** up to 8 MB, or 16 MB in the AAA Amigas; and the A500's **slow RAM** up to 1.5 MB. Each model keeps its own, and starts with what it was sold with.
- **Saved states** (the built-in Amiga's panel, **State**): keeps the Amiga just as it is, floppies and all, and goes back to it later, in the middle of a game, a demo or a day at the Workbench. The list has the newest first; **Save its state as...** puts one in a file of its own. It works on every model, with any accelerator. A hard disk isn't part of a state, so if yours has been written to since, you're asked first. A floppy whose file has changed since comes back as it was, write-protected, and the file is left alone.
- **A demo for it** (File, New as, Amiga, **Amiga AAA boing ball (68030)**): the bouncing ball of 1984, and what it might have been in 1994, in 68030 assembly to read and change: a lit ball with a soft shadow at 60 frames a second in 32,768 colours, five of them at once, a tune in 16 bits, and a 24-bit picture the processor ray-traces as you watch the rest. The left mouse button ends it and starts the Amiga again. Once that picture has come, the right one goes from it to the large ball, the small ones and back, and moving the mouse up and down pulls its red, green and blue apart, each at its own speed until they settle again. It runs on a 68040 or 68060 too, says which it has, and has that picture ready much sooner. A bar round its lower words fills as the processor paints the next ball, and again as it traces the last picture, the words turning over where it has reached them.
- **An AAA demo disk** (`AAA-Demo-Disk.adf`, with this release's downloads): one floppy with the boing ball, OS Bench and the AAA tests, 24 things to see and time, from HAM10 and 24-bit chunky screens to copper lists that blit by themselves and a Mandelbrot set on the DSP. Open it, press F9 and choose an AAA Amiga. It holds nothing but programs of ours, free under CC0.
- **DOOM for the AAA Amigas** is a project of its own, as its source is under the GPL: [AAADoom](https://github.com/jolyonralph/aaadoom), id Software's DOOM on a 320×240 chunky screen, with its sound on Mary's eight channels. Bring your own WAD.
- **Kickstart 3.3 for it** (its panel, **Kickstart 3.3**, on unless you turn it off): your own Kickstart 3.1 (its file is never changed) with an extension ROM of ours beside it that gives the Amiga's system the AAA chips. It says so: the Shell, the insert-disk screen and Version show Kickstart 3.3, 43.1. Workbench and any program that asks for a screen can have 640×480, 800×560 or 320×240 in 256 or 32,768 colours, or 1024×768 in 256, chosen in Commodore's own ScreenMode preferences (its colours slider goes to 32,768 for those modes); menus, windows, text and drawing are done in chunky pixels by the new blitter; and the older AA screens (256 colours, HAM8, super-high resolution, DblPAL, Multiscan) work too, so software written for an AGA Amiga through the system should run as it is. Screens pull down by their title bars to show the ones behind, each keeping its own colours (640×480, 800×560 and 1024×768 go together, in 256 and 32,768 colours alike; not with 320×240 or the older screens), and one larger than the monitor scrolls as the pointer reaches its edge; a smaller one has black around it. graphics.library gains calls to read, write and fill in 15- and 24-bit colour and to get at a screen's pixels.
- **OS Bench** (the Amiga panel's **Benchmark** button; File, New as, Amiga, **Amiga OS benchmark (68000)** for its source): a small Amiga program that times pixels, lines, fills, patterns, ellipses, text, scrolling, copying, windows and memory on any screen the Amiga has, planar or chunky, and shows the last two runs side by side with how many times faster the newer is. It can be run from the Shell too, and saves its results as text.
- **Workbench in ROM**, for the AAA Amiga with Kickstart 3.3: on by default. With no floppy to start from, it comes up with its Workbench in a few seconds, ready to open the files on any disk you insert; a floppy that starts by itself still does. Your own Workbench 3.1 disk is found among your Kickstarts, or chosen once with **Disk...** and kept from then on.
- **An assembler for the DSP3210**, the signal processor of the Amiga 5000 and 3000+, as part of the editor: open a `.dsp` file and it's coloured, checked as you type, and explained in the instruction reference. It knows what the chip is bad at telling you: an answer used before it's ready is underlined, with how much later would do, and orders of instructions the chip doesn't allow are errors. `INCDSP "rings.dsp"` in 68000 source assembles one into your program, with its labels to be had from the 68000's side. F9 in a `.dsp` runs the program that takes it in, and Tools, Disassemble turns DSP code back into source.
- **A debugger for the built-in Amigas**, from the A500's 68000 to AAA's 68060: F9 on 68000 source, and it stops at the breakpoints beside its lines, with their conditions and hit counts, wherever the system has loaded it. Step, step over, run to the cursor, or one instruction at a time into the ROM; the registers, memory, calls and instructions are beside the source, and can be changed. Watchpoints stop it when a program reads or writes a place, and say so when it was the blitter that wrote there. **A program that crashes is stopped on the line that did it**, before the Guru. **Beam, copper and blitter** shows what the chips are doing, with the copper's list at the instruction it's in, the kind of screen, and AAA's own registers by name. **The DSP3210** stops at a line of its `.dsp` too: its registers, its accumulators with what the multiplier is still given of them, and the answers on their way to memory. For a disk or a program without its source, **Debug** on the Amiga's bar stops whatever it's running, and it can be stopped at an address.
- **AAA's modes in Limonite Paint** (New picture, Amiga AAA): **HAM10**, where a pixel changes all eight bits of red, green or blue, so 16.7 million colours in ten planes, at 640×480, 800×560, 320×240 and a PAL television's 320×256; 24-bit and 16-bit chunky pictures, HAM8, 256 and 16 colours up to 1024×768, PackLut (two of 256 colours to each 4×4 block, which Paint keeps to as you draw), and sprites 32, 64 and 128 pixels wide. A HAM10 picture is saved as an IFF file of ten planes, and one of 16 bits keeps the colours you painted while it shows and saves the nearest AAA has.
- **AAA pictures and sprites for your own programs** (Limonite Paint, File, Export, Raw image data and Amiga sprites): AAA's pictures as its chips read them, as data or as source that assembles: planes one after another or interleaved, chunky pixels of 4 and 8 bits, 16-bit words, a 24-bit picture's red, green and blue each by itself, PackLut and PackHy blocks, and HAM8 and HAM10 with their planes in the chips' order. Its palettes are 24-bit longwords. Sprites are 32, 64 or 128 pixels wide in 4 or 16 colours, side by side for wider ones, with a table of them ready to give to the chips.
- **Songs for the AAA Amiga in LimTracker** (New as, Music, AAA Amiga, 8 tracks; or Convert, from any song): eight tracks on the AAA chips' eight channels, each track on the channel you choose, to the left, the right or both, with its own volume; samples of 8 or 16 bits, each at the rate you give it. Songs are saved as .a8m, which other trackers open as an .xm. **Export** (Disk op., AAA Amiga) makes the song for your own programs, with a **68030 replayer** in source and a program that plays it: the song is worked out beforehand and made into code, so a tick takes about a tenth of a PAL raster line on average on a 25 MHz 68030, and under one at worst in ten songs tried. It can start anywhere, fade, mark moments for a demo (E8x), and be played by the frame, by a timer, or by the copper.
- **OctaMED songs** (`.med`, `.mmd0` to `.mmd3`): MED's, OctaMED's and OctaMED SoundStudio's play in the preview, in LimAmp and as Audioscapes, and open in LimTracker or the piano roll. Four to 64 tracks, 8- and 16-bit samples, instruments sampled over several octaves, **synth and hybrid sounds** with their volume and waveform programs, the later versions' sections, sides and echo, and tempos other trackers can't have. LimTracker opens one as an .xm to edit, and Convert makes that into a song for the AAA Amiga; synth sounds are recorded as samples there, and long blocks are split.
- **TFMX songs** (`mdat.` and `smpl.` pairs, or one `.tfx` or `.tfmx` file): Chris Hülsbeck's music for Turrican, Turrican II, Apidya, X-Out and other Amiga games plays in the preview, in LimAmp and as Audioscapes, and saves as a sound file. Open the `mdat` file; its samples come from the `smpl` file beside it. A file's songs are listed to choose from, songs for **seven voices** play too, and packed files are unpacked. Checked tick by tick against the original Amiga routines in 176 songs: 169 are exact, the rest nearly so.
- **Instruments that are small programs**, for the AAA Amiga's songs in LimTracker (Instrument, **Program...**): a list of steps that runs as each note plays, to loop a part of a sample and move it along, fade, slide, wobble, echo, play chords from one note, or do something else when the key's let go of, so that a few hundred bytes of sample make a sound that lives. Start from a ready-made one and hear it as you change it. The 68030 replayer plays them the same.
- **TFMX songs on the AAA Amiga**, both ways: **Edit as an AAA Amiga song** opens one in LimTracker, its macros as instrument programs, to be changed like any other; **Export for the AAA Amiga...** makes it straight into the replayer's own data, for your programs.
- **The AAA Programming Manual** (Help, How To Code, or Retro, Amiga): how to program the AAA Amigas, in nineteen chapters with seventeen example programs. With the system: screens of 256 and 32,768 colours, writing pixels yourself, and one program that runs on an A1200 too. On the hardware: the kinds of picture, the new copper and blitter, sprites, eight channels of 16-bit sound, the genlock, the CD drive, the DSP, and what each thing costs in time. One chapter converts a game's scene from the A1200 step by step. There's an index of every register, and a list of what isn't certain about chips that were never sold. **Copy the AAA manual's examples to a folder** gives you the programs, and F9 runs them.
- **An AAA Amiga among your saved machines** (Retro, Machines, **New machine...**, an Amiga whose model is **Amiga AAA**): it has settings and a hard disk of its own, starts from that or from the Workbench in its ROM with nothing in its drive, and runs on the built-in Amiga. A hard disk with a partition table (RDB) will do now: its first partition is DH0:.
- **DISKS** (on the built-in Amiga's panel and the PC's): one button for the floppy drives and what's in them. The Amiga can have up to four, DF0: to DF3:, connected with **Add device** and taken away with **Disconnect**, each a 3.5" DSDD drive or a 3.5" HD one that takes 1.76 MB disks too (Kickstart 2 and later); the PC has A: and B:, of 5.25" or 3.5" and either density, or any. **Insert**, **Eject** and **Reinsert**, which puts a disk back as its file is now. Drives are remembered, and the disks in the others stay there when the Amiga restarts. A drive added while the machine runs isn't seen until it's reset, so a notice says so, with a button to do it.
- **Accelerators** for the built-in Amigas (the panel, or a saved machine's settings): a 68030 at 25, 33, 40 or 50 MHz, a **68040** at 25, 33 or 40 MHz, a **68060** at 50 or 66 MHz or a **68LC060** at 75 MHz, in any of them, from the A500 to the AAA Amiga, with fast memory of its own. **Unlimited** runs any of them as fast as your computer can and shows the speed it's reaching, while the chips, picture and sound keep to theirs. The 68030 has its MMU but no FPU yet. The 68040 has both, and its two 4K caches with copyback; as on a real one, put the **68040.library** from Workbench 3.1's Install disk in the Libs drawer of the disk you start from, and programs that want a maths coprocessor find a whole one. The 68060 runs two instructions at once where the real one could, and starts Workbench as it is. Its **68060.library**, which Commodore never made, is Limoniter's own and in a ROM on the card, so there's nothing to find or install: with Kickstart 2.04 or later the FPU, the caches with copyback and every instruction the chip left out are there from the start, and a disk with the 68040.library on it starts too. The 68LC060 has no FPU.
- **Full screen for every machine in a panel** (the **Full screen** button there, or F11 while it has the keyboard; Ctrl+F11 on the Archimedes and the machines run by a core, which have an F11 of their own): its picture alone, as large as fits, in a window of its own, while Limoniter stays where it was. With more than one monitor it shows how they stand and asks which, and **Remember this monitor** goes straight there from then on. Move the pointer to the top of the screen for the way back, the other monitors and the tick; the same key comes back too.
- **Steadier sound from every machine in a panel**: a little of it is kept in hand, so a picture that comes late, or a busy moment in Limoniter's window, isn't heard as a gap or a click. The built-in Amigas' sound no longer waits for the window to be drawn, and the AAA Amigas take much less of your computer's time to run: DSPlayer's MP3s played in jerks on the Amiga 5000 before.
- **Every built-in Amiga has a clock with a battery** (the A501's and A2000's), which gives your computer's date and time, so files are dated properly. Kickstart 2 and later read it as they start; Workbench 1.3's `SetClock Opt Load` finds it, and gets this century right. A program can set it without touching your computer's own clock.
- **A hard disk for the AAA Amiga** (its panel, **Hard disk: Choose...**): an AmigaDOS hard disk image (`.hdf`) is `DH0:`, read and written, with Kickstart 3.3. **Its changes are written to the image itself**, so keep a copy of one you value.
- **A CD-ROM drive for the AAA Amigas** (**DISKS**, the **CD0:** row): put in a disc's image (an ISO, a BIN with its CUE sheet, or a ZIP with either in it) or join your computer's own CD or DVD drive to it with **Use E:**, whatever its letter, and with Kickstart 3.3 the disc is `CD0:`, with its icon on the Workbench. Discs can be changed at any time, and long names (Rock Ridge's and Joliet's) are kept. It's read only, and as fast as a double-speed drive of the time: 300 KB a second, while the Amiga gets on with other things. (Choose **CD: as fast as possible** if you'd rather not wait.) A drive of your computer's stays joined the next time. Kickstart 3.3 **starts from a CD** as it does from a floppy: any disc with `S/Startup-Sequence`, or a boot block, that's in when the Amiga's turned on or reset. No special files are needed.
- **Music CDs on the AAA Amigas**: put one in `CD0:` (from your computer's own drive on Windows, or a CUE sheet with its BIN or WAV files) and Kickstart 3.3's **CD player** opens on a screen of its own and plays it, whether the Workbench is running or the Amiga's turned on with nothing else to start from. The blitter draws the music as it's heard: its wave as a ring and its pitches as rays of colour, streaming outwards. Space plays and pauses, the left and right arrows change track, up and down the volume, and Esc closes it, or use the buttons. Programs can play CDs too, by the calls Commodore's own `cd.device` had, and can read the sound as it plays, which the CD32 couldn't. A program can have the music as it plays, too: the drive's digital sound goes to Mary's disk input, in the CD mode the chip was designed with.
- **High-density floppies as standard on the AAA Amigas**: every drive they have takes 1.76 MB disks as well as ordinary ones. A program that sets Mary's own faster rate reads and writes them at full speed.
- **Floppies that can be written to, on the built-in Amigas**: disks made in Limoniter (**New** in **DISKS**, or File, New disk or tape image) are the Amiga's to write on, and what it writes is in the disk's file a second later. Every other disk is write-protected, and is never changed.
- **PC floppies in the built-in Amigas' drives**: images of 720K, and of 1.44 MB in a high-density drive. Workbench's own `PC0:` (Mount it from Storage/DOSDrivers) reads, writes and formats them.
- **F9 on an Amiga hard disk image** (`.hdf`): the built-in Amiga starts with it as its hard disk and nothing in its drive, as an A1200 or an AAA Amiga (the one you chose last, if it takes a hard disk). The Amiga writes to the image, so the first time F9 asks whether to run it or a copy, which is made beside it and opened. Your own hard disk setting stays as it is. A program you've chosen inside the image still runs by itself.
- **F9 on a CD image** (an ISO, or a CUE sheet or BIN with a CD's file system): starts an AAA Amiga with the disc in `CD0:`.
- **F9 on a PC hard disk image** (`.img` and the like, a plain image with a partition table): the built-in PC starts from it, with nothing in its drives, on the model you chose last. It asks the first time in the same way. The image needs DOS on a partition marked active, and at most 32 heads, as disks for old PCs have. The PC now writes only what changed to a hard disk's image, not all of it each time.
- **Macintosh machines with hard disks** (Retro, Machines, **New machine...**, kind **Macintosh**): a Macintosh of any built-in model with its own name, memory, settings and up to two hard disks, kept like the saved PCs and Amigas, and started in a tab of its own on the built-in Macintosh. A new hard disk (20, 40 or 80 MB) comes already formatted, so it's on the desktop as soon as you start from your own System disk; drag a System Folder to it or install on it, and the Mac starts from it after that. Or use one you have: a whole hard disk's image, or a volume by itself as Mini vMac has them, is copied into the machine's folder. F9 on a Mac floppy asks which of them to run it on. It needs your own ROM, as the built-in Macintosh does.
- **Colour Macintoshes built in, on our own 68020 and 68030** (Retro, Apple, Macintosh, under **Model**, or a saved machine of that model), each on your own ROM for it: the **LC** (a 68020 at 16 MHz), the **LC II** and the **Color Classic** (a 68030 at 16 MHz), the **LC III** (a 68030 at 25 MHz, with up to 36 MB), and the **Classic II**, a 68030 with the black and white screen of the compact Macs. The others have up to 10 MB, and all have sound, hard disks, keyboard and mouse as the other Macs have. The LC, LC II and LC III take a 13-inch screen with 256 colours or a 12-inch one with thousands (**Screen** on the panel). System 7.5 starts on all five to its desktop. The ones with a 68030 have its memory management unit, so virtual memory works.
- **The Macintosh SE/30** built in (Retro, Apple, Macintosh, under **Model**): the fastest of the compact black and white Macs, a 68030 at 16 MHz with a 68882 maths coprocessor, up to 8 MB, its own sound chip, hard disks and 1.4 MB floppies, on your own ROM for it. System 6 and 7 start on it, from a floppy or a hard disk.
- **The Macintosh IIci** built in, the first of the desktop Macs here: a 68030 at 25 MHz with a 68882 and up to 32 MB, on your own ROM for it. It has a 13-inch screen with up to 256 colours, or a 640 x 870 portrait one with 16 greys (**Screen** on the panel), and hard disks and 1.4 MB floppies. System 6.0.8 and 7 start on it.
- **1.4 MB floppies in the built-in Macintosh**, on the SE/30, IIci, LC, LC II, LC III, Classic II and Color Classic: a SuperDrive reads, writes and formats 1.4 MB disks, 800K and 400K ones and a PC's 720K ones. **Disks** can give it a blank 1.4 MB one. F9 on a 1.4 MB Mac disk runs it on one of these if you've chosen its ROM, and in Mini vMac if not.
- **AppleTalk on the built-in Macintosh** finds its line free when nothing's connected. System 7.5 with AppleTalk switched on stopped partway through starting, waiting for ever to send; it now goes on to its desktop.
- **Hard disks you already have, on a saved machine** (Retro, Machines, **New machine...** or **Add a hard disk...**, **One I have**): an Amiga `.hdf` or a plain PC image is copied into the machine's own folder, and yours isn't changed. The built-in PCs take a disk's shape from its own partition table, so ones made by other emulators or read from real drives work.
- **A genlock with a video of yours** (the Amiga panel, **Genlock: Video...**): an MP4 or another video plays behind the Amiga's picture and shows through its background, as a genlock did with a video recorder, on every model. It loops unless you turn that off, and is heard or not as you like. The border, a bitplane or single colours can be the key, as the ECS and AAA chips allow. It uses your own FFmpeg.

**Assembler**
- **RS, RSRESET and RSSET** (68000) give offsets, as in Devpac, rather than leaving room in the program.
- **68000 sums in Devpac's order**: shifts first, then `&`, `^` and `|`, then `*` and `/`, then `+` and `-`, so `40<<16+258` is what an Amiga or ST listing means by it. Put brackets where a listing of yours relied on the old order.

## 0.26.0

Released 26 December 2026.

Limoniter 0.26.0 writes code with you and builds in the PC. Suggestions from an AI model of your choosing, on your own computer if you like, appear as grey text as you type; language servers' hints and colours are drawn in their places, the scope you're in stays at the top, and Tree-sitter reads a dozen languages as they're typed. The IBM PC, PC XT, Compaq Portable, PCjr, Tandy 1000 and Amstrad PC1512 and PC1640 are built in and need no ROMs, and a PC or an Amiga can be saved with hard disks of its own. The Synthesizer gains an analogue side, LimAmp sends a DJ's headphones and speakers their own sound, and Excel and Word files up to 2003 open.

**Writing code**
- **AI completion** (Settings, AI completion; Code, Assistant): grey text shown after the cursor as you type, from a model on your own computer (Ollama, LM Studio or llama.cpp's server, found by itself when running, with the command to fetch a small code model shown to copy), your own Anthropic API key (Claude Haiku) or any OpenAI-compatible server. **Tab** takes it, **Ctrl+Right** a word, **Esc** drops it, and typing what it says keeps the rest showing; a suggestion of several lines pushes the lines below down while it shows. After an edit, a mark in the margin and a hint after the line show where the same change probably belongs next: **Tab** goes there, **Tab** again makes it. Off until you switch it on, it says where your code goes, and it's never used on files Git ignores, `.env` and key files, read-only files or files of 64 MB and more. A key is kept in the system's keychain; the status bar shows its state and, for the paid sources, the tokens used today.
- **Inlay hints in their places** (View, Show, **Inlay hints**): a language server's hints (a variable's type, a parameter's name) are drawn inside the line, where they belong, in small faint patches, without changing the text: the cursor, selection and clicks skip over them. Hover for the server's note; Ctrl+click one that names a type to go to it. With them off, holding Ctrl+Alt shows them. Asked for only the lines on screen and a screenful either side, again after edits and when the server says its hints have changed.
- **Semantic colours** (View, Show, **Semantic colours**): a language server's idea of what each name is (a type, function, parameter, macro, property or constant) colours it from the syntax scheme, over the grammar's colours; read-only and static names are italic and deprecated ones struck through. The lines you edit lose them until the server has answered again, rather than being coloured wrongly. Whole files up to 3000 lines, then the lines on screen.
- **Themes name their semantic colours**: a VS Code theme's `semanticTokenColors` (`"variable.readonly": "#..."`, `"function": { "foreground": ..., "italic": true }`, `"*.deprecated": { "strikethrough": true }`, with `type` covering classes and structs and `function` methods, the most exact rule winning) now colours a language server's names, whether the theme is a .vsix extension's or a theme file it includes; its `semanticHighlighting: false` leaves them to the usual colours. A theme that says nothing for a name gets the syntax scheme's colour for the scope VS Code's fallback map names (a read-only variable `variable.other.constant`, an enum member `variable.other.enummember`, a built-in function `support.function`), as before. Semantic tokens for a screenful now arrive at once while the whole file's (or what changed since) is still being worked out, and are one set with it: a full answer or an edit's delta replaces them, rather than the two being kept apart.
- **Sticky headers** (View, Show, Sticky scroll): the scopes the top of the text is inside (the function, the class, the `impl`, a short `if` or `for`) stay pinned along the top, up to five (Settings, **Sticky lines**), in their syntax colours; click one to go there. From the language server's symbols where it has them, else from how the lines are indented.
- **A better document map** (Settings, **Document map width**): the file drawn small in its syntax colours from a picture made only when the text changes, with the visible part shaded (click or drag to scroll), and marks for the selection, copies of the word, problems and Git changes. Files of 64 MB and more keep the plain map.
- **Document map colourings** (right-click the map; Settings, **Document map colours**): **Syntax colours** as before, **Plain** (the shapes of the text in one dim colour) or **Newest**, which tints each line from cool to warm by how recently it changed: lines edited since the file was opened (kept as lines move, with undo counted as a fresh change), and older ones from the date of the Git commit that last changed them, found in the background when Newest is first shown and after each save. Hover the map in Newest for "Line 120: changed 3 min ago" or the commit's date, hash and author. Colour tags show over the map in every colouring. Files of 64 MB and more keep the plain map.
- **Tree-sitter**: Rust, C, C++, Python, JavaScript, TypeScript and TSX, Go, Java, Bash, PHP and JSON are now read by Tree-sitter, which builds an exact syntax tree as you type (updated after each change, on another thread when a file is big, so typing never waits). Their colours come from it, mapped to the colour scheme's own scopes; folds follow functions, blocks and other parts of the tree rather than indentation; **Expand selection** and **Shrink selection** (Shift+Alt+Right and Left, Edit, Select) grow the selection to the word, then the expression, the statement, the block and the function around it, and back; and the outline, breadcrumbs and sticky scroll list functions and classes from it. Tree-sitter's C runtime and each language's scanner are ported to safe Rust and its grammars' tables are built in, so nothing outside Limoniter is needed. **Tree-sitter colouring, folding and selection** (Settings, Appearance) switches back to the grammars. Not used for files of 64 MB or more.
- **Languages inside languages, and HTML and CSS by Tree-sitter**: `.html`, `.htm` and `.css` files are now read by Tree-sitter too, and a language inside another is parsed with its own grammar: the HTML around a PHP file's `<?php ?>` blocks is coloured as HTML (it was left plain), and an HTML page's `<script>` as JavaScript and `<style>` as CSS, in PHP files too. Each part is reparsed on its own after an edit. Trees take about a third less memory, and an edit in a 10,000-line file reparses in 3 to 4 ms. Where a VS Code theme has semantic colours, Tree-sitter's colours follow them (a theme's `function` colour for every function), falling back to the colour scheme's scopes as before.
- **Ghost text and inlay hints everywhere in the text view**: AI completion's grey text now wraps with word wrap on, pushing the lines below down, and does the same in filtered and folded views, where it used to cover the rows below. It is offered with the cursor in the middle of a line too, when only closing brackets and quotes follow it (as in VS Code), or whatever follows if **Suggest in the middle of a line, whatever follows** is ticked in Settings, AI completion: a one-line suggestion sits between the cursor and the rest of the line, which moves along, and a longer one has the rest of the line after its last grey line. Tab, Ctrl+Right and Esc work as before. Inlay hints are now drawn in word-wrapped text too, their room counting towards where the rows break, and the view scrolls by cells, so wide hints cannot hide the cursor at the right edge. Still off for files of 64 MB and more.
- **Send to Slack**: Tools, **Send to Slack...** posts a message, the selected text (as code or as it is) and the file's name to a channel you've added, and shows what goes before it goes. It can also say in a channel when a command run from Limoniter or an AI agent finishes, if it took a while; that's off until you turn it on, and holds nothing they printed. Settings, Slack says how to add a channel. Limoniter only posts: it never reads anything from Slack.
- **Preview is easier to find**: it's in the View menu itself again, above Word wrap, as well as in Show as.
- **Rename… in a tab's right-click menu** renames its file on disk, the tab following, as File, Rename does.
- **Tabs that aren't files** (Auto DJ, catalogue entries, comparisons, games) share an icon of their own.

**PCs built in, and machines that keep their disks**
- **The IBM PC built in** (F9 on a PC floppy image or a `.COM` program; Run on, **Built-in PC**): an IBM PC 5150 (CGA or monochrome, 64K to 640K), PC XT 5160 with its hard disk, Compaq Portable (its sharp green text) or Amstrad PC1512 (its 640×200 sixteen-colour mode, mouse, joystick and battery clock), with our own 8088 or 8086 and the board's chips clocked together. It starts with Limoniter's own BIOS, written for it in x86 assembly and assembled when it's first used (the screen, floppy and XT hard disk, keyboard, clock, the option ROMs of cards), so DOS boots with no ROMs at all; your own IBM, Compaq or Amstrad ROMs, from files, folders or ZIPs (**ROMs...** on the panel), are known by their own checksums and used instead, IBM's cassette BASIC with them so BASICA runs. A `.COM` goes on a copy of your DOS floppy (**DOS disk...**) with an AUTOEXEC.BAT that runs it, or without one on a floppy Limoniter's own small loader starts. A saved machine's hard disks are on the XT's controller. The display can be CGA, MDA, Hercules or a VGA card in a slot (with its own BIOS), and AdLib, Sound Blaster and MPU-401 cards can be put in (a Sound Blaster is set in AUTOEXEC.BAT). The panel has two drives, Ctrl+Alt+Del, Save and Load state, and a debugger: registers, the program disassembled, Step and Step over, breakpoints, memory and a log of the I/O ports.
- **Three more PCs built in**: the **Amstrad PC1640** (640K and its Paradise EGA, which turns into a CGA, MDA or Hercules when a program writes to one), the **IBM PCjr** and the **Tandy 1000** (their 160x200 and 320x200 modes in 16 colours, 640x200 in four, and their three-voice sound chip), on Limoniter's own BIOS. Chosen on the PC's panel or for a saved machine. **Hold the mouse** gives an Amstrad its own mouse, until F12.
- **Our own 8088 and 8086**, the processors of the built-in PCs (the IBM PC and XT, the Amstrad PC1512 and PC1640), run a clock at a time as the real chips are: the prefetch queue, every bus cycle and the microcode's own timing, so programs that count cycles see what a real PC does. All the opcodes, undocumented ones too, and the flags as the chips leave them. Checked against the SingleStepTests: the 8088 matches the real chip's results in all three million tests, and its bus clock by clock in all but 307. Ported from MartyPC (MIT licence).
- **EGA and VGA for the PC of our own**: IBM's EGA and VGA built in (every write mode, Mode X, the split screen, smooth scrolling, the VGA's 256 colours), with a video BIOS of Limoniter's own in the card's ROM, so no IBM ROM is needed; the Amstrad PC1640's Paradise EGA, which turns itself into a CGA, MDA or Hercules card for programs that want one; and the PCjr's and Tandy 1000's 16-colour modes.
- **The PC's sound cards**, for the PC of Limoniter's own: the **AdLib**, the **Sound Blaster** 1.5, 2.0, Pro and Pro 2 (digitised sound by DMA with its ADPCM and high-speed modes, the Pro's mixer and stereo, FM by two OPL2s or an OPL3), an **MPU-401** whose General MIDI music plays through the SoundFont chosen for MIDI files, or Limoniter's own instruments, and the **PCjr's and Tandy 1000's** three-voice sound. Programs find them as they find the real cards, by their timers, the DSP's reset and version and the BLASTER setting. The FM chips are Aaron Giles's ymfm (BSD licence) ported to safe Rust, giving the same samples to the bit; everything is heard at your computer's own rate, band-limited, mixed with the speaker.
- **Composite colour on the built-in PCs**: the CGA can be plugged into a composite television, from the PC's panel, for the colours many games and demos were drawn for.
- **The Amstrad PC1512's own BIOS calls** (INT 15h, 0 to 6: its mouse, the memory its batteries keep, its colour planes and version), which its own software may use.
- **A mouse driver for the Amstrad PCs' own mouse**, on the GEM test's floppy.
- **Tests for the built-in PCs**: Retro, Machines, **Tests for the built-in PCs...** downloads a program, puts it on a PC of its own with FreeDOS and starts it: the demos **8088 MPH** and **Area 5150**, the benchmark **TOPBENCH**, the **GEM Desktop** on the PC1512, **Commander Keen 1** and the demo of **Commander Keen 4** on the PC1640. Each says whose it is, and is checked against what it should be. The machine is kept for the next time.
- **Saved machines and hard disks** (Retro, Machines): a PC or an Amiga with its own settings and disks, kept in a folder of its own (`machines/NAME` beside the settings, with a small text description you can read), so it can be copied or backed up whole. **New machine** picks the kind, the Amiga's model and a hard disk by size; **Open** shows a disk as any image, to copy files in and out while the machine is off; **Copy** makes another machine with the same disks and remembers it, **Put back as last copied** returns the machine to how it was then, and **Rename** and **Delete** (asked first) do what they say. **F9** on a PC or Amiga program, once machines are saved, asks for a fresh system (no hard disk, keeps nothing, as before) or one of them, the one last used first, with **Always use this** for the folder. The program goes in on a floppy made for the run, never on the hard disk, and a lock stops a second window starting a machine that is running. PC disks are raw images, blank for FDISK and FORMAT or ready formatted (FAT12 for DOS 2.0 and later up to 16 MB, FAT16 up to 32 MB for DOS 3.0, up to 504 MB for DOS 3.31), and the box says which DOS can use what you choose; Amiga disks are `.hdf` files, plain or with a partition table (RDB) and one partition for the Amiga to format. A **Drive A** button on the running machine swaps its floppy for any image that is open or in a folder. Disks are made as sparse files, so a 504 MB disk takes only what is on it. Used with DOSBox Pure for the PC and PUAE for the Amiga; the PC of Limoniter's own will use the same machines and disks.
- **A saved machine's settings can be changed**: Retro, Machines, **Settings...** for a PC's model, memory, display and sound cards or an Amiga's model, also chosen when it's made. What's on its disks stays as it is.
- **An Amiga hard disk can come already formatted**: a saved Amiga's new disk, up to 512 MB, has its partition formatted with the Fast File System and named, so Workbench can be installed on it at once.
- **A Machines panel** (Window, Machines; View's panels; Retro, Machines): every machine Limoniter can run in one list, docked at a side or floating, with those **running now** first (how long, Stop, Show here), then the **saved machines** (Start, Settings, and the folder files are copied into) and the **built-in** ones (Start a fresh one at its BASIC, or as it starts with nothing; Settings). **Drag a file onto a machine** from the Explorer, a tab, a disk image's list of files or the desktop: a program it runs is run there, as Run on does; a disk image goes in the empty drive of a running machine (asking which when several are empty or none is) or starts a stopped one with it; any other file is copied onto a saved machine's hard disk, into `DOWNLOADS` by default (a PC's FAT disk, or an Amiga's .hdf with or without a partition table; refused while that machine is running with it, saying to stop it first). Several of these at once are offered as a choice; the machine lights while a file is over it, with words saying what letting go will do, or why it can't take it. **One machine runs inside the panel**, its screen and controls as its panel beside a file has them, so it can sit docked anywhere. Files of 64 MB and more aren't taken.
- **Programs on several disks run as a set**: F9 (or Run) on any disk of a set (`Name (Disk 1 of 3).adf`, `Name-2.adf`, `Name_B.adf` and the like, an `.m3u` list, or a ZIP holding several disks) starts the whole set from its first disk, for the Amiga, C64, Atari ST, Spectrum and PC cores. On an Amiga the first four disks go in DF0 to DF3 at once, as PUAE's multi-drive option does, and the machine has at least 1 MB of memory (0.5 MB of slow memory is added to a 0.5 MB model), so a program that reads any drive or uses the extra memory finds it. The panel has a control for each drive, named as the machine names it (**DF0:** to **DF3:** on an Amiga, **Drive 8** on a C64, **A:** on an ST), showing the disk in it or "empty" and opening a list of the set's disks (one already in another drive says so, and picking it swaps the two), **Empty** and **Choose a file…**. DF0 changes while the machine runs, through libretro's disk control interface in the helper (limoniter-retro 0.1.4); another drive, or DF0 with an older helper, starts the machine again with the new layout, and its hover says so before you click. Drive A on a saved machine adds the floppy and the rest of its set to the machine's list. The disks used are copies in the run's own folder, so the originals are never written.
- **Run on lists every machine that takes the file in front**, the built-in ones first (the PC, the Mac, the Acorns), and **Where F9 runs these…** at its foot changes where F9 runs that machine's programs, without a trip to Settings.
- **Run on Built-in PC** on DOSBox Pure's panel (and the same for any machine Limoniter has built in) switches the running program over, and F9 runs there from then on.
- **F9 on a PC disk with DOS's own IBMBIO.COM or IO.SYS chosen** starts the disk rather than running that file alone.
- **`:` types in DOSBox Pure** and the other cores: keys typed with Shift (`:`, `?`, `+`, `|`, `!`) go as the key they're on.

**Old disks and files**
- **Replace a damaged Amiga file from other disks** (an Amiga disk with a damaged file, Repair a copy…, **Find a replacement…**): looks through a folder of disk images (ADF, ADZ, ZIPs; the folder is remembered) for files of the same path and ranks them: same size as the file's header says, every intact data block byte for byte equal (decisive), the `$VER:` version against the Workbench the disk's other libraries and commands carry, and the date stamp. Each candidate says why it fits or doesn't, and the same file on several disks is one entry. **Repair with this file** saves a repaired copy (never the original) with only the bad blocks written again from the match, or the whole file with a warning when the intact blocks differ; checksums and the bitmap are put right, and the report says what changed. OFS and FFS, any file (libs, devs, c, fonts).
- **Notes kept with a disk image** (Greaseweazle's **Serial number** and notes boxes; File properties' **Notes**): a serial number, where a disk came from, what's wrong with it, kept in a small text file beside the image (`Game.adf.notes`, as `.missing` sits beside it), for any disk, tape, flux or cartridge image or any file at all. Greaseweazle saves what's in its boxes beside each image it reads, and leaves it there for the next disk of a batch until **Clear**. **Name this disk**, Rename, the Explorer's rename and drag, and **Curate** take the notes (and the `.missing` list) along; moving a file to the Recycle Bin says they go too. File properties shows the notes of any saved file, editable in place (empty deletes them); the disk browser marks an image that has notes. The Explorer's filter and Go to file also find a file by words in its notes (three letters or more), after the names.
- **HP 150 disks with a damaged first sector**: when only the sector that says how the disk is laid out is lost and everything else agrees, the disk opens as if it were good, and **Repair a copy...** saves one with the sector made again. The image itself isn't changed.
- **Quieter HP 150 reads**: with the HP 150 kind of disk chosen, Greaseweazle's message about each track's extra sector 17, which every such disk has, is no longer shown.
- **Greaseweazle's kinds of disk** now list **Amiga HD (1.76 MB)** and **Macintosh HD (1.4 MB)**; Identify names a Mac's 1.4 MB disk as the Mac kind, so it's saved and curated as a Mac's rather than a PC's.
- **Greaseweazle**: a read that doesn't identify the disk first clears what an earlier Identify said, so the window no longer describes the last disk looked at.
- **Older Excel and Word files**: Excel 5, 95 and 97 to 2003 workbooks (`.xls`) open in the data viewer, a tab for each sheet, with their dates, and formulas' last worked-out values; Word 6, 95 and 97 to 2003 documents (`.doc`) open as pages, as the older word processors' do, with headings, bold, italic, underlining, tables, footnotes and headers, fast-saved ones put back in order. From your own disk or from inside a disk image or an archive. Files with a password say so; fonts, pictures and the formulas themselves aren't carried over.
- **Worksheets inside disk images and archives open as tables**: a Lotus 1-2-3 `.wks` or `.wk1`, or an Excel `.xlsx`, opened from a disk image (an HP 150 disk, say) goes to the data viewer, as one on your own disk does, rather than showing as hex.
- **The oldest zip files open**: files PKZIP 1 shrunk are unpacked, as imploded ones already were.
- **Programs described in File properties**: Details now tell what an executable is, by its contents rather than its ending. **Amiga hunk files**: executable, library (with its name, version and number of functions), device, resource, object file or object library, each hunk's kind, memory (chip/fast), size and relocations, total memory needed, symbols and debug information, overlays, the `$VER:` string, the libraries and devices it names, what Kickstart it needs, and what an Amiga cruncher made of it and what it unpacks to. **DOS .COM**: whether it fits, what it starts with (a jump over data), a packer (PKLITE, DIET, UPX), a copyright line, and an .EXE renamed to .COM. **MZ .EXE**: every header field, the load image and any overlay data after it, packers (PKLITE with its version, LZEXE, DIET, EXEPACK, UPX), DOS extenders (DOS/4GW, PMODE/W, DJGPP, Phar Lap and others) and Borland, Turbo, Microsoft and Watcom runtimes. **Windows 3.x NE**: target system, expected Windows version, module name and description, segments and imported modules. **Windows PE**: 32 or 64 bit, machine, subsystem, compile time, linker version, entry point, sections with their sizes and rights, imported and exported libraries, .NET runtime, signature, symbols file, data after the sections, and the version resource (company, product, description, versions, copyright, original name). **LE/LX** (DOS extenders, OS/2, VxDs): CPU, system and objects. The same Details show for a program chosen inside a disk image or archive (Info in the browser). Only headers and tables are read, never the whole of a large file, and nothing is done for files of 64 MB and more.
- **Edit as text** (Edit, Edit as text...; the hex view's right-click menu): a stretch of bytes in a binary file, such as an old demo's scroll text, edited as a text tab of its own, with the rest of the file out of reach. With a selection it takes those bytes; with none, the text under the cursor, found (also by **Select text block**, which says how it ended) by growing both ways over bytes that read as text in the file's character set up to a zero or $FF byte, or a last character with its top bit set. A box lets you change the start and length first. The letters are read in the hex view's character set, or in a guessed own font order (a constant offset: A = 0, A = 1, space = 0, ASCII minus 32) that is offered first when it makes the text far more readable; the tab's bar names the encoding and changes it live. The tab keeps the block's own rules, learned from it: the length never changes and the bar counts what's left, like (24 characters left); typing or pasting past the end is refused with a note; shorter text is filled out with spaces or zeros (your choice) before the end marker, which stays; a block with no line breaks lets Enter lay the text out in lines to read, but they are not counted or written; one with line breaks (CR, LF, CR LF, $9B) counts them and writes them in its own kind; a block of capitals only turns lower case typed into capitals; characters the encoding can't write are refused; control bytes show as tokens such as {$1F} that can be moved but not mistyped. Save (Ctrl+S) writes the bytes into the binary's tab as one Undo, not to disk; if the bytes changed meanwhile it says so and refuses; closing the tab with unsent changes asks. A ROM's header checksum or an Amiga boot block's checksum that the write leaves wrong is said, with a button to put it right. Off for files of 64 MB and more.

**Music, sound and pictures**
- **An analogue synthesizer** (Tools, Music and sound, Synthesizer): beside the FM one, with **FM** and **Analogue** at the top of the tab to change between them, each keeping the sound it had. It has three oscillators (triangle, shark fin, saw, pulse and sine), noise, and a 24 dB ladder filter that can be made to whistle by itself and be played, for the fat basses, leads and warm pads that FM is weak at. **One note at a time** plays as a synthesizer with one voice does, sliding between keys, and works with FM too. A **phaser**, for FM too, gives swirling strings, and **hard sync** a tearing lead: try **Phased strings** and **Laser harp**. There are 13 sounds to begin with, and **Surprise me** makes more. It has the same pads, recording, effects, knobs and files, and its sounds can be used in the piano roll and made into samples for the trackers.
- **DJ routing for LimAmp** (Settings, Sound, **DJ routing**; LimAmp's menu, **DJ routing**): LimAmp's sound can now go to several outputs at once through buses of its own: **Master** for the audience, **Headphones (cue)** for you, **Booth**, **Record** (Master taken before any monitoring), and a feed for each deck before its fader, with Preview and Sampler named for later. Each output is put on a device and a pair of its channels (or one channel, for a splitter cable) in a matrix with a live meter, its status and latency, a test tone (asked first on a live Master) and a fallback for when its device is lost (none unless you set one). Presets: **Standard playback** (as LimAmp always played), **Laptop DJ** (two devices), **Professional DJ** (two pairs of one interface), **Split mono** (Master on the left, your cue on the right) and **External mixer** (Deck A and B on pairs of their own). Each Auto DJ deck has a lit **CUE** button, and LimAmp's player can be cued from its menu: several at once, heard before their faders, with the headphones' own volume, a Cue/Master blend and split cue. Private sound is never put on a channel that carries Master, Booth, Record or a deck feed: such a routing is refused, and the rule holds when a device is lost or a preset changed. A second device's clock is followed so it never runs dry or over; a lost device is named and the rest play on; underruns are counted and said; the devices are listed with their rates, channels, formats and buffers, and what the driver opens. While a DJ routing plays, Windows isn't let fall asleep. WASAPI exclusive, ASIO, the full DJ mixer and MIDI controllers are to come.
- **Keep an Auto DJ track in a third of the mix** (right-click a track in LimAmp's playlist, the Auto DJ tab or the Suggest an order box: **Keep in the first third**, **middle third**, **last third**, and **Anywhere in the mix** to let it go): the track moves into the middle of that third now (the ones between shifting along, and it can be undone), and Suggest an order keeps it inside that third, with the group it is in. It is refused, with a word, for the start or end of the mix, a kept place, a group, tracks already played, or a third that is full. The choice belongs to that playlist alone, since a track that opens one set may close another; the menu ticks the third, and the track shows its third beside its other marks. Playlists of fewer than three tracks have no thirds.
- **The 1990s visualiser fills its space**: no grey panel round it, and as many bars and rows as fit, each showing its own part of the sound.
- **Pictures can be turned in the preview**: buttons above the picture turn it a quarter clockwise or anticlockwise, moving GIFs too. The file isn't changed; **Save as PNG** saves it the way up it's shown.

**Put right**
- **Repaired**: the built-in PC could stop, and Limoniter with it, when a program read its hard disk. The 8086 assembler could put labels a byte or two wrong when a jump was exactly at the edge of its reach; now they always settle, and it says so if they can't.
- **Open with shows Limoniter's icon**: its entry now carries the icon itself, and a registration left pointing at a program that's gone (a renamed folder, a moved build) is pointed at this copy when it starts.

## 0.25.1

Released 22 December 2026.

Limoniter 0.25.1 repairs a copy of a damaged Amiga disk, names known boot-block viruses, calibrates the mouse for F9's machines and reads Word for Windows 1 and 2 documents. It fixes the Amiga's buttons and function keys in Limoniter's window and the docking of tool windows, opens Mega Drive cartridges named `.md`, and lets Greaseweazle sort the disks it reads into a curated archive.

- **Mega Drive cartridges named `.md`**: a file ending in `.md` whose bytes are a Mega Drive cartridge opens in hex, as a `.gen` does, not as Markdown, with a preview of its header: the console, copyright and date, domestic and overseas titles, product code, the checksum stored and worked out (and whether they match), the I/O devices, ROM, RAM and save RAM ranges, regions and size. F9 runs it on the Mega Drive core. A Markdown file that merely says SEGA stays Markdown. (Interleaved `.smd` files aren't read yet.)
- **Greaseweazle can curate the disks it reads**: tick **Curate** by the folder it saves in, and each file goes to `folder\machine\type`, such as `amiga\flux` for a flux image, `amiga\adf` for an ADF, `atari-st\st` or `c64\d64`, with the folders made as needed and raw flux of a disk it can't place in `unknown\flux`. Notes beside an image go with it, and the panel shows where the next read will go. Off unless you turn it on.
- **A curated archive folder** (Settings, Opening): one folder where ROMs, disk images and tape images are kept sorted as `machine\type\name`. Greaseweazle's **Curate** option writes into it (with none set, into the folder it saves in). And a ROM, disk or tape image opened from Downloads, the Desktop, a temporary folder, a CD-ROM or a USB key gets a bar offering to **Move** it into the archive (the tab follows) or **Copy** it, with its `.missing` notes and the like; a disk that can't be written to offers only Copy, and nothing is ever written over. **Don't ask for this file** is remembered.
- **Word for Windows 1 and 2 documents** (old documents reader): `.DOC` files that start with the bytes DB A5 open as pages, with paragraphs, bold and italic, centred paragraphs, headings, footnotes, header text and tables as real tables. Fast-saved files are followed piece by piece, so their text comes out whole and in order; fields show their results. Pictures are marked and noted, and underlining, fonts and sizes aren't carried over (the notes say so). Word 6, 95 and 97 to 2003 files are not read yet.
- **Repair a copy of a damaged Amiga disk** (Repair a copy... in the disk browser of a damaged ADF, and in the Greaseweazle window after a read): makes `NAME (repaired).adf` beside the image, and `NAME (repaired).txt` listing the files to put back from another copy, and never changes the original. Every file that uses a sector that couldn't be read (or a block the disk itself shows is wrong: a header or folder with a bad checksum, an Old File System data block out of order) is taken off, folders keep their other files, entries lost behind a damaged part of a folder are put back, a lost folder is made again as `Recovered-<block>` with its files, a lost root or boot block is made again, and the bitmap is rebuilt from what's left. Every bad block and every block of a removed file becomes a clean zeroed one, and files can then be added to the copy in the disk browser. A damaged boot block gets a standard bootable AmigaDOS one (tick **Install a standard bootable boot block**, ticked for you when the boot block is damaged and offered unticked when it reads but isn't the standard one, as old disks often carried boot-block viruses). If the root and bitmap are both lost, what a search of the disk finds goes in a folder called `Recovered` and the report says it may be old deleted files. For DD and HD disks, OFS and FFS; other file systems later.
- **Calibrate the mouse for an emulated machine** (F9's Amiga and the other machines with a mouse, in Limoniter's window): the machine's pointer now stays under the PC's. **Calibrate mouse** (on the machine bar and under Options, Mouse) pins the pointer in the corner, moves it a count a frame at two distances, finds its picture by comparing the pictures and works out how many screen pixels a count moves it across and down, saying so if the pointer speeds up (turn off Accelerate in Workbench's Input preferences); if it can't be found it asks you to click the pointer's tip. The scales are kept for each core and picture size. Moves too small for a count are carried to the next frame instead of lost, across and down are scaled separately, and when the PC's pointer comes over the screen the machine's is walked in small steps to be under it. **Line up** does that again if they drift apart, and a setting hides the PC's pointer over a calibrated screen.
- **Greaseweazle, docked narrow**: Kind of disk, Tracks and Save in are one width, which shrinks with the panel, and Choose... and Curate go under the folder when there's no room beside it.
- **LimAmp keeps a mix's first and last tracks in place** when the list is randomised, sorted or reversed.
- **Boot blocks recognised** (the disk browser, File properties and Identify for Amiga disks): a disk's boot block is told as the standard AmigaDOS one (1.x, 2.0 and later, Limoniter's own), empty, not bootable or unknown, and with a boot block brainfile chosen in Settings (**Boot block brainfile**, **Get it...** downloads Safe Hex International's from Aminet after an I understand box) a known boot block virus is named in the warning colour, with a note that Repair a copy can install a standard boot block. **Scan for boot-block viruses...** (Retro, Set up) looks through a folder and the folders in it, including the curated archive, for .adf, .adz and .dms disks on a background thread with Cancel, and lists the viruses first; click a disk to open it. Limoniter ships no list of its own: the brainfile is the person's to choose or download.
- **The Amiga in Limoniter's window**: Pause, Reset, Mute, Save state, Load state, Memory and Options work while it runs, instead of being greyed out, and every function key, F1, F3 and F9 among them, goes to the machine once its screen is clicked.
- **Tool windows dock**: Greaseweazle, the serial monitor, the EPROM programmer and reading a tape recording dock as a panel at the left or right when dragged against that side by their title bar.
- **Where F9 runs programs** is in Settings (Devices and emulators), with **Change** and **Forget** for each machine.
- **Boot block brainfile** is also under Retro, Set up: **Get it...**, **Choose file...** and **Use none**.

## 0.25.0

Released 21 December 2026.

Limoniter 0.25.0 makes music and runs more machines. There's a synthesizer, a piano roll that edits and records MIDI songs, and MIDI keyboards played straight into both and into the trackers. The compact Macintosh and the Acorn Archimedes are built in, with your own ROMs, along with the VZ200, the VZ300 and the Mattel Aquarius. GIFs and videos play, and can be cropped, trimmed and converted. The Greaseweazle window tells what an old floppy is and names it for you, and two more How To Code guides cover the Atari 2600 and the BBC Micro.

**Making music**
- **Synthesizer** (Tools, Music and sound): a tab for making and playing sounds with a six-operator FM synthesizer, from a MIDI keyboard, the computer's letters or the piano on the screen, over LimAmp or any other music if you like. **Simple** has six large knobs that work on any of its 14 sounds, and **Surprise me**; **Full** has the six operators as blocks to join by dragging. It reads DX7 sounds from `.syx` files, which come out close rather than the same. **Stop all sound** silences everything.
- **Piano roll** (**Edit in the piano roll** by a MIDI file's Play, or File, New, Music, MIDI song): every note drawn, and heard at once as you change it. Each track has its own instrument, level and pan: a General MIDI sound, a SoundFont's, the synthesizer's or one from the sample library.
- **Record what you play** (the red button, or Shift+Space): onto the chosen track, with pedals, bend and knobs, a count-in, a metronome, passes round a loop kept as takes, and the speakers' delay allowed for. **Keep what I just played** (Shift+Enter) saves what you played with nothing recording.
- **MIDI keyboards** (Settings, Sound): found as they're plugged in. **Assign controller**, then turn a knob to give it a control; pads play drums; and all of it is remembered for each keyboard. **Measure the delay** shows how long a key takes to be heard.
- **MIDI files play as they're written**, with every note at its exact time, on SoundFonts played whole. **Tracks** mutes any of them or lets you hear some alone.
- **SoundFonts inside a song**, if you choose: only the sounds it uses, or all of them, packed with nothing lost, so that a `.limsong` plays the same where nobody has them.
- **The trackers and MIDI**: play and write patterns from a MIDI keyboard, open a module in the piano roll, and make an Amiga or PC module from a piano-roll song, with what won't fit listed first.
- **Sounds made into samples**: **Make samples** turns any synthesizer sound into a tracker instrument, sample-library instruments or WAV files, and **Record** keeps your playing as a sample.

**Pictures and video**
- **GIFs** are shown moving, with play, pause and a step each way. **Crop, resize and trim a GIF** does so to a size or a shape, with every frame, time and loop kept, and shows the size in bytes before saving.
- **Videos** (MP4, M4V, WebM, QuickTime and Matroska) play beside their bytes, through the FFmpeg on your computer; Limoniter offers to install it, and shows the command first.
- **Convert videos** between MP4 and WebM, one or several at once, and **Make a GIF from a video**, choosing the clip, its size and its colours.

**New machines built in**
- **The compact Macintosh**: the 128K, 512K, Plus, SE and Classic, with your own ROMs. F9 on a floppy's or a hard disk's image runs it in a panel beside the file, with sound, drives that read, write and format, and a debugger. Retro, Apple, Macintosh switches one on with no disk.
- **The Acorn Archimedes**: an A310 with your own RISC OS ROMs. F9 runs RISC OS floppies, ARM source and BBC BASIC V; files can be added to RISC OS discs, changed and deleted, keeping their types and dates.
- **The VZ200 and VZ300, and the Mattel Aquarius**, with your own ROMs, their BASICs listed and typed as text, and their tapes. **The Enterprise 64 and 128** run in Limoniter's window through ep128emu, and the **SAM Coupé's** discs in SimCoupé or MAME.

**Acorn's 8-bit machines**
- **BeebAsm source** is built by Limoniter's own assembler, and F9 runs the disc it describes. BBC BASIC's inline assembler is coloured and checked, and hovering explains the MOS calls and the hardware.
- **Mode 7 teletext editor** (Retro): type and draw pages with their control codes, and save them as `.tti`, screen bytes or a BASIC program.
- **A 6502 second processor** for the built-in BBC Micro and Master, **sideways ROMs** made, checked and run, the Atom's tapes as sound, joysticks on keys, and tapes and discs saved back.
- **Rebuild a program** takes programs from the BBC Micro, Electron and Atom as well as the Spectrum.
- BeebEm, Elkulator and MAME can be used beside b2.

**How To Code**
- **The Atari 2600** in 17 chapters with 19 example programs, and **the BBC Micro and the Electron** in 21 chapters with 21 programs, in Help and on the website, free to use (CC0).

**Old floppies (Greaseweazle)**
- **Identify this disk** reads a few tracks and says what it is, from PC, Amiga and Atari ST to Macintosh, BBC Micro and HP 150. Reading a disk does that first by itself and needs no file name typed: **Name this disk** offers its label, or its one program or file, when it's been read, and never writes over a file.
- **3-inch disks**: the Spectrum +3's, the Amstrad PCW's (180K and 720K) and the Amstrad CPC's (data and system) are read into `.dsk` files, the kind their emulators open, and `.dsk` files are written back to real disks. The HP 150's disks, one-sided and double-sided, and the Macintosh's 400K and 800K ones are in the list of kinds too, and Commodore 64 disks are easier to find in it. F9 on a flux image runs the disk decoded from it, as F9 on the disk image would.
- After **Identify this disk**, **Read the disk** uses what it found instead of looking at the disk again.
- **Damaged files named**: when a read leaves sectors that couldn't be read, the summary says which files they spoil ("2 sectors missing: these files are damaged: …", and when a folder, the root, the bitmap, the FAT or the directory is hit), on Amiga, PC, Atari ST, Commodore 1541, 1571 and 1581 disks and the 3-inch +3, PCW and CPC ones. The disk browser marks those files, saying why when you point at them, and keeps knowing: the list stays in a small `.missing` file beside the image. Flux images and ImageDisk or Teledisk images with sectors that never read are marked the same way.
- **Copy protected Amiga games from flux**: tracks a game wrote its own way (its own sync, a long track, its own layout) are kept as they are in an extended ADF, the kind UAE, FS-UAE and PUAE run, and F9 on the flux image runs that. Identify says when an Amiga disk has such tracks, and reading its sectors then reads its flux and makes the extended ADF itself. A disk with weak bits, which no ADF can hold, is said to need its `.scp`.
- **Sectors got back**: a sector no revolution reads cleanly is put together bit by bit from the majority of its readings, or, where they disagree on only a few bits, from the one way of those bits that passes its checksum; **Combine with another read...** in a flux disk's view takes each sector from whichever read of the disk has it. Each sector got back says how (Amiga and IBM MFM disks).

**Spreadsheets**
- **Lotus 1-2-3 worksheets** (`.wks`, `.wk1`, and Symphony's `.wrk` and `.wr1`) open in the data viewer like spreadsheets: words, numbers, dates and times, percentages and decimals as their format byte says, and each formula's last worked-out value, with the formulas themselves written out in 1-2-3's own notation (`@SUM(A1..A5)`) on a second **Formulas** sheet. Save as CSV can also write a `.wk1` of the rows shown. The later `.wk3` and `.wk4` files aren't read yet.

**Windows that carry on while you work**
- **Greaseweazle, the serial monitor, the EPROM programmer and Read a tape recording dock as panels**: drag one against the left or right side of Limoniter's window by its title bar, and it stays there as a panel while you work in your tabs. **Float as a window** undoes it, and each is docked where it was the next time.

**LimAmp and Auto DJ**
- **Beatmatched joins sound clean**: the speed is changed in a new way, **Steady**, **Crisp** or **Turntable**, chosen for each join.
- **Rate transitions** from 1 to 5 stars: Auto DJ plays those you liked again, and finds another way where you didn't.
- **A time bar** says how long the whole list plays for and when it will end. **Slow songs are no longer counted at double speed**: songs analysed before are analysed again the next time they play.
- The 1970s display's tape deck has a **ZERO** button, and its rewind stops at 000.

**Game controllers**
- **USB pads and joysticks** work with the built-in machines (the Spectrum's Kempston joystick, the ZX80, ZX81, Jupiter Ace, BBC Micro and Master, VZ, Aquarius, Atari 2600 and Vectrex), with the Amiga, Atari ST and C64 in Limoniter's window, and as the RetroPad of the consoles there. In **Controls…**, click a control's game controller box and press a button or push a stick or hat: no layout is assumed, so any pad works, its buttons named by number as Windows' Game Controllers settings shows them. Any button can be one of the machine's keys too. A stick moves the BBC Micro's and the Vectrex's joysticks as far as it's pushed. Pads are read by the helper, limoniter-retro, from version 0.1.3 (Get an emulator downloads it).

**Languages**
- Each language is fetched from limoniter.com when you choose it and kept for working offline, so languages and corrections come without a new Limoniter. The program is smaller for it.

**Mended**
- A click in a tracker is no longer lost when something new is drawn above it at that moment.
- A machine running in Limoniter's window (PUAE's Amiga, VICE's C64 and the others with a keyboard) has every key once its screen is clicked, its function keys too: Limoniter's own shortcuts, such as F1 for the command box, wait until something else is clicked. Its Memory and Options show under the screen again, rather than below the foot of the panel, and **Hold the mouse** keeps the mouse in the window as the machine's own, as WinUAE does, until F12 or the middle button.
- The built-in Atom starts instead of waiting for a printer, fast tape saves on the BBC Micro are whole, and the built-in Atari 2600 no longer loses a line when a WSYNC ends on a line's last cycle.
- **AMOS memory banks** (open a `.abk`, an `.abs`, or an AMOS program that has banks): a folder for each bank, holding what it is. Sprites and icons come out as PNGs, one each (with the hot spot noted in the file) and a sheet of them all; packed screens (Pac.Pic.) as a PNG, HAM and extra half-brite included; samples as WAVs, named, at their own rate, and they play; tracker banks as their `.mod`; AMAL programs and Resource messages as text. Every bank also comes out whole as a `.abk`, and what Limoniter can't read yet (AMOS's own Music, Resource's images, data banks) as its bytes, in hex. Add a PNG (as a screen, a sprite or an icon), a WAV (as a sample), a module or a bank file with Add, take a sprite, sample or bank off, and rename a sample. A program's banks are kept when its listing is tokenised again.

## 0.24.0

Released 17 December 2026.

Limoniter 0.24.0 edits Markdown and RTF files as the pages they make, opens the files of the old word processors as pages, puts tabs, terminals and a machine's screen in windows of their own for a second monitor, and opens web pages from F9 in a Chrome or Edge window of its own. AI agents can work by rules and within limits, run as another user, and rebuild a Spectrum program from its tape. And LimAmp's Auto DJ becomes a DJ: it hears each song's beat, bars, key and phrases, beatmatches and blends from phrase to phrase with the equaliser and effects, suggests the best order with your say over it, saves DJ sets and exports the mix, all on a tab of its own.

**Writing**
- **Visual Markdown editing** (Show, Preview, Visual editing, or the **Visual** button of Show as): a `.md` file edited as it reads, as Typora and Obsidian's live preview do. The Markdown of a line shows, dimmed, only while the caret is in it, and a bar has bold, italic, links (Ctrl+K), headings, lists, task boxes, quotes, code blocks, tables, pictures and rules. A table is a grid you type in, with rows and columns put in, moved and aligned from its right-click menu; pictures dropped or pasted are saved beside the file; Mermaid diagrams and TeX maths are drawn in place (the maths by Limoniter's own layout, in the preview too); and spelling mistakes are marked. The view never rewrites the file: every edit is an edit of its text, so the rest of its bytes stay as they were.
- **Visual RTF editing** (Settings, Files, "Open RTF files as a page to edit", or the **Visual** button; File, New as, Rich Text document): a `.rtf` file edited as a page, as WordPad did, with fonts, sizes, colours, highlights, alignment, indents, lists, tables and pictures, a bar, and WordPad's keys. What the view doesn't understand is kept, and pictures dropped or pasted are saved in the file as WordPad writes them.
- **Old documents open as pages**: a file from an old word processor that Limoniter is sure of opens as a page of its conversion to RTF, read only, saying what format it is, how sure Limoniter is and why. **Save as RTF...** and **Edit as RTF** take it further, notes give the byte offset wherever something was skipped, and **Bytes** shows the original beside the page, a selection in one showing its place in the other. **Read as...** tries any reader on a file, and **All documents to RTF...** converts every document on a disk image, or in a folder of the Project panel, at once.
- **New readers for old documents**: Acorn VIEW, SpeedScript, WordStar 5, 6 and 7 (footnotes and all), Windows Write, Word for DOS, Microsoft Works for DOS, Quill (out of QL microdrive images), LocoScript (out of PCW discs: all of version 1, the words of 2 to 4), Tasword Two, AtariWriter and AtariWriter Plus (out of ATR images), AppleWorks and AppleWorks GS (out of ProDOS images, whose file types the image browser now shows), geoWrite (out of D64 images), Psion Word, and MacWrite 4.5 to 5.

**Windows, the web and looks**
- **Pop-out windows for a second monitor**: right-click a tab and choose **Move to its own window**; the terminals, a built-in machine's screen (the machine keeps running) and the debugger can go too. Drag them to any monitor, and close one to put it back. F11 makes one full screen, and where each was put is kept with the project and opens again with it.
- **Web pages in a browser window of Limoniter's own**: F9 on a web project, or Serve this folder, opens the page in a Chrome or Edge window with its own profile, back where you last put it for that project. F9 again reloads it rather than opening another tab, and the page's console, errors and warnings show in the Output panel with the file and line as a link. Without Chrome or Edge, or with it turned off (Settings, Web pages), the default browser opens as before.
- **Terminal tabs** show just the terminal's name ("app (2)" for a second one), and **Close** is on a terminal tab's right-click menu.
- **Gradient backdrops**: wherever a backdrop picture can be chosen there's **Gradient...** too, linear or radial with two to four colours, or made from the theme's colours, drawn smooth at any size. A theme can give the Project, Functions and AI agents panels and the other side panels a backdrop each, and a project's own panel pictures come first.
- **A LimAmp skin that matches the theme**: LimAmp's **Theme colours** look takes the window theme's colours and stays readable whatever they are. **Make a skin for this window theme** links the two in one click, **Save this look as a skin file** writes a `.wsz` that Winamp opens too, and New from a picture can make skins with a quiet slice of the photo behind them.

**AI agents**
- **Approve by rule**: let an agent make edits and new files inside its own folder, and run the commands you list (`cargo build`, `make`), without asking. Anything that chains, pipes or redirects is still asked, paths are judged by where they really lead, and the transcript says each time something went through by rule.
- **Limits** of rounds, minutes at work and spending for each session, with a default for each account: the session stops after the step it's on and says which limit it reached, and **Continue once** carries on.
- **Questions with choices** from the agent, shown as a form in the transcript, and **investigation notes** about a program being taken apart, tied to its addresses, kept in `.limoniter/notes/` and marked on the disassembly's lines (Tools, **Investigation notes**).
- **Rebuild a program** (Project, Rebuild a program...): give it a ZX Spectrum `.tap` or `.sna` and it makes a project with the original kept by its SHA-1 and Limoniter's disassembly as the source, and Claude Code or Codex rebuilds it in rounds, in its own copy and within your limits. Limoniter's own checks compare every byte with the original, and run the two side by side in the built-in Spectrum to compare their screens; Tools, **Rebuild rounds...** shows each round.
- **Run as another user**: an account can name a user the agent runs as (in WSL through `wsl -u`; on Linux and macOS through sudo, with a rule or a password asked once), so it can't reach what that user can't. The session shows the user.
- When Claude Code stops by itself, everything it said on its way out is shown, even on a busy machine. The New session box is quicker, looking at Git only when a separate copy is wanted.

**LimAmp's Auto DJ**
- **The Auto DJ tab** (MISC, Auto DJ, Show the Auto DJ tab): two decks with each track's cover, a scrolling waveform and its marks, the crossfader moving by itself, a dial for the mode, the next transition with a countdown, and **Preview** to hear it. Previous, Play, Pause and Next sit between the decks; with Auto DJ on, Pause fades out and Play fades back in (LimAmp's buttons and the media keys too). The mix is a list, a song to a line with its tempo and key, and a line between songs says what each transition will do and, where a mode falls back to a plain fade, why. Drag a song to move it, or click a transition to change it by hand.
- **DJ mode beatmatches**: every beat of each song is heard (a live drummer's drift and a change of tempo kept), with its bars, and the next song comes in on a bar, sped up or slowed to the tempo of the one playing and eased back afterwards. In a blend the basses are swapped on a bar, never both at once, and songs that can't be matched are echoed out or filtered away. Where the beat isn't sure, it fades as Smooth does.
- **Club mode blends from phrase to phrase**: Auto DJ also hears each song's key (on the Camelot wheel) and its phrases and sections (intro, build, drop, breakdown, outro), scores several ways from one song into the next for rhythm, key, energy, sound and voices on top of each other, and plays the best, with long blends of 16 or 32 bars. **Crazy** (experimental) throws in spinbacks, brakes and scratches on a bar.
- **The best order, with your say over it**: **Suggest an order** scores how well each song really mixes into the next and offers a better order beside the old one, with a reason for each move. Start or end with a track, keep tracks in place or together, choose the shape of the set, or reorder only what's still to come; **Suggest a swap** tints the other tracks from green to red by how well they'd fit.
- **Play once or Loop**: by default the last track now plays out to its end, then there's silence; **Loop** starts the list again, mixed in like any other track. It's LimAmp's Repeat, so a playlist you had on repeat stays on Loop.
- **Replay request**: right-click a track that has played and it plays again where it fits best among the tracks still to come, never last. It's for this time only, never saved with the playlist, and **Cancel replay request** takes it back.
- **DJ sets**: save the playlist with its Auto DJ choices as an ordinary M3U8 that any player plays in order; opening it brings everything back, finding tracks that have moved by their names.
- **Export the mix** as one WAV, FLAC or MP3, made exactly as Auto DJ plays it, with a cue sheet if you like.
- **Tuned on real music**: bars are found from the kick, the backbeat and the chords changing, and the key no longer leans a fifth upward. Songs analysed before are analysed again the next time they play.

## 0.23.3

Released 16 December 2026.

Limoniter 0.23.3 mends the AI agents panel, where the end of every line could be cut off, and where many subagents pushed the box you type in out of sight, and adds Send now for a message waiting to be sent.

**AI agents**
- **Nothing in the transcript is wider than the panel any more**: a long command the agent ran (its line in the transcript can't wrap) made the transcript, and the box you type in, wider than the panel, so the end of every line after it was cut off, the more so the narrower the panel. A command's line is now cut to fit with an ellipsis, with all of it when you point at it; pictures are kept to the panel's width; each part of the transcript keeps to the panel's width whatever is in the part before it; and the box you type in can't be widened by the transcript at all.
- **A long list of subagents no longer pushes the box you type in off the panel**: the list of subagents and tasks above the transcript grew with every subagent, pushing the transcript and the box you type in below the bottom of the panel. It now keeps to a strip of its own (at most a quarter of the panel) that scrolls, with the running ones first.
- **Send now** beside a message waiting to be sent: it stops what the agent is doing and sends that message at once (the others still wait their turn after it), as Stop and then Send would.

## 0.23.2

Released 15 December 2026.

Limoniter 0.23.2 brings LimAmp's Auto DJ, which plays a playlist as one continuous mix, opens a project's terminals again with it, lets you select and copy in a terminal, and makes a question from an AI agent hard to miss.

**LimAmp**
- **Auto DJ** (the playlist window's MISC menu, **Auto DJ**): the playlist played as one continuous mix, in its own order. **Radio** trims the silence between songs and overlaps them briefly, **Smooth** crossfades from where a song starts fading out, and **Album** plays gapless, keeping an album's quiet songs quiet. **Level the loudness** (on at first) brings every song to the same loudness through a limiter that never clips, and **Keep songs whole** never cuts a song short. Each song is measured once in the background (its loudness, where its sound starts and ends, how it fades in and ends), and where the measuring isn't sure, Auto DJ does a clean fade. The choice is kept for each playlist, and LimAmp's title says when a change of song is coming.
- **Choosing a LimAmp skin works while a theme brings its own**: a document or window theme can bring a LimAmp skin, and while one did, a skin chosen from LimAmp's Skin menu (or a skin file, the museum or Paint) was hidden by the theme's and seemed to do nothing. The one chosen now shows at once, and that theme brings it from then on.

**Terminals**
- **Terminals open again with their project**: the terminals open in a project when it's closed (or when Limoniter quits) come back when it's opened again, each in its folder and with its name, as its files do. Nothing is run in them again; a terminal ticked **Keep with this project** still runs its start command. They're noted in your own project file, not in the folder that goes into Git, and the **Reopen** tick when closing a project covers them too.
- **Select and copy in a terminal**: drag across the text, double-click a word or triple-click a line. **Ctrl+C** copies what's selected, and with nothing selected interrupts the program as it should (before, Ctrl+C and Ctrl+X never reached the program at all). **Ctrl+Shift+C** and **Ctrl+Shift+V** copy and paste, and the terminal's right-click menu has **Copy** and **Paste**. On a Mac, Cmd+C copies and Ctrl+C interrupts.

**AI agents**
- **A question waiting for you stands out**: a question from Claude Code or Codex, a request to allow something, or a plan to agree to is tinted with the accent colour and edged with it until it's answered, pulses for its first few seconds, and the transcript scrolls to its top when it comes, so a long one is read from its start.
- **Signing in to Claude in WSL works**: the sign-in command was typed as PowerShell takes it, which bash refused ("syntax error near unexpected token `&'"). It's now typed as the shell it goes to takes it: bash in WSL or Git Bash, PowerShell or cmd.

## 0.23.1

Released 15 December 2026.

Limoniter 0.23.1 gives AI agents environment variables of their own (a token or a password, kept out of the project's files), sends the agent less with each message, and lets you rename a terminal on its tab, kept with the project.

**AI agents**
- **Environment variables for AI agents**: names and values (a token, a password, a proxy) given to Claude Code and Codex when a session starts, for each account (**Environment…** in the account menu, the usual account too) and for each project (Project settings, General, **Environment for AI agents**). The project's wins over the account's for the same name. A **Secret** one shows as dots, with an eye to look, and is ticked already for names with TOKEN, KEY, SECRET or PASSWORD in them. They're kept in a file beside Limoniter's settings that only you can read, never in the project's files (which go into Git), the transcript or the logs, and a session in WSL gets them through `WSLENV`, never on a command line. The agent can read them, so tell it a variable's name rather than its value.
- **Less sent with each message**: the file in front is named once rather than with every message while it stays in front, and with Settings, Send what the editor shows with each AI agent prompt, the selection and its problems go again only when they change; the row above the box says what the agent has already. After the conversation is condensed, they're sent again. Limoniter's team tools are offered to the agent only in a team, so other sessions start with fewer tools to read.

**Terminals**
- **Rename a terminal on its tab**: right-click a terminal's tab (or double-click it), choose **Rename…** and type the name on the tab itself. Enter or clicking away keeps it, Escape leaves it as it was, and an empty name goes back to the usual one. In a project, a renamed terminal is kept with the project and opens again with its name.
- Terminal settings says, under a kept terminal's environment, that it's written into the project's file, which goes into Git, so passwords and tokens don't belong there.

## 0.23.0

Released 15 December 2026.

Limoniter 0.23.0 is the retro release that reads from paper: a 1980s magazine's scanned type-in listing read into a program that runs. It also brings a software catalogue (ZXDB, the TOSEC and No-Intro lists, Atari Legend, the demoscene archive and your own collection), the BBC Micro, BBC Master, Acorn Electron and Acorn Atom built in, every target machine running from F9, tapes on the 128K with a bar for each file, Wi-Fi USB sticks and SD cards as devices, BIOS files fetched when they're missing, and LimAmp playlists that follow a folder. Every new piece of text is in German, French, Italian and Spanish too.

**Load from paper**
- **Retro, Load from paper** (or just open the PDF): a magazine's scanned PDF opens in a tab of its pages, read by Limoniter's own PDF reader (JPEG, fax, JBIG2 and JPEG 2000 scans, broken files rebuilt). Draw boxes round a listing's parts in the order they're read, across columns and pages.
- **Read in the machine's own print**: a listing printed by a Spectrum or a C64 is matched against the machine's font, cell by cell, with the slant, rows and the printer's dot found from the page. Limoniter then learns the printer's own letters from what the BASIC is sure of, and puts right what the BASIC says a character must be (`RE5TORE` is RESTORE). On a whole issue checked against its typed-in tapes, 92% of characters are read right. Typeset listings can be read by your own Claude Code or Codex instead, or both, with the differences marked.
- **Review only the doubts**: each printed row's scan sits above its text, doubts tinted, lines the BASIC won't take in red, F8 for the next doubt. What you correct teaches Limoniter that printer's letters, and the boxes not yet reviewed are read again.
- **Make the program** opens the checked listing in a tab, where F9 runs it; Save as .tap writes it out. The Contents tab names the issue from ZXDB and lists its type-ins, with a LOAD button that fetches ZXDB's typed-in tape where there is one.

**The software catalogue**
- **One panel for every catalogue** (File, Open retro, From the software catalogue): **ZXDB**, the open database of Sinclair software, fetched when you ask and kept on your computer; **TOSEC** and **No-Intro** checksum lists; **Atari Legend** for the Atari ST; the **demoscene archive** (Pouet and scene.org, a file fetched only when you open it); and **your collection**: folders of your own tapes, disks, snapshots, cartridges and ROMs, zips included, matched by checksum.
- **Entry pages** with screens, authors and publishers, releases, files with Open, Run and Send to device, magazine references with their pages, related titles and remakes. Programs whose owners don't allow them to be given away offer nothing to fetch.
- **Files recognised**: a tape, disk or snapshot you open that a catalogue knows says so above it, a tape read from a recording is named after its entry, and AI agents can search the catalogue too. Each source is credited wherever it's shown.

**Machines**
- **The BBC Micro (Model A and B), BBC Master 128, Acorn Electron and Acorn Atom built in**, in a panel beside the file, as the Spectrum is: BBC BASIC listings, discs (.ssd, .dsd), UEF tapes, 6502 source assembled for the BBC, Atom BASIC and .atm programs, with mode 7's teletext, the sound chip, tapes, discs through the 8271 or 1770, and the debugger at a program's lines. Acorn's ROMs are chosen once, or fetched with Get BIOS files.
- **A Machine list on the running machine's panel**, beside mute, pause, BREAK and restart: switch a BBC program between the Model B, Model A, Master and Electron, the Spectrum between 48K, 128K and USR 0, or an in-window core between the machines it offers (the C64's models, the Amiga's, the Atari 8-bits', the MSX's and others). The program starts again on the one chosen.
- **Every target machine runs from F9**: the BBC Micro (b2), the Apple II (AppleWin) and the classic Mac (Mini vMac) in Limoniter's window through their libretro cores, and the Oric-1 and Atmos in Oricutron. A test keeps every target machine runnable.
- **Get BIOS files** (Retro, Set up): BIOS and ROM files that a core or built-in machine is missing are downloaded from RetroBIOS, after an "I understand" box the first time, since such files aren't always free to use and checking that you may use them is up to you. Every file is checked by its SHA-1, and programs are never downloaded. Several Kickstarts can be kept, with the one the Amiga starts with chosen.
- **ROMs you choose are kept**: a ROM chosen from Downloads, the desktop or a USB stick is copied into Limoniter's own folder, so tidying Downloads doesn't leave a machine without its ROM.
- **New BASIC files draw something**: a sine wave on the Spectrum, lines from the middle on the Next, a rose on the BBC, a Lissajous figure on the ZX81, a spiral in OpticBASIC, colour diamonds on the C64, rings of blocks on the ZX80 and a diamond of stars in the Jupiter Ace's Forth.
- The Jupiter Ace takes typed lines at its editor's own pace, so no key is lost.

**Tapes and devices**
- **Tapes on the 128K**: a tape runs in the built-in Spectrum on the 48K, the 128K or in USR 0 mode, as you choose, or as the tape's TZX hardware block or the catalogue says. While it loads, the tape's list shows a **bar beside each file** and highlights the one loading. The ROM's loads go in at once; **Real speed** loads as the machine would, stripes and sound.
- **Wi-Fi USB sticks** as Send to device targets: a Raspberry Pi Zero W or Zero 2 W plugged into a Gotek (or anything that reads a USB stick) shows a disk image as the stick. Sending puts the file in the image and hands the stick back as if it had been pulled out and plugged in again. Limoniter can set the Pi up, showing what it would change first.
- **FlashAir Wi-Fi SD cards** in a machine's SD slot, sent to by the card's own upload page and checked afterwards.

**Music and writing**
- **LimAmp playlists follow a folder**: drop a single folder on a playlist (or use Add a folder) and music put in the folder later joins it at its place by name, while music taken away leaves. Tracks you removed by hand stay out. Stop following is in the list menu.
- **The music preview's Decade display** shows a track playing in LimAmp, from LimAmp's own sound, and its buttons work LimAmp.
- LimAmp's **Light skin** is tidier, and docked, LimAmp is always the outermost panel.
- **Rhymes and Thesaurus in the right-click menu**: in song lyrics, screenplays and a manuscript's chapters, a selected word's menu offers its rhymes (Ctrl+F7) and the thesaurus (Shift+F7).
- A sound file's cover pictures can be scaled to 500 pixels.

**Projects**
- **Switch to no project** (Project menu, or **No project** on the project bar): the project in front goes behind, still open with its tabs, and a file made then belongs to no project. Click the project on the bar to bring it back.

**Fixes**
- Typing into an empty tag field (an MP3's album, say) no longer loses the keys after the first letter.
- An AI agent's checkpoint leaves out files Git can't read (a link from Linux that Windows can't open) instead of failing.
- The 1970s deck winds its tape over music playing in LimAmp.

## 0.22.1

Released 12 December 2026.

Limoniter 0.22.1 fixes four things found in 0.22.0: a New session box that could stop the window in a project inside WSL, the AI agent being sent the file in front with every message, Preview in Open a module from Modland, and a read-only box when editing an MP3's tags.

**Fixes**
- **New session in a project inside WSL** no longer stops the window. A project in WSL, saved and opened again, came back with its folder in a mix of both slashes, so Git ran from Windows across the share instead of inside WSL, and the New session box waited for it. Git runs inside WSL for such projects again, and the box asks it on a thread of its own, as does the session bar's Ask the other to review.
- **The AI agent is told which file is open, not what's in it.** Each message names the file in front, and the agent reads that file, or any other, itself when it needs to. What's selected in it and the language servers' problems go with one message from the **+** in the row above the box, or with every message with Settings, Send what the editor shows with each AI agent prompt, which is now off for everyone.
- **Preview in File, Open a module from Modland** plays: it stopped as soon as it started.
- **Editing an MP3's tags** (or another sound file's) no longer brings up the read-only box after Enter or a click beside a tag. The tags are written into the file properly; its bytes stay read-only by hand, and they take the keys only when clicked.

## 0.22.0

Released 12 December 2026.

Limoniter 0.22.0 is the working-together release: teams, so people on the same repository in different places see each other's work, message, send files and give each other's AI agents tasks, through Git or the team's own relay; several projects in one window with a project bar; F9 building and running Rust projects; the agent panel's MCP servers and accounts; every key changeable, with a Vim keymap; tidier menus; Edit with Limoniter for mindat.org; GeoJSON maps of the Moon and the poles; Compile manuscript; screenplay revisions; and a Decade slider that turns the music preview's display from 1970s VU meters to a 2020s ribbon.

**Working together**
- **Teams** (Tools, Team): people working on the same repository from different places see who's online, which files each has **flagged** (a flag, not a lock), and where their uncommitted lines overlap. **Messages** with links into the code, **files and patches** sent to each other, **tasks for each other's AI agents** (only if the other person allows it), and a **shared memory** in `.limoniter/memory/` that Claude Code and Codex read. It all travels through Git, in each member's own hidden ref, signed and encrypted with keys no server ever sees.
- **The team's own relay**: `limoniter-relay`, installed on a Linux server with one command (`curl -fsSL https://limoniter.com/relay/install.sh | sudo sh`), which prints each person's pass; or as a container, or from Team, Host the relay here. Members also link **directly** when their routers allow, files up to 50 MB go straight across, and a summary says what happened while you were away.
- **Several projects in one window**: a **project bar** above the tabs, where each project keeps its own tabs, Explorer, Git, tasks, terminals, agent sessions and team; the ones behind keep running. All shows every tab with colour stripes; Ctrl+Alt+O switches.

**Coding**
- **F9 on a Rust project** builds it in release and starts its program. Limoniter built from its own source opens in a window of its own with its own settings, and a copy still running is moved aside for the build.
- **Agent panel**: MCP servers added, removed and signed in to from the panel, through each program's own command; Claude Code and Codex **accounts as named profiles**, chosen for each session; pictures an agent makes shown as thumbnails and opened as tabs.
- **Every key changeable**: two-key chords, Limonite Paint's and the debugger's keys in the Keyboard shortcuts box, and a **Vim keymap** (modes, motions, operators and text objects, counts, registers, `.`, search and `:` commands), also offered in Coming from. The Sublime Text and IntelliJ presets were checked against their own key files.
- **Find across lines**: a Find box of several lines, and Replace across lines in files of any size.
- **Developer tools**: XML to and from JSON, YAML and TOML with one stated convention; the JSON manager sharing the preview's editable tree, and YAML and TOML trees edited without losing comments or layout; JWT signatures beyond HMAC (RS, PS, ES256, ES384, ES512 and EdDSA, from a PEM key, certificate, JWK or JWKS); cron's `L`, `W` and `#`; QR codes in numeric and alphanumeric modes; lossy **WebP** saving in Limoniter's own Rust.
- **Menus tidied**: each menu now answers one question, and the specialised things are in sub-menus. File has Open recent, Open remote, Open retro and Open a link, Save elsewhere, and every export in File, Export; Run on machine and Send to device are in Retro, with a new Retro, Set up; Go to file is in Search; View has Show as, Tabs, Bars and Writing; Code has Languages and Developer tools; Tools is in groups. Your toolbar buttons, your own keys and a Custom profile follow their commands to their new places, and F1 still finds a command by its old name.
- On Windows the Open folder box lists WSL's Linux distributions.

**Maps and mindat.org**
- **GeoJSON maps of the Moon and the poles**, each in its own projection (the Moon, and the Arctic and Antarctic polar maps); rotate, extend and split shapes, and give points their altitude; `//` comments kept; FlatGeobuf, GTFS and GeoTIFF imported; Ctrl+V pastes onto the map.
- **mindat.org**: localities searched on the map and opened or added, and **Edit with Limoniter**: a locality's outline sent from mindat.org to Limoniter, edited on the map with its parent's outline for reference, and sent back.

**Writing**
- **Compile manuscript**: a book's chapters, in the outline's order, as **DOCX**, **EPUB 3** or **PDF**, in standard manuscript format or as a book to read.
- **Screenplays**: revision pages and colours (Final Draft's too), locked scene and page numbers with A-pages and OMITTED, page ranges for printing and PDF, bold, italic and underline when printing on Windows, copying from the page view, and the Scenes list for one character.
- The name maker has first names from England and Wales, France, Ireland and Norway.

**Music, pictures and files**
- **Decade slider** in the music preview: six looks for its display, from 1970s VU meters and a tape counter that turns, through the 1980s' text (the default, now with its own text buttons and colour, green or amber screens) and a 1990s Winamp analyser, to a 2000s car stereo, a 2010s pocket player and a 2020s spatial ribbon that answers the mouse.
- **Tab icons** tell a sound or module file from its editor: the cover's thumbnail for a sound file, a waveform for the sound editor, the tracker's own icon.
- **Preview** in the Modland box: a track is heard before it's opened, and opening it then doesn't download it again.
- **Read-only for packed files**: sound, pictures, video, archives, documents and fonts open read-only in hex, as a byte changed by hand would most likely break them. Typing offers **Allow editing**; Settings, Hex mode turns it off.
- **Picture details**: Nikon's and Sony's scrambled maker notes decoded (checked on real Nikon files), BigTIFF read, and C2PA signatures and certificate chains checked.

## 0.21.0

Released 8 December 2026.

Limoniter 0.21.0 is the retro music and games release: a tracker in the look of ProTracker and a chip tracker for nine machines' sound chips, a sound editor, a sample library, MIDI files made into modules, chip music from the C64, ST, Spectrum and more, Save as audio in every old format, LimAmp (a Winamp 2 style player that loads classic skins), Audioscapes, Spotify and Now playing in the status bar, a platform game kit whose games are released for the ZX Spectrum and the Spectrum Next, cassette recordings read into tape images, and character sets in Paint. Every new piece of text is in German, French, Italian and Spanish too.

**Making music**
- **Tracker** (File, New as, Music): Limoniter's own module editor in the look of the later ProTrackers, made for a large window: Amiga 4 and 8 tracks (`.mod`) and PC 8 or 16 tracks (FastTracker 2 `.xm`), with any `.mod`, `.xm`, `.s3m` or `.it` opening in it. Every track side by side with its scope and VU meter, the sample list and wave beside the pattern, piano keys, blocks, transpose, undo for everything, every change heard at once, and **Convert** between targets. Modules save back byte for byte.
- **Chip tracker** (`.lcs`): songs for the sound chips of nine machines (Spectrum 128, Amstrad CPC, MSX, Atari ST, Spectrum Next with its three AYs, Master System, Game Gear, BBC Micro and Atari 2600), with volume, arpeggio, pitch, mix, noise and wave tables, saved as WAV or VGM. An AY song is saved as a Spectrum 128 program by Limoniter's own Z80 player, which matches the tracker register for register.
- **Sound editor**: a sound's waveform down to single samples, selections that snap to zero crossings, cut, paste, mix, gain, normalise, fades and envelopes drawn as curves, **Correct to a key** (with Guess the key) and **Tune to a note**.
- **Sample library** (Tools, Music): instruments kept as ordinary WAV files in folders you can see and sync, with Limoniter's starter instruments, reached from the tracker and the sound editor.
- **MIDI files as modules**: a `.mid` opens and plays as a ProTracker or FastTracker module, its instruments from a SoundFont you choose or made by Limoniter.
- **Restore 8-bit samples**: an old module's or WAV's 8-bit samples made 16-bit, the steps smoothed without inventing anything, compared by ear and by eye.

**Playing and saving music**
- **Chip music played**: C64 SID tunes on Limoniter's own 6502, Atari ST and Amstrad YM files, VGM and VGZ logs, and Spectrum and CPC `.ay` files, in the preview, LimAmp and Audioscapes.
- **Save as audio** and **Convert to audio**: WAV, AIFF, IFF 8SVX, FLAC, MP3, Ogg Vorbis, Sun `.au`, VOC, AVR and raw samples, with machine presets (Amiga Paula rates, Atari ST, SoundBlaster, C64 and Spectrum digis), a good resampler, dither and Listen first. The MP3 and Vorbis encoders are Limoniter's own.
- **Raw sound in and out**, every depth and byte order, and **Open raw sound** with the wave drawn as you choose the layout.
- **Sound tags** shown and edited for MP3, FLAC, Ogg, WAV, AIFF and 8SVX, pictures included, rewriting only the tag.
- **Text spectrum**: green, orange and red rows of characters in the music preview, one column a voice for a module.

**LimAmp, Audioscapes and Spotify**
- **LimAmp** (Tools, LimAmp, or its button on the status bar): a music player in the style of Winamp 2, with the main window, playlist and a ten-band equaliser that really filters, shade modes, double size, docking at a side of the window, Winamp's keys and the media keys.
- **LimAmp skins**: LimAmp's own Light, Dark and Grey, and the Winamp 2 classic skins (`.wsz`) you already have, drawn pixel for pixel. **Get skins** searches the Winamp Skin Museum, and Paint edits skins and makes new ones.
- **Audioscapes**: music linked to a document theme, fading between themes. **One sound at once**: whatever you start, the newest sound wins and the Audioscape waits.
- **One file, one playback**: the same file open in LimAmp, the preview, the tracker and the sound editor is one playback that all of them follow.
- **Now playing**: another program's music (Spotify, a browser, a media player) in the status bar with its controls, giving way when Limoniter makes a sound.
- **Spotify** (Tools, Spotify): Limoniter as a remote control for Spotify through its Web API, with your own free Spotify app and the sign-in kept in the system's secret store.
- **Find modules online**: Modland's archive searched, a module heard first, opened in a tab or added to an Audioscape.

**The game kit**
- **Platform games** (File, New as, Games; `.lgame`): rooms of tiles, the player with moves from presets and every number editable, enemies, lifts, keys, doors and pickups, played at once with F5, recorded and replayed.
- **The rules language**: the game's rules written in words (`when touched if player is not invincible: lose a life`), checked as you type with problems in plain English and suggestions, coloured and completed, with **Why it happened** to step through each tick.
- **Released for the ZX Spectrum and the Spectrum Next**: F9 makes a 48K `.tap` and a Next `.nex` from generated Z80 source you keep, running the game's own rules through a small Z80 interpreter, tick for tick as Play does. The Next uses its tilemap and hardware sprites, and the music comes from the chip tracker.

**Retro**
- **Read a tape recording** (File, Open from audio): a cassette recording, from a sound file or live from a line input, read into a tape image for the Spectrum, CPC, ZX81, ZX80, C64, VIC-20, BBC Micro, Electron and MSX, every block checked and a bad one kept and marked.
- **Character sets in Paint** (File, New character set; `.lfont`, `.psf`, `.bdf`): a font as a sheet of glyphs painted with Paint's tools, keyed by character rather than position and compiled for each machine's codes.
- **Character and sprite editor**: Commodore 64 characters and sprites, hires and multicolour, beside the Spectrum's and the Next's.
- **Place a picture** in Paint, made into the page's colours and moved, scaled and turned as a new layer, and a **reference picture** to trace over.

**Languages**
- Every piece of text added since 0.19.0 is in German, French, Italian and Spanish.

## 0.20.1

Released 5 December 2026.

Limoniter 0.20.1 makes the Spectrum Next a live drive on your desktop, installs NextSync onto the Next's SD card for you, adds Save all and Reopen closed tab, checks the keymap presets against the real editors' keys, and fixes a handful of things found in 0.20.0.

**The Spectrum Next**
- **Install NextSync on the Next's SD card** (Run menu, or the Next's device in Manage devices): with the Next's card in this computer, Limoniter downloads Jari Komppa's `.sync` (NextSync 1.2, its checksum checked) and Julien Clauzel's `.sync5` (the newest ZX-Next-Unite release), writes them to the card's `dot` folder, and puts this computer's address in `nextsync.cfg`, so `.sync` and `.sync5` find Limoniter without typing it. Files already there are kept as `.bak`; Eject afterwards.
- **The Next as a live remote drive**: with `.sync5` running on the Next, its card appears in Limoniter as a remote folder: browse it, open a file, edit it and save it back, checked by CRC-32, make, rename and delete. Send to device puts a file straight onto the card and checks it; files sent from the Next with `.sync5 -send` arrive in a folder you choose and open in tabs. The classic `.sync` fetch works as before.
- The NextSync device box links to where `.sync` comes from.

**Editing**
- **Save all** (File, Ctrl+K S) saves every changed file, asking for a name for each new one.
- **Reopen closed tab** (File, Ctrl+Shift+T), with a list of recently closed tabs: each comes back at the same place, in the same view.
- **Test** moves to Ctrl+; A, VS Code's Run all tests, so Ctrl+Shift+T can reopen tabs as it does there.
- **Keymap presets checked** against UltraEdit's, Notepad++'s, Sublime Text's and IntelliJ's published default keys, with Delete line, Save all and Reopen closed tab where each editor has them; F9 stays Run in every one.

**Fixes**
- The ribbon's More drop-downs now follow your profile.
- Coming from UltraEdit reads real wordfiles properly.
- The GeoJSON feature editor's property boxes show their text whole.

## 0.20.0

Released 5 December 2026.

Limoniter 0.20.0 is the modern coders' release: an agent panel you can build Limoniter in, source control for large repositories with changelists and line-by-line staging, multiple carets, find across lines, screenplays and novels, web and data tools with a gradient maker, GeoJSON maps edited as geojson.io does, every picture's metadata with AI badges, File properties that know each kind of file, your own keys with keymap presets, Coming from VS Code, UltraEdit or a JetBrains IDE, and profiles for retro coders, modern coders and writers.

**Getting started**
- **Profiles**: Retro, Modern, Writer or All (the default, as before) decide which menus, ribbon groups, New as sections and start page sections show; Customise shows or hides each one, and a project can name its own. Nothing is taken away: the command box and keys reach everything.
- **Coming from…** (the first run's welcome, and Settings, Import) finds VS Code's, UltraEdit's or a JetBrains IDE's settings on this computer and brings across what you tick: settings, keys, themes, snippets, grammars, recent folders and more. Your settings are saved to a file first.
- **Your own keys**: a Keyboard shortcuts editor in Settings (search, press a key to find what has it, record, reset, clashes shown first) and keymap presets for UltraEdit, Notepad++, Sublime Text and JetBrains. F9 stays Run in every one.
- **New as** has new sections: **Web** (HTML, CSS, JavaScript, TypeScript), **Data** (JSON, GeoJSON, CSV, SQL, YAML, TOML, XML) and **Creative writing** (a manuscript, a screenplay, song lyrics).

**The agent panel**
- **Build in Limoniter with Claude Code or Codex**: Auto permission mode, a turn the agent starts by itself shown as working, and the editor's file, selection and problems sent with each prompt; pictures pasted or dropped into a prompt; a `/` list of commands and skills.
- **Questions with choices** come as a form in the transcript; **edit the plan** before Start on this plan.
- **Checkpoints and rewind**: the files and the conversation taken back to any turn.
- **MCP servers** listed, switched and reconnected; **sign in and out** from the panel; **usage** with the cost at API prices and a graph of the week.

**Source control**
- **Large repositories**: Sync, a fetch in the background, ↓behind ↑ahead in the status bar, status read again on save, and line endings kept as Git keeps them.
- **Stage the selected lines**, or undo the changes on them, from the right-click menu and the diffs to stage from (Changes and Staged), as VS Code does.
- **Changelists**, as JetBrains' editors have them: named lists of uncommitted work, files and stretches of lines, each committed on its own (what else is staged stays staged).
- **Folder comparisons that ask Git first**, and Ignore line-ending differences as one switch.

**Editing**
- **Multiple carets**: Ctrl+D (Ctrl+K Ctrl+D to skip), Ctrl+Shift+L, Ctrl+Alt+Up and Down, Alt+click, with Enter and word moves at every cursor.
- **Find and replace across lines** with `^p`, `\n` or a pasted new line, in Find, Replace and Find in files.
- **Huge files without exceptions**: Trim, Sort, Remove duplicates, changing case, Fingerprint and Word Count go through multi-gigabyte files in the background.
- **Go to definition, Peek, Find all uses and Rename** on the right-click menu; **Find usages of a file or folder** across a project, resolved as each language's tools would.
- Shortcut clashes settled VS Code's way (Ctrl+Shift+P, Ctrl+H, F2, F5, Ctrl+P and the rest); F9 stays Run.
- **Mindat Markup** (`.mindatml`) coloured, its prose spell-checked.

**Writing**
- **Screenplays** in Fountain: coloured, Tab and Enter moving between elements, a scene navigator with each scene's page and length, and the pages beside the text in industry-standard layout, printed or saved as PDF with scene bookmarks; Final Draft (`.fdx`) read and written.
- **Manuscripts**: a novel as a folder of Markdown chapters, with the Manuscript panel's scenes, corkboard (Ctrl+K B) and outline (Ctrl+K L), characters, places and word-count goals.
- **Distraction-free writing** (Ctrl+K Z) with focus dimming and typewriter scrolling; **Readability** scores and hardest sentences; a **Name maker** for characters.

**Tools for the web and data**
- **Gradient maker**: stops, midpoints and easing mixed in RGB, linear light, OKLab, OKLCH or HSL; out as CSS, SVG, Tailwind, a colour scale or GIMP; as a machine's palette range; or a colour a line for the Amiga, C64, Atari ST, SNES, Mega Drive, Atari 8-bit, VGA and Spectrum Next, with a program to try it.
- **Web tools**: a Shadow builder, an Easing curve builder, CSS units and Palette from a colour; the regex tester says a pattern in words.
- **Developer tools**: JSON, YAML and TOML converted into one another; JWTs read, UUIDs, hashes, Unix times and cron in words; Tidy SVG; pictures resized and converted (to AVIF too); a QR code maker; a .gitignore and a licence added; HTTP status and MIME references.
- **JSON as a tree** in the preview: click a value to edit it, add, move, delete or change type, every edit the smallest change to the text, with Undo; YAML and TOML shown read-only.

**Maps**
- **GeoJSON** (`.geojson`, or JSON that is GeoJSON) shows as a map, with coastlines and borders offline and its Tree and Table beside it.
- **Edited on the map** as geojson.io does: draw, drag and add points, holes, a feature editor, the feature table, union, intersection, difference, buffer and more, a ruler, Lock and Clear all; every change a small edit to the text.
- **Import and export** KML, KMZ, GPX, TCX, CSV, XLSX, WKT, TopoJSON, polylines, OSM and Shapefiles, and photos' locations.
- **Online map layers and place search**, off until you turn on Online map services: OpenStreetMap, Esri, OpenTopoMap, Macrostrat geology, mindat.org's layers and more, with Nominatim search.

**Files**
- **Picture details** under the preview and in File properties: the format's whole structure, colour depth, bit planes and palette, and every piece of metadata (EXIF, maker notes, IPTC, XMP, ICC, Photoshop, C2PA) in tables to sort and search. **AI Generated** and **AI Edited** badges when the metadata says so.
- **File properties for every kind**: sound files (every tag and cover picture), music modules, SID and ST tunes, animations, disk images and archives (the whole contents as a table).
- **Windows**: choosing a folder on a OneDrive Desktop no longer says "No object for moniker".

New features show in English in the other languages until 0.21.0.

## 0.19.5

Released 3 December 2026.

Limoniter 0.19.5 brings tile maps into Limonite Paint, painted with each machine's own pens, the consoles' palette banks and presets, the Spectrum screen designer and the Next Layer 2 painter folded into Paint, palette files in every format matched to each machine, and a Please wait box when opening takes a while.

**Limonite Paint: tile maps**
- **Tile maps and CharPad projects open in Paint** (`.ltm`, `.ctm`, or File, New tile map), each map layer a Paint layer, painted with all of Paint's tools; a tile changes everywhere it's used (or, switched off, the place painted gets its own).
- **Painted with the machine's pens**: on a C64 multicolour map the toolbox holds Background, Multicolour 1, Multicolour 2 and the character's colour (00, 01, 10, 11), and painting sets those bits; hires, ECM, bitmap modes, the Spectrum's INK and PAPER and the consoles' palettes have their own. The pens' colours are set in one place, the **Colours** section: the shared colours, and each tile's or character's own in a grid laid out as the tile, with a Multicolour switch per character.
- **The Tiles panel**: place, fill, pick, copy and stamp tiles; flip, turn, invert and tidy; **New tile**; the tile and character under the mouse shown. Double-click a tile to paint it large, with **Close tile, return to map**. A faint tile grid and alternate tiles shaded.
- **Tile sets** saved and loaded on their own (`.lts`, PNG sheets, raw and `.64c` charsets, another project's tiles), replacing the set or added to it, with whatever doesn't match the map listed first.
- The cursor takes the shape of the picture's pixels (twice as wide on C64 multicolour).

**Limonite Paint: the consoles**
- **Palette banks**: each tile takes its colours from one of the machine's palettes, the cell grid showing which.
- **Presets** for the NES, Game Boy and Game Boy Color, SNES (mode 1 and mode 7), Master System, Game Gear and Mega Drive / Genesis, and the 16-colour arcade boards given their banks; a picture loaded into them finds its palettes and dithers each tile within its own.

**Limonite Paint: the Spectrum and the Next**
- **Everything the Spectrum screen designer did** is in Paint: text in the 48K ROM's letters at a cell as PRINT AT puts it (or with INK only), the attribute lock, cells selected, copied, cut, pasted and flipped with their colours, the screen scrolled a pixel or a cell at a time, and the AT row, column and addresses under the mouse.
- **Everything the Next Layer 2 painter did** too: its 9-bit palette and `.nxp` files, and `.nxi`, `.sl2`/`.slr`, BMP, PNG and a `.nex` that shows it, byte for byte as before. Both old tools' menu items now open Paint.

**Palettes**
- **Palette, Load palette file…** in every mode reads GIMP, Lospec `.hex`, `#` lists, Paint.NET, Adobe `.ase` and `.aco`, JASC, Photoshop `.act` and more, and fits the colours to the machine: snapped to its levels, distinct colours from its list, palette banks filled in order, HAM re-encoded, a fixed palette shown with the nearest colours. **Save palette…** writes `.gpl`, `.pal`, `.act`, `.hex`, `.ase` or source.

**Please wait**
- Opening something that takes a while (a large file, picture or tile map) shows a small box saying what's happening, with a bar as a project's large files come back; the Explorer reads folders in the background.

## 0.19.4

Released 3 December 2026.

Limoniter 0.19.4 lets Limonite Paint's cell machines keep each cell's INK and PAPER, with a raw bitmap view, inverting and swapping cells and a one-off Normalise, and adds the early arcade boards and Workbench icon presets.

**Limonite Paint: cell machines**
- **Each cell keeps its INK and PAPER**: an opened Spectrum, Timex, C64 or MSX screen saves back byte for byte, a cell of one colour keeps its hidden INK, and painting a cell keeps each colour in its role.
- **Cell colours and Bitmap** rows in the Layers panel: hide the colours to see and paint the raw bitmap (the left button sets bits, the right clears them), or hide the bitmap to see the attributes alone.
- **Invert the cell's pixels** and **Swap INK and PAPER, keeping the look**: `x` and `X` in cell mode, Ctrl+right-click on a cell, or the Picture menu for every cell the selection touches.
- **Normalise the cells' colour order** (Picture menu) now runs once over the whole screen, the lower colour number becoming each cell's PAPER, and changes no pixel.
- **Paint cell colours** is ticked while it's in use, and the title bar says what it paints: INK with the left button and PAPER with the right, or on multicolour cells the colour chosen with 1, 2 and 3 (the bit pairs 01, 10 and 11).
- Painting cell colours with the bitmap hidden no longer writes the attributes view's pattern into the picture.

**Limonite Paint: more presets**
- **The early arcade boards**: a black and white bitmap on an upright screen, the same under coloured film (one colour to each 8 lines), a colour PROM (16 of 256 colours, 3 and black to each 8x8 tile or 16x16 sprite), and 16-colour palettes of 12-bit colour.
- **Workbench icons**: presets for every kind (classic, NewIcons, GlowIcons, OS 4 PNG); a `.info` opens on the right one and saves as its own kind first.

**Fixes**
- Nudging a selection with the arrow keys keeps part-transparent pixels part-transparent.
- The Atari 2600 and 8-bit palettes in Palettes… are the colours Limoniter shows those machines in.
- The Audioscape page's list of themes is grouped by folder.

## 0.19.3

Released 2 December 2026.

Limoniter 0.19.3 gives Limonite Paint layer masks, more ways to select, an Effects box, palette tools, dither painting, a see-through background and many more files, and gives themes folders and several backdrop pictures; and colour swatches open again when clicked.

**Limonite Paint: layers and selections**
- **Layer masks** (Layer, Mask, or the Mask button under the Layers panel): show all, hide all or from the selection; painted with any tool (white shows, black hides, grey blends on true colour and HAM pictures); turned off, applied or deleted; kept in OpenRaster files.
- **More ways to select**: Shift adds and Alt takes away with every selection tool; invert the selection; select the colours not in the palette, the see-through pixels or the layer's pixels; copy or cut to a new layer; drag a closed lasso's points; a tolerance for the magic wand; the arrow keys nudge the selection (Ctrl+arrows the layer), Shift for ten.

**Limonite Paint: effects and palettes**
- **Effects…** (Picture menu, Ctrl+E): brightness, contrast, saturation, hue, gamma, blur, sharpen, sepia, colour levels and invert, and Displace, Glow, Ripples, Speckles, Texture, Dehaze, Pixelate, Emboss, Edge detect, Posterize and Noise, with a live preview, kept to the palette on indexed pictures. **Remove stray pixels** fills lone pixels and tiny islands.
- **A Palette menu**: **Adjust these colours** turns several chosen colours at once (hue, saturation, brightness, contrast, Spread, Reverse); **Palettes…** is a library of 30 palettes, the machines' own and pixel artists' freely published ones (DawnBringer, PICO-8, Endesga, Resurrect 64, Sweetie 16 and more).
- **Dither painting** (i, Shift+I to invert): every tool paints through a pattern fixed to the page, Bayer at every level, lines, checks or your own, and Fill can mix two colours.
- **A see-through background**: a New picture can start see-through, shown as a checkerboard, and saving asks whether to flatten it onto a palette colour, keep it see-through, or save a **sprite and a mask**.
- **Normalise the cells' colour order** (Mode menu, on the cell machines): the lower colour number is each cell's PAPER in the saved file.

**Limonite Paint: more files**
- Amiga **Workbench icons** (all four kinds), **Photoshop PSD** with its layers and Atari ST **Degas** pictures opened and saved; **Aseprite**, NEOchrome and **SHAM** pictures opened; saving straight into an **Amiga disk image**; and SHAM, Amiga hardware **sprites**, **SVG** and **PDF** exported.

**Themes**
- **Theme folders**: Default holds Limoniter's own themes; make, rename and delete your own folders and drag themes into them; one set of folders for document and window themes, shown as submenus wherever themes are offered.
- **Several backdrop pictures** in a theme: each new tab takes the next picture, which then changes every few minutes, at start, never, or **with the Audioscape's tracks** (a picture can be given to a track), shuffled or in order, fading from one to the next.
- **New theme from a picture** can link the document theme to the existing window theme that looks closest to the one it would have made.

**Fixed**
- **Colour swatches open again when clicked**: since 0.19.0 a click on a colour swatch did nothing, so a theme's colours couldn't be changed.

## 0.19.2

Released 2 December 2026.

Limoniter 0.19.2 brings the cell machines to Limonite Paint (the Spectrum, Timex, C64 and MSX with their colour clash), HAM and HAM8 pictures, the historic PC graphics cards from Hercules to VGA, crop and resize, much faster big brushes, and a Convert to that can zoom, keep a picture's shape, adjust it first, and go greyscale.

**Limonite Paint: cell machines**
- **The Spectrum, Timex, C64 and MSX** switched on, painting within their cells: choose what happens on a clash (the new colour wins, the old one stays, or the nearest), see the cell grid, paint a cell's colours directly, and view the attributes alone.
- **Their files**: Spectrum `.scr` and `.tap`, Timex hi-colour, C64 Koala, Art Studio and Advanced Art Studio, MSX `.sc2`, read and written.
- **Converting** to a cell machine keeps to its cells, with the Spectrum's BRIGHT and the C64's shared background chosen for you or by you.

**Limonite Paint: HAM and HAM8**
- **HAM6 and HAM8 pictures** are painted in true colour and turned into HAM by an encoder that finds the best base palette (quick while you paint, best when you ask: Picture, Re-encode HAM). Opening one asks whether to edit it as HAM or as true colour. **Edit HAM values** works on the values themselves.
- **Every HAM mode**: OCS HAM6 interlace, AGA HAM6 and HAM8 in lo-res, hi-res and super-hi-res, interlaced or not, each saved with its own display mode.
- **Any colour** on HAM and true colour pictures: a **Colour…** button under the colour indicator, a row of recent colours, and an eyedropper that picks the exact colour.
- While a stroke is painted on a HAM picture it shows in its own colours; the HAM result is worked out when the mouse is let go, so painting stays quick.

**Limonite Paint: the historic PC cards**
- **New presets**: Hercules (green, amber and white screens) and Hercules InColor, CGA hi-res, mode 5 and the 160x100 16-colour trick, CGA composite colour, IBM PCjr and Tandy 1000, Plantronics ColorPlus, Amstrad PC1512, Olivetti M24, EGA mono, MCGA, and VGA modes 11h and 12h.
- **PCX** files (PC Paintbrush, every kind from 1-bit to 24-bit) and **BSAVE** screen dumps from BASIC, read and written.
- **CGA composite**: a 1-bit picture shown as an NTSC monitor turns it into colours, with an artifact-colour ink that paints them.

**Limonite Paint: more**
- **Crop to selection**, **Crop to the picture**, **Resize…** (by pixels or %, keeping its shape, Nearest, Bilinear or Lanczos) and **Canvas size…** (with where the picture stays) in the Picture menu, each one undo step, keeping to the machine's limits.
- **Big brushes are much faster**: a 128-pixel brush on a 1920x1080 true colour picture went from about 9 ms a step to about 1.3 ms.
- **Shared palette** (Picture, Shared palette…): one palette made for two or more pictures, saved as GIMP, Microsoft, Photoshop or assembler palette files.
- **A palette from a file** when making a new picture or converting one, and **Greyscale** for a new picture.
- The colour box for OCS/ECS and other machines with few levels shows only the colours the machine has, in bands.

**Convert to**
- **Resize**: the picture at any size from 1/16 to 16 times, with a zoom slider beside the preview (and the mouse wheel), moved to show any part of it.
- **Keep its shape**: at Actual size and Resize, a picture keeps its shape on a machine whose pixels aren't square.
- **Adjust first**: saturation, contrast and posterize before the colours are matched, so a picture for an 8-bit machine dithers less messily.
- **Greyscale**: the picture made grey and given the greys that suit it best; on machines that pick from a set, its greys, and if you like its nearly greys such as cream and brown.
- Machines that choose their colours from a set (the BBC Micro, CGA, EGA, the Atari 8-bit) no longer pick the same colour twice.

**Themes**
- With **Also make a window theme** ticked, the window shows the window theme being made from a picture.

**Settings**
- A **Sound** page holds the Audioscape and module playback settings, and the Close button no longer runs over the box's edge.

## 0.19.1

Released 1 December 2026.

Limoniter 0.19.1 makes MOD files play in tune, adds a page for managing Audioscapes with tracker modules to find online and hear first, plays modules smoother if you like, and makes autosave work as VS Code's does. Limonite Paint can convert a picture to another machine's format.

**Music**
- **MOD files in tune**: ProTracker modules played about a sixth of a semitone sharp. They now play at the PAL Amiga's clock with ProTracker's own period table, as an Amiga (and libopenmpt) plays them.
- **Module playback** (Settings, Appearance, and a **Sound** menu in the module player): **smoother samples**, **stereo brought in** from an Amiga module's hard left and right, **8-bit hiss softened**, and **a small room** around the sound. Each can be turned on or off; with all four off a module plays exactly as the tracker played it.

**Audioscapes**
- **An Audioscapes page** in the Themes box: every Audioscape with its tracks and the themes using it. Make a new one with a name, copy, rename (the themes follow) and delete (it says which themes lose it), and give one to several themes at once. It opens at the selected theme's Audioscape.
- **Find modules online**: search Modland's archive by title, author or tracker, hear a module first, and add it to the Audioscape. Modules are the work of their authors.
- **Preview** an Audioscape, or one track, while editing it. Hearing a track or module first pauses the Audioscape that's playing, which carries on after; a preview stops when its box closes.
- **Open a theme's files**: a theme's picture, and each track (right-click), open in a tab as any file does, or show in the file manager.

**Limonite Paint**
- **File, Convert to…**: the picture in front converted to another machine's format (an Amiga picture to the Next, say) as a new, untitled picture, with the fit, dither, palette (including the picture's own) and a preview. Pixels keep the shape they had on screen.
- **Choose the part that shows**: when a picture is bigger than the page (Fill, or Actual size), scroll bars beside the preview, or dragging it, choose which part.

**Themes**
- **New theme from a picture** makes document themes; tick **Also make a window theme** for one that goes with each, linked to it.

**Autosave as VS Code has it**
- **After a delay** now counts from the last change, so a file saves once you stop typing, and the delay starts at a second.
- **Only files in the open folder**, a new choice, and a project's `.vscode` settings for saving with errors, the folder's files only, and keeping unsaved files when quitting.
- Saving on changing tab or leaving the window formats the file first if Format on save is on, and pages from the live server reload after an autosave.

**Fixes**
- **The Retro menu's tools** (the converters, sprite, tile and screen editors, sound effects, Ripper, the hardware guides, the early computers' programs) work with no file open, as do Compare, Merge, Assemblers, Compilers, the Git wizard and the colour tags.

## 0.19.0

Released 1 December 2026.

Limoniter 0.19.0 brings **Limonite Paint**, a pixel editor in the style of Deluxe Paint, with modern layers. It paints for each retro machine within that machine's limits: Amiga, PC, arcade, C64, Spectrum and Next. It opens and saves IFF, OpenRaster and the usual picture files, and makes icons and favicons too. Themes can now have a picture behind the text and music of their own, called an Audioscape, which fades as you change tabs. Every picture converter has seven more dithers. The editor adds word highlighting and completion, a proper sort, tag lists, file encryption and two more regular expression syntaxes.

**Limonite Paint**
- **A New picture box** (Tools, Limonite Paint, or File, New as, Picture) with presets for each machine: **Amiga OCS/ECS** and **Amiga AGA** (lo-res, hi-res, interlace, Super-Hires, Productivity, Extra Half-Brite, HAM), PC **CGA, EGA and VGA**, **Arcade**, **C64**, **Spectrum** and the **Next**, and a **Modern** machine for icons. Each preset shows its size, colours and pixel shape, and a **Depth** box sets the bitplanes an Amiga picture uses. A note says how the mode builds its picture: planar, chunky, or cells with attributes.
- **Layers**, with opacity, blend modes, hide, lock and merge, in an **OpenRaster** (`.ora`) file. A History panel with undo and redo.
- **Tools**: brushes you pick up from the picture (and stretch, turn, flip and keep), continuous and dotted freehand, lines, curves, and rectangles, circles, ellipses and polygons that cycle between outline, filled and both, fill, airbrush, text with a font box, and the brush selector.
- **Aids**: symmetry, a magnifier, and a grid with snap and an **isometric** option. Keys are the single letters Deluxe Paint users know.
- **Palette editing** with a colour picker held to the machine: only the levels the machine has, and its own colour list where it has one.
- **Each bitplane as its own layer**: draw on one plane, show one alone, and clear, invert, copy or swap planes.
- **Load a picture into the open picture**: open a picture while Paint is in front and choose how to fit it to the page (with a border, filled or stretched), the dither, and the palette, with a live preview. **Picture, Reduce colours** cuts a picture to a number of colours or bitplanes, and **Increase colours** adds palette places without changing how it looks. Previews have a magnifying glass.
- **Files**: IFF ILBM and PBM (keeping colour cycling, masks and other chunks), PNG, JPEG, BMP, **WebP**, ICO and OpenRaster, and a raw export for programmers (interleaved or chunky, with the palette and as assembler source).
- **Icons and favicons**: **File, Export, Icon set** makes a favicon set (a multi-size `.ico`, the PNGs, `apple-touch-icon.png`, `site.webmanifest` and the `<link>` lines to paste), a Windows `.ico` and a macOS `.icns`. Layers named for a size ("32") are used as that size.

**Dithers**
- Every picture converter (Amiga, Atari ST, C64, Retro, Next tiles and sprites, the bitplane tool and Paint) offers **blue noise**, **void-and-cluster**, **Atkinson**, **Stucki**, **Jarvis–Judice–Ninke**, **Sierra** and **Ostromoukhov** besides ordered and Floyd–Steinberg, each with a hover note.

**Audioscapes**
- **Music for a theme**: an Audioscape is a named list of music (MP3, Ogg, FLAC, WAV, AIFF and tracker modules) that any document theme can be linked to, built-in themes too. It plays while that theme is in front, **fades between themes**, and fades out for a theme with none. Turn it on in Settings, Appearance.
- **A player in the status bar**: the track's cover art, title, artist, the time and a bar to seek, **previous, pause and next**, repeat (none, all or one), shuffle, and **Pause when Limoniter isn't in front** for this session. The media keys work it, and a pause is remembered between runs.
- **Ambient tracks** can be downloaded (checked on the way) and heard first, and made into an Audioscape each. Their music is credited as "Made with Suno".

**Themes**
- **A picture behind the text** (backdrop) for any document theme, with strength, brightness, contrast, saturation, blur, tint and position, as Fill or Fit. **Keep the writing readable** holds it back until the text reads on every part. Five example themes with free pictures are built in.
- **Themes made from a picture**: View, Theme, New theme from a picture finds its main colours and makes a dark and a light theme, with readable text. Swap the background and accent, or shuffle.
- **Built-in themes are locked.** Right-click one for Edit, Use for documents and **Make a copy to change**. Backdrops survive an older Limoniter rewriting the settings.
- **A window theme to go with a document theme**: the window fades over a third of a second as you change tabs.
- **Look for a project**: a document theme of its own, and pictures behind the Project and Functions panels. A single file can have its own theme from its tab's menu.
- **One colour box** everywhere in Limoniter: a square and sliders, hex typed in any form, copy as `#hex`, `rgb()`, `$0RGB` and more, and the last colours chosen.

**Window**
- **File tabs on one row that scrolls**, with ‹ › buttons and a list of every open file; switch it off in View or Settings to wrap the tabs again.
- **Terminals kept with a project** open again with it, with their start command. Closing a project asks what to do with its tabs.
- Dialog title bars now fit their boxes.

**Editing**
- **Every copy of the word at the cursor** is marked in the view and the document map. **Word completion** from the file and the other open files (Ctrl+Space, or as you type).
- **Sort lines** by a column range or a delimited field, with more keys, as numbers or by length, plus Remove duplicate lines, Delete blank lines, Reverse and Shuffle.
- **Tag lists** (View, Panels): lists of things to insert with a double-click, such as HTML tags, entities and keywords. A list is a plain file, and a project can have its own.
- **Encrypt with a password** (File, This file): AES-256-GCM, with the key from Argon2id. The password is asked for when the file opens and is never kept.
- **Regular expression syntaxes**: Find and Replace can read Perl (as before), **UltraEdit** (`%`, `^p`) or **Unix** patterns.
- **Comparing**: folder comparisons can **ignore changes older than** a time, **update as files change**, and **choose what the AI changed** since the last copy.

**Fixes**
- **Language servers found outside the PATH**, such as an npm install, so Intelephense is no longer reported as missing when it's there. When a server is installed but fails, the bar says why.
- **The update check** runs at each start, and every six hours while Limoniter is open.
- **Kickstarts** are read from MAME zips, including ROMs split into chips.
- The cursor no longer vanishes in dialogs over Paint.

## 0.18.1

Released 28 November 2026.

Limoniter 0.18.1 fixes the Files changing panel on macOS.

**Files changing**
- **On a Mac**, a file that's saved is marked as changed, not as new, and a file written and deleted at once shows as deleted. Changes made before the panel opened no longer appear in it.

## 0.18.0

Released 28 November 2026.

Limoniter 0.18.0 makes Limoniter the place where Claude Code and Codex work. Both run in a panel beside your files, and both work with `claude` and `codex` in the terminal. Each edit is a diff to accept or change. Both can work on one project at once, with Limoniter as referee. 0.18.0 also adds tools for writers: rhymes, a thesaurus, metre, and song lyrics for Suno. Colour tags can now be named, a colour picker writes colours the way an Amiga, a Spectrum or a web page expects them, and a Greaseweazle reads and writes real floppy disks.

**AI agents**
- **The AI agents panel** (View, Panels; Tools, New AI agent session): Claude Code or Codex working on the project from a side panel, as in VS Code. Choose the permission mode, the model and the effort, and change them as it works. The transcript shows its answers as Markdown, its thinking and each tool it uses, folded. `@` mentions a file, a message typed while it works waits its turn, and Stop interrupts. Sessions run side by side as tabs, and past ones can be carried on.
- **Each edit opens as a diff** in the editor: Accept, Reject, or change the text first and then Accept. Commands ask **Allow once**, **Allow for this session** or **Refuse**.
- **Codex** with its own permission levels (Read only, Ask before changes, Workspace write, Full access), its own models and reasoning effort, and a tool server from Limoniter that gives it the problems, the open file, the selection and the open tabs.
- **Claude Code in Limoniter's terminal** connects by itself, as it does with VS Code: its proposed edits open as a review tab (Accept with Alt+A, Reject with Alt+R), it sees what you select and the problems the language servers have found, and **Edit, Mention in Claude Code** puts the file and the selected lines in its prompt.
- **In WSL**: on Windows the panel finds Claude Code and Codex in your WSL distributions too, and runs them there on your project, with every path translated both ways.
- **A copy of its own**: a session can work in its own Git worktree, so it can't disturb your work or another agent's. **Review and merge** shows what it changed and merges it back with Limoniter's three-way merge. **Ask the other to review** hands the changes to the other tool to look over.
- **Claude Code and Codex together** on one copy: files and folders can be **claimed** for a session (by you, from the Explorer, or by the agent), and another session's edits there are refused with a message saying who has them. **Builds and tests wait their turn**, one at a time across sessions. A **task board** hands out tasks for the sessions to take.
- **Usage** (Tools, Usage of AI tools): what Claude Code and Codex have used today or this week, by tool and model, counted from the tools' own logs so that sessions in a terminal count too. It also shows the plan's five-hour and weekly limits with their reset times, and the sessions running now with their tokens and how full their context is.
- **Files changing** (View, Panels): the project's files as they change, newest first, each marked **You**, an agent's name, or **Elsewhere**.

**Opening files from a terminal**
- `limoniter notes.txt:42` opens the file in the Limoniter window already open, at that line; `--new-window` gives it a window of its own, and `--wait` waits until it's closed, so Limoniter can be Git's editor (`git config core.editor "limoniter --wait"`).
- In Limoniter's own terminal the command reaches that terminal's window. The Windows installer can add it to PATH for every terminal.
- In WSL, a small `limoniter` script (offered when a WSL terminal opens) runs the Windows Limoniter with the paths turned into Windows' form.

**Writing**
- **Words** (Tools, Words): rhymes for the word at the cursor (Ctrl+F7) and a thesaurus (Shift+F7), both kept in the program, so nothing is downloaded. Syllable counts beside each line, the stress and metre of a passage ("iambic pentameter"), haiku and limerick checks, and repeated words, filler words and adverbs marked.
- **Song lyrics** (File, New as, Song lyrics): section tags such as `[Verse]` and `[Chorus]`, coloured, folded and offered as you type, a style box kept in the file, Suno's length limits shown as you write, and the syllables and rhyme scheme of each section in the margin.

**Colours**
- **Colour tags of your own**: tags with a name, a colour and a key of your own ("To check", "Slow"), kept in your settings or with the project. The six can be renamed, and the tag menu is now in View.
- **A colour picker** (Tools, Ctrl+Alt+K, or More… on the swatch beside a colour) that writes the colour in the file's own form: hex, rgb(), hsl() or oklch() for the web, `$0RGB` and AGA's halves on the Amiga, INK and BRIGHT on the Spectrum, and the palettes of the C64, CPC, Next, Atari ST and others, each machine's nearest colour shown. It has a contrast checker and an eyedropper for anywhere on the screen.

**Floppy disks**
- **Greaseweazle**: read and write real floppy disks through a Greaseweazle USB controller. **File, Open from a floppy disk** reads an Amiga, PC, Atari ST, Commodore 1541, Apple II or BBC disk (or any of the 159 kinds its `gw` program knows, or raw flux) and opens the image in the disk browser, with a progress bar by track and the sectors that couldn't be read. **File, Write to a floppy disk** writes an image back, read back to check. **Retro, Greaseweazle** also cleans the heads, measures the drive's speed and erases a disk, and **Set up Greaseweazle** installs the tools, tests the connection and updates the firmware.

**Retro**
- **Set up the Amiga** (File, Run on): downloads the emulator, finds your Kickstarts (Amiga Forever's too) or uses the free AROS, and sets F9. Amiga programs then run in Limoniter's window, booted straight into them.
- **Watchpoints**: stop when an address is read or written, or when its value changes, rises or falls. **Conditional breakpoints**, with hit counts. Both work on the built-in machines, the Amiga debugger, ZEsarUX and VICE.
- **The trainer** (Run on, Trainer…) finds where a game keeps its lives or score, and freezes them.
- A **debug console port** on each built-in machine shows what a program writes to it in the Output panel.

**And**
- With no project open, the Project panel lists the **recent projects** to open.
- **File, New as**: RGC BASIC and Turbo Rascal are under **Any machine** with the assemblers, the ZX Spectrum demo is with the Spectrum, and C has a sub-menu of its own, plain C first.

## 0.17.1

Released 27 November 2026.

Limoniter 0.17.1 lets you install an emulator for Limoniter's window straight from F9, lets you change what F9 remembers, and offers a new Amiga C project from File, New as.

**Emulators in Limoniter's window**
- **Install from F9**: when a machine's "in Limoniter's window" choice is greyed out because limoniter-retro or its core isn't downloaded, the **Run on machine** box has a button that downloads what's missing in one go ("Install limoniter-retro and the PUAE core").

**F9**
- **Where F9 runs programs**, in Devices and emulators: each machine F9 remembers, with **Change** and **Forget**. Before, undoing "Always run there" meant editing the settings file.

**And**
- **File, New as, Amiga** offers **New Amiga C project…** beside the single files.

## 0.17.0

Released 27 November 2026.

Limoniter 0.17.0 runs emulators inside its own window, adds an SSH terminal, groups the Functions panel by class, and gives F9 three more machines: CP/M, the Agon Light and the Neo6502.

**Emulators in Limoniter's window**
- Machines run in a **panel beside your file**, docked like the built-in ones: the Spectrum (Fuse), C64 and the other Commodores (VICE), the Amiga (PUAE), Mega Drive, Master System and Game Gear (Genesis Plus GX, PicoDrive), Atari 2600 (Stella), and more, through libretro cores.
- **Keys, joypad and mouse** go to the machine; **Reset**, **Save state** and **Load state**; and a **memory view** of the machine as it runs.
- **F9's Run on** offers each machine "in Limoniter's window", and remembers it if you like.
- **Get an emulator** downloads the cores, and the small helper program that runs them, **limoniter-retro**: a separate GPL project, so Limoniter itself stays Apache-2.0.

**F9 on more machines**
- **CP/M**: Z80 source at 100h (or saying `; machine: cpm`) is built as a .COM and run in **RunCPM**, in the Terminal panel.
- **Agon Light**: BBC BASIC runs in **fab-agon-emulator**, from an SD card folder made for the run.
- **Neo6502**: 6502 code runs in its **emulator**, loaded at its address.

**Code**
- **The Functions panel by class**: each function under the class it's in, the rest under Not in a class; **Order** as in the file, A to Z, or private A to Z then public; private ones marked; classes fold; hovering shows the signature.
- **Project and Functions in one strip** (View, Panels, Stack Project and Functions): one above the other, with a divider to drag.
- **An SSH terminal**: SSH: and a server's name in the terminal's **+**, File, **Open a terminal on a server (SSH)**, and **Open a terminal here** in a remote project. It uses SFTP's saved servers, logins, keys and host key checks, and the server's terminal follows the panel's size.

**Projects**
- **Open the last project when Limoniter starts** (Settings, Files, and on the start page).
- **Always shown**: files and folders the recency slider never hides (README.md, src/main.rs, docs/, *.toml), in Project settings, Files, or with **Always show** in a right-click in the Explorer and the Project panel.

**And**
- **Dialogs can be moved**: About and the other boxes in the middle of the window can be dragged.
- **File, New as**: OpticBASIC is with the ZX machines.

## 0.16.4

Released 23 November 2026.

Limoniter 0.16.4 puts Code and Retro on the menu bar, adds File, Export and a choice of shell for the terminal, starts npm's tools on Windows, and fixes a crash, the window size slider and Settings' widths.

**Menus**
- **Code** and **Retro** on the menu bar, as the ribbon has them. **Tools** keeps what's for any file.
- **File, Export**: Code as a picture, a tape's sound (WAV), and the tokenised BASIC programs.
- What works on plain text (tokenising as BASIC, reformatting, Format document) is greyed out while a file shows as a notebook, a table, the data viewer or a picture.
- **ROT13** and **ROT26** in Edit, Change case.

**Windows**
- npm's programs, such as **Intelephense** and **Prettier**, start now: Windows said they weren't found.
- The terminal's **+** offers PowerShell, Command Prompt, Git Bash and each **WSL** distribution, and keeps the one you choose.
- Downloaded tools (the PHP and JavaScript debuggers) are put in place even when a virus scanner holds the new files for a moment.

**Notebooks**
- **Code as a picture** on a notebook crashed Limoniter: it uses the chosen cell now, and a picture too big to draw is refused instead.
- **Convert a number** works on what's selected in a cell.
- The example notebook shows its **Install** button when pandas or matplotlib is missing, and installing a Python kernel adds pandas and matplotlib.

**Fixes**
- **Window font and size**: the window keeps its size while the slider's dragged, taking the new size when it's let go.
- **Settings**: rows that were wider than the box wrap onto a second line.

## 0.16.3

Released 22 November 2026.

Limoniter 0.16.3 installs packages into a notebook's kernel from the notebook itself, makes installing a Python kernel work on Windows, and tidies two menus.

**Notebooks**
- **Install packages into this kernel** (the Kernel menu): type the names, such as `matplotlib` or `pandas==2.2`, and they're installed into the kernel's own Python (with `%pip install`) or R, with the output shown as it comes and a Stop button.
- **Install x** under a "No module named 'x'" error installs the package it needs (`cv2` is opencv-python, `PIL` is pillow, `sklearn` is scikit-learn and so on), then offers to run the cell again.
- **Install a kernel** now works on Windows, where the commands failed in PowerShell. The kernel is registered so Jupyter finds it too, and the notebook picks it up by itself when it's ready.
- **Interrupt** stops a running cell on Windows, where ipykernel ignores the interrupt message Limoniter sent.

**Menus**
- **File, New as** starts with the three kinds you chose last.
- **Spectrum GRAPH mode** and **UDG pictures** are in Tools, ZX Spectrum and Next, not Format, Tokenised BASIC.

## 0.16.2

Released 22 November 2026.

Limoniter 0.16.2 makes the Explorer's recency slider quick on big projects, opens links again, puts the licences behind a button in the About box, and adds example notebooks.

**Fixes**
- **The recency slider is quick on big projects**: it no longer reads every file under every folder. Each folder's own files are ranked by their dates, and its subfolders by the folder's own date, as the folder is shown.
- **Links open again**: the About box's GitHub link and the tools' website links did nothing when clicked.
- **Project settings**: each tab fills the window, so making it taller shows more, not empty space.

**Small additions**
- **Example notebooks**: File, New as has a Python notebook and an R notebook to try a kernel with. They show printed text, a result, a table, a plot, an error with its traceback and, in Python, `input()` answered in a box.
- **Licence information** in the About box opens the licences of Limoniter and of the work it's built on, in a tab to read.

## 0.16.1

Released 22 November 2026.

Limoniter 0.16.1 gives projects a settings window of their own, reads VS Code's project settings, colours CSV columns and queries their rows, checks the spelling in code, and can put the tabs down the side, with a toolbar of your own buttons.

**Projects**
- **Project settings**: one window, from the gear on the Project panel or File, Project, Project settings, for everything a project keeps:
  - files and folders to hide, or to leave out of search and Go to file;
  - the indent, line endings, encoding and formatter;
  - autosave;
  - the `.env` file, the Python environment and the working folder;
  - which language servers run;
  - file colours and templates;
  - only what you change is written, in the `.limproj` or in `.limoniter/project.json`, so it can go into Git.
- **VS Code's project settings**: a folder's `.vscode` is read as VS Code reads it:
  - `settings.json` gives the project its exclusions, indent, formatters, autosave and the rest;
  - `tasks.json` adds its tasks, and `launch.json` its debug setups;
  - the extensions it recommends are offered;
  - `.code-workspace` files open as projects;
  - Import into Limoniter makes them the project's own.
- **The recency slider** now hides git-ignored files too, and counts a new file as the newest at once.

**Editing**
- **Rainbow CSV**: each column of a CSV or TSV file in its own colour in the text view. **Query the rows** asks for some of them in SQL's words (`SELECT`, `WHERE`, `GROUP BY`, `ORDER BY`, `COUNT`, `SUM`…), and the answer opens in the data viewer, worked out in the background.
- **Spell checking for code**: only comments and strings, and if you like the words in names (`getHTTPResponse` is get, HTTP, Response), with a word list kept per project and the words programmers use already known.
- **Tabs down the side**, grouped by folder, and a **toolbar** under the menus with the buttons you choose.

**Web**
- **ESLint** runs beside the TypeScript server in projects that use it, with its fixes in Quick fix.
- **Debug an npm script** from Tools, Tasks or the Debug link beside each script in `package.json`.
- Autosave's "when another tab or panel is chosen" now notices the Explorer, Search, Output and the terminal too.

## 0.16.0

Released 22 November 2026.

Limoniter 0.16 is a release for modern coding: Jupyter notebooks, Python and R as their users expect them, Node and React, PHP's own tools, a data viewer, a database browser, one Tests panel, `.http` request files and Docker Compose, each built on the language servers, debugger and tasks Limoniter already has.

**Jupyter notebooks**
- **`.ipynb` files open as notebooks**:
  - code cells are edited in place with their language's colours, and Markdown cells are shown as they read;
  - outputs show below each cell: text with terminal colours, PNG, JPEG and SVG pictures, plots, pandas tables as a grid, and errors with their traceback;
  - run a cell, all, above or below, interrupt and restart, all with Jupyter's keys (Shift+Enter, A, B, D D, M, Y);
  - a notebook is saved exactly as Jupyter saves it, and Git compares it cell by cell;
  - File, New as starts a Python or an R notebook.
- **Kernels with nothing else installed**: Limoniter speaks Jupyter's protocol and ZeroMQ itself, finds the kernels Jupyter knows of (Python's ipykernel, R's IRkernel and any other), and offers to install one when there's none.
- **The Variables panel** lists what a notebook's kernel holds, as RStudio's Environment pane does. Double-click a pandas or R data frame to open it in the data viewer.

**Python and R**
- **Environments**: a project's virtual environments (venv, uv, Poetry, conda) are found, and the one in use shows in the status bar, where a click picks another or makes one. F9, the debugger, pytest, the language server and the kernels all use it.
- **A Python and R console** beside the editor. Ctrl+Enter sends the line or the selection, as RStudio does, and plots are kept to step back through.
- **`# %%` cells** in ordinary scripts get Run cell and Run above links, as in VS Code.
- R's languageserver, and R Markdown and Quarto previews with Knit / Render.

**Data and databases**
- **A data viewer** for `.xlsx` workbooks (read by Limoniter itself), JSON lines, query results and data frames:
  - millions of rows, sorted, filtered and summed up column by column;
  - copied as a spreadsheet copies them, or saved as CSV;
  - View, Open in the data viewer shows a CSV file there too.
- **A database browser** for SQLite, PostgreSQL and MySQL/MariaDB, through Limoniter's own clients with TLS:
  - the Database panel shows schemas, tables and columns;
  - double-click a table for its rows;
  - in a `.sql` file, **Ctrl+Enter** runs the statement at the cursor, and an error is marked at its place;
  - passwords are kept only in the system's keychain.

**Node, React and the web**
- npm, pnpm, yarn or bun, as the project's lock file says. **F9** starts a front-end's dev server (Vite, Next and the rest) and opens the page. Node is debugged with js-debug.
- JSX and TSX coloured and laid out properly, with components in the outline.
- **Emmet**: `ul>li.item*3` and Tab, in HTML, JSX, Vue, Svelte, PHP templates and CSS.
- **`.env` files**: values hidden until you look, a warning when one isn't left out of Git, and given to tasks and F9.
- **`.http` request files**, as VS Code's REST Client has them:
  - Send request above each request;
  - the response laid out;
  - variables, environments, values taken from an earlier response, and cookies.
- **Docker Compose**: a Containers panel with each service's state and ports. For each service: up, down, restart, rebuild, logs and a shell.

**PHP, tests and tidying**
- PHP: Intelephense or Phpactor, Composer's commands as tasks, debugging with Xdebug, and php-cs-fixer.
- **One Tests panel** for pytest, Jest, Vitest, PHPUnit, R's testthat, `cargo test` and `go test`: run one, a file's, the failed ones or all, with each failure marked at its line.
- Formatters kept in the project (`node_modules/.bin`, `vendor/bin`, `.venv/bin`) come first, and R is formatted with styler.
- **Outdated packages**: what npm, pip, Composer and R have newer versions of, in one table, updated as tasks.

**Projects and files**
- **A recency slider** at the bottom of a project's Explorer: show only the newest 25% (or any share) of the files, with how many are shown and hidden. The order is unchanged.
- **A project's own file templates**, in File, New as, with blanks filled in, and folders of templates making several files at once.
- **Autosave as VS Code has it**:
  - after a delay (from 1 second), when you change tab, or when the window loses the focus;
  - it can leave alone files with errors;
  - **hot exit**: Quit doesn't ask about unsaved files, and they come back next time.
- File, **Close all** and **Close the others**, also on a tab's right-click menu.

**Windows**
- No more consoles flashing up and taking the focus when Limoniter starts a program.
- Every system dialog now stays in front of Limoniter's window, so a click can't hide one.

## 0.15.0

Released 21 November 2026.

Limoniter 0.15 is a release for retro coders: the whole 680x0 family, How To Code for the ZX Spectrum and a games chapter for the Amiga, the ZX80, the Vectrex and three of the first computers ever built, the Sinclair QL, five more machines for F9, structure templates for the hex view, tape audio, and Limoniter updating itself.

**The 680x0 family, complete**
- Limoniter's own assembler and disassembler now take every 680x0: the **68010, 68020, 68030, 68040, 68060 and CPU32** as well as the 68000 and 68008, the **68881/68882 maths coprocessor** with floating-point constants in every size, and the **68030's and 68851's MMUs**. `MACHINE 68020` (or `MC68030`, `FPU 1`, `OPT P=68020/68881`), or a setting, chooses; an instruction a processor hasn't got is refused, naming the one that has. Everything matches vasm byte for byte, and every opcode the disassembler reads assembles back to the same bytes.
- **Warnings as vasm gives them**: `moveq #143,d7`, an offset that changes sign, an immediate too big for its size, all shown beside their lines without stopping the build.

**How To Code**
- **How To Code: the ZX Spectrum** (Help, and Tools, ZX Spectrum and Next), a second guide by Comrade J and Mnemonic of Share and Enjoy, CC0: 14 chapters on the 48K, the 128K and the Next, from contended memory and the floating bus to border effects timed to the T-state, masked sprites, beeper and AY music, paging, and the Next's copper, Layer 2 and sprites, with 19 examples (and Catch, a small whole game), each run on Limoniter's built-in Spectrum, in Fuse and in ZEsarUX.
- **Chapter 17 of How To Code v8, Writing games**, built round Gem Cave, a small whole Amiga game: eight-way scrolling over a tile map, sprites and bobs, collisions, the CD32 pad, sound effects over music, and staying friendly to WHDLoad, each example run on Kickstart 1.3 and 3.1, a 68020, a 68040, an A1200 and a CD32.
- Both guides read like a book in Limoniter: the contents page links every chapter, a link turns the page in the same tab, a bar at the top has Back, Forward, Contents and Close (Alt+Left and Alt+Right work too), and the examples' names open them.

**New machines**
- **A built-in ZX80**, its picture going blank while a program runs as the real one's did, with `.o` files loaded, saved, listed and tokenised, and File, New as, ZX80 BASIC.
- **A built-in Vectrex**: its 6809, VIA and AY, and the vector screen drawn as glowing lines that fade like phosphor, with breakpoints and stepping; you choose its BIOS once.
- **Early computing** (Tools): the **Manchester Baby** (1948), with Kilburn's first program; **EDSAC** (1949), its real Initial Orders reading your source as paper tape, with Wilkes's table of squares; and the **PDP-8** (1965), with its front panel and Teletype, PAL source and paper tapes.
- **Sinclair QL programming**: QDOS programs with their headers, microdrive cartridges made and browsed, and F9 into sQLux, Q-emuLator or MAME.
- **F9 on more machines**: the **Amstrad CPC**, **Apple II**, **Atari 8-bit computers**, **Atari 7800** and **SNES**, with their emulators found or installed for you.
- **Control hints** on every built-in machine, with keys you can change and a Kempston joystick on the Spectrum.

**Tools**
- **Structure templates**: a Structure panel beside the hex view names a file's fields, colours their bytes and follows the cursor both ways; 16 formats built in (Amiga hunks, IFF, ADF, TAP, TZX, D64, PNG, ZIP, ELF and more), and templates of your own in a simple language.
- **Tape audio**: Spectrum, CPC, ZX80 and ZX81, Commodore, BBC and MSX tapes made into the sound of the tape (WAV), to load on a real machine.
- **PHP tools** (Tools, PHP): short tags made long, the "headers already sent" fixer, `array()` to `[]`, a PHP 7/8 upgrade check, old files made UTF-8, `php -l` on save, and F9 serving a page.
- **TRSE** (Turbo Rascal) and **RGC BASIC**, coloured and run with F9.
- **Open a ZIP, or a web address, as a project.**
- The **68000 disassembler** reads real demos properly (since 0.14.4), and Limoniter's Spectrum now keeps the Z80's H'L' right in snapshots it hands to other emulators.

**Limoniter itself**
- **Limoniter updates itself**: Help, Check for a newer Limoniter offers Install now, checking every download against the release's signed list first, and it never restarts with unsaved work. The previous version is kept, to go back to. (Copies before 0.15 need one last download by hand.)
- **A portable Windows download**: unzip `Limoniter-…-Windows-portable.zip` anywhere, and it keeps everything in a folder beside itself.
- **Menus and boxes follow the window**: a menu that had to scroll in a small window now grows again when the window does.
- **Settings** has the shortcut everyone expects, **Ctrl+,** (Cmd+, on a Mac), and **File, Quit** is there with **Ctrl+Q** (Cmd+Q). The About box says what Limoniter is today, and its scroller bends each letter round the wave, as demos did, apostrophes and all.

## 0.14.4

Released 21 November 2026.

Limoniter 0.14.4 fixes the 68000 disassembler on real Amiga demos, and gives a project's Explorer filters, colours and a sense of what's being worked on.

**The 68000 disassembler, put right on a real demo**
- A demo such as SAE's MULater now comes back from its source exactly: the same program, with every relocation, through Limoniter's own assembler and through plain vasm. Before, `/*` inside one of a demo's tables was taken as the start of a comment in Limoniter's assembler, and the check that followed turned correct instructions into bytes and lost relocations, so the rebuilt program could crash.
- Pointers to bitplanes, buffers and tables are no longer followed as code, so there are no more pages of `ori.b #0,d0`; tables of numbers are no longer shown as text.
- Copper lists come out as `dc.w` pairs with the custom chips' register names, their WAITs and SKIPs explained; interrupt and exception vectors are named.
- A big disassembly is much faster: MULater's takes 0.4 seconds instead of 18.

**Projects**
- **Hide what you don't need:** right-click a folder in the Explorer for Hide this folder, or a file for Hide .o files; hidden things also leave Go to file and searching, and come back from the project's settings or with Show hidden items. When you open a folder with build or dependency folders (`node_modules`, `target`, `build`…), Limoniter offers to hide them.
- **Recently edited files stand out:** in the Explorer's A–Z list, a file edited lately has its name in bold with a dot whose colour says how lately (today, this week, this month), and folders holding them are marked too. It goes by Limoniter's saves and Git's history, so a fresh clone doesn't light up everything; choose the time span from the Explorer's menu.
- **Colour this file:** right-click a tab to give a file a tint (blue, green, amber, red, rose, violet) or a theme of its own, so several files of the same kind are told apart at a glance; rules can colour a folder's files or a pattern (`admin/`, `config/production.php`). Kept with the project.
- **Open recent, with Projects and Files apart:** File › Open recent and the start page show recent projects first, and a Files tab with files grouped by the project they belong to; a project's file opens its project too.

## 0.14.3

Released 21 November 2026.

Limoniter 0.14.3 fixes boxes and menus that didn't fit the window, takes Limoniter's own assembler beyond the 68000, and gives the About box a demo screen.

- **Boxes and menus fit any screen.** A box taller or wider than the window used to be cut off with no way to reach the rest; now it stays on the screen and scrolls, with its OK and Cancel buttons kept in sight below. Menus longer than the window, such as File › New as and its sub-menus, scroll too, and a menu from the menu bar opens below the bar. This applies to every box and menu in Limoniter, and new ones get it automatically.
- **The 68008, 68010, 68020 and 68030 in Limoniter's own assembler and disassembler.** `MACHINE 68020` (or `MC68020`, `OPT P=68020`) in the source, or a setting, chooses the processor. The 68020/030's addressing modes (scaled indexes, memory indirect), bit fields, CAS, CHK2, 64-bit multiply and divide, PACK and the rest assemble to exactly vasm's bytes, and the disassembler reads them back for an A1200's or A4000's programs. An instruction a processor hasn't got is refused, naming the one that has it. The maths chips, the MMU and the 68040/060's own instructions come next.
- **Cycle counts beside 68000 code**, as for the 6502, Z80 and 6809, and the Sinclair QL's 68008's counts.
- **Four 68000 mistakes put right:** `bra.l`, `tst.w a0` and `cmp #n,x(pc)` are 68020 instructions and are now refused for a 68000 (as vasm refuses them) instead of being quietly assembled as something else; `move ccr,d0` now gives the right bytes; and a PC-relative offset out of reach is refused.
- **The About box** opens with an 80s demo screen: the Limoniter logo over bouncing copper bars, and a sine scroller saying what Limoniter is.
- A test that couldn't run on Windows (it needs a Unix shell) no longer stops Windows' checks.

## 0.14.2

Released 21 November 2026.

Limoniter 0.14.2 is for Amiga programmers above all: new C projects with their makefiles kept up to date, locale catalogs, Workbench icons, the AutoDocs in a window, AmigaShell scripts, GNU as, and Shell programs run on your own computer with vamos. It also installs Boriel's ZX Basic for you, puts File, New as into sub-menus with the modern languages, and brings everything from 0.14.1, which was never published.

**Amiga C**
- **New Amiga C project** (Tools, Amiga, or Project) makes a folder from a template: a Shell or Workbench program for AmigaOS 1.3 or 3, a ReAction program for 3.2, an MUI 5 program, or a multilingual program with its catalog. It comes with makefiles for amiga-gcc, vbcc and SAS/C, a Workbench icon and build tasks.
- **Makefiles kept up to date:** as you add, rename and delete C files, Limoniter rewrites only its own part of each makefile, choosing the maths library when you use floating point. F9 builds the way the makefiles do.
- **Import an Amiga C project** sorts a folder of sources, headers, guides, icons and SAS/C's files, and adds makefiles only where there are none.
- **Locale catalogs:** FlexCat's `.cd` and `.ct` files are coloured and checked against each other (missing strings, lengths, `%` commands, Latin 1), and Limoniter writes the `.catalog` files and the strings' header itself, or with FlexCat.

**Workbench icons and vamos**
- **`.info` files are shown as their pictures**, normal and selected, whichever kind they are: the original icons, NewIcons, GlowIcons and OS 4's PNG icons. **Workbench icon…** changes the kind, default tool, stack, position and tool types, and an icon you don't change is saved byte for byte.
- **An icon for every program F9 builds**, if you want one, from Limoniter's own or one you choose.
- **vamos** (from amitools) runs AmigaShell programs and scripts on your own computer, with their output in the Output panel. Limoniter offers to install it, and SAS/C can build through it.

**Reading and writing Amiga code**
- **AutoDoc reader** (Tools, Amiga): the NDK's autodocs, and MUI's if you point to them, in a window beside your source. Right-click a function to jump to its explanation.
- **AmigaShell scripts are coloured** (the Startup-Sequence, `.key` and `.bra` lines, IF, SKIP and LAB), with their labels in the outline.
- **GNU as's 68000 dialect** (m68k-amigaos-as) is coloured and used to build. Source written for one assembler is never handed to another, and a project can choose its own.

**Also new**
- **Boriel's ZX Basic installed for you:** when zxbc isn't found, F9 and the Compilers box offer to install it: the ready-made build from boriel.com on Windows and Linux, or a private Python environment elsewhere.
- **File, New as is in sub-menus** by machine, with **Modern languages**: an HTML page, CSS, JavaScript, TypeScript, JSON, Python, C, C++, Rust, Go, Java, C#, PHP, Ruby, Lua, shell, PowerShell and batch scripts, SQL, YAML, TOML and XML.
- **Plain HTML is recognised as HTML** when a file has no name to go by, rather than as Svelte.

**From 0.14.1**
*Emulators*
- **Get an emulator** now installs MAME on Windows, from its GitHub releases, along with Hatari, XRoar, WinUAE, BlastEm, Fuse, BGB, Gearsystem, Gearcoleco and TIC-80. On Linux it adds Mesen, TIC-80 and SameBoy, and on a Mac BlastEm, Gearsystem and FCEUX. The Mac commands for Stella, mGBA and ZEsarUX, which no longer worked, are put right.
- **Emulators you unpack yourself are found:** in a folder at the top of a drive (`C:\MAME`), and as a program straight inside Downloads or the Desktop, as MAME's own unpacker leaves it.
- MAME's link now goes to its GitHub releases, as its website isn't answering.

*For 6809 and Dragon programmers*
- **Cycle counts beside 6809 and 6309 code**, as for the 6502 and Z80: every opcode and indexed mode, from Motorola's and Hitachi's figures. The 6309's counts are given for its native mode or its 6809 mode, as the source sets with `PRAGMA 6309` or `LDMD`. They show in the status bar and on hover, and selected lines are added up.
- **F9 to a Dragon DOS disk:** with `; run from: disk`, or the choice in XRoar's settings, the program goes on a disk made for the run, and XRoar starts with it in drive 1 and `RUN"NAME.BIN"` typed. A `.vdk` disk you open runs with F9 too, and files on a Dragon DOS disk can be renamed.

*Also*
- **Debug settings kept:** the program, arguments, folder and debugger chosen for each file are kept for next time. A project's files keep them with the project, so they move with it; other files keep them in Limoniter's settings.
- `limoniter --version` (or `-V`) prints the version with no window. An option Limoniter doesn't know is now refused with the usage, rather than opened as a file.
- F9 says "A program was made" for an Amiga program or another assembler's program, instead of calling it a tape. Its problem count is translated too.

## 0.14.0

Released 20 November 2026.

Limoniter 0.14 is a workshop for the older machines as much as an editor. How To Code v8, the Amiga demo coders' guide, is rewritten, tested and built in. An Atari 2600, a ZX81 and a Jupiter Ace are built in beside the Spectrum. You can now build for the Game Boy, the NES, Sega's consoles and the ColecoVision, compile Boriel's ZX Basic and C for the retro machines, and debug Amiga code in Copperline, stepping backwards as well as forwards. Crunched Amiga files are unpacked. For everyday work there's a start page, an optional ribbon, Mermaid diagrams and PDFs from Markdown, SFTP and FTP projects, and VS Code extensions' themes and grammars.

**How To Code v8**
- **The Amiga demo coders' guide of 1993, rewritten** for today's tools and released as CC0. It has 18 chapters: the startup, interrupts, the copper, the blitter, the display, AGA, chunky to planar (processor, blitter and Akiko), input, sound, 3D vectors, the processors from the 68000 to the 68060, loading and memory, debugging, releasing and further reading. Open it from **Help** or **Tools, Amiga**.
- **Every fact checked** against the Hardware Reference Manual and the NDK 3.2. Its 31 example programs were run on emulated A500s (Kickstart 1.3 and 3.1), faster processors, A1200s and a CD32, both ways, each giving the machine back. Where v7 was wrong, it says so.
- **One startup for every demo**: it takes the machine, or keeps the system running so files can load, chosen by one setting. It puts back everything it changed, the audio filter and AGA's BPLCON4 included, and can check for AGA first.
- **File, New as, Amiga demo** starts from the guide's startup, all in one file. **Copy How To Code's examples to a folder** puts them in a project of your own.
- `limoniter --assemble SOURCE OUTPUT [NAME=VALUE…]` builds an Amiga program from the command line, as F9 does.
- The guide is on limoniter.com too, and the Markdown preview now follows links to files beside a page and shows their PNG and SVG pictures.

**Built-in machines**
- **An Atari 2600**, beside Stella and MAME: a cycle-exact 6507 with every undocumented opcode, the TIA's picture and sound, the RIOT, and bank switching from 2K to F4, FA, E0, E7 and 3F. Debugging works at the source line, and its frames match MAME's pixel for pixel.
- **A ZX81**, its picture made by the Z80 as on the real one, in SLOW and FAST modes. It runs `.p` files, BASIC tokenised from text, and machine code in a REM.
- **A Jupiter Ace**, with redefinable characters, tapes and Forth typed in.
- The ZX81's and Ace's ROMs aren't Limoniter's to give away: choose your own once, and it's checked by its CRC.

**New machines to build for**
- **Game Boy**: the SM83 in RGBDS's syntax, cartridges made as rgbfix makes them, and F9 in SameBoy, mGBA, Gambatte, BGB, Mesen or MAME.
- **NES**: iNES and NES 2.0 files, run in Mesen, FCEUX, Nestopia or MAME. The 65C02, the HuC6280 (PC Engine) and the SNES's SPC700 are assembled and disassembled too.
- **Sega Mega Drive / Genesis**: its ROM header and checksum fixed, run in BlastEm or MAME. The starter has the Z80 play a note.
- **Sega Master System, Game Gear and SG-1000, and the ColecoVision**: their cartridge headers and checksums written, run in Emulicious, Gearsystem, Gearcoleco or MAME.
- **PICO-8 and TIC-80 carts**: their sprite sheet, map and sounds shown beside the code, and F9 runs them.
- Each has a starter under **File, New as**.

**Compilers**
- **Boriel's ZX Basic**: coloured, its SUBs and FUNCTIONs in the outline, completion and hover, and F9 compiling to a tape and running it.
- **C for the older machines**: cc65, llvm-mos, z88dk, SDCC, SGDK, vbcc and amiga-gcc found, with starters. Their errors are marked on their lines, and F9 compiles and runs the result. SAS/C sources are built with amiga-gcc or vbcc through a compatibility header.

**Amiga**
- **Copperline**, the cycle-driven Amiga emulator, joins FS-UAE and WinUAE. F9 boots the program straight away. With copperline-ctl, it's debugged at your source lines, with **Step back** (Shift+F10), memory, a CPU profile by line, and its warnings about chip misuse and self-modifying code.
- **Crunched files unpacked**: PowerPacker, Imploder, StoneCracker, CrunchMania and ByteKiller, as data or as programs. Programs are rebuilt with their hunks and relocations. Disassemble shows the real code, and **Save the decrunched program** writes it out.
- The 68000 assembler now refuses the 68020's forms (`MULU.L`, `TST` of a PC-relative address and the like) instead of quietly making different instructions.

**Tools for retro work**
- **Tile map and level editor**: characters, tiles and maps for the C64, the Spectrum and 1 to 8 bits a pixel. It reads and writes CharPad projects (versions 5 to 9), and writes maps out as source.
- **Raster and copper designer**: bars and splits dragged on a picture of the screen, made into an Amiga copper list, C64 raster interrupts or Atari ST Timer B code.
- **Unit tests for assembly**: Z80 and 6502 routines run with registers and memory set, checked, and their cycles counted.
- **Instruction reference** and **call graph** panels.
- **Serial terminal**, for serial ports and the Ultimate 64, with XMODEM and YMODEM. **EPROM programming** with TL866 and T48 programmers, through minipro.
- **Patches, checksums and entropy**: IPS, BPS and UPS patches made and applied; CRCs and sums, with ROM header checksums put right; a file's entropy shown along it.
- Z80 lines show their T-states, and microcontrollers can be flashed with PlatformIO, avrdude or ipecmd.

**Everyday work**
- **A start page** when every tab is closed: Start, Recent, Learn and a tip.
- **A ribbon**, switched on beside Find a command, made from the very same commands as the menus.
- **VS Code extensions**: their themes, grammars, snippets, file icons and language settings, installed from a .vsix or from Open VSX.
- **Markdown**: Mermaid diagrams drawn in the preview, the preview saved as a PDF, a table of contents kept up to date, lists carried on, tables lined up, and markdownlint's problems marked.
- **Remote work**: SFTP and FTP folders opened as projects, kept in step with the server. FTP and FTPS files are opened and saved directly. `sftp://` addresses open from anywhere, and hosts come from `~/.ssh/config`.
- **Writing code**:
  - indentation guides, problems shown at the end of their line, colours shown under where they're written, and TODO and FIXME coloured with a panel listing them;
  - comments hidden on request, and Find that skips comments and strings;
  - HTML tags closed and renamed in pairs, file paths finished as you type them, and doc comments written from a function's signature;
  - external formatters run on save, and a regular expression tester.
- **Code as a picture**, a **live server** for web pages, **file icons**, the **time spent** on each project (only if switched on), and SVG drawn in the preview.
- **Your own layout**: the window's own font, the status bar's items, panels that hide themselves, and a note of the keys for commands you choose from menus.
- **Colour as** is now a box you can search, by kind, by machine or A to Z. Amiga E is coloured.
- Every new piece of text is in German, Spanish, French and Italian.

## 0.13.0

Released 18 November 2026.

Limoniter is now a full IDE for a folder of code: open the folder and work across all of it, with the Explorer, Go to file and symbol, a Search panel, split editors, terminals in tabs, more from language servers, and debugging for Python, C, C++ and Rust. For retro work there are x86 and ARM assemblers, the Hitachi 6309, Vectrex cartridges, Dragon DOS disks and Amiga boot disks.

**Working on a folder of code**
- **Open folder** (File, Open folder): any folder becomes a project, with an **Explorer** like VS Code's. Files are created, renamed, moved by dragging and deleted in place, and Git's status shows beside each one. Every file is indexed in the background, keeping to `.gitignore`.
- **Go to file** (Ctrl+E) finds any file from a few letters of its name. **Go to symbol** finds a function or label in the folder (Ctrl+T), or in this file (Ctrl+Shift+O).
- **Search panel** (Ctrl+Shift+F): results as you type, as a tree of files and lines. With text to put in its place, each match shows the change before it's made. Replace in one file or all, after a question.
- **Split editor:** another file beside the one in front (Ctrl+\, or Ctrl+Enter in Go to file). Clicking either pane brings it to the front.
- **Breadcrumbs** above the text show the folders and the function you're in, each a menu. **Sticky scroll** keeps the function you've scrolled into at the top.
- **Peek definition** (Alt+F12) shows a definition without leaving your place. F12 now finds definitions by name across the folder too.
- **Terminals in tabs:** as many as you like, kept running when the panel's hidden.
- **.editorconfig** files are followed: indentation, line endings, trailing spaces and the final newline.

**Language servers**
- **Quick fixes** (Ctrl+.), **Format document** (Shift+Alt+F) and format on save, **parameter hints** as you type a call, and **inline type hints**.
- **Offered when you need them:** a language server that's installed is offered for its files. One that isn't installed is installed in a terminal, then started.

**Debugging** (Tools, Run, Debug, Ctrl+F5)
- **Python** with debugpy, and **C, C++ and Rust** with gdb or lldb-dap, through the Debug Adapter Protocol.
- **Breakpoints** beside the line numbers, and the stopped line marked. The Debug panel has the call stack, variables to open level by level, and a console that works out expressions. F5, F10, F11 and Shift+F11 step as in VS Code.

**Retro machines**
- **x86 assembler** in NASM's syntax, for the 8086 to the Pentium and later. `.COM` programs and boot sectors run in DOSBox or QEMU.
- **ARM:** an assembler and disassembler for the Archimedes's ARM2 and ARM3, with RISC OS's SWI names. Later ARM code (ARMv7, Thumb and AArch64, Raspberry Pi kernels included) is disassembled too.
- **Hitachi 6309:** its registers and instructions in the 6809 assembler, as lwasm takes them (PRAGMA 6809 turns them off), and in the disassembler.
- **Vectrex cartridges:** a starter with the cartridge header and the BIOS's routine names. F9 runs it in MAME or ParaJVE. Disassembled cartridges name the BIOS calls.
- **Dragon 32 and 64:** `; machine: dragon32` makes F9 build a Dragon DOS binary and run it in XRoar. The Dragon DOS disk window (Tools, Dragon and Vectrex) makes, reads and changes disks.
- **Amiga boot disks with no file system** (Tools, Amiga): code assembled to chosen sectors, a map of the disk, and a boot block that loads them, checked for size.

**Also**
- **Several clipboards** (Ctrl+0 to Ctrl+9 choose one).
- **Music saved as WAV**, and a module's samples as 8SVX.
- The **DEC Technical** character set.
- The ripper finds **15-sample Soundtracker modules** by their instruments' st-NN: names.
- **Translations completed:** about 1,800 more pieces of text in each language.
- A **What's new** page on limoniter.com.

## 0.12.0

Released 17 November 2026.

Limoniter now speaks French, German, Italian and Spanish. It also makes sound effects for four sound chips, finds the music and graphics inside old games and disks, and shows where a program sits in memory after every build. There are new graphics editors for the Spectrum, the Next and the Atari 2600.

**Languages**
- **The whole window in French, German, Italian or Spanish** (Settings, Appearance, Language): the menus, settings, buttons, messages, and the comments in the source Limoniter writes for you.
- **Each language is listed under its own name** (Deutsch, Español, Français, Italiano), with a globe beside the setting, so you can always find your way back.

**Sound effects** (Tools, Sound effects)
- **Effects for four sound chips:** the **AY** (ZX Spectrum 128, Amstrad CPC, MSX), the C64's **SID**, the Atari 2600's **TIA** and the Spectrum's **beeper**.
- **Draw the notes and the volume** on a graph, type each frame's values, or start from a preset (pickup, laser, explosion, power-up, hit, jump, blip, siren) and change its shape. Random and Vary make new ones.
- **Each change plays straight away.** The AY uses the built-in Spectrum's own emulation, and the beeper runs its player on a Z80, so what you hear is what the player does.
- **AYFX banks** from AYFX Editor open, and are saved the way it saves them.
- **Out come the effects with a player to call** once a frame. **Program to run** opens a program that plays each one in turn, for F9 on the built-in Spectrum, VICE, Stella or MAME.

**Ripper** (Tools, Ripper)
- **Music found in any file:** a game, a demo, a snapshot, or a disk, tape or archive image, including every file inside it and a DMS disk's raw tracks.
  - Tracker modules (ProTracker and its kin, S3M, XM, IT), SID, SNDH (Pack-Ice packed too), YM, PT3 and AY files.
  - Each is measured from its own header. Open it in a tab to hear it, or save one or all of them.
- **Graphics found in any bytes:** see them as characters, C64 multicolour and sprites, NES and Game Boy tiles, Amiga and Atari ST bitplanes, a Spectrum screen, or the Next's 8-bit colours, at any offset and width. Save as a PNG, copy as source, or open in the right editor.

**Building programs**
- **A memory map after every build** for the Spectrum, C64, BBC Micro, Color Computer and Atari 2600. A bar over the Output panel shows the program among the machine's ROM, screen, system areas and I/O, and how much memory is still free. It warns when code lands somewhere it can't go or shouldn't, such as ROM, the C64's I/O, the screen or contended memory.

**Graphics editors**
- **Spectrum screen designer:** lines, boxes, ellipses, fill, text in the ROM's font, selections, scrolling, an attribute lock, redo and zoom.
- **Picture converter** for the Spectrum, Timex hi-res, Next, CPC, MSX and BBC Micro.
- **Spectrum Next Layer 2 painter:** every Layer 2 mode and LoRes, with palette editing. The Next's tilemap can be made from a picture, and sprites cut from a sheet, each with a `.nex` that shows them.
- **Atari 2600 sprites and playfield:** sprite frames with a colour on each line, playfields made from pictures, out as DASM tables and programs that show them.

**Also**
- **AMOS and STOS programs** are listed, and tokenised back from a listing.
- **Column mode with Word wrap on** now offers to turn Word wrap off for you.

## 0.11.0

Released 16 November 2026.

Music and sound play in the preview, there's a 68000 disassembler, and the Atari 2600 is supported from end to end: disassemble a cartridge, write your own, and run it in Stella or MAME.

**Music and sound**
- **Tracker modules play**, with Limoniter's own player:
  - ProTracker `.mod` files from the Amiga
  - the PC's Scream Tracker 3 (`.s3m`), FastTracker 2 (`.xm`) and Impulse Tracker (`.it`) modules
  - each with its own tracker's effects
- **The player** has Play, Pause, Stop, Loop and a slider to move through the song. The pattern scrolls past as it plays, and clicking a channel's number switches it off or on. The music keeps playing while you work on other files.
- **Sound files play** too: MP3, WAV, FLAC, Ogg Vorbis and AIFF, and the Amiga's 8SVX samples, Creative VOC files and Sun and NeXT `.au` files. Their tags (title, artist, album) are shown beside them.

**The 68000**
- **A 68000 disassembler** (Tools, Disassemble) works out what a file is:
  - Amiga programs come back as sections, with their relocations as labels, so they can be changed and rebuilt
  - Atari ST programs, with their symbols
  - Amiga boot blocks and Atari ST boot sectors
  - Mega Drive cartridges, followed from their vectors
  - Kickstart ROMs
- **What the code does is named beside it:** the Amiga's library calls (`jsr -552(a6) ; exec OpenLibrary`) and custom chip registers, and the ST's hardware and GEMDOS, BIOS and XBIOS calls.
- **The source always assembles back** to exactly the same bytes, with Limoniter's own assembler or vasm.

**The Atari 2600**
- **Cartridges** (`.a26`) are recognised with their bank switching worked out: F8, F6, F4 and the Superchip's, FA, E0, E7, FE, 3F and DPC.
- **Disassembled into DASM source** that rebuilds the cartridge:
  - code followed from bank to bank
  - the TIA's and RIOT's registers named
  - each instruction's cycles beside it
  - code that runs past a scanline's 76 cycles pointed out
  - graphics drawn as pixels
- **DASM source** is made into a cartridge, and **F9** runs it in **Stella** or **MAME**.
- **File, New as, Atari 2600** starts a whole frame that runs straight away.
- **Get an emulator** now installs Stella and MAME.

**Also**
- **The assembler** reads DASM's `processor`, `seg.u`, `rorg` and `.w`, and the 68000's MOVEP.
- **Amiga programs** with debug hunks or Kickstart 2.0's short relocation tables are read.
- **The website's home page** shows what Limoniter does for writing new software for older machines, and its figures are up to date.

## 0.10.0

Released 16 November 2026.

Lots of everyday editing improvements, previews of web pages, pictures and old documents, a value inspector for hex, two new disassemblers, and support for the Cambridge Z88 and the Amstrad NC100, NC150 and NC200.

**Editing**
- **Surround with** (Edit): puts the selection in brackets, quotes, a tag or a snippet, and leaves it selected.
- **Bookmarks** (Search): go to any bookmark from a list; copy, cut or delete the bookmarked lines, or delete every other line; swap bookmarked and not; clear them all.
- **Tabs and spaces** (Format): whether Tab types spaces, the tab size, and converting tabs and spaces, including in the indent only.
- **Convert** (Format): Base64 encode and decode, and JSON to XML and back.
- **Column markers** at chosen columns (such as 72 or 80), and **line spacing**.
- **Your own highlighting grammars:** put Sublime Text `.sublime-syntax` files in the grammars folder (Settings, Editing).

**Files and windows**
- **Window, Layouts** saves which panels are open under a name, so you can switch between them. **Window, Gather windows** brings every box back onto the screen.
- **Move to the Recycle Bin** (File, This file), or to the Trash on Mac and Linux.
- **Changes made by other programs** can be checked for every two seconds. Files with no unsaved changes can be reloaded without asking, staying at the end to follow a growing log.
- **File properties** shows the file's owner, the program it opens with, and its lines of code.
- **Save and restore settings** (Tools) puts all of Limoniter's settings in one file, to keep or to move to another computer.
- **Check for a newer Limoniter** (Help) asks GitHub. It also runs once a day by itself, which can be turned off.

**Previews and conversions**
- **Web pages** (`.html`) are laid out in the preview, without their scripts or styles.
- **PNG and JPEG** open as pictures.
- **Old word processors' documents** opened by themselves are shown converted: WordStar, WordPerfect, Protext, 1st Word, Signum!, Final Writer, Wordworth, ProWrite and others. **Format, Save the document as** saves them as text, Markdown, RTF or CSV.

**Hex and character sets**
- **The value inspector** (View, Hex) reads the bytes at the cursor as numbers:
  - integers and IEEE floats, in either byte order
  - IBM hexadecimal floats
  - VAX F, D, G and H floats
  - packed decimal
  - RADIX-50
- **New character sets:**
  - the national versions of ASCII (ISO 646)
  - DEC Special Graphics
  - ASCII with the top bit set, as Prime computers kept text
  - the Amstrad PCW's text and screen sets, the Cambridge Z88's, and the Amstrad NC's

**Machine code**
- **An x86 disassembler** covers everything from the 8086 to AVX-512. It reads DOS `.COM` and `.EXE` files, Windows programs and DLLs, and Linux programs, and follows their code from where it starts.
- **An ICL 2900 disassembler** lists the code in SFL, from ICL's *2900 Order Code*.
- **6502 source** runs on a BBC Micro when it calls the MOS, and on a C64 when it uses the KERNAL. When the code doesn't say, F9 asks, or a `; machine:` line in the source can say.

**Cambridge Z88 and Amstrad NC100, NC150 and NC200**
- **BBC BASIC (Z80)** programs are listed, and tokenised from a listing.
- **Z88 card images** (`.epr`) open in the browser, and **PipeDream** documents and spreadsheets are converted.
- **The Z80 disassembler** names the Z88's operating system calls when asked.
- **NC memory card images** (`.card`) in ZCN's format open in the browser, and program cards are recognised.

**Also**
- **Get an emulator** (File, Send to device, Manage devices) installs any emulator Limoniter runs programs in:
  - on Windows, it downloads and installs ZEsarUX, b2, openMSX, FS-UAE and VICE itself
  - on Linux and Mac, it runs apt or Homebrew in the Terminal panel
  - otherwise, it opens the emulator's download page
- **The table generator and the character and sprite editor** write their data in the form you choose:
  - assemblers: 68000 `dc` lines, Z80 `db`, ACME or 64tass for the 6502, 6809 `fcb`, NASM
  - BASIC DATA lines
  - arrays for C, PHP, Python, JavaScript or Rust
  - Spectrum BASIC that sets the UDGs, for characters
- **Apple II Integer BASIC** programs are listed.
- **A file formats page** on the website lists every format Limoniter reads or writes.

**Fixed**
- The Amiga, Atari ST and C64 hardware guides' lists of registers ran across the window on top of each other.
- Assembling for a machine that runs from a disk said a tape was made.

## 0.9.1

Released 15 November 2026.

The Mac app now runs on Intel Macs as well as Apple Silicon ones: one app for both, in the same download.

## 0.9.0

Released 15 November 2026.

Limoniter now compares files and whole folders, keeps folders in sync, and merges three versions of a file, and Git can use it for diffs and conflicts. There are also new tools for writing demos and intros on the Amiga, Atari ST and Commodore 64.

**Compare and merge**
- **Compare files…** opens two files side by side in a tab, and both sides can be edited. Changed lines and the words within them are marked. An arrow copies a difference across, and Undo takes it back. Spaces, case and line endings can be ignored, and the differences can be saved as a patch. Binary files are compared byte by byte in hex, and pictures as pictures, with where they differ shown.
- **Compare folders…** compares two folders as a tree. Either side can be a folder, a Git revision, a disk image or archive, or a folder on an SFTP server. You can compare by size and time or by contents, and leave out what `.gitignore` leaves out.
- **Update** and **Mirror** keep folders in sync. You see every copy and deletion before anything happens, deletions are confirmed a second time, and each file that's replaced or deleted is backed up first. Files changed on both sides since the last sync are shown as conflicts and left alone.
- **Saved comparisons** keep their sides, filters and rules. They're saved in your project or on their own. **Rules** set how each kind of file is compared (as text that ignores timestamps, as bytes, as pictures, or skipped), and by default build folders such as `.git/`, `target/` and `node_modules/` are skipped.
- **Reports** can be saved as HTML, text, a counts-only summary, or CSV. **Apply a patch** shows what fits before anything is changed, and backs up each file first.
- **Merge** shows the original, mine and theirs above a result you can edit. Changes made on only one side are merged already, and each conflict waits for Take mine, Take theirs or Take both.
- **Git:** files with conflicts get **Resolve in merge…**. **Use Limoniter for Git diff and merge** makes `git difftool` and `git mergetool` open Limoniter. It asks first if you already use another tool, and **Stop using Limoniter for Git** puts back your earlier settings. The command line takes `limoniter --diff LEFT RIGHT` and `limoniter --merge BASE MINE THEIRS RESULT`.

**Amiga**
- **Code hints** from the Amiga NDK 3.2, downloaded from Aminet when you ask: what each function does and its arguments, `_LVO` offsets in the 68000 assembler, and structure fields on hover.
- **A guide to the hardware registers** for OCS, ECS and AGA, shown on hover, plus copper list tools.
- **A bitplane converter** that turns a PNG or JPEG into planes, a palette, ILBM, source, sprites and bobs.
- **Executables** built by the 68000 assembler, which run in FS-UAE or WinUAE, and source-level debugging through their GDB servers.
- **Demo tools:** a blitter minterm calculator, a table generator, and demo and copper starters. Shrinkler, Cranker, LSPConvert and P61 can be run on your files, and ProTracker modules show their details.

**Atari ST**
- **A guide to the hardware registers**, shown on hover, TOS calls, and calculators for the STE blitter and MFP timers, plus ST and STE demo starters.
- **A picture, sprite and font converter**, and Spectrum 512 pictures read and written.
- **Running in Hatari**: choose the machine, memory, monitor and CPU. Limoniter finds your TOS, or downloads EmuTOS. It makes bootable floppies and uses Hatari's profiler by label and line.
- **Music and packers:** SNDH and YM details, Pack-Ice and Atomik files unpacked wherever they're opened, and YM2149 tables.

**Commodore 64**
- **KickAssembler and 64tass**, with KickAssembler downloaded when you ask (its download states no licence, and Limoniter says so first). A guide to the VIC-II, SID, CIA and KERNAL, shown on hover.
- **Raster timing:** 6502 cycle counts, a raster line calculator, stable raster interrupts, and demo and intro starters.
- **A picture, sprite and charset converter**, with C64 modes in the character and sprite editor.
- **SID tunes, packers, CRT cartridges and TAP tapes.**

**Also**
- **OpticOS 1.0.2**, and Limoniter checks OpticOS's releases for newer ROMs and installs them (this can be turned off).
- Hatari keeps the program's output in the log while you're debugging.

## 0.8.0

Released 14 November 2026.

Limoniter now runs on Linux, writes to many more machines' disks, and converts Amiga and Atari ST word processor documents.

**Linux**
- **AppImage and .deb** downloads, for 64-bit Intel and AMD computers. It runs under Wayland and X11, and remote-file passwords are kept in GNOME Keyring or KWallet.

**Changing more disk images**
- **Add, delete and rename files** on Apple II DOS 3.3 and ProDOS disks, BBC Micro DFS and ADFS discs, Spectrum TR-DOS disks and SCL archives, Mac HFS disks (resource forks, types and creators included), and Atari MyDOS and SpartaDOS disks; Applesoft and TR-DOS BASIC listings are tokenised as they go on.
- **New blank images** for each of them: Apple II 140K and 800K, BBC 100K to 640K, TR-DOS 640K, Mac 400K, 800K and 1.4MB, MyDOS and SpartaDOS.
- Each is checked against its machine's own tools: AppleCommander, a2kit, beebtools, MMB_Utils, Apple's fsck_hfs, hfsutils, lsatr, and a Pentagon's TR-DOS running in ZEsarUX.

**Amiga and Atari ST documents**
- **Converted to Markdown, plain text or RTF**: IFF formatted text (FTXT), ProWrite, AmigaGuide (each node a section, with its links), Protext, 1st Word and 1st Word Plus, WordPerfect 4 and 5 (Amiga, ST and DOS), Signum! 1 and 2, Final Writer and Wordworth. Bold, italics, underlining, headings, footnotes, headers and footers are kept.

**More media read**
- **Oric** Sedoric disks, **ZX81** programs on TZX tapes, **Color Computer and Dragon** `.cas` tapes, **Atari 8-bit** Koala and HIP pictures, **Compact Pro** archives and **Disk Copy 6** images.
- **Flux images** of Commodore 1571 disks, Apple II 13-sector disks, and Mac 400K and 800K disks.

**Easier to use**
- **File › Open a file from the web**: opens a file from an http or https address.
- **Open recent** has **Clean up** (removes files that are gone) and **Clear list**.
- **Screen readers** can follow the editor, tabs, the command box and the image browser; **F10** opens the menus, and **Ctrl+F6** moves out of the editor.
- **OpticOS**: the Spectrum keyboard shows OpticOS's own keys.
- **A user guide** on the website: [limoniter.com/guide](https://limoniter.com/guide/).

## 0.7.0

Released 14 November 2026.

Limoniter now writes to the disks and tapes it reads, builds sjasmplus projects as sjasmplus does, runs OpticOS's BASIC, and reads many more machines' media, floppy flux images among them.

**Changing disk and tape images**
- **Add, delete and rename files** (or drop them on the tab) on Spectrum TAP/TZX tapes and +3 disks, Commodore D64/D71/D81, PC and Atari ST FAT disks, Amiga ADF, Atari 8-bit DOS 2 and Color Computer RS-DOS images; make folders, reorder a tape. Each change is saved at once and can be undone.
- **File › New disk or tape image**: blank ones, formatted as their machine formats them.
- Every writer is checked against its machine's own tools (c1541, mtools and fsck, amitools, atrcopy, ToolShed, cpmtools, fuse-utils).

**For the Spectrum Next**
- **sjasmplus projects build as sjasmplus builds them**: devices and paged memory (MMU, SLOT, PAGE), SAVENEX with all its commands, SAVESNA, SAVEBIN, SAVETAP and the rest, written beside the source; MODULE, STRUCT, DEFINE, IFUSED, RELOCATE, fake instructions and more. 52 real projects from GitHub give the same bytes as sjasmplus.
- **.nex files open** as their loading screen, palette and banks; Next Layer 2 and LoRes screens are pictures.
- **Dot commands** build, and go on a NextZXOS SD card image from the browser.

**OpticOS**
- **OpticBASIC**, the BASIC of the OpticOS replacement ROM, lists and tokenises exactly as the ROM does, and **F9 runs it** on the built-in Spectrum with the OpticOS ROM (included, MIT licence).

**More media read**
- **Floppy flux images** from a Greaseweazle, SuperCard Pro or KryoFlux (`.scp`, `.hfe`, KryoFlux streams): PC, Atari ST, Amiga, C64, Apple II and more, decoded to their files.
- **Mac**: HFS+ disks and `.dmg` images; MacBinary, BinHex and StuffIt archives.
- **Apple II WOZ** images; **Atari 8-bit** XEX programs and pictures.
- **TRS-80** BASIC and tapes, **ZX81** programs, **MSX** tapes, **SAM Coupé** disks and BASIC, **Oric** tapes and BASIC.

## 0.6.0

Released 13 November 2026.

Limoniter becomes an IDE, for the old machines and the new: completion, hover, go to definition, renaming and problems as you type in Z80, 6502, 6809 and 68000 source, language servers for everything else, a fuller debugger with watches, a memory window and a profiler, a disassembler, a character and sprite editor, a Spectrum screen designer, a terminal and tasks.

**Knowing your code** (Z80, 6502, 6809 and 68000 source)
- **Completion** as you type: instructions, directives, your labels and macros; BASIC keywords in Spectrum and Commodore listings.
- **Hover** over a label for its value, or an instruction for its address, bytes and timing.
- **Go to definition** (F12), **Find all uses** (Shift+F12) and **Rename** (Ctrl+F12), across INCLUDEd files.
- **Problems as you type**, and an **outline** of labels, macros and ORGs in the Functions panel.

**Language servers** for everything else (Settings, Editing; off until switched on)
- Completion, hover, definitions, uses, renaming and problems from rust-analyzer, clangd, pylsp, gopls and others.

**Debugging**
- **Call stack, watches and a memory window** that picks out what changed.
- **Conditional breakpoints** (`A=0 && [count]>3`) and **stopping when an address is written**.
- **Spectrum BASIC**: breakpoints on lines, a statement at a time, and its variables, on the built-in Spectrum.
- **6809 programs in XRoar** and **68000 programs in Hatari**.
- **A real Next**, through DeZog's dezogif on a serial cable (not yet tried on a real Next: tell us how it goes).
- **A profiler** on the built-in Spectrum: T-states by routine and line.

**Tools for the old machines**
- **Disassembler** for the Z80 (and Next), 6502 and 6809: traced, labelled, and always assembling back to the same bytes.
- **Character and sprite editor**: UDGs, fonts and the Next's 256-colour sprites, to and from DB lines and files.
- **Spectrum screen designer**: draw with INK, PAPER, BRIGHT and FLASH; bring in a PNG; save a .scr.

**For every project**
- **Terminal** (Ctrl+`): your shell in a panel, on a real pseudo-terminal.
- **Tasks**: build, run and test commands found from Cargo, Make, npm, Go, pytest and CMake, or your project's own; **Ctrl+Shift+B** builds, **Ctrl+Shift+T** tests.
- **Problems read back** from compilers and marked by their lines; **test results** listed test by test, with Run only this.

## 0.5.1

Released 13 November 2026.

New files of any kind from File › New as, assembling to a plain binary, and one box to choose the assembler for each processor.

- **File › New as** starts a new file of a kind: Spectrum, Next, C64 or BBC BASIC (ready for F9, and GRAPH mode for the Spectrum's), Z80, 6502, 6809 or 68000 assembler with a few lines to begin with, Markdown, or text in a retro encoding. The list is yours to change: each kind is a file ending, an encoding, line endings, colouring and starting text (File › New as › Change this list, or Settings).
- **Assemble and save as binary** (File › Run on) saves just the assembled bytes, with no loader or header, and says the address to load them at.
- **One Assemblers box** (File › Run on › Assemblers, or Settings) chooses Limoniter's own assembler or an installed one for each processor, all in one place. A program you point to is matched to its processor.
- **Fixed:** assembler source ending `.z80` opened as a Spectrum snapshot. It now opens as source; real snapshots still open as snapshots.

## 0.5.0

Released 13 November 2026.

Limoniter now writes machine code, runs it and debugs it: assemblers for the Z80, 6502, 6809 and 68000 built in, F9 to assemble and run on the built-in Spectrum or in an emulator, and a debugger with breakpoints and stepping. Spectrum BASIC gets GRAPH mode, UDGs drawn as their pictures, and a Spectrum keyboard on the screen.

**Write machine code, run it and debug it**
- **Assemblers built in** for the Z80 (with the Next's extra instructions), the 6502, the 6809 and the 68000. Each gives exactly the same bytes as the tool people already use: sjasmplus, ACME, lwasm and vasm. They understand those tools' ways of writing too, ca65's as well for the 6502.
- **Or use your own**: File › Run on › Assembler… picks sjasmplus or Pasmo for the Z80, ACME for the 6502, lwasm for the 6809 or vasm for the 68000. Problems go in the Output panel; click one to go to its line.
- **F9 assembles and runs**: a Spectrum tape with a BASIC loader (48K or 128K), a Next `.nex`, a C64 program, or an Atari ST program in Hatari. A 6809 program is saved as a CoCo `.bin`. **Assemble and save** saves it without running.
- **A debugger**: click beside a line number for a breakpoint. When the program stops there, the line is marked and the registers are shown, with Step, Step over and Carry on. It works on the built-in Spectrum, in ZEsarUX (so Next programs too) and for 6502 programs in VICE.
- The status bar shows each line's address, bytes and how long it takes to run.

**Spectrum BASIC**
- **GRAPH mode** (Ctrl+Shift+9) types block graphics and UDGs as the Spectrum's GRAPHICS key does.
- **UDGs are drawn as their pictures**, taken from the tape or snapshot the program came from, its DATA lines, or a file you choose.
- **zmakebas and bas2tap listings** convert to programs exactly as those tools do. Settings chooses which way listings write graphics.
- **A Spectrum keyboard** under the built-in Spectrum, with every key's words and symbols, for the key combinations.

**Also**
- Packaging for the Microsoft Store and winget is ready, for when Limoniter is published there.
