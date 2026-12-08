use super::*;
use crate::limamp_skin::tests::{stored_zip, tiny_skin};
use crate::limamp_skin::{decode_bmp, encode_bmp};

#[test]
fn every_sprite_in_the_table_lies_inside_its_sheet() {
    let own = Skin::own();
    let all = all_sprites();
    assert!(all.len() > 150);
    for n in &all {
        assert!(own.has(n.sprite), "{} {:?}", n.label, n.sprite);
        assert!(!n.label.is_empty());
    }
    // Every sheet has some sprites.
    for s in Sheet::ALL {
        assert!(!sprites_of(s).is_empty(), "{s:?}");
    }
}

#[test]
fn a_new_skin_has_every_sheet_at_its_size() {
    let p = SkinProject::new_own();
    let own = Skin::own();
    assert_eq!(p.images.len(), 13);
    for s in Sheet::ALL {
        let (a, b) = (&p.images[&s], &own.sheets[&s]);
        assert_eq!((a.w, a.h), (b.w, b.h), "{s:?}");
    }
    // Saved and read again by LimAmp: the same sheets.
    let back = Skin::from_wsz(p.wsz_bytes(), "x").unwrap();
    for s in Sheet::ALL {
        assert_eq!(back.sheets[&s], p.images[&s], "{s:?}");
    }
    assert_eq!(back.vis, p.vis);
    assert_eq!(back.pl, p.pl);
}

#[test]
fn the_bitmap_writer_makes_files_the_decoder_reads() {
    let mut im = Image::new(7, 3);
    im.rect(0, 0, 7, 3, [10, 20, 30]);
    im.set(6, 2, [200, 100, 50]);
    let b24 = bmp_bytes(&im, false);
    assert_eq!(u16::from_le_bytes([b24[28], b24[29]]), 24);
    let b8 = bmp_bytes(&im, true);
    assert_eq!(u16::from_le_bytes([b8[28], b8[29]]), 8);
    assert!(b8.len() < b24.len() + 8);
    for b in [&b24, &b8] {
        let back = decode_bmp(b).unwrap();
        assert_eq!(back, im);
    }
    // More than 256 colours stays 24-bit even when 8 is wanted.
    let mut many = Image::new(20, 20);
    for (i, p) in many.px.iter_mut().enumerate() {
        *p = [(i % 256) as u8, (i / 256) as u8, 7, 255];
    }
    let b = bmp_bytes(&many, true);
    assert_eq!(u16::from_le_bytes([b[28], b[29]]), 24);
    assert_eq!(decode_bmp(&b).unwrap(), many);
}

#[test]
fn a_skin_opened_and_saved_gives_the_same_pictures_and_texts() {
    let mut cursor = Image::new(4, 4);
    cursor.rect(0, 0, 4, 4, [1, 2, 3]);
    let mut eight = Image::new(99, 13);
    eight.rect(0, 0, 99, 13, [0, 0, 220]);
    let zip = stored_zip(&[
        ("Tiny/MAIN.BMP", encode_bmp(&{
            let mut m = Image::new(275, 116);
            m.rect(0, 0, 275, 116, [200, 0, 0]);
            m
        })),
        ("tiny/Numbers.bmp", bmp_bytes(&eight, true)),
        ("tiny/viscolor.txt", b"1,2,3,\n4, 5, 6 // dots\n".to_vec()),
        ("tiny/PLEDIT.TXT", b"[Text]\nNormal=#112233\nCurrent=#FFFFFF\nNormalbg=#000000\nSelectedbg=#0000FF\nFont=Tahoma\n".to_vec()),
        ("tiny/region.txt", b"[Normal]\nNumPoints=4\n".to_vec()),
        ("tiny/readme.txt", b"Tiny skin\nAuthor: Pat\n".to_vec()),
    ]);
    let first = SkinProject::from_wsz(zip.clone(), "Tiny").unwrap();
    assert!(first.eight.contains(&Sheet::Numbers) && !first.eight.contains(&Sheet::Main));
    assert_eq!(first.font, "Tahoma");
    assert_eq!(first.maker, "Pat");
    assert_eq!(first.extras.len(), 1);
    let saved = first.wsz_bytes();
    let second = SkinProject::from_wsz(saved.clone(), "Tiny").unwrap();
    for s in Sheet::ALL {
        assert_eq!(first.images[&s], second.images[&s], "{s:?}");
    }
    assert_eq!(first.vis, second.vis);
    assert_eq!(first.pl, second.pl);
    assert_eq!(second.vis[0], [1, 2, 3]);
    assert_eq!(second.pl.normal, [0x11, 0x22, 0x33]);
    assert_eq!(second.font, "Tahoma");
    assert_eq!(second.maker, "Pat");
    assert_eq!(second.extras, first.extras);
    assert!(second.eight.contains(&Sheet::Numbers), "an 8-bit sheet stays 8-bit");
    assert_eq!(second.images[&Sheet::Main].get(5, 5), Some([200, 0, 0, 255]));
    // And a second save is the same file contents.
    assert_eq!(second.pledit_txt(), first.pledit_txt());
    assert_eq!(second.viscolor_txt(), first.viscolor_txt());
    let _ = (tiny_skin(), cursor);
}

#[test]
fn a_sheet_goes_to_a_page_and_back_unchanged() {
    let sheet = Skin::own().sheets[&Sheet::Main].clone();
    let page = page_of(&sheet);
    assert_eq!((page.width, page.height), (sheet.w, sheet.h));
    assert!(!page.is_indexed());
    let back = image_of(&page);
    assert_eq!(back, sheet);
}

#[test]
fn a_painted_sheet_shows_in_the_preview_and_a_click_finds_its_sprite() {
    let mut p = SkinProject::new_own();
    let (before, placed) = compose_preview(&p.to_skin());
    assert_eq!((before.w, before.h), PREVIEW_SIZE);
    let main = p.images.get_mut(&Sheet::Main).unwrap();
    main.rect(2, 100, 8, 8, [255, 0, 255]);
    let (after, _) = compose_preview(&p.to_skin());
    assert_ne!(before, after);
    assert_eq!(after.get(4, 102), Some([255, 0, 255, 255]));
    // A button painted over in the buttons sheet shows where the button is.
    let sprite = skin::cbutton(1, true);
    p.images.get_mut(&Sheet::CButtons).unwrap().rect(i32::from(sprite.x), i32::from(sprite.y), 4, 4, [0, 255, 0]);
    let (shown, _) = compose_preview(&p.to_skin());
    assert_eq!(shown.get(16 + 23 + 1, 88 + 1), Some([0, 255, 0, 255]));
    // Clicking the close button of the main window, then the main window's own background.
    let hit = sprite_at(&placed, 268, 7).unwrap();
    assert_eq!(hit.sprite.sheet, Sheet::TitleBar);
    assert_eq!((hit.sprite.x, hit.sprite.y), (skin::BTN_CLOSE.x, skin::BTN_CLOSE.y));
    assert_eq!(sprite_at(&placed, 3, 100).unwrap().sprite, skin::MAIN_BG);
    assert!(sprite_at(&placed, 300, 5).is_none());
}

#[test]
fn the_colour_files_are_written_as_winamp_reads_them() {
    let mut p = SkinProject::new_own();
    p.pl.normal = [1, 2, 255];
    p.vis[3] = [9, 8, 7];
    p.name = "Zest".into();
    p.maker = "Me".into();
    assert!(p.pledit_txt().contains("Normal=#0102FF"));
    assert!(p.viscolor_txt().lines().nth(3).unwrap().starts_with("9,8,7,"));
    assert_eq!(p.viscolor_txt().lines().count(), 24);
    assert!(p.readme_txt().starts_with("Zest"));
    assert!(p.readme_txt().contains("Maker: Me"));
}
