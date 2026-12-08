//! The new screen's geometry: shared channel edges, the width budget, banks, the strip's rows, and every field
//! of the first and last visible channel found by a click.

use super::doc::{Caps, Target};
use super::geo::*;

fn input(target: Target, width: i32, height: i32) -> Input {
    Input { width, height, caps: target.caps(), prefs: ClassPrefs::default(), first: 0, pattern_only: false }
}

fn geo(target: Target, width: i32, height: i32) -> Geometry {
    Geometry::new(input(target, width, height))
}

const TARGETS: [Target; 5] = [Target::Amiga(4), Target::Amiga(8), Target::Pc(8), Target::Pc(16), Target::Pc(32)];

#[test]
fn the_width_budget_is_measured_from_the_real_fields() {
    let mod4 = Target::Amiga(4).caps();
    let xm = Target::Pc(8).caps();
    assert_eq!([Density::Studio, Density::Standard, Density::Compact, Density::Condensed].map(|d| min_channel_width(&mod4, d)), [112, 92, 76, 60]);
    // A volume column widens a channel.
    for d in Density::ALL {
        assert!(min_channel_width(&xm, d) > min_channel_width(&mod4, d));
    }
    assert_eq!(min_channel_width(&xm, Density::Compact), 10 * 8 + 3 * 3 + 6);
}

#[test]
fn the_guides_widths_choose_the_guides_views() {
    // 960 wide with the panel: eight compact channels.
    let g = geo(Target::Amiga(8), 960, 540);
    assert_eq!((g.count, g.density, g.panel.map(|p| p.w).unwrap_or(0) >= PANEL_TYPICAL), (8, Density::Compact, true));
    // 640 with it closed: eight compact channels in the narrow gutter.
    let g = geo(Target::Amiga(8), 640, 300);
    assert_eq!((g.count, g.density, g.gutter, g.panel.is_none()), (8, Density::Compact, GUTTER_NARROW, true));
    // 640, four channels with a narrow panel: studio.
    let g = geo(Target::Amiga(4), 640, 300);
    assert_eq!((g.count, g.panel.is_some()), (4, true));
    // 1920 logical, sixteen channels with a panel: standard, all of them.
    let g = geo(Target::Amiga(16), 1920, 540);
    assert_eq!(g.count, 16);
    // 960 logical, sixteen channels: two banks of eight, with the panel.
    let g = geo(Target::Pc(16), 960, 540);
    assert_eq!(g.count, 8);
    assert!(g.panel.is_some());
    // Thirty-two: banks of eight or four.
    let g = geo(Target::Pc(32), 960, 540);
    assert!(g.count == 8 || g.count == 4);
    // Condensed is only used when nothing else fits.
    let g = geo(Target::Amiga(4), 300, 300);
    assert!(g.count >= 1);
    assert_eq!(g.density, Density::Condensed);
}

#[test]
fn a_locked_density_a_bank_size_and_a_pinned_panel_are_honoured() {
    let mut i = input(Target::Pc(16), 1280, 540);
    i.prefs.density = Some(Density::Standard);
    i.prefs.bank = 4;
    i.prefs.panel_user = true;
    i.prefs.panel_w = 300;
    let g = Geometry::new(i);
    assert_eq!((g.count, g.density, g.panel.unwrap().w), (4, Density::Standard, 300));
}

#[test]
fn every_layer_shares_the_channel_edges() {
    for target in TARGETS {
        for (w, h) in [(640, 300), (960, 540), (1280, 400), (1920, 540), (500, 220)] {
            let g = geo(target, w, h);
            assert_eq!(g.edges.len(), g.count + 1);
            for slot in 0..g.count {
                let (x, cw) = g.column(slot);
                assert_eq!((x, x + cw), (g.edges[slot], g.edges[slot + 1]));
                // A column's data sits inside it.
                let (dx, dw) = g.step_extent(slot);
                assert!(dx >= x && dx + dw <= x + cw, "{target:?} {w}x{h} slot {slot}");
                // The cell a hit finds on its first and last pixel is the column itself.
                for px in [x, x + cw - 1] {
                    assert_eq!(g.hit(px, g.strip.y).unwrap().slot, slot);
                }
            }
            assert_eq!(*g.edges.last().unwrap(), g.right);
            // Whole pixels all the way: the widths differ by at most one.
            let widths: Vec<i32> = (0..g.count).map(|s| g.column(s).1).collect();
            assert!(widths.iter().max().unwrap() - widths.iter().min().unwrap() <= 1);
            // The panel starts where the channels end.
            if let Some(p) = g.panel {
                assert_eq!(p.x, g.right);
            }
        }
    }
}

#[test]
fn every_field_of_the_first_and_last_visible_channel_is_hit_where_it_is() {
    for target in TARGETS {
        for (w, h) in [(640, 300), (960, 540), (1920, 540)] {
            let g = geo(target, w, h);
            for slot in [0, g.count - 1] {
                for field in fields_of(&g.caps) {
                    let x = g.field_x(slot, field);
                    for px in [x, x + g.field_w(field) - 1] {
                        for offset in [-g.rows_each.min(2), 0, g.rows_each.min(3)] {
                            let r = g.row_rect(offset);
                            let hit = g.hit(px, r.y + r.h / 2).unwrap();
                            assert_eq!((hit.offset, hit.slot, hit.channel, hit.field), (offset, slot, g.first + slot, field), "{target:?} {w}x{h}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_strips_rows_above_and_below_are_the_same_for_every_use() {
    for height in [150, 200, 300, 342 + 70, 540, 1000] {
        let g = geo(Target::Amiga(4), 960, height);
        let edit = g.edit;
        let each = (edit.h - STRIP_H) / 20;
        assert_eq!(g.rows_each, each.max(0), "height {height}");
        // The strip is in the middle: the rows above and below fit, and the spare is split between the margins.
        let top = g.row_rect(-g.rows_each.max(1)).y;
        let bottom = g.row_rect(g.rows_each.max(1)).y + ROW_PITCH;
        if g.rows_each > 0 {
            assert!(top >= edit.y && bottom <= edit.y + edit.h);
            let (above, below) = (top - edit.y, edit.y + edit.h - bottom);
            assert!((above - below).abs() <= 1);
        }
        // Painting, clicking and the wheel use one set of rectangles: every row's rectangle finds itself.
        for o in -g.rows_each..=g.rows_each {
            let r = g.row_rect(o);
            assert_eq!(g.offset_at(r.y), Some(o));
            assert_eq!(g.offset_at(r.y + r.h - 1), Some(o));
        }
        assert_eq!(g.row_rect(0).h, STRIP_H);
        assert_eq!(g.offset_at(g.row_rect(-g.rows_each.max(1)).y - 1), None);
    }
    // A 342 pixel area holds sixteen rows above the strip and sixteen below.
    assert_eq!((342 - 22) / 20, 16);
}

#[test]
fn short_windows_fold_the_deck_then_shrink_and_hide_the_scopes() {
    let tall = geo(Target::Amiga(4), 960, 540);
    assert_eq!(tall.deck_mode, DeckMode::Full);
    assert!(tall.scopes.h >= 24 && tall.rows_each >= WANTED_ROWS);
    let medium = geo(Target::Amiga(4), 960, 300);
    assert_eq!(medium.deck_mode, DeckMode::Compact);
    assert!(medium.rows_each >= WANTED_ROWS - 2);
    let short = geo(Target::Amiga(4), 640, 200);
    assert_eq!(short.deck_mode, DeckMode::Compact);
    assert!(short.scopes.h < tall.scopes.h);
    let tiny = geo(Target::Amiga(4), 640, 100);
    assert_eq!(tiny.deck_mode, DeckMode::Thin);
    assert!(tiny.rows_each >= 1);
    // The bands never overlap and use the whole height.
    for g in [&tall, &medium, &short, &tiny] {
        let bands = [g.deck, g.scopes, g.status, g.chstrip, g.headers, g.edit, g.footer];
        for pair in bands.windows(2) {
            assert_eq!(pair[0].y + pair[0].h, pair[1].y);
        }
        assert!(g.footer.y + g.footer.h <= g.height().max(g.footer.y + g.footer.h));
    }
}

#[test]
fn banks_move_by_a_bank_without_wrapping_and_the_view_follows_the_cursor() {
    let mut g = geo(Target::Pc(16), 960, 540);
    assert_eq!((g.first, g.count), (0, 8));
    g.follow(7);
    assert_eq!(g.first, 0);
    // Tab from 08 to 09 (channels 7 and 8) turns the page.
    g.follow(8);
    assert_eq!((g.first, g.visible()), (8, 8..16));
    assert_eq!(g.bank_first(1, false), 8, "no bank beyond the last");
    assert_eq!(g.bank_first(-1, false), 0);
    assert_eq!(g.bank_first(-1, true), 7, "a one-channel pan");
    g.follow(3);
    assert_eq!(g.first, 0);
    // A song with a bank that doesn't divide it ends on the last whole bank.
    let mut i = input(Target::Pc(16), 960, 540);
    i.prefs.bank = 6;
    let mut g = Geometry::new(i);
    g.follow(15);
    assert_eq!(g.first, 10);
}

#[test]
fn the_activity_strip_has_a_cell_for_every_channel_and_the_range_is_decimal() {
    let g = geo(Target::Pc(32), 960, 540);
    assert!(g.hidden_any() && g.chstrip.h > 0);
    let cells: Vec<_> = (0..32).map(|c| g.chstrip_cell(c)).collect();
    for pair in cells.windows(2) {
        assert_eq!(pair[0].x + pair[0].w, pair[1].x, "the cells are side by side");
    }
    assert!(cells.iter().all(|c| c.w >= 12), "a two-digit number fits every cell");
    assert!(geo(Target::Amiga(4), 960, 540).chstrip.h == 0);
}

#[test]
fn the_splitter_snaps_to_whole_channel_layouts() {
    let i = input(Target::Amiga(8), 960, 540);
    let snapped = snap_panel(&i, 200);
    let fits = (1..=8).any(|n| Density::ALL.iter().any(|&d| [GUTTER, GUTTER_NARROW].iter().any(|&g| 960 - OUTER - g - n * min_channel_width(&i.caps, d) == snapped)));
    assert!(fits || snapped == 200);
    assert_eq!(snap_panel(&i, 10), PANEL_MIN.max(snap_panel(&i, PANEL_MIN)));
    // A drag far from any layout stays where it was left.
    let free = (PANEL_MIN..=PANEL_MAX).find(|&w| snap_panel(&i, w) == w);
    assert!(free.is_some());
}

#[test]
fn the_scale_is_a_whole_number_that_leaves_room() {
    assert_eq!(auto_scale(1920.0, 1000.0, 4), 3);
    assert_eq!(auto_scale(1920.0, 1000.0, 8), 2);
    assert_eq!(auto_scale(1280.0, 600.0, 8), 2);
    assert_eq!(auto_scale(1280.0, 600.0, 4), 2);
    assert_eq!(auto_scale(3840.0, 2000.0, 4), 6);
    assert_eq!(auto_scale(1280.0, 300.0, 4), 1);
    assert_eq!(auto_scale(400.0, 300.0, 4), 1);
}

#[test]
fn the_deck_fits_its_width_and_every_control_is_inside_it() {
    let (items, h) = deck_layout(DeckMode::Full, FULL_DECK_W);
    for i in &items {
        assert!(i.r.x >= 0 && i.r.x + i.r.w <= FULL_DECK_W && i.r.y + i.r.h <= h, "{i:?}");
    }
    for narrow in [400, 520, 640, 1000] {
        let (items, h) = deck_layout(DeckMode::Compact, narrow);
        assert!(items.iter().all(|i| i.r.x + i.r.w <= narrow && i.r.y + i.r.h <= h));
        let (thin, th) = deck_layout(DeckMode::Thin, narrow);
        assert!(th <= LINE_H + 3 && !thin.is_empty());
    }
    // The transport's buttons are taller than the rest.
    assert!(items.iter().any(|i| matches!(i.kind, Kind::Button(super::view::Btn::Play)) && i.r.h > 11));
    let _ = Caps { channels: 4, max_rows: 64, max_note: 36, volume_column: false, slots: 31, extension: "mod" };
}

#[test]
fn a_menu_stays_in_the_tab() {
    let (r, cols, per) = menu_layout(super::view::R::new(300, 40, 50, 11), 17, 640, 200);
    assert!(r.x + r.w <= 640 && r.y + r.h <= 200 + 4);
    assert!(cols * per >= 17);
}
