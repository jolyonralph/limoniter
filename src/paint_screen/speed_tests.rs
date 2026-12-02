//! How fast a large brush drags: the editor's own work and the screen's per-frame work, per step. The ignored
//! `drag_speed` prints a table (run it with `--release -- --ignored --nocapture drag_speed`); `a_big_brush_step_is_quick`
//! is a loose bound that shows a regression, and `strokes_paint_the_same_pixels` pins what a scripted stroke paints.

use super::*;
use crate::paint::brush::PaintMode;
use crate::paint::editor::new_page;
use crate::paint::format::{Format, Kind};
use crate::paint::page::{Ink, Page};
use crate::paint::raster::{self, Brush};
use std::time::{Duration, Instant};

fn true_colour(w: usize, h: usize) -> Page {
    let mut f = Format::custom(w, h, 256);
    f.kind = Kind::TrueColour;
    f.size_fixed = false;
    new_page(f)
}

fn preset(id: &str) -> Page {
    new_page(Format::presets().into_iter().find(|f| f.id == id).unwrap())
}

fn editor_of(page: Page) -> Editor {
    let mut e = Editor::new(page);
    e.set_rgb(Pen::Left, [200, 40, 90]);
    e.select_tool(Tool::Continuous);
    e
}

/// A path of `n` steps about the page, some pixels apart.
fn path(w: i32, h: i32, n: usize) -> Vec<Pt> {
    let (cx, cy, rx, ry) = (w as f32 / 2.0, h as f32 / 2.0, w as f32 / 3.0, h as f32 / 3.0);
    (0..n).map(|i| {
        let t = i as f32 * 0.07;
        ((cx + rx * t.cos() * (1.0 + 0.2 * (t * 3.0).sin())) as i32, (cy + ry * t.sin()) as i32)
    }).collect()
}

#[derive(Default)]
struct Times {
    stamp: Duration,
    flatten: Duration,
    image: Duration,
    upload: Duration,
    begin: Duration,
    end: Duration,
}

/// Drags the path as the screen does: each step is a drag and then a frame's refresh.
fn run(tab: &mut PaintTab, ctx: &egui::Context, pts: &[Pt]) -> Times {
    let mut t = Times::default();
    tab.refresh(ctx);
    let s = Instant::now();
    tab.editor.press(pts[0], Pen::Left, Mods::default());
    t.begin = s.elapsed();
    tab.refresh(ctx);
    for &p in &pts[1..] {
        let s = Instant::now();
        tab.editor.drag(p, Mods::default());
        t.stamp += s.elapsed();
        // The frame, as `refresh` does it, piece by piece.
        if let Some(r) = tab.editor.take_refresh() {
            let r = flatten::display_rect(&tab.editor.page, r.intersect(tab.editor.page.rect()));
            let s = Instant::now();
            flatten::flatten_rect(&tab.editor.page, &mut tab.flat, r);
            t.flatten += s.elapsed();
            let s = Instant::now();
            let image = tab.image(r);
            t.image += s.elapsed();
            let s = Instant::now();
            if let Some(tex) = &mut tab.texture {
                tex.set_partial([r.x0 as usize, r.y0 as usize], image, egui::TextureOptions::NEAREST);
            }
            t.upload += s.elapsed();
        }
    }
    let s = Instant::now();
    tab.editor.release(*pts.last().unwrap(), Mods::default());
    t.end = s.elapsed();
    tab.refresh(ctx);
    t
}

fn tab_of(page: Page, size: i32, custom: bool) -> PaintTab {
    let mut e = editor_of(page);
    if custom {
        stripes(&mut e.page, size);
        let r = PRect::new(0, 0, size, size);
        e.select_tool(Tool::PickBrush(false));
        e.pick_up(r, None, false, true);
        e.select_tool(Tool::Continuous);
    } else {
        e.brush_index = 4;
        e.brush_size = size;
    }
    PaintTab::new(e)
}

#[test]
#[ignore]
fn drag_speed() {
    let ctx = egui::Context::default();
    let cases: Vec<(&str, Page)> = vec![
        ("true colour 512x512", preset("modern-icon-512")),
        ("true colour 1920x1080", true_colour(1920, 1080)),
        ("amiga lo-res 320x256", preset("amiga-lores-pal")),
        ("HAM6 320x256", preset("amiga-ham6")),
    ];
    println!("{:<24} {:<14} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}   (ms per step; press and release are once)", "page", "brush", "stamp", "flatten", "image", "upload", "press", "release");
    for (name, page) in cases {
        for (bname, size, custom) in [("round 64", 64, false), ("round 100", 100, false), ("picked 100", 100, true), ("picked 128", 128, true)] {
            let (w, h) = (page.width as i32, page.height as i32);
            let mut tab = tab_of(page.clone(), size, custom);
            let n = 200;
            let t = run(&mut tab, &ctx, &path(w, h, n + 1));
            let ms = |d: Duration| d.as_secs_f64() * 1000.0 / n as f64;
            println!("{:<24} {:<14} {:>8.3} {:>8.3} {:>8.3} {:>8.3} {:>8.1} {:>8.1}", name, bname, ms(t.stamp), ms(t.flatten), ms(t.image), ms(t.upload), t.begin.as_secs_f64() * 1000.0, t.end.as_secs_f64() * 1000.0);
        }
    }
}

/// Something to pick up: stripes of two colours over the page's corner.
fn stripes(page: &mut Page, size: i32) {
    let (a, b) = if page.is_indexed() { (Ink::Index(1), Ink::Index(2)) } else { (Ink::Rgb([250, 200, 20]), Ink::Rgb([20, 90, 200])) };
    page.stroke("t", |p| {
        for y in 0..size {
            for x in 0..size {
                p.plot(x, y, if (x / 7 + y / 5) % 2 == 0 { a } else { b });
            }
        }
    });
}

/// A scripted stroke the way the tool did it before the fast paths: the union of the stamps through a sorted set,
/// and a pixel at a time through `plot`.
fn slow_stroke(page: &mut Page, brush: Option<(&crate::paint::brush::CBrush, PaintMode)>, round: &Brush, ink: Ink, pts: &[Pt]) {
    page.begin_stroke("slow");
    let paint = |page: &mut Page, centres: &[Pt]| match brush {
        None => {
            let set: std::collections::BTreeSet<Pt> = centres.iter().flat_map(|&c| round.stamp(c)).collect();
            let mut v: Vec<Pt> = set.into_iter().collect();
            v.sort_by_key(|&(x, y)| (y, x));
            for (x, y) in v {
                page.plot(x, y, ink);
            }
        }
        Some((cb, mode)) => {
            for &c in centres {
                for ((x, y), colour) in cb.stamp(c, mode, page.resolve(ink).unwrap_or(ink)) {
                    page.plot(x, y, colour);
                }
            }
        }
    };
    paint(page, &[pts[0]]);
    page.ham_live();
    for w in pts.windows(2) {
        paint(page, &raster::line(w[0], w[1]));
        page.ham_live();
    }
    page.end_stroke();
}

fn same_picture(a: &Page, b: &Page, what: &str) {
    assert_eq!(flatten::flatten(a), flatten::flatten(b), "{what}: what is seen");
    for (la, lb) in a.layers.iter().zip(&b.layers) {
        assert!(la.surface == lb.surface && la.mask == lb.mask, "{what}: the layer");
    }
}

#[test]
fn strokes_paint_the_same_pixels() {
    let pages: Vec<(&str, Page)> = vec![("true colour", true_colour(160, 120)), ("indexed", preset("amiga-lores-pal")), ("HAM6", preset("amiga-ham6")), ("cells", preset("zx-spectrum"))];
    for (name, page) in pages {
        for custom in [false, true] {
            let mut start = page.clone();
            stripes(&mut start, 24);
            let mut e = editor_of(start.clone());
            if custom {
                e.select_tool(Tool::PickBrush(false));
                assert!(e.pick_up(PRect::new(0, 0, 24, 24), None, false, false));
                e.select_tool(Tool::Continuous);
            } else {
                e.brush_index = 4;
                e.brush_size = 21;
            }
            let ink = e.ink(Pen::Left);
            let pts = path(page.width as i32, page.height as i32, 40);
            let round = e.brush();
            let cb = e.custom.clone();
            let mode = e.mode;
            e.press(pts[0], Pen::Left, Mods::default());
            for &p in &pts[1..] {
                e.drag(p, Mods::default());
            }
            e.release(*pts.last().unwrap(), Mods::default());
            let mut slow = start;
            slow_stroke(&mut slow, cb.as_ref().map(|c| (c, mode)), &round, ink, &pts);
            same_picture(&e.page, &slow, &format!("{name}, {}", if custom { "picked brush" } else { "round brush" }));
        }
    }
}

/// The fastest of five strokes of a 128-pixel brush on 512x512 true colour, per step, in the editor's own work and
/// the frame's: a generous bound, only there so that a regression shows.
#[test]
fn a_big_brush_step_is_quick() {
    let ctx = egui::Context::default();
    let pts = path(512, 512, 31);
    let mut best = f64::MAX;
    for _ in 0..5 {
        let mut tab = tab_of(preset("modern-icon-512"), 128, true);
        let started = Instant::now();
        run(&mut tab, &ctx, &pts);
        best = best.min(started.elapsed().as_secs_f64() * 1000.0 / 30.0);
    }
    assert!(best < 20.0, "a step takes {best:.1} ms");
}
