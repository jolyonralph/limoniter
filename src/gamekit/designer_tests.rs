//! The designer's Rules panel and Play: problems between the lines, sound in Play, and the trace.

use super::game::*;
use super::lang::{self, Context, Diag};
use super::play::{Play, Watch};
use super::play_sound::{Audio, MUSIC_LEVEL};
use super::rules::*;
use super::rules_ui;
use super::sample::sample;
use super::sim::{self, JUMP, Logged, RIGHT, State};
use crate::chiptrack::export::ChipPlayer;
use eframe::egui;

fn temp_folder(name: &str) -> std::path::PathBuf {
    let dir = std::path::PathBuf::from("/tmp/claude-0/gamekit-designer21").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn energy(buf: &[f32]) -> f32 {
    buf.iter().map(|v| v * v).sum()
}

/// Runs a closure with a Ui in a frame (fonts and all, no window).
fn with_ui<R>(f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ctx = egui::Context::default();
    let mut f = Some(f);
    let mut out = None;
    // The first frame loads the fonts; the second is the one used.
    for _ in 0..2 {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            if let Some(f) = f.take() {
                out = Some(f(ui));
            }
        });
        if out.is_some() {
            break;
        }
    }
    out.unwrap()
}

// ---------- Problems between the lines ----------

#[test]
fn a_problem_makes_room_for_its_words_under_its_line_and_pushes_the_text_below_down() {
    let g = sample();
    let cx = Context::of(&g);
    let text = "game\n  when a room is entered if in room \"The Atic\": lose a life\n  every second: take 1 from air\n";
    let (_, diags) = lang::parse(text, &cx);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].line, 1);
    let (plain, with, third_with, third_plain) = with_ui(|ui| {
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let line_h = ui.ctx().fonts_mut(|f| f.row_height(&font));
        let visuals = ui.visuals().clone();
        let none = rules_ui::place_problems(ui.painter(), &visuals, text, &[], &font, 600.0);
        let placed = rules_ui::place_problems(ui.painter(), &visuals, text, &diags, &font, 600.0);
        let a = ui.painter().layout_job(rules_ui::layout(ui.painter(), text, &cx, &[], &none, &font, line_h, 600.0, &visuals, &mut Vec::new()));
        let b = ui.painter().layout_job(rules_ui::layout(ui.painter(), text, &cx, &diags, &placed, &font, line_h, 600.0, &visuals, &mut Vec::new()));
        let words = placed[0].galley.size().y;
        assert!(words >= line_h * 0.9, "the words have a line of their own");
        (a.rect.height(), b.rect.height(), b.rows[2].pos.y, a.rows[2].pos.y)
    });
    assert!(with > plain + 5.0, "the whole text is taller by the problem's line: {plain} {with}");
    assert!(third_with > third_plain + 5.0, "the text below moved down: {third_plain} {third_with}");
}

#[test]
fn a_problem_is_shown_pushed_in_to_where_it_starts_and_in_the_themes_error_colour() {
    let g = sample();
    let cx = Context::of(&g);
    let (_, diags) = lang::parse("when a room is entered if in room \"The Atic\": lose a life", &cx);
    with_ui(|ui| {
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let placed = rules_ui::place_problems(ui.painter(), ui.visuals(), "when a room is entered if in room \"The Atic\": lose a life", &diags, &font, 2000.0);
        assert!(placed[0].indent > 100.0, "pushed in");
        let colour = placed[0].galley.job.sections[0].format.color;
        assert_eq!(colour, ui.visuals().error_fg_color);
        assert!(placed[0].galley.job.text.contains("There's no room called 'The Atic'"));
    });
}

#[test]
fn a_suggestion_can_be_clicked_to_make_the_change() {
    let g = sample();
    let cx = Context::of(&g);
    let text = "game\n  when a room is entered if in room \"The Atic\": lose a life\n";
    let (_, diags) = lang::parse(text, &cx);
    let d: &Diag = &diags[0];
    assert!(d.message.ends_with("Did you mean 'The Attic'?"), "{}", d.message);
    assert_eq!(d.fix.as_deref(), Some("\"The Attic\""));
    let (next, caret) = rules_ui::apply_fix(text, d).unwrap();
    assert_eq!(next, "game\n  when a room is entered if in room \"The Attic\": lose a life\n");
    assert_eq!(next.chars().nth(caret - 1), Some('"'));
    assert!(lang::read(&next, &cx).is_ok(), "the change mends it");
    // A counter, written as a word.
    let (_, d) = lang::parse("when scorre reaches 3: lose a life", &cx);
    let (next, _) = rules_ui::apply_fix("when scorre reaches 3: lose a life", &d[0]).unwrap();
    assert_eq!(next, "when score reaches 3: lose a life");
    // A problem with no suggestion has nothing to apply.
    let (_, d) = lang::parse("when a room is entered: zzz", &cx);
    assert!(rules_ui::apply_fix("when a room is entered: zzz", &d[0]).is_none());
}

#[test]
fn the_rules_panel_draws_with_problems_in_the_text() {
    let mut tab = super::tab::GameTab::new(sample());
    with_ui(|ui| {
        super::rules_ui::rules_panel(&mut tab, ui);
    });
    let edit = tab.rules_edit.as_mut().unwrap();
    edit.text.push_str("\ngame\n  when a room is entered if in room \"The Atic\": lose a life\n");
    edit.wrote = true;
    let ctx = egui::Context::default();
    for _ in 0..3 {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::rules_ui::rules_panel(&mut tab, ui);
        });
    }
    let edit = tab.rules_edit.as_ref().unwrap();
    assert!(edit.diags.iter().any(|d| d.fix.is_some()));
}

// ---------- Sound in Play ----------

fn jump_until_sound(g: &Game, play: &mut Play) -> bool {
    for _ in 0..40 {
        play.tick(g, JUMP);
        if play.audio.started.iter().any(|n| n == "jump") {
            return true;
        }
    }
    false
}

#[test]
fn a_jump_makes_a_sound_and_mute_makes_none() {
    let g = sample();
    let mut play = Play::new(&g);
    play.audio.volume = 1.0;
    let mut silence = vec![0.0f32; 2 * 4410];
    play.audio.render(&mut silence);
    assert_eq!(energy(&silence), 0.0, "nothing before the jump");
    assert!(jump_until_sound(&g, &mut play), "jumping plays the release's sound for it");
    let mut heard = vec![0.0f32; 2 * 4410];
    play.audio.render(&mut heard);
    assert!(energy(&heard) > 1.0, "the jump is heard");
    // The same, muted.
    let mut quiet = Play::new(&g);
    quiet.audio.muted = true;
    quiet.audio.volume = 1.0;
    assert!(!jump_until_sound(&g, &mut quiet), "muted, no sound is started");
    let mut buf = vec![0.0f32; 2 * 4410];
    quiet.audio.render(&mut buf);
    assert_eq!(energy(&buf), 0.0);
    // Volume scales it.
    let mut soft = Play::new(&g);
    soft.audio.volume = 0.5;
    assert!(jump_until_sound(&g, &mut soft));
    let mut half = vec![0.0f32; 2 * 4410];
    soft.audio.render(&mut half);
    assert!((energy(&half) * 4.0 - energy(&heard)).abs() < energy(&heard) * 0.01);
}

#[test]
fn a_rules_sound_plays_the_releases_file_for_it_or_a_simple_default() {
    let mut g = sample();
    let folder = temp_folder("sound-files");
    // A sound effect file for "collect" in the 48K release's folder.
    let machine = crate::sfx::Machine::Spectrum48Beeper;
    let effect = crate::sfx::Effect::from_shape("collect", machine, &crate::sfx::Shape::preset(crate::sfx::Preset::Siren));
    let bank = crate::sfx::Bank { machine, effects: vec![effect.clone()] };
    std::fs::write(folder.join("collect.asm"), bank.source("collect", false).unwrap()).unwrap();
    g.releases[0].sounds = vec![("collect".into(), "collect.asm".into())];
    let mut audio = Audio::new();
    audio.volume = 1.0;
    audio.set_folder(Some(folder.clone()));
    audio.sound(&g, "collect");
    let mut file_sound = vec![0.0f32; 2 * 20000];
    audio.render(&mut file_sound);
    let want = crate::sfx::sound::render(machine, &effect, 44100);
    for (i, w) in want.iter().take(2000).enumerate() {
        assert!((file_sound[i * 2] - w).abs() < 1e-6, "sample {i}");
    }
    // Without a file, the simple default.
    let mut plain = Audio::new();
    plain.volume = 1.0;
    plain.sound(&g, "die");
    let mut buf = vec![0.0f32; 2 * 20000];
    plain.render(&mut buf);
    assert!(energy(&buf) > 1.0);
    // Release 2 (the Next) has no files: its collect is not the 48K's file.
    let mut next = Audio::new();
    next.volume = 1.0;
    next.set_folder(Some(folder));
    next.choose_release(1);
    next.sound(&g, "collect");
    let mut other = vec![0.0f32; 2 * 20000];
    next.render(&mut other);
    assert_ne!(other[..4000], file_sound[..4000]);
    // A file that isn't there is said, and the default plays.
    g.releases[0].sounds = vec![("collect".into(), "missing.asm".into())];
    let mut lost = Audio::new();
    lost.set_folder(Some(temp_folder("sound-nothing")));
    lost.sound(&g, "collect");
    assert_eq!(lost.notes.len(), 1);
    assert_eq!(lost.started, vec!["collect".to_string()]);
}

#[test]
fn the_musics_samples_come_from_the_song() {
    let mut g = sample();
    let folder = temp_folder("music-file");
    let song = crate::chiptrack::demo_song(crate::chiptrack::Machine::Spectrum128);
    std::fs::write(folder.join("tune.chip"), crate::chiptrack::file::write(&song)).unwrap();
    g.releases[1].music = Some("tune.chip".into());
    let mut audio = Audio::new();
    audio.volume = 1.0;
    audio.set_folder(Some(folder));
    audio.choose_release(1);
    audio.play_music(&g);
    assert!(audio.music_playing());
    let mut heard = vec![0.0f32; 2 * 22050];
    audio.render(&mut heard);
    let mut reference = vec![0.0f32; 2 * 22050];
    ChipPlayer::new(&song, 44100).render(&mut reference);
    assert!(energy(&heard) > 1.0);
    for i in 0..heard.len() {
        assert!((heard[i] - (reference[i] * MUSIC_LEVEL).clamp(-1.0, 1.0)).abs() < 1e-5, "sample {i}");
    }
    // Muted, the music is silent, and carries on from where it was.
    audio.muted = true;
    let mut quiet = vec![0.0f32; 2 * 1000];
    audio.render(&mut quiet);
    assert_eq!(energy(&quiet), 0.0);
    // Play starts the release's music, and `play the music` does too.
    let mut play = Play::new(&g);
    play.audio.choose_release(1);
    let folder = std::path::PathBuf::from("/tmp/claude-0/gamekit-designer21/music-file");
    play.start_audio(&g, Some(folder));
    assert!(play.audio.music_playing());
}

#[test]
fn the_volume_and_mute_are_what_the_audio_starts_with() {
    let a = Audio::new();
    assert!(!a.muted && a.volume > 0.0 && a.volume <= 1.0);
}

// ---------- Why it happened ----------

#[test]
fn the_trace_keeps_events_rules_and_changed_counters_with_old_and_new_values() {
    let g = sample();
    let mut play = Play::new(&g);
    for _ in 0..400 {
        play.tick(&g, 0);
    }
    // The ready-made "every 10 ticks: take 1 from air" ran, and air changed.
    let t = play.trace.iter().find(|t| t.vars.iter().any(|(v, _, _)| usize::from(VAR_AIR) == *v)).expect("air changed");
    let (_, old, new) = t.vars.iter().find(|(v, _, _)| usize::from(VAR_AIR) == *v).copied().unwrap();
    assert_eq!(new, old - 1);
    assert!(t.logged.iter().any(|l| matches!(l, Logged::Rule(_))), "the rule that ran is there");
    // Its rule is a line in the rules text.
    let text = g.rules_source();
    let lines = lang::rule_lines(&text, &Context::of(&g));
    assert_eq!(lines.len(), g.rules.len() + g.rooms.iter().map(|r| r.rules.len()).sum::<usize>() + g.kinds.iter().map(|k| k.rules.len()).sum::<usize>() + g.actor_kinds.iter().map(|k| k.rules.len()).sum::<usize>());
    let Some(Logged::Rule(n)) = t.logged.iter().find(|l| matches!(l, Logged::Rule(_))) else { panic!() };
    let line = text.lines().nth(lines[*n]).unwrap();
    assert!(line.contains("every 10 ticks") || line.contains("every"), "{line}");
    let described = super::play_ui::describe(&g, &lines, &text.lines().collect::<Vec<_>>(), t);
    assert!(described.iter().any(|l| l.rule_line == Some(lines[*n])));
    assert!(described.iter().any(|l| l.text.contains(&format!("{old} \u{2192} {new}"))));
}

#[test]
fn the_trace_is_kept_to_the_last_few_hundred_ticks() {
    let g = sample();
    let mut play = Play::new(&g);
    for _ in 0..20000 {
        play.tick(&g, 0);
    }
    assert!(play.trace.len() <= super::play::TRACE_KEPT);
    assert!(play.trace.len() > 100);
}

#[test]
fn logging_changes_nothing_in_how_the_game_plays() {
    let g = sample();
    let mut a = State::new(&g);
    let mut b = State::new(&g);
    b.log = true;
    let mut seed: u32 = 99;
    for t in 0..3000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let input = if t % 40 < 30 { RIGHT } else { sim::LEFT } | if (seed >> 24) < 40 { JUMP } else { 0 };
        sim::step(&g, &mut a, input);
        sim::step(&g, &mut b, input);
        b.logged.clear();
        assert_eq!(a.digest(), b.digest(), "tick {t}");
        assert_eq!(a.effects, b.effects);
    }
}

#[test]
fn play_can_be_paused_stepped_one_tick_and_watched() {
    let g = sample();
    let mut play = Play::new(&g);
    play.paused = true;
    assert_eq!(play.advance(&g, 100.0, 0), 0, "paused, time does not run");
    let before = play.state.tick;
    play.step_once(&g, 0);
    assert_eq!(play.state.tick, before + 1);
    assert!(play.paused);
    play.step_once(&g, 0);
    assert_eq!(play.state.tick, before + 2);
    // Watching air: play pauses when it changes.
    play.carry_on();
    play.watch.push(Watch::Counter(usize::from(VAR_AIR)));
    let start = play.watched_value(Watch::Counter(usize::from(VAR_AIR)));
    for _ in 0..30 {
        if play.paused {
            break;
        }
        play.tick(&g, 0);
    }
    assert!(play.paused, "paused when the watched counter changed");
    assert!(play.stopped_by.is_some());
    assert_eq!(play.watched_value(Watch::Counter(usize::from(VAR_AIR))), start - 1);
    play.carry_on();
    assert!(!play.paused);
    // An ability can be watched too.
    play.watch = vec![Watch::Ability(Ability::Fly.index())];
    assert_eq!(play.watched_value(Watch::Ability(Ability::Fly.index())), 0);
}

#[test]
fn the_play_view_draws_with_the_trace_and_the_rules_beside_it() {
    let mut tab = super::tab::GameTab::new(sample());
    tab.start_play();
    for _ in 0..3 {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::ui::draw(&mut tab, ui, false);
        });
    }
    let play = tab.play.as_mut().unwrap();
    play.show_rules = true;
    play.focus_line = Some(3);
    let ctx = egui::Context::default();
    for _ in 0..2 {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::ui::draw(&mut tab, ui, false);
        });
    }
    assert!(tab.play.is_some());
}

#[test]
fn a_wrapped_line_keeps_its_rows_together_with_the_problem_after_them() {
    let g = sample();
    let cx = Context::of(&g);
    let text = "game\n  when a room is entered if in room \"The Atic\": show \"Hello there and a long message to make it wrap\"\n  every second: take 1 from air\n";
    let (_, diags) = lang::parse(text, &cx);
    assert_eq!(diags.len(), 1);
    with_ui(|ui| {
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let line_h = ui.ctx().fonts_mut(|f| f.row_height(&font));
        let visuals = ui.visuals().clone();
        let wrap = 480.0;
        let placed = rules_ui::place_problems(ui.painter(), &visuals, text, &diags, &font, wrap);
        let galley = ui.painter().layout_job(rules_ui::layout(ui.painter(), text, &cx, &diags, &placed, &font, line_h, wrap, &visuals, &mut Vec::new()));
        // Rows: 0 is "game"; the wrapped line's rows follow; the last row is the one before "every second".
        let every = text[..text.find("every").unwrap()].chars().count();
        let last = galley.layout_from_cursor(egui::text::CCursor::new(every)).row - 1;
        assert!(last >= 2, "the line wrapped into several rows (last row {last})");
        for r in 1..last {
            assert!(galley.rows[r + 1].pos.y - galley.rows[r].pos.y < line_h + 2.0, "row {r} stays a plain row");
        }
        let after = galley.rows[last + 1].pos.y - galley.rows[last].pos.y;
        assert!(after >= line_h + placed[0].galley.size().y - 1.0, "the room for the problem is after the last row: {after}");
    });
}

#[test]
fn a_problem_far_to_the_right_still_gets_a_wide_enough_row() {
    let g = sample();
    let cx = Context::of(&g);
    let text = "game\n  when a room is entered if the exit is open and the exit is closed and in room \"The Atic\": lose a life\n";
    let (_, diags) = lang::parse(text, &cx);
    assert!(diags[0].start > 60);
    with_ui(|ui| {
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let cw = ui.painter().layout_no_wrap("M".into(), font.clone(), egui::Color32::WHITE).size().x;
        let wrap = 700.0;
        let placed = rules_ui::place_problems(ui.painter(), ui.visuals(), text, &diags, &font, wrap);
        let width = wrap - placed[0].indent;
        assert!(width >= wrap * 0.5 && width >= 40.0 * cw, "wide enough: {width}");
        assert!(placed[0].indent <= 4.0 * cw + 1.0, "indented to the line's own indentation and a little: {}", placed[0].indent);
        assert!(placed[0].galley.rows.len() <= 3);
    });
}
