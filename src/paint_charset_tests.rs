//! Character sets in Limonite Paint, in the whole window: a font opened as a sheet, painted, saved as each format
//! and read back, the New character set box for each kind, the panel drawn, and the operations as undo steps.

use super::paint_host::PaintAct;
use super::tests::{app_with, draw};
use super::*;
use crate::font_map;
use crate::font_sheet::SheetInfo;
use crate::paint::text::Face;
use paint_charset_host::{NewCharsetBox, PixelKind, Start};
use crate::lfont::own_8x8;

fn folder(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("limoniter-paint-charset-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&f).unwrap();
    f
}

fn page(app: &mut Limoniter) -> &mut crate::paint::page::Page {
    let at = app.active;
    &mut app.docs[at].paint.as_deref_mut().unwrap().editor.page
}

#[test]
fn a_font_opens_as_a_sheet_and_saves_back_as_each_file() {
    let dir = folder("files");
    let font = own_8x8();
    let path = dir.join("a.lfont");
    std::fs::write(&path, font.to_text()).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_font_page(&path));
    draw(&mut app, &ctx, Vec::new());
    let p = page(&mut app);
    assert_eq!((p.width, p.height), (128, 56));
    assert_eq!(p.charset.as_ref().unwrap().cells.len(), font.glyphs.len());
    // Saved unchanged, the file is the same font.
    let at = app.active;
    assert_eq!(app.paint_write_charset(at, &path), Some(true));
    assert_eq!(crate::lfont::Font::from_text(&std::fs::read_to_string(&path).unwrap()).unwrap(), font);
    // Painted on, a pixel survives to the file.
    let mut px = page(&mut app).sheet_pixels().unwrap();
    px[0] = 1;
    assert!(page(&mut app).set_sheet_pixels("Test", &px));
    for name in ["b.lfont", "b.psf", "b.bdf", "b.bin", "b.prg"] {
        let p = dir.join(name);
        assert_eq!(app.paint_write_charset(at, &p), Some(true), "{name}");
        assert!(std::fs::metadata(&p).unwrap().len() > 100);
    }
    let back = crate::font_files::read(&std::fs::read(dir.join("b.lfont")).unwrap(), "b.lfont").unwrap();
    assert_eq!(back.glyphs[0].pixels[0], 1);
    let psf = crate::font_files::read(&std::fs::read(dir.join("b.psf")).unwrap(), "b.psf").unwrap();
    assert_eq!(psf.glyphs.len(), font.glyphs.len());
    // A picture's ending isn't a font's.
    assert_eq!(app.paint_write_charset(at, &dir.join("c.png")), None);
    assert_eq!(std::fs::read(dir.join("b.prg")).unwrap()[..2], [0x00, 0x30]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_new_box_makes_a_set_for_each_machine_and_kind() {
    let (mut app, ctx) = app_with("");
    app.paint_act(PaintAct::NewCharset);
    assert!(app.paint_new_charset.is_some());
    draw(&mut app, &ctx, Vec::new());
    app.paint_new_charset = None;
    for (machine, kind, size, count, start) in [
        (Some("spectrum"), PixelKind::OneBit, (8, 8), 96, Start::Generic),
        (Some("c64-upper"), PixelKind::OneBit, (8, 8), 128, Start::Generic),
        (Some("c64-upper"), PixelKind::C64Multi, (4, 8), 128, Start::Generic),
        (Some("atari8"), PixelKind::OneBit, (8, 8), 128, Start::Blank),
        (None, PixelKind::TwoBit, (8, 8), 256, Start::Generic),
        (None, PixelKind::Next4, (8, 8), 256, Start::Generic),
        (None, PixelKind::Next8, (8, 8), 64, Start::Blank),
        (Some("pc"), PixelKind::OneBit, (8, 16), 256, Start::Generic),
        (None, PixelKind::OneBit, (6, 8), 96, Start::Generic),
        (None, PixelKind::OneBit, (16, 16), 96, Start::Outline),
    ] {
        let mut b = NewCharsetBox::default();
        b.machine = machine.map(|id| font_map::machines().iter().position(|m| m.id == id).unwrap());
        b.kind = kind;
        b.size = size;
        b.count = count;
        b.start = start;
        b.face = b.faces.iter().position(|f| matches!(f, Face::Outline { family, .. } if family.starts_with("Hack"))).unwrap_or(0);
        let info = b.sheet().unwrap_or_else(|e| panic!("{machine:?} {kind:?}: {e}"));
        assert_eq!((info.font.width, info.font.height, info.font.depth), (size.0, size.1, kind.depth()));
        assert!(info.cells.len() >= count.min(96), "{machine:?} {kind:?}");
        app.open_charset_sheet(info);
        for _ in 0..2 {
            draw(&mut app, &ctx, Vec::new());
        }
        let p = page(&mut app);
        assert_eq!(p.palette.len(), (1usize << kind.depth()).max(2));
        assert_eq!(p.aspect, if kind == PixelKind::C64Multi { 2.0 } else { 1.0 });
        let font = p.charset.as_ref().unwrap().read_back(&p.sheet_pixels().unwrap());
        // 'A' is there with its pixels, except in the blank sets.
        if start != Start::Blank {
            assert!(font.find_char('A').unwrap().pixels.iter().any(|v| *v != 0), "{machine:?} {kind:?}");
        }
    }
}

#[test]
fn the_panels_operations_are_undo_steps_on_the_selection_or_all() {
    let (mut app, ctx) = app_with("");
    app.open_charset_sheet(SheetInfo::new(own_8x8(), None, 0));
    draw(&mut app, &ctx, Vec::new());
    let before = page(&mut app).sheet_pixels().unwrap();
    let info = page(&mut app).charset.as_deref().unwrap().clone();
    let mut px = before.clone();
    assert!(info.apply(&mut px, &(0..info.cells.len()).collect::<Vec<_>>(), crate::font_sheet::Op::Invert));
    assert!(page(&mut app).set_sheet_pixels("Invert", &px));
    assert_eq!(page(&mut app).sheet_pixels().unwrap(), px);
    assert!(page(&mut app).undo().is_some());
    assert_eq!(page(&mut app).sheet_pixels().unwrap(), before);
    // The panel draws, with the preview as the C64 has it and a report for the Spectrum.
    app.charset_ui.show_as = Some("c64-upper");
    draw(&mut app, &ctx, Vec::new());
    app.charset_ui.show_as = None;
    draw(&mut app, &ctx, Vec::new());
}
