//! What sits beside Play: the sound's controls, the trace of why things happened (each tick's events, the rules that
//! ran, the counters and abilities that changed) and the rules themselves to read, a click on a rule in the trace
//! going to its line.

use super::game::Game;
use super::lang::{self, Context};
use super::play::{Play, TickTrace, Watch};
use super::rules::ABILITIES;
use super::rules_ui;
use super::sim::{self, Logged};
use crate::i18n::{tf, tr};
use eframe::egui::{self, Color32, FontId, Ui};

/// The keys held in a tick, in words.
fn keys_text(input: u8) -> String {
    let mut parts = Vec::new();
    for (bit, word) in [(sim::LEFT, tr("left")), (sim::RIGHT, tr("right")), (sim::UP, tr("up")), (sim::DOWN, tr("down")), (sim::JUMP, tr("jump"))] {
        if input & bit != 0 {
            parts.push(word.to_string());
        }
    }
    parts.join("+")
}

/// A watched thing's name.
pub fn watch_name(g: &Game, w: Watch) -> String {
    match w {
        Watch::Counter(i) => g.counters.get(i).map_or_else(String::new, |c| c.name.clone()),
        Watch::Ability(i) => ABILITIES.get(i).map_or_else(String::new, |a| a.label()),
    }
}

/// One tick of the trace as lines of words; a rule's line is given with its place in the text.
pub struct TraceLine {
    pub text: String,
    /// The line (0-based) in the rules text this is about, when it is a rule.
    pub rule_line: Option<usize>,
}

/// What a tick's entry says, in order: the events and rules, what was played, and what changed.
pub fn describe(g: &Game, rule_lines: &[usize], source: &[&str], t: &TickTrace) -> Vec<TraceLine> {
    let names = g.names();
    let mut out = Vec::new();
    for l in &t.logged {
        match l {
            Logged::Event(e) => out.push(TraceLine { text: lang::event_text(*e, &names), rule_line: None }),
            Logged::Crossed { var, old, new } => out.push(TraceLine { text: tf!("{} went from {old} to {new}", names.var(*var)), rule_line: None }),
            Logged::Rule(n) => {
                let line = rule_lines.get(*n).copied();
                let words = line.and_then(|l| source.get(l)).map_or_else(|| tf!("rule {}", n + 1), |s| s.trim().to_string());
                out.push(TraceLine { text: format!("  \u{2192} {words}"), rule_line: line });
            }
        }
    }
    for e in &t.effects {
        let text = match e {
            sim::Effect::Sound(n) => tf!("played the sound \"{n}\""),
            sim::Effect::Music(n) => tf!("played the music \"{n}\""),
            sim::Effect::Message(m) => tf!("showed \"{m}\""),
            sim::Effect::Border(c) => tf!("flashed the border colour {c}"),
        };
        out.push(TraceLine { text, rule_line: None });
    }
    for (v, old, new) in &t.vars {
        out.push(TraceLine { text: format!("{}: {old} \u{2192} {new}", g.counters.get(*v).map_or("", |c| c.name.as_str())), rule_line: None });
    }
    for (a, old, new) in &t.abilities {
        out.push(TraceLine { text: format!("{}: {old} \u{2192} {new}", ABILITIES.get(*a).map_or_else(String::new, |x| x.label())), rule_line: None });
    }
    out
}

/// The sound's controls: mute, volume, and which release's sounds.
pub fn sound_controls(g: &Game, play: &mut Play, ui: &mut Ui) {
    let before = (play.audio.muted, play.audio.volume);
    ui.checkbox(&mut play.audio.muted, tr("Mute")).on_hover_text(tr("Silences the sound and the music"));
    ui.add(egui::Slider::new(&mut play.audio.volume, 0.0..=1.0).show_value(false)).on_hover_text(tr("Volume"));
    if g.releases.len() > 1 {
        let shown = g.releases.get(play.audio.release).map_or_else(String::new, |r| r.machine.clone());
        let mut chosen = play.audio.release;
        egui::ComboBox::from_id_salt("gamekit-play-sounds").selected_text(shown).show_ui(ui, |ui| {
            for (i, r) in g.releases.iter().enumerate() {
                ui.selectable_value(&mut chosen, i, &r.machine);
            }
        });
        if chosen != play.audio.release {
            play.audio.choose_release(chosen);
            play.audio.play_music(g);
        }
    }
    if play.audio.music_playing() {
        ui.label("\u{266A}").on_hover_text(tr("The music is playing"));
    }
    if before != (play.audio.muted, play.audio.volume) {
        play.audio.remember();
    }
    for note in std::mem::take(&mut play.audio.notes) {
        ui.colored_label(ui.visuals().warn_fg_color, note);
    }
}

/// The panel beside Play: the trace, or the rules.
pub fn side_panel(g: &Game, play: &mut Play, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut play.show_rules, false, tr("Why it happened"));
        ui.selectable_value(&mut play.show_rules, true, tr("Rules"));
    });
    ui.separator();
    let text = g.rules_source();
    let cx = Context::of(g);
    let rule_lines = lang::rule_lines(&text, &cx);
    let source: Vec<&str> = text.lines().collect();
    if play.show_rules {
        rules_view(g, play, ui, &text, &cx, &rule_lines);
        return;
    }
    watching(g, play, ui);
    ui.separator();
    if let Some(why) = &play.stopped_by {
        ui.colored_label(ui.visuals().warn_fg_color, why.clone());
    }
    if play.trace.is_empty() {
        ui.weak(tr("Nothing has happened yet. Each tick where a rule ran, something was played or a counter changed shows here."));
    }
    let mut go = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        for t in &play.trace {
            let head = format!("{} {} \u{B7} {} {}{}", tr("tick"), t.tick, tr("room"), t.room + 1, if t.input == 0 { String::new() } else { format!(" \u{B7} {}", keys_text(t.input)) });
            ui.label(egui::RichText::new(head).strong().small());
            for l in describe(g, &rule_lines, &source, t) {
                match l.rule_line {
                    Some(line) => {
                        if ui.add(egui::Label::new(egui::RichText::new(l.text).monospace()).sense(egui::Sense::click())).on_hover_text(tr("Show this rule in the rules")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            go = Some(line);
                        }
                    }
                    None => {
                        ui.label(egui::RichText::new(l.text).monospace());
                    }
                }
            }
        }
    });
    if let Some(line) = go {
        play.focus_line = Some(line);
        play.show_rules = true;
        play.scroll_to_focus = true;
    }
}

/// The counters and abilities being watched, and the means to add more.
fn watching(g: &Game, play: &mut Play, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        crate::fit::menu_button(ui, tr("Watch"), |ui| {
            for (i, c) in g.counters.iter().enumerate() {
                if ui.button(&c.name).clicked() {
                    if !play.watch.contains(&Watch::Counter(i)) {
                        play.watch.push(Watch::Counter(i));
                    }
                    ui.close();
                }
            }
            ui.separator();
            for (i, a) in ABILITIES.iter().enumerate() {
                if ui.button(a.label()).clicked() {
                    if !play.watch.contains(&Watch::Ability(i)) {
                        play.watch.push(Watch::Ability(i));
                    }
                    ui.close();
                }
            }
        });
        ui.checkbox(&mut play.pause_on_watch, tr("Pause when one changes"));
    });
    let mut remove = None;
    for (n, w) in play.watch.clone().into_iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("{}: {}", watch_name(g, w), play.watched_value(w))).strong());
            if ui.small_button("\u{2715}").clicked() {
                remove = Some(n);
            }
        });
    }
    if let Some(n) = remove {
        play.watch.remove(n);
    }
}

/// The rules as text to read beside Play: the lines that ran in the last tick marked, and the one clicked in the trace.
fn rules_view(g: &Game, play: &mut Play, ui: &mut Ui, text: &str, cx: &Context, rule_lines: &[usize]) {
    let _ = g;
    ui.weak(tr("To change the rules, stop playing and use the Rules panel."));
    let ran: Vec<usize> = play.trace.last().filter(|t| t.tick == play.state.tick).map(|t| t.logged.iter().filter_map(|l| if let Logged::Rule(n) = l { rule_lines.get(*n).copied() } else { None }).collect()).unwrap_or_default();
    let font = FontId::monospace(13.0);
    let scroll = std::mem::take(&mut play.scroll_to_focus);
    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        for (n, line) in text.lines().enumerate() {
            let mut job = rules_ui::layout(ui.painter(), line, cx, &[], &[], &font, 0.0, f32::INFINITY, ui.visuals(), &mut Vec::new());
            let focus = play.focus_line == Some(n);
            if focus || ran.contains(&n) {
                let fill = if focus { Color32::from_rgba_unmultiplied(120, 160, 255, 80) } else { Color32::from_rgba_unmultiplied(90, 200, 120, 60) };
                for s in &mut job.sections {
                    s.format.background = fill;
                }
            }
            let response = ui.label(job);
            if focus && scroll {
                response.scroll_to_me(Some(egui::Align::Center));
            }
        }
    });
}
