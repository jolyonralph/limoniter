use super::*;

/// A ROM of our own: colours the screen, and plays a square wave on two channels, one a side.
fn made_up_rom() -> Vec<u8> {
    let program: &[u16] = &[
        0x13FC, 0x0003, 0x00BF, 0xE201, // move.b #3,$bfe201
        0x13FC, 0x0002, 0x00BF, 0xE001, // move.b #2,$bfe001: the overlay off
        0x33FC, 0x0F84, 0x00DF, 0xF180, // move.w #$f84,$dff180
        0x33FC, 0x7F81, 0x0000, 0x1000, // move.w #$7f81,$1000: the sample
        0x23FC, 0x0000, 0x1000, 0x00DF, 0xF0A0, // move.l #$1000,$dff0a0
        0x33FC, 0x0001, 0x00DF, 0xF0A4, // move.w #1,$dff0a4
        0x33FC, 0x0FA0, 0x00DF, 0xF0A6, // move.w #4000,$dff0a6
        0x33FC, 0x0040, 0x00DF, 0xF0A8, // move.w #64,$dff0a8
        0x33FC, 0x8201, 0x00DF, 0xF096, // move.w #$8201,$dff096
        0x60FE, // bra.s *
    ];
    let mut words = vec![0u16; 0x2_0000];
    words[..4].copy_from_slice(&[0x0004, 0, 0x00FC, 0x0100]);
    words[0x80..0x80 + program.len()].copy_from_slice(program);
    words.into_iter().flat_map(u16::to_be_bytes).collect()
}

#[test]
fn it_runs_on_its_own_thread_and_gives_its_picture_and_sound() {
    let amiga = Amiga::start(&Model::A500.setup(made_up_rom(), Vec::new(), false, Model::A500.stock()), None, 44_100, true).unwrap();
    amiga.run(10);
    {
        let shown = amiga.shown.lock().unwrap();
        assert_eq!((shown.frames, shown.width, shown.height), (10, SHOWN_WIDTH, 572));
        assert_eq!(shown.picture.len(), SHOWN_WIDTH * shown.height * 4);
        assert_eq!(shown.picture[SHOWN_WIDTH * 4 * 300 + 400..][..4], [0xFF, 0x88, 0x44, 0xFF]);
        // Ten frames at 50 a second, near enough, and a wave of 443 a second on the left only.
        assert!((8_700..9_000).contains(&shown.sound.len()), "{}", shown.sound.len());
        let late = &shown.sound[4_410..];
        assert!(late.iter().all(|[_, right]| *right == 0.0));
        let turns = late.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count();
        assert!((42..=46).contains(&turns), "{turns}");
        assert!(late.iter().any(|[left, _]| *left > 0.35) && late.iter().all(|[left, _]| left.abs() <= 0.5));
    }
    // Let go, it runs by itself at its own speed.
    let mut amiga = amiga;
    amiga.pause(false);
    let began = Instant::now();
    while amiga.shown.lock().unwrap().frames < 20 {
        assert!(began.elapsed() < Duration::from_secs(20), "it never ran");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(began.elapsed() > Duration::from_millis(150), "ten frames take a fifth of a second");
}

#[test]
fn a_program_goes_on_a_floppy_that_starts_it() {
    let program: Vec<u8> = (0..40_000u32).map(|i| (i * 7) as u8).collect();
    let disk = floppy_with("demo", &program).unwrap();
    takes_floppy(&disk).unwrap();
    let identity = crate::amiga_bootblock_id::identify(&disk[..1024]);
    assert_eq!(crate::amiga_bootblock_id::checksum_for(&disk[..1024]).to_be_bytes(), disk[4..8], "{identity:?}");
    let volume = crate::media::open(Arc::new(disk), "x.adf").unwrap();
    let top = volume.list(None).unwrap();
    let demo = top.iter().find(|e| e.name == "demo").unwrap();
    assert_eq!(volume.read(demo).unwrap(), program);
    let inside = volume.list(Some(top.iter().find(|e| e.name == "s").unwrap())).unwrap();
    assert_eq!(volume.read(&inside[0]).unwrap(), b"demo\n");
    assert!(floppy_with("big", &vec![0; 900_000]).is_err());
}

#[test]
fn whats_chosen_is_kept_and_keys_are_the_amigas() {
    let chosen = Chosen { model: Some(Model::A600), ntsc: true, stick: true, fast_disks: true, fast_cd: true, plain_kickstart: true, workbench: "C:\\Disks\\Work bench=3.1.adf".into(), no_workbench: true, limstart: true, memory: vec![(Model::A600, Memory { chip: 2048, slow: 0, fast: 4 }), (Model::A500, Memory { chip: 1024, slow: 1536, fast: 0 })], accelerator: Accelerator::ALL.last().copied(), hard_disk: "D:\\Work.hdf".into(), video_once: true, video_hushed: true, drives: [Some(false), None, Some(true), None], cd_drive: "E:".into() };
    assert_eq!(Chosen::from_text(&chosen.to_text()), chosen);
    assert_eq!(Chosen::from_text(&Chosen::default().to_text()), Chosen::default());
    // What was one size for them all, and what a model can't have.
    let older = Chosen::from_text("fast-ram=4\nmemory-a3000=9999 512 64\n");
    assert_eq!((older.memory(Model::A1200).fast, older.memory(Model::A500).fast, older.memory(Model::Aaa)), (4, 4, Model::Aaa.stock()));
    assert_eq!(older.memory(Model::A3000), Memory { chip: 2048, slow: 0, fast: 8 });
    for model in Model::ALL {
        assert_eq!(model.stock().within(model), model.stock(), "{}", model.name());
    }
    use eframe::egui::Key;
    for (key, code) in [(Key::A, 0x20), (Key::M, 0x37), (Key::Num0, 0x0A), (Key::P, 0x19), (Key::F10, 0x59), (Key::Backslash, 0x0D), (Key::Slash, 0x3A), (Key::ArrowLeft, 0x4F)] {
        assert_eq!(key_code(key), Some(code), "{key:?}");
    }
    assert_eq!(key_code(Key::F12), None, "it lets the mouse go");
}

#[test]
fn an_accelerator_is_named_and_goes_in_any_model() {
    for card in std::iter::once(None).chain(Accelerator::ALL.map(Some)) {
        assert_eq!(accelerator_from(&accelerator_id(card)), card);
    }
    for (model, own) in [(Model::A500, 7.0), (Model::A1200, 14.0), (Model::A3000, 25.0), (Model::A4000, 25.0), (Model::A4000For40, 25.0), (Model::A3000Plus, 25.0), (Model::Aaa, 25.0), (Model::A5000, 33.0)] {
        for (card, megahertz) in [(None, own), (Some(Accelerator::m68030(50)), 50.0)] {
            let setup = model.setup(vec![0; 0x8_0000], Vec::new(), false, model.stock()).with_accelerator(card);
            let amiga = Amiga::start(&setup, None, 44_100, true).unwrap();
            amiga.run(1);
            assert_eq!(amiga.shown.lock().unwrap().megahertz.floor(), megahertz, "{}", model.name());
        }
    }
}

#[test]
fn only_a_68060_has_a_rom_on_its_card() {
    assert!(card_rom(None, false).unwrap().is_none() && card_rom(Some(Accelerator::m68040(40)), true).unwrap().is_none());
    let card = Accelerator::ALL.into_iter().find(|card| card.chip == Chip::M68Lc060);
    assert_eq!(card_rom(card, false).unwrap().unwrap().long(0xF0_0000), Some(0x3333_3360));
    let beside = card_rom(card, true).unwrap().unwrap();
    assert_eq!((beside.long(0xE0_0003), beside.long(0xF0_0000)), (Some(0x3333_3360), None));
}

#[test]
fn floppies_of_other_sizes_are_refused() {
    assert!(takes_floppy(&vec![0; 901_120]).is_ok());
    assert!(takes_floppy(&vec![0; 82 * 11_264]).is_ok());
    assert!(takes_floppy(&vec![0; 1_802_240]).is_ok(), "a high-density one");
    assert!(takes_floppy(&vec![0; 737_280]).is_ok() && takes_floppy(&vec![0; 1_474_560]).is_ok(), "a PC's");
    assert!(takes_floppy(&vec![0; 368_640]).unwrap_err().contains("high-density"));
    assert!(takes_floppy(&[0; 512]).is_err());
}

/// The AAA Amiga starts a program from the same ROM, and its picture is whatever size the program makes it.
#[test]
fn the_aaa_amiga_runs_too() {
    let mut rom = made_up_rom();
    // Its Kickstart is where the later ones are.
    rom[4..8].copy_from_slice(&0x00F8_0100u32.to_be_bytes());
    let amiga = Amiga::start(&Model::Aaa.setup(rom, Vec::new(), true, Model::Aaa.stock()), None, 44_100, true).unwrap();
    amiga.run(10);
    let shown = amiga.shown.lock().unwrap();
    assert_eq!(shown.frames, 10);
    assert_eq!(shown.picture.len(), shown.width * shown.height * 4);
    assert!(shown.width > 600 && shown.height > 400, "{} by {}", shown.width, shown.height);
    let middle = (shown.height / 2 * shown.width + shown.width / 2) * 4;
    assert_eq!(shown.picture[middle..][..4], [0xFF, 0x88, 0x44, 0xFF]);
    // Ten frames at 60 a second, less a little for the first.
    assert!((6_800..7_500).contains(&shown.sound.len()), "{}", shown.sound.len());
    assert!(shown.sound[4_000..].iter().any(|[left, right]| *left > 0.2 && *right == 0.0));
}

/// The AAA demo that comes with Limoniter: assembled, it takes the machine over and has the ball bouncing.
#[test]
fn the_aaa_ball_bounces() {
    let text = crate::amiga_starters::AAA_BOING;
    let made = crate::asm::assemble(&crate::asm::m68k::M68k, Path::new("boing.s"), text, &|_| Err(String::new()));
    assert!(made.problems.is_empty(), "{:?}", made.problems);
    let program: Vec<u8> = made.chunks.iter().flat_map(|chunk| chunk.bytes.iter().copied()).collect();
    let mut machine = aaa::machine::Machine::new(&aaa::machine::Setup { ntsc: true, rom: vec![0; 0x8_0000], extension: Vec::new(), fast: 4, accelerator: None, dsp: false }).unwrap();
    // Started where it takes the machine over.
    machine.start_program(&program, 4);
    let mut shown = Shown::default();
    // Where the ball is: the middle of what's red.
    let mut places = Vec::new();
    for frame in 0..1800 {
        machine.frame();
        if (500..800).contains(&frame) && frame % 10 == 0 {
            show_aaa(&machine, &mut shown);
            let red: Vec<usize> = shown.picture.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[0] > 150 && p[1] < 70 && p[2] < 70).map(|(at, _)| at).collect();
            assert!(red.len() > 5_000, "{} at {frame}", red.len());
            let mean = |of: &dyn Fn(usize) -> usize| red.iter().map(|at| of(*at)).sum::<usize>() / red.len();
            places.push((mean(&|at| at % shown.width), mean(&|at| at / shown.width)));
        }
    }
    assert_eq!((shown.width, shown.height), (674, 489));
    let range = |of: &dyn Fn(&(usize, usize)) -> usize| places.iter().map(of).max().unwrap() - places.iter().map(of).min().unwrap();
    assert!(range(&|p| p.0) > 200 && range(&|p| p.1) > 150, "{places:?}");
    // By now the flat ball of 1984 has given way to one with light on it.
    show_aaa(&machine, &mut shown);
    let colours: std::collections::HashSet<[u8; 4]> = shown.picture.as_chunks::<4>().0.iter().copied().collect();
    // (The flat one has 26, and the lit one more than 900.)
    assert!(colours.len() > 500, "{}", colours.len());
}

/// Makes the floppy an Amiga program is started from: `AMIGA_PROGRAM=… AMIGA_FLOPPY=….adf`.
#[test]
#[ignore = "writes a floppy image for trying by hand"]
fn a_program_goes_on_a_floppy() {
    let program = std::fs::read(std::env::var("AMIGA_PROGRAM").expect("AMIGA_PROGRAM")).expect("the program");
    let floppy = floppy_with("boing", &program).expect("a floppy");
    std::fs::write(std::env::var("AMIGA_FLOPPY").expect("AMIGA_FLOPPY"), floppy).expect("written");
}

#[test]
fn the_benchmark_goes_on_a_floppy() {
    let program = crate::cli_assemble::assemble(Path::new("Bench.s"), crate::amiga_starters::BENCH).unwrap();
    takes_floppy(&floppy_with("Bench", &program).unwrap()).unwrap();
}

#[test]
fn the_aaa_tests_disks_menu_assembles() {
    crate::cli_assemble::assemble(Path::new("Tests.s"), include_str!("starters/amiga_aaa_tests.s")).unwrap();
}

/// The A1200 shows a program's picture too, takes a partition's image as a whole drive and writes it back to the file.
#[test]
fn the_a1200_runs_and_a_partition_is_a_drive() {
    let mut rom = made_up_rom();
    rom.resize(0x8_0000, 0);
    let (first, second) = rom.split_at_mut(0x4_0000);
    second.copy_from_slice(first);
    let amiga = Amiga::start(&Model::A1200.setup(rom, Vec::new(), false, Memory { fast: 4, ..Model::A1200.stock() }), None, 44_100, true).unwrap();
    amiga.run(3);
    let shown = amiga.shown.lock().unwrap();
    assert_eq!((shown.width, shown.height), (SHOWN_WIDTH, (HEIGHT - 1 - TOP) * 2));
    assert_eq!(shown.picture.len(), shown.width * shown.height * 4);
    drop(shown);

    let path = std::env::temp_dir().join(format!("limoniter-partition-{}.hdf", std::process::id()));
    let mut image = vec![0u8; 40 * 16_384];
    image[..4].copy_from_slice(b"DOS\x01");
    std::fs::write(&path, &image).unwrap();
    let mut disk = DiskFile::open_whole(&path).unwrap();
    assert_eq!(disk.length(), 41 * 16_384);
    let mut block = [0; 512];
    for (at, start) in [(0, b"RDSK"), (512, b"PART"), (16_384, b"DOS\x01")] {
        assert!(disk.read(at, &mut block));
        assert_eq!(&block[..4], start);
    }
    assert!(disk.write(16_384 + 512, &[7; 512]) && !disk.write(0, &[7; 512]));
    drop(disk);
    assert_eq!(std::fs::read(&path).unwrap()[512..1024], [7; 512]);
    // One with a table of its own is as it is.
    crate::hard_disk::make_formatted_hdf(&path, 10, "DH0", "Work").unwrap();
    let mut disk = DiskFile::open_whole(&path).unwrap();
    assert!(disk.read(0, &mut block) && block.starts_with(b"RDSK"));
    assert_eq!(disk.length(), std::fs::metadata(&path).unwrap().len());
    drop(disk);
    std::fs::remove_file(&path).unwrap();
}

/// What the Amiga writes is in the disk's file a little after, or when the disk's taken out or the machine stops; a disk
/// that isn't ours is left alone.
#[test]
fn what_is_written_on_a_floppy_goes_to_its_file() {
    // Turns the first drive's motor on, and writes a track of $AAAA over and over.
    let program: &[u16] = &[
        0x13FC, 0x0003, 0x00BF, 0xE201, 0x13FC, 0x0002, 0x00BF, 0xE001, // the overlay off
        0x13FC, 0x00FF, 0x00BF, 0xD300, 0x13FC, 0x007F, 0x00BF, 0xD100, 0x13FC, 0x0077, 0x00BF, 0xD100, // the drive
        0x33FC, 0x8100, 0x00DF, 0xF09E, // two microseconds a bit
        0x41F9, 0x0001, 0x0000, 0x303C, 0x18FF, 0x30FC, 0xAAAA, 0x51C8, 0xFFFA, // the track, in memory
        0x33FC, 0x8210, 0x00DF, 0xF096, 0x23FC, 0x0001, 0x0000, 0x00DF, 0xF020, // the DMA
        0x33FC, 0xD8FF, 0x00DF, 0xF024, 0x33FC, 0xD8FF, 0x00DF, 0xF024, 0x60FE, // written
    ];
    let mut rom = made_up_rom();
    for (n, word) in program.iter().enumerate() {
        rom[0x100 + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
    }
    let folder = std::env::temp_dir().join(format!("limoniter-amiga-writes-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let before = vec![0x55; 901_120];
    for ours in [true, false] {
        let path = folder.join(format!("{ours}.adf"));
        std::fs::write(&path, &before).unwrap();
        let amiga = Amiga::start(&Model::A500.setup(rom.clone(), Vec::new(), false, Model::A500.stock()), None, 44_100, true).unwrap();
        amiga.ask(Ask::Insert(0, before.clone(), ours.then(|| path.clone())));
        amiga.run(60);
        amiga.settle();
        let trouble = amiga.shown.lock().unwrap().trouble.take();
        // A track of nothing but clock bits has no sectors, which an image has no way to say.
        assert_eq!(trouble.is_some_and(|words| words.contains("true.adf")), ours);
        assert!(std::fs::read(&path).unwrap() == before);
    }
    // One of an Amiga's own tracks is kept.
    let path = folder.join("track.adf");
    std::fs::write(&path, &before).unwrap();
    let mut works_rom = rom.clone();
    let track = limoniter_amiga::machine::floppy::encode(0, &[0x33; 11 * 512]);
    // It's copied from the ROM: the loop that fills memory takes its words from there.
    let at = 0x100 + 24 * 2;
    works_rom[at..at + 24].copy_from_slice(&[0x41F9u16, 0x0001, 0x0000, 0x43F9, 0x00FC, 0x1000, 0x303C, (track.len() - 1) as u16, 0x30D9, 0x51C8, 0xFFFC, 0x4E71].map(u16::to_be_bytes).concat());
    let rest: Vec<u8> = [0x33FCu16, 0x8210, 0x00DF, 0xF096, 0x23FC, 0x0001, 0x0000, 0x00DF, 0xF020, 0x33FC, 0xC000 | track.len() as u16, 0x00DF, 0xF024, 0x33FC, 0xC000 | track.len() as u16, 0x00DF, 0xF024, 0x60FE].iter().flat_map(|word| word.to_be_bytes()).collect();
    works_rom[at + 24..at + 24 + rest.len()].copy_from_slice(&rest);
    for (n, word) in track.iter().enumerate() {
        works_rom[0x1000 + n * 2..][..2].copy_from_slice(&word.to_be_bytes());
    }
    let amiga = Amiga::start(&Model::A500.setup(works_rom, Vec::new(), false, Model::A500.stock()), None, 44_100, true).unwrap();
    amiga.ask(Ask::Insert(0, before.clone(), Some(path.clone())));
    amiga.run(60);
    drop(amiga);
    let after = std::fs::read(&path).unwrap();
    assert!(after[..11 * 512].iter().all(|&byte| byte == 0x33) && after[11 * 512..] == before[11 * 512..]);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// LimStart is the A500's alone, wants no ROM of the person's, and starts.
#[test]
fn limstart_is_a_system_for_the_a500() {
    let chosen = Chosen { limstart: true, ..Chosen::default() };
    let nowhere = Path::new("/nowhere/at/all");
    assert!(kickstart(Model::A600, nowhere, &chosen).is_none() && kickstart(Model::A500, nowhere, &Chosen::default()).is_none());
    let system = kickstart(Model::A500, nowhere, &chosen).expect("it's in Limoniter");
    let Setup::Old(setup) = Model::A500.setup(system.rom, Vec::new(), false, Model::A500.stock()) else { panic!("an old one") };
    let mut machine = limoniter_amiga::machine::Machine::new(&setup).unwrap();
    // An A500 always has a drive.
    machine.hardware.drives.all[0] = Some(limoniter_amiga::machine::drive::Drive::new(false));
    (0..300).for_each(|_| machine.frame());
    // It shows its picture, on some of the lines of a frame.
    use limoniter_amiga::debug::Debugged;
    let shows = (0..40_000).any(|_| {
        machine.one(None);
        machine.chips().shown > 0
    });
    assert!(shows, "{:?}", machine.chips());
}
