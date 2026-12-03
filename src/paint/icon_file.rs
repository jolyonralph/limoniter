//! Amiga Workbench icons (`.info`) in Paint: each picture of the icon becomes a layer ("Normal", and "selected" for
//! how it looks when it is picked), and saving makes an icon of the kind the person chooses from the picture, keeping
//! an old icon's type, tool types, default tool, stack and place when one is saved over. The reading and the writing
//! of the icon's parts are `amiga_icon`'s.

use super::files::{self, Raw};
use super::flatten;
use super::page::{Blend, Page};
use crate::amiga_icon::{self, ImageKind, Make, Pictures};
use crate::i18n::tr;

/// The name of the layer that holds how the icon looks selected.
pub const SELECTED: &str = "selected";

/// Whether the bytes are an icon Paint can open.
pub fn looks_like(bytes: &[u8]) -> bool {
    amiga_icon::looks_like(bytes)
}

/// The icon as a picture: its best picture as a layer, and the selected one as a second layer, hidden. A classic icon
/// is on the Workbench colours, in the depth it was drawn in; the others bring their own palette.
pub fn load(bytes: &[u8]) -> Result<Page, String> {
    let icon = amiga_icon::Icon::read(bytes)?;
    let pictures = icon.pictures();
    let best = pictures.first().ok_or_else(|| tr("This icon has no picture.").to_string())?;
    let layer = |name: &str, rgba: &[u8], visible: bool| Raw { name: name.into(), visible, opacity: 100, blend: Blend::Normal, offset: (0, 0), width: best.width, height: best.height, rgba: rgba.to_vec(), index: None };
    let mut raws = vec![layer(tr("Normal"), &best.normal, true)];
    if let Some(selected) = &best.selected {
        raws.push(layer(SELECTED, selected, false));
    }
    let planar = matches!(best.kind, ImageKind::Planar | ImageKind::Planar1);
    let palette = planar.then(|| {
        let kind = match (best.kind, best.colours) {
            (ImageKind::Planar1, _) => Make::Classic4Old,
            (_, 0..=4) => Make::Classic4,
            _ => Make::Classic8,
        };
        amiga_icon::classic_palette(kind).to_vec()
    });
    let mut page = files::build(best.width, best.height, raws, palette, None)?;
    if planar {
        // The Amiga's own 12-bit colours.
        page.palette.depth = 4;
        page.format.depth = 4;
    }
    page.aspect = best.aspect;
    page.current = 0;
    // The picture is of the icon's own kind, so New picture, the size limits and Save know what it is.
    let make = make_of(bytes).unwrap_or(Make::Classic4);
    if let Some(mut format) = super::format::preset(preset_id(make)) {
        format.width = best.width;
        format.height = best.height;
        format.kind = page.format.kind;
        format.palette = page.palette.colours.clone();
        format.depth = page.format.depth;
        format.aspect = best.aspect;
        page.format = format;
    }
    Ok(page)
}

/// The preset (see `format`) for each kind of icon.
pub fn preset_id(make: Make) -> &'static str {
    match make {
        Make::Classic4Old => "amiga-icon-classic-wb1",
        Make::Classic4 => "amiga-icon-classic-4",
        Make::Classic8 => "amiga-icon-classic-8",
        Make::NewIcons => "amiga-icon-newicons",
        Make::GlowIcons => "amiga-icon-glow",
        Make::Png => "amiga-icon-png",
    }
}

/// The kind of icon a picture of this format is for, if it is one of the icon presets.
pub fn make_for_format(format: &super::format::Format) -> Option<Make> {
    Make::ALL.into_iter().find(|m| preset_id(*m) == format.id)
}

/// The kind of icon the bytes are, for saving over it as the same kind.
pub fn make_of(bytes: &[u8]) -> Option<Make> {
    let icon = amiga_icon::Icon::read(bytes).ok()?;
    let best = icon.pictures().into_iter().next()?;
    Some(match best.kind {
        ImageKind::Planar1 => Make::Classic4Old,
        ImageKind::Planar if best.colours <= 4 => Make::Classic4,
        ImageKind::Planar => Make::Classic8,
        ImageKind::NewIcons => Make::NewIcons,
        ImageKind::GlowIcons => Make::GlowIcons,
        ImageKind::Png => Make::Png,
    })
}

/// The page with only the layers `keep` says yes to, flattened to colours with alpha.
fn seen(page: &Page, keep: impl Fn(&str) -> bool, show: bool) -> Option<Vec<u8>> {
    let mut only = page.clone();
    only.layers.retain(|l| keep(&l.props.name));
    if only.layers.is_empty() {
        return None;
    }
    if show {
        only.layers.iter_mut().for_each(|l| l.props.visible = true);
    }
    Some(flatten::flatten(&only).rgba(only.palette.transparent))
}

fn is_selected(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case(SELECTED)
}

/// The picture as an icon of this kind. The layers called "selected" make the second picture; the rest, as they are
/// seen, the first. `existing` is the icon file being saved over, if any: its details are kept.
pub fn icon_bytes(page: &Page, kind: Make, existing: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let normal = seen(page, |n| !is_selected(n), false).ok_or_else(|| tr("There is no layer for the icon's picture: every layer is called \"selected\".").to_string())?;
    let selected = seen(page, is_selected, true);
    let details = existing.and_then(|b| amiga_icon::Icon::read(b).ok()).map_or_else(amiga_icon::new_details, |i| i.details());
    amiga_icon::make(kind, &Pictures { width: page.width, height: page.height, normal: &normal, selected: selected.as_deref() }, &details)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::Format;
    use crate::paint::page::{Layer, Page, Surface};

    /// A 12 by 8 picture of the Workbench colours in a pattern, with a corner see-through when asked.
    fn picture(colours: usize, clear_corner: bool) -> Page {
        let mut f = Format::custom(12, 8, colours);
        f.palette = (0..colours).map(|i| [(i * 40 + 10) as u8, (i * 17) as u8, 200 - (i * 20) as u8]).collect();
        let mut page = Page::new(f);
        page.layers[0].surface = Surface::Indexed((0..96).map(|i| ((i % 12 + (i / 12) * 2) % colours) as u8).collect());
        if clear_corner {
            page.layers[0].mask[0] = 0;
        }
        page
    }

    fn flat(page: &Page) -> Vec<u8> {
        flatten::flatten(page).rgba(page.palette.transparent)
    }

    fn with_selected(page: &mut Page) {
        let mut layer = Layer::transparent(page.width, page.height, page.is_indexed(), SELECTED);
        for i in 0..page.width * page.height {
            layer.mask[i] = 255;
            if let Surface::Indexed(v) = &mut layer.surface {
                v[i] = ((i + 1) % page.palette.len()) as u8;
            }
        }
        page.layers.push(layer);
    }

    #[test]
    fn newicons_glowicons_and_png_round_trip_the_pictures_and_their_see_through_corner() {
        for kind in [Make::NewIcons, Make::GlowIcons, Make::Png] {
            let mut page = picture(5, true);
            with_selected(&mut page);
            let bytes = icon_bytes(&page, kind, None).unwrap();
            assert!(looks_like(&bytes), "{kind:?}");
            let back = load(&bytes).unwrap();
            assert_eq!(back.layers.len(), 2, "{kind:?}: normal and selected");
            assert_eq!(back.layers[1].props.name, SELECTED);
            assert!(!back.layers[1].props.visible);
            let want = seen(&page, |n| !is_selected(n), false).unwrap();
            assert_eq!(flat(&back), want, "{kind:?} keeps the colours and the clear corner");
            let shown = seen(&back, is_selected, true).unwrap();
            assert_eq!(shown, seen(&page, is_selected, true).unwrap(), "{kind:?} keeps the selected picture");
        }
    }

    #[test]
    fn classic_icons_come_back_on_the_workbench_palette_in_four_or_eight_colours() {
        for (kind, colours) in [(Make::Classic4Old, 4), (Make::Classic4, 4), (Make::Classic8, 8)] {
            let mut page = picture(colours, false);
            page.palette.colours = amiga_icon::classic_palette(kind).to_vec();
            let bytes = icon_bytes(&page, kind, None).unwrap();
            assert_eq!(bytes[..4], [0xE3, 0x10, 0x00, 0x01]);
            let back = load(&bytes).unwrap();
            assert_eq!(back.palette.colours, amiga_icon::classic_palette(kind).to_vec(), "{kind:?}");
            assert_eq!(flat(&back), flat(&page), "{kind:?}");
            assert_eq!(back.palette.depth, 4);
            assert_eq!(back.layers[0].ink_at(1, 0), page.layers[0].ink_at(1, 0));
        }
    }

    #[test]
    fn saving_over_an_icon_keeps_its_type_tool_types_stack_and_place() {
        let old = amiga_icon::tests::made(&["DONOTWAIT", "CX_PRIORITY=0"], Some("SYS:Utilities/MultiView"), true);
        let mut icon = amiga_icon::Icon::read(&old).unwrap();
        let mut d = icon.details();
        d.stack = 20000;
        d.position = Some((30, 40));
        icon.set_details(&d);
        let old = icon.to_bytes();
        let page = load(&old).unwrap();
        for kind in Make::ALL {
            let bytes = icon_bytes(&page, kind, Some(&old)).unwrap();
            let again = amiga_icon::Icon::read(&bytes).unwrap().details();
            assert_eq!(again, d, "{kind:?}");
        }
        // A new icon is a project with a stack.
        let fresh = amiga_icon::Icon::read(&icon_bytes(&page, Make::Classic4, None).unwrap()).unwrap().details();
        assert_eq!((fresh.kind, fresh.stack, fresh.position), (4, 4096, None));
    }

    #[test]
    fn saving_over_an_icon_can_keep_its_kind() {
        let page = picture(4, false);
        for kind in Make::ALL {
            let bytes = icon_bytes(&page, kind, None).unwrap();
            assert_eq!(make_of(&bytes), Some(kind));
        }
        assert_eq!(make_of(b"not an icon"), None);
    }

    #[test]
    fn an_icon_with_no_second_layer_has_only_the_first_picture() {
        let page = picture(4, false);
        let bytes = icon_bytes(&page, Make::GlowIcons, None).unwrap();
        let icon = amiga_icon::Icon::read(&bytes).unwrap();
        assert_eq!(icon.pictures()[0].kind, ImageKind::GlowIcons);
        assert!(icon.pictures()[0].selected.is_none());
        let mut only = picture(4, false);
        only.layers[0].props.name = SELECTED.into();
        assert!(icon_bytes(&only, Make::Png, None).is_err());
    }

    #[test]
    fn every_kind_of_icon_has_a_preset_of_its_own_with_its_limits() {
        use crate::paint::format::{self, Kind};
        for make in Make::ALL {
            let f = format::preset(preset_id(make)).unwrap();
            assert_eq!(f.group, "Amiga icons");
            assert_eq!(make_for_format(&f), Some(make));
            assert!(!f.size_fixed && f.starts_clear, "{make:?}: any size, a clear first layer");
            let big = f.with_size(5000, 5000);
            let limit = match make {
                Make::NewIcons => 93,
                Make::GlowIcons => 256,
                _ => 1024,
            };
            assert_eq!((big.width, big.height), (limit, limit), "{make:?}");
            assert_eq!(f.kind == Kind::TrueColour, make == Make::Png);
        }
        assert_eq!(format::preset("amiga-icon-classic-wb1").unwrap().palette, amiga_icon::classic_palette(Make::Classic4Old).to_vec());
        assert_eq!(format::preset("amiga-icon-classic-8").unwrap().palette.len(), 8);
        assert!(format::preset("amiga-icon-classic-4").unwrap().fixed && !format::preset("amiga-icon-glow").unwrap().fixed);
        assert!(make_for_format(&format::preset("amiga-hires").unwrap()).is_none());
    }

    #[test]
    fn opening_an_icon_picks_the_preset_of_its_kind_and_a_new_picture_of_it_saves_as_that_kind() {
        for kind in Make::ALL {
            let mut page = picture(4, false);
            if kind != Make::Png {
                page.palette.colours = amiga_icon::classic_palette(kind).to_vec();
            }
            let bytes = icon_bytes(&page, kind, None).unwrap();
            let back = load(&bytes).unwrap();
            assert_eq!(back.format.id, preset_id(kind), "{kind:?}");
            assert_eq!((back.format.width, back.format.height), (12, 8));
            assert_eq!(make_for_format(&back.format), Some(kind));
            // Saved again from the opened picture, with no file there to say, it keeps its kind.
            let again = icon_bytes(&back, make_for_format(&back.format).unwrap(), None).unwrap();
            assert_eq!(make_of(&again), Some(kind));
        }
    }
}
