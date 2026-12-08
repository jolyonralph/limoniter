//! The designer's Rules panel: the game's rules as text, with colours, completion of names, help on words under the
//! pointer, and the checker's problems shown on and under the lines. The text is the game's rules (and is kept in the
//! `.lgame` file); a text with a problem leaves the rules as they were.

use super::bytecode;
use super::game::*;
use super::lang::{self, Colour, Context, Diag};
use super::rules::*;
use super::tab::*;
use crate::i18n::{tf, tr};
use eframe::egui;
use eframe::egui::text::{CCursor, CCursorRange, LayoutJob};
use eframe::egui::{Color32, FontId, Stroke, TextFormat, Ui};
use std::sync::Arc;

fn colour_of(c: Colour) -> Color32 {
    let light = crate::theme::is_light();
    match (c, light) {
        (Colour::Keyword, false) => Color32::from_rgb(120, 180, 255),
        (Colour::Keyword, true) => Color32::from_rgb(20, 80, 190),
        (Colour::Action, false) => Color32::from_rgb(220, 160, 100),
        (Colour::Action, true) => Color32::from_rgb(150, 80, 10),
        (Colour::Number, false) => Color32::from_rgb(150, 220, 150),
        (Colour::Number, true) => Color32::from_rgb(20, 120, 40),
        (Colour::Text, false) => Color32::from_rgb(230, 200, 120),
        (Colour::Text, true) => Color32::from_rgb(130, 90, 0),
        (Colour::Name, false) => Color32::from_rgb(180, 150, 230),
        (Colour::Name, true) => Color32::from_rgb(100, 50, 160),
        (Colour::Comment, false) => Color32::from_gray(130),
        (Colour::Comment, true) => Color32::from_gray(120),
        (Colour::Section, false) => Color32::from_rgb(240, 120, 160),
        (Colour::Section, true) => Color32::from_rgb(170, 20, 80),
        (Colour::Plain, false) => Color32::from_gray(220),
        (Colour::Plain, true) => Color32::from_gray(30),
    }
}

/// How the problems are laid out: the line each is under, its words laid out, and how far it is pushed in.
pub struct Placed {
    pub diag: usize,
    pub indent: f32,
    pub galley: Arc<egui::Galley>,
}

fn problem_colour(ui_visuals: &egui::Visuals, warning: bool) -> Color32 {
    if warning { ui_visuals.warn_fg_color } else { ui_visuals.error_fg_color }
}

/// Each problem's words laid out for the space under its line.
pub fn place_problems(painter: &egui::Painter, visuals: &egui::Visuals, text: &str, diags: &[Diag], font: &FontId, wrap: f32) -> Vec<Placed> {
    let cw = painter.layout_no_wrap("M".into(), font.clone(), Color32::WHITE).size().x;
    diags
        .iter()
        .enumerate()
        .map(|(i, d)| {
            // Pushed in to where the problem starts, unless that leaves too narrow a column for its words: then only
            // to the line's own indentation and a little more.
            let own = text.lines().nth(d.line).map_or(0, |l| l.chars().take_while(|c| c.is_whitespace()).count());
            let wanted = d.start as f32 * cw;
            let room = wrap - wanted;
            let indent = if room >= (wrap * 0.5).max(40.0 * cw) { wanted } else { ((own + 2) as f32 * cw).min((wrap * 0.5).max(0.0)) };
            let mut job = LayoutJob::default();
            job.wrap.max_width = (wrap - indent).max(80.0);
            let mut format = TextFormat::simple(font.clone(), problem_colour(visuals, d.warning));
            if d.fix.is_some() {
                format.underline = Stroke::new(1.0, format.color);
            }
            job.append(&d.message, 0.0, format);
            Placed { diag: i, indent, galley: painter.layout_job(job) }
        })
        .collect()
}

/// Which character of a line carries the height of the problems under it: a space (it can't be seen to move), or the
/// last character.
fn tall_char(chars: &[char], last_row_from: usize) -> Option<usize> {
    let mut from = last_row_from.min(chars.len());
    // A space the wrap dropped at the end of the row above is not part of the last row.
    while from < chars.len() && chars[from].is_whitespace() && from > 0 && last_row_from > 0 {
        from += 1;
    }
    chars[from..].iter().rposition(|c| c.is_whitespace()).map(|p| p + from).or(chars.len().checked_sub(1))
}

/// A character that carries a line's height and so is drawn again, in place, by `paint_problems` (it is made
/// invisible where the text puts it, which is half the problems' height too low).
pub struct Over {
    pub line: usize,
    pub ch: char,
    pub colour: Color32,
    pub underline: Option<Color32>,
    pub font: FontId,
}

/// Where the last row of a line begins (in characters) when it is wrapped to `wrap`.
fn last_row_start(painter: &egui::Painter, chars: &[char], font: &FontId, wrap: f32) -> usize {
    let body: String = chars.iter().collect();
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    job.append(&body, 0.0, TextFormat::simple(font.clone(), Color32::WHITE));
    let galley = painter.layout_job(job);
    galley.rows.iter().take(galley.rows.len().saturating_sub(1)).map(|r| r.glyphs.len()).sum()
}

/// The text as a laid-out job: each token coloured, problems underlined, and the room for the problems' words left
/// under their lines (`placed`; they are painted there afterwards, in `paint_problems`).
pub fn layout(painter: &egui::Painter, text: &str, cx: &Context, diags: &[Diag], placed: &[Placed], font: &FontId, line_h: f32, wrap: f32, visuals: &egui::Visuals, over: &mut Vec<Over>) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let red = visuals.error_fg_color;
    let amber = visuals.warn_fg_color;
    for (ln, line) in text.split_inclusive('\n').enumerate() {
        let body = line.trim_end_matches('\n');
        let chars: Vec<char> = body.chars().collect();
        let mut colour = vec![Colour::Plain; chars.len()];
        for (a, b, c) in lang::colours(body, cx) {
            for slot in colour.iter_mut().take(b.min(chars.len())).skip(a) {
                *slot = c;
            }
        }
        // 0 none, 1 warning, 2 error
        let mut flag = vec![0u8; chars.len()];
        for d in diags.iter().filter(|d| d.line == ln) {
            for slot in flag.iter_mut().take(d.end.min(chars.len())).skip(d.start) {
                *slot = (*slot).max(if d.warning { 1 } else { 2 });
            }
        }
        // The room for the problems under this line.
        let room: f32 = placed.iter().filter(|p| diags[p.diag].line == ln).map(|p| p.galley.size().y).sum();
        let tall = if room > 0.0 { tall_char(&chars, last_row_start(painter, &chars, font, wrap)) } else { None };
        let mut i = 0;
        while i < chars.len() {
            let mut j = i + 1;
            if tall != Some(i) {
                while j < chars.len() && tall != Some(j) && colour[j] == colour[i] && flag[j] == flag[i] {
                    j += 1;
                }
            }
            let piece: String = chars[i..j].iter().collect();
            let mut format = TextFormat::simple(font.clone(), colour_of(colour[i]));
            format.valign = egui::Align::TOP;
            match flag[i] {
                2 => format.underline = Stroke::new(1.5, red),
                1 => format.underline = Stroke::new(1.5, amber),
                _ => {}
            }
            if tall == Some(i) {
                format.line_height = Some(line_h + room);
                if !chars[i].is_whitespace() {
                    over.push(Over { line: ln, ch: chars[i], colour: format.color, underline: (flag[i] > 0).then_some(format.underline.color), font: font.clone() });
                    format.color = Color32::TRANSPARENT;
                    format.underline = Stroke::NONE;
                }
            }
            job.append(&piece, 0.0, format);
            i = j;
        }
        if line.ends_with('\n') {
            let mut format = TextFormat::simple(font.clone(), colour_of(Colour::Plain));
            format.valign = egui::Align::TOP;
            job.append("\n", 0.0, format);
        }
    }
    job
}

/// Paints each problem's words under its line, and answers a click: the problem and whether it was a click.
pub fn paint_problems(ui: &Ui, text: &str, out_galley: &egui::Galley, origin: egui::Pos2, diags: &[Diag], placed: &[Placed], over: &[Over], line_h: f32) -> Option<usize> {
    let starts: Vec<usize> = std::iter::once(0).chain(text.chars().enumerate().filter(|(_, c)| *c == '\n').map(|(i, _)| i + 1)).collect();
    let mut clicked = None;
    for o in over {
        let Some(&line_start) = starts.get(o.line) else { continue };
        let len = text.chars().skip(line_start).take_while(|c| *c != '\n').count();
        let row = out_galley.layout_from_cursor(CCursor::new(line_start + len)).row;
        let Some(row) = out_galley.rows.get(row) else { continue };
        let Some(glyph) = row.glyphs.last() else { continue };
        let pos = origin + egui::vec2(row.pos.x + glyph.pos.x, row.pos.y);
        let rect = ui.painter().text(pos, egui::Align2::LEFT_TOP, o.ch, o.font.clone(), o.colour);
        if let Some(u) = o.underline {
            ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.5, u));
        }
    }
    let mut used: std::collections::HashMap<usize, f32> = std::collections::HashMap::new();
    for p in placed {
        let d = &diags[p.diag];
        let Some(&line_start) = starts.get(d.line) else { continue };
        let line: Vec<char> = text.chars().skip(line_start).take_while(|c| *c != '\n').collect();
        // Under the last row of the whole line, however it wrapped.
        let row = out_galley.layout_from_cursor(CCursor::new(line_start + line.len())).row;
        let Some(row) = out_galley.rows.get(row) else { continue };
        let below = used.entry(d.line).or_insert(0.0);
        let pos = origin + egui::vec2(p.indent, row.pos.y + line_h + *below);
        *below += p.galley.size().y;
        let rect = egui::Rect::from_min_size(pos, p.galley.size());
        let colour = problem_colour(ui.visuals(), d.warning);
        ui.painter().galley(pos, p.galley.clone(), colour);
        let response = ui.interact(rect, ui.make_persistent_id(("gamekit-problem", p.diag)), egui::Sense::click());
        if response.clicked() {
            clicked = Some(p.diag);
        }
        if let Some(fix) = &d.fix {
            response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tf!("Click to change it to {fix}"));
        } else {
            response.on_hover_cursor(egui::CursorIcon::Text);
        }
    }
    clicked
}

/// Rules to start from, as text to add.
fn templates() -> Vec<(String, &'static str, bool)> {
    let actor = |label: &str, text: &'static str| (label.to_string(), text, true);
    vec![
        actor(tr("An actor: walk to and fro along its floor"), "every 2 ticks: walk 1 forward"),
        actor(tr("An actor: patrol between its two points"), "every 2 ticks: move 1 between its patrol points"),
        actor(tr("An actor: chase the player along the floor"), "every 3 ticks: walk 1 towards the player"),
        actor(tr("An actor: fly towards the player"), "every 3 ticks: move 1 towards the player"),
        actor(tr("An actor: run from the player when near"), "every 2 ticks if the player is within 48: walk 1 away from the player"),
        actor(tr("An actor: turn round at a wall or an edge"), "every 2 ticks if it is blocked ahead: turn round"),
        actor(tr("A lift: up and down between its two points"), "every tick: move 1 between its patrol points"),
        (tr("When a room is entered: show a message").to_string(), "when a room is entered: show \"Hello\"", false),
        (tr("When all pickups are collected: open the exit").to_string(), "when all pickups are collected: open the exit", false),
        (tr("Every so often: take from the air").to_string(), "every 5 seconds: take 5 from air", false),
        (tr("While flying: use up fuel").to_string(), "every 5 ticks if player can fly: take 1 from keys", false),
        (tr("Invincible for ten seconds").to_string(), "when touched: player is invincible for 10 seconds, collect it", false),
        (tr("Fly for ten seconds").to_string(), "when touched: player can fly for 10 seconds, collect it", false),
        (tr("A chance of a sound when jumping").to_string(), "when the player jumps if 50% chance: play the sound \"jump\"", false),
        (tr("A message when a counter reaches a number").to_string(), "when score reaches 500: show \"Well done\"", false),
        (tr("When dying: flash the border").to_string(), "when the player dies: flash the border colour 2", false),
    ]
}

/// The word being typed before the caret: where it starts (in characters), the word, and whether it is inside quotes.
fn word_before(text: &str, caret: usize) -> (usize, String, bool) {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let mut a = caret;
    while a > 0 && (chars[a - 1].is_alphanumeric() || matches!(chars[a - 1], '_' | '\'' | '-')) {
        a -= 1;
    }
    let line_start = chars[..a].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1);
    let quotes = chars[line_start..a].iter().filter(|c| **c == '"').count();
    (a, chars[a..caret].iter().collect(), quotes % 2 == 1)
}

fn line_col(text: &str, index: usize) -> (usize, usize) {
    let mut line = 0;
    let mut col = 0;
    for (i, c) in text.chars().enumerate() {
        if i == index {
            break;
        }
        if c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

pub fn rules_panel(tab: &mut GameTab, ui: &mut Ui) {
    ui.strong(tr("Rules"));
    ui.label(tr("The game's rules, written in words: when something happens, what it does. The ready-made rules are here too: read them, change them, add your own."));
    // Make the text again when the game changed some other way (undo, a renamed room).
    if tab.rules_edit.as_ref().is_none_or(|e| e.seen != tab.revision) {
        let text = tab.game.rules_source();
        let cx = Context::of(&tab.game);
        let diags = lang::read(&text, &cx).map_or_else(|d| d, |(_, w)| w);
        tab.rules_edit = Some(RulesEdit { text, diags, seen: tab.revision, ..RulesEdit::default() });
    }
    let Some(mut edit) = tab.rules_edit.take() else { return };
    let cx = Context::of(&tab.game);
    let id = egui::Id::unique("gamekit-rules-text");
    let font = egui::TextStyle::Monospace.resolve(ui.style());

    ui.horizontal_wrapped(|ui| {
        crate::fit::menu_button(ui, tr("Add a rule"), |ui| {
            for (label, text, actor) in templates() {
                if ui.button(label).clicked() {
                    if !edit.text.ends_with('\n') && !edit.text.is_empty() {
                        edit.text.push('\n');
                    }
                    let section = if actor { format!("actor \"{}\"", tab.game.actor_kinds.get(usize::from(tab.actor_kind)).map_or("", |k| k.name.as_str())) } else { "game".to_string() };
                    edit.text.push_str(&format!("\n{section}\n  {text}\n"));
                    edit.wrote = true;
                    ui.close();
                }
            }
        });
        if ui.button(tr("Open as a text tab")).on_hover_text(tr("A copy of the rules text in a tab of its own, to read or keep")).clicked() {
            tab.acts.push(GameAct::OpenRulesText(edit.text.clone()));
        }
        if ui.button(tr("Write it out again")).on_hover_text(tr("Makes the text again from the game's rules (your comments go)")).clicked() {
            edit.text = lang::print(&tab.game);
            edit.wrote = true;
        }
    });

    let mut hover: Option<String> = None;
    let diags_for_layout = edit.diags.clone();
    let cx_for_layout = cx.clone();
    let line_h = ui.ctx().fonts_mut(|f| f.row_height(&font));
    let visuals = ui.visuals().clone();
    let mut over: Vec<Over> = Vec::new();
    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| -> Arc<egui::Galley> {
        over.clear();
        let placed = place_problems(ui.painter(), &visuals, text.as_str(), &diags_for_layout, &font, wrap);
        ui.painter().layout_job(layout(ui.painter(), text.as_str(), &cx_for_layout, &diags_for_layout, &placed, &font, line_h, wrap, &visuals, &mut over))
    };
    let out = egui::TextEdit::multiline(&mut edit.text).id(id).code_editor().desired_width(f32::INFINITY).desired_rows(22).lock_focus(true).layouter(&mut layouter).show(ui);
    let response = out.response.clone();
    let typed = response.changed() || edit.wrote;
    if let Some(pos) = response.hover_pos() {
        let index = out.galley.cursor_from_pos(pos - out.galley_pos).index;
        let (line, col) = line_col(&edit.text, index.into());
        let here: Vec<&Diag> = edit.diags.iter().filter(|d| d.line == line && col >= d.start && col < d.end.max(d.start + 1)).collect();
        if let Some(d) = here.first() {
            hover = Some(d.message.clone());
        } else if let Some(word) = edit.text.lines().nth(line).and_then(|l| lang::word_at(l, col)) {
            hover = lang::help(&word);
        }
    }
    if let Some(h) = hover {
        egui::Response::clone(&response).on_hover_text(h);
    }
    if typed {
        edit.diags = tab.game.set_rules_text(&edit.text);
        edit.seen = tab.revision + u64::from(!diags_are_errors(&edit.diags));
        edit.wrote = false;
        edit.suggest.clear();
    }
    // The problems, each on a line of its own under the line it is about.
    {
        let placed = place_problems(ui.painter(), ui.visuals(), &edit.text, &edit.diags, &font, out.galley.job.wrap.max_width);
        let shown_for = out.galley.job.text.clone();
        if shown_for == edit.text
            && let Some(i) = paint_problems(ui, &edit.text, &out.galley, out.galley_pos, &edit.diags, &placed, &over, line_h)
        {
            let d = edit.diags[i].clone();
            let starts: Vec<usize> = std::iter::once(0).chain(edit.text.chars().enumerate().filter(|(_, c)| *c == '\n').map(|(i, _)| i + 1)).collect();
            let line_start = starts.get(d.line).copied().unwrap_or(0);
            let mut caret = line_start + d.start;
            if let Some((next, at)) = apply_fix(&edit.text, &d) {
                caret = at;
                edit.text = next;
                edit.diags = tab.game.set_rules_text(&edit.text);
                edit.seen = tab.revision + u64::from(!diags_are_errors(&edit.diags));
                edit.suggest.clear();
            }
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
            state.store(ui.ctx(), id);
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
    }
    if response.has_focus()
        && let Some(range) = out.cursor_range
    {
        let caret: usize = range.primary.index.into();
        let (at, prefix, in_quote) = word_before(&edit.text, caret);
        edit.suggest = lang::completions(&prefix, in_quote, &cx);
        edit.prefix_at = at;
        edit.prefix_len = prefix.chars().count();
    }
    if !edit.suggest.is_empty() {
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            ui.weak(tr("Complete:"));
            for s in &edit.suggest {
                if ui.small_button(s).clicked() {
                    chosen = Some(s.clone());
                }
            }
        });
        if let Some(word) = chosen {
            let chars: Vec<char> = edit.text.chars().collect();
            let from = edit.prefix_at.min(chars.len());
            let to = (edit.prefix_at + edit.prefix_len).min(chars.len());
            let mut next: String = chars[..from].iter().collect();
            next.push_str(&word);
            next.extend(&chars[to..]);
            edit.text = next;
            let caret = from + word.chars().count();
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
            state.store(ui.ctx(), id);
            ui.ctx().memory_mut(|m| m.request_focus(id));
            edit.suggest.clear();
            edit.diags = tab.game.set_rules_text(&edit.text);
            edit.seen = tab.revision + u64::from(!diags_are_errors(&edit.diags));
        }
    }

    // What the checker found, under the text.
    let errors = edit.diags.iter().filter(|d| !d.warning).count();
    if edit.diags.is_empty() {
        ui.label(egui::RichText::new(tr("The rules read fine.")).color(Color32::from_rgb(90, 190, 110)));
    } else if errors > 0 {
        ui.label(egui::RichText::new(tf!("{errors} problems. The game keeps the last rules that read fine until they are mended.")).color(ui.visuals().error_fg_color));
    }

    // The bytecode the machines run.
    ui.checkbox(&mut edit.show_code, tr("Show the compiled rules (what the machines run)"));
    if edit.show_code {
        match bytecode::compile(&tab.game) {
            Ok(p) => {
                ui.label(tf!("{} bytes of code, {} rules, {} texts.", p.code.len(), p.rules.len(), p.strings.len()));
                let mut listing = p.listing();
                ui.add(egui::TextEdit::multiline(&mut listing).code_editor().desired_width(f32::INFINITY).interactive(false));
            }
            Err(e) => {
                for m in e {
                    ui.label(m);
                }
            }
        }
    }
    tab.rules_edit = Some(edit);

    ui.separator();
    ui.strong(tr("Counters"));
    let mut remove = None;
    for (i, c) in tab.game.counters.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(80.0));
            ui.add(egui::DragValue::new(&mut c.initial).range(0..=65535).prefix(tr("start ")));
            ui.add(egui::DragValue::new(&mut c.max).range(1..=65535).prefix(tr("most ")));
            ui.checkbox(&mut c.show, tr("shown"));
            if i >= 4 && ui.small_button("\u{2715}").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        tab.game.counters.remove(i);
    }
    if ui.button(tr("Add a counter")).clicked() && tab.game.counters.len() < MAX_VARS {
        let n = tab.game.counters.len() - 3;
        tab.game.counters.push(Counter { name: tf!("counter {n}"), initial: 0, max: 255, show: true });
    }
    ui.separator();
    ui.strong(tr("What the 8-bit machines allow"));
    for (what, used, most) in tab.game.limits() {
        let text = format!("{what}: {used} / {most}");
        ui.label(if used > most { egui::RichText::new(text).color(Color32::from_rgb(230, 90, 90)) } else { egui::RichText::new(text) });
    }
}

/// The text with a problem's suggestion put in its place, and where the caret goes (in characters).
pub fn apply_fix(text: &str, d: &Diag) -> Option<(String, usize)> {
    let fix = d.fix.as_ref()?;
    let line_start: usize = text.split_inclusive('\n').take(d.line).map(|l| l.chars().count()).sum();
    let chars: Vec<char> = text.chars().collect();
    let from = (line_start + d.start).min(chars.len());
    let to = (line_start + d.end).min(chars.len());
    let mut next: String = chars[..from].iter().collect();
    next.push_str(fix);
    next.extend(&chars[to..]);
    Some((next, from + fix.chars().count()))
}

fn diags_are_errors(d: &[Diag]) -> bool {
    d.iter().any(|d| !d.warning)
}
