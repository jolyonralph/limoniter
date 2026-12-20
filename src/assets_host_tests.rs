use super::super::tests::app_with;
use super::*;

fn run(app: &mut Limoniter, ctx: &Context) {
    for _ in 0..3 {
        ctx.run_ui(Default::default(), |ui| app.assets_windows(ui.ctx())).textures_delta.clear();
    }
}

#[test]
fn every_window_draws() {
    let (mut app, ctx) = app_with("");
    app.doc().text.set_content(vec!["<svg xmlns=\"http://www.w3.org/2000/svg\"><g/></svg>".into()]);
    for action in [Action::TidySvg, Action::ResizePictures, Action::CropGif, Action::ConvertVideos, Action::GifFromVideo, Action::QrCode, Action::AddGitignore, Action::AddLicence, Action::HttpStatus, Action::MimeTypes] {
        app.assets_command(action);
    }
    run(&mut app, &ctx);
    assert!(app.assets.tidy.is_some() && app.assets.qr.is_some() && app.assets.refs.is_some());
    // The QR code was made, and a longer text and each level still draw.
    for ecc in qr::Ecc::ALL {
        let q = app.assets.qr.as_mut().unwrap();
        q.ecc = ecc;
        q.text = "x".repeat(300);
        run(&mut app, &ctx);
        assert!(app.assets.qr.as_ref().unwrap().made.as_ref().unwrap().6.is_ok());
    }
    app.assets.qr.as_mut().unwrap().text = "y".repeat(4000);
    run(&mut app, &ctx);
    assert!(app.assets.qr.as_ref().unwrap().made.as_ref().unwrap().6.is_err());
    for f in pr::Format::ALL {
        for by in pr::By::ALL {
            let p = app.assets.pictures.as_mut().unwrap();
            p.options.format = f;
            p.options.by = by;
            run(&mut app, &ctx);
        }
    }
    app.assets.refs.as_mut().unwrap().tab = RefTab::Mime;
    app.assets.refs.as_mut().unwrap().query = "png".into();
    run(&mut app, &ctx);
}

#[test]
fn tidy_svg_is_one_undo_and_only_for_svg() {
    let (mut app, ctx) = app_with("");
    app.doc().text.set_content(["<svg xmlns=\"http://www.w3.org/2000/svg\">", "<!-- gone -->", "<rect width=\"10.00001\" height=\"5\"/>", "</svg>"].map(String::from).to_vec());
    app.assets_command(Action::TidySvg);
    run(&mut app, &ctx);
    // The window made its result; press Tidy by applying it as the button does.
    let text = match &app.assets.tidy.as_ref().unwrap().made {
        Some((_, _, _, Ok(t))) => t.clone(),
        other => panic!("{other:?}"),
    };
    assert!(!text.contains("gone") && text.contains("width=\"10\""), "{text}");
    app.doc().text.replace_selection_or_all(&text);
    assert!(!app.doc().text.line(0).contains("gone"));
    app.doc().text.undo();
    assert!(app.doc().text.all_lines().iter().any(|l| l.contains("gone")));
    let (mut plain, _ctx) = app_with("");
    plain.doc().text.set_content(vec!["hello".into()]);
    plain.assets_command(Action::TidySvg);
    assert!(plain.assets.tidy.is_none());
}

#[test]
fn the_qr_svg_goes_in_at_the_cursor_and_references_put_text_in() {
    let (mut app, _ctx) = app_with("");
    let code = qr::encode(b"hello", qr::Ecc::M, 1, None).unwrap();
    app.insert_from_tool("QR code maker", &code.svg(4, 4, [0, 0, 0], [255, 255, 255]));
    assert!(app.doc().text.line(0).starts_with("<svg"));
    app.insert_from_tool("References", "404 Not Found");
    assert!(app.doc().text.all_lines().iter().any(|l| l.contains("404 Not Found")));
}

#[test]
fn gitignore_and_licence_files_are_written_to_the_folder_without_clobbering() {
    let dir = std::env::temp_dir().join(format!("limoniter-assets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "").unwrap();
    let (mut app, ctx) = app_with("");
    app.docs[app.active].path = Some(dir.join("main.rs"));
    app.assets_command(Action::AddGitignore);
    assert!(app.assets.ignore.as_ref().unwrap().chosen[0], "Rust ticked for a Cargo folder");
    app.assets_command(Action::AddLicence);
    run(&mut app, &ctx);
    assert_eq!(app.assets_folder().as_deref(), Some(dir.as_path()));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_webp_choice_draws_and_is_remembered_for_the_session() {
    let (mut app, ctx) = app_with("");
    app.assets_command(Action::ResizePictures);
    let p = app.assets.pictures.as_mut().unwrap();
    assert_eq!(p.options.webp, crate::webp_lossy::Choice { lossy: false, quality: 80 }, "lossless at first, with 80 ready");
    p.options.format = pr::Format::WebP;
    p.options.webp = crate::webp_lossy::Choice { lossy: true, quality: 65 };
    run(&mut app, &ctx);
    // Closed and opened again, it starts from the last choice; Paint's Save as WebP box starts from it too.
    app.assets.pictures = None;
    app.assets_command(Action::ResizePictures);
    assert_eq!(app.assets.pictures.as_ref().unwrap().options.webp, crate::webp_lossy::Choice { lossy: true, quality: 65 });
    assert_eq!(app.assets.webp, crate::webp_lossy::Choice { lossy: true, quality: 65 });
    // And what it makes is a lossy WebP.
    let img = crate::quantise::Image { width: 40, height: 30, rgba: (0..40 * 30).flat_map(|i| [(i % 256) as u8, 90, 200, 255]).collect() };
    let options = pr::Options { format: pr::Format::WebP, ..app.assets.pictures.as_ref().unwrap().options.clone() };
    let made = pr::encode(&img, &options).unwrap();
    assert_eq!(&made[12..16], b"VP8 ");
    assert_eq!(crate::quantise::read_picture("a.webp", &made).unwrap().width, 40);
}
