use super::*;
use crate::amiga_bootblock_id::tests::{bbbf, odd_boot_block};

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("limoniter-bootblock-host-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn frame(app: &mut Limoniter, ctx: &Context) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
}

#[test]
fn the_scan_box_finds_a_virus_in_a_folder_and_lists_it_first() {
    let folder = scratch("scan");
    let virus = odd_boot_block(4);
    let places = [3u8, 4, 5, 6];
    let total = places.iter().fold(0u32, |s, i| s.wrapping_add(u32::from_be_bytes(virus[usize::from(*i) * 4..usize::from(*i) * 4 + 4].try_into().unwrap())));
    let mut adf = vec![0u8; 901_120];
    adf[..1024].copy_from_slice(&virus);
    std::fs::write(folder.join("a-clean.adf"), {
        let mut clean = vec![0u8; 901_120];
        clean[..1024].copy_from_slice(&crate::amiga_bootblock_id::standard_boot_block(1, 880, true));
        clean
    })
    .unwrap();
    std::fs::create_dir_all(folder.join("deeper")).unwrap();
    std::fs::write(folder.join("deeper/z-bad.adf"), &adf).unwrap();
    let brainfile = folder.join("Bootblock.brainfile");
    std::fs::write(&brainfile, bbbf(&[(places, total, "Test Bug")], "BBBF 1.0")).unwrap();
    id::set_brainfile(Some(&brainfile)).unwrap();

    let (mut app, ctx) = super::super::tests::app_with("");
    app.open_boot_scan();
    app.running.boot_blocks.scan.as_mut().unwrap().folder = folder.display().to_string();
    // The Scan button is pressed by the same path as a click would take: set it going the way the box does.
    let state = app.running.boot_blocks.scan.as_mut().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let rows = scan::scan(std::path::Path::new(&state.folder), id::current_brain().as_deref(), &cancel, &mut |_, _, _| {});
    assert_eq!(rows.len(), 2);
    assert!(first_is_virus(&rows), "{rows:?}");
    assert!(rows[0].path.ends_with("z-bad.adf"));
    assert_eq!(rows[1].identity.as_ref().unwrap().kind, id::Kind::Standard);
    state.rows = rows;
    state.scanned = true;
    state.scanned_folder = folder.clone();
    for _ in 0..3 {
        frame(&mut app, &ctx);
    }
    assert!(app.running.boot_blocks.scan.is_some(), "the box stays open with its results");
    id::set_brainfile(None).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_scan_runs_in_the_background_and_can_be_cancelled() {
    let folder = scratch("cancel");
    for n in 0..5 {
        std::fs::write(folder.join(format!("{n}.adf")), vec![0u8; 2048]).unwrap();
    }
    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();
    let rows = scan::scan(&folder, None, &cancel, &mut |done, total, _| {
        seen.push((done, total));
        if done == 2 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(seen, [(1, 5), (2, 5)]);
    assert_eq!(rows.len(), 2, "what was looked at before Cancel is kept");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_scan_box_runs_on_its_own_thread_from_the_button() {
    use crate::access::tests::{find, nodes};
    use egui::accesskit::Role;
    let folder = scratch("button");
    std::fs::write(folder.join("one.adf"), {
        let mut d = vec![0u8; 4096];
        d[..1024].copy_from_slice(&odd_boot_block(8));
        d
    })
    .unwrap();
    let (mut app, ctx) = super::super::tests::app_with("");
    ctx.enable_accesskit();
    app.open_boot_scan();
    app.running.boot_blocks.scan.as_mut().unwrap().folder = folder.display().to_string();
    let press = |app: &mut Limoniter, name: &str| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
        output.textures_delta.clear();
        let found = nodes(&output);
        let b = find(&found, Role::Button, name).unwrap_or_else(|| panic!("no {name}")).bounds().unwrap();
        let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        for pressed in [true, false] {
            let events = vec![egui::Event::PointerMoved(at), egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }];
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
            output.textures_delta.clear();
        }
    };
    frame(&mut app, &ctx);
    press(&mut app, "Scan");
    for _ in 0..200 {
        frame(&mut app, &ctx);
        if app.running.boot_blocks.scan.as_ref().is_some_and(|s| s.scanned) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let state = app.running.boot_blocks.scan.as_ref().unwrap();
    assert!(state.scanned && state.rows.len() == 1, "{} rows", state.rows.len());
    assert_eq!(state.rows[0].identity.as_ref().unwrap().kind, id::Kind::Unknown);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn getting_the_brainfile_asks_the_person_to_say_they_understand_first() {
    use crate::access::tests::{find, listing, nodes};
    use egui::accesskit::Role;
    crate::bios_get::forget_agreed_for_tests();
    let (mut app, ctx) = super::super::tests::app_with("");
    ctx.enable_accesskit();
    app.open_brainfile_get();
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() };
    let _ = ctx.run_ui(input.clone(), |ui| app.draw_frame(ui));
    let mut output = ctx.run_ui(input, |ui| app.draw_frame(ui));
    output.textures_delta.clear();
    let found = nodes(&output);
    let button = find(&found, Role::Button, "Download").unwrap_or_else(|| panic!("{}", listing(&found)));
    assert!(button.is_disabled(), "Download waits for I understand");
    assert!(matches!(app.running.boot_blocks.get.as_ref().unwrap().stage, GetStage::Understand { ticked: false }));
}

#[test]
fn a_virus_boot_block_is_said_in_the_disk_view() {
    use crate::access::tests::nodes;
    let virus = odd_boot_block(12);
    let places = [3u8, 4, 5, 6];
    let total = places.iter().fold(0u32, |s, i| s.wrapping_add(u32::from_be_bytes(virus[usize::from(*i) * 4..usize::from(*i) * 4 + 4].try_into().unwrap())));
    let folder = scratch("view");
    let brainfile = folder.join("Bootblock.brainfile");
    std::fs::write(&brainfile, bbbf(&[(places, total, "Test Bug")], "BBBF 1.0")).unwrap();
    id::set_brainfile(Some(&brainfile)).unwrap();
    let mut bytes = crate::media::write::Blank::AmigaDd.make("GAME");
    bytes[..1024].copy_from_slice(&virus);
    let image = folder.join("infected.adf");
    std::fs::write(&image, &bytes).unwrap();
    let clean = folder.join("clean.adf");
    std::fs::write(&clean, crate::media::write::Blank::AmigaDd.make("CLEAN")).unwrap();
    let (mut app, ctx) = super::super::tests::app_with("");
    ctx.enable_accesskit();
    let said = |app: &mut Limoniter| {
        let mut found = Vec::new();
        for _ in 0..3 {
            let mut output = ctx.run_ui(crate::app::tests::input(Vec::new()), |ui| app.draw_frame(ui));
            output.textures_delta.clear();
            found = nodes(&output);
        }
        found.iter().filter_map(|(_, n)| n.label().or(n.value()).map(str::to_string)).filter(|l| l.starts_with("Boot block:")).collect::<Vec<_>>().join("\n")
    };
    assert!(app.open_path(&image));
    let lines = said(&mut app);
    assert!(lines.contains("Test Bug virus") && lines.contains("a known virus"), "{lines}");
    // A clean disk says only what its boot block is.
    assert!(app.open_path(&clean));
    let lines = said(&mut app);
    assert!(lines.contains("Boot block: ") && !lines.contains("virus"), "{lines}");
    id::set_brainfile(None).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
}
