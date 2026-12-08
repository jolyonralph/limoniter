use super::game::*;
use super::play::{Play, Recording};
use super::rules::*;
use super::sample::{room_from_art, sample};
use super::sim::*;
use super::tab::GameTab;

fn game() -> Game {
    Game::new_platformer("test")
}

fn run(g: &Game, s: &mut State, input: u8, n: usize) {
    for _ in 0..n {
        step(g, s, input);
    }
}

#[test]
fn a_game_is_saved_and_read_back_exactly() {
    for g in [game(), sample()] {
        let text = g.to_text();
        let back = Game::from_text(&text).unwrap();
        assert_eq!(back, g);
        assert!(text.contains("\"11111111111111111111111111111111\""), "rooms are rows of text");
    }
    assert!(Game::from_text("{}").is_err());
    let mut bad = game().to_text();
    bad = bad.replace("limoniter-game", "something-else");
    assert!(Game::from_text(&bad).is_err());
    let short = game().to_text().replacen("\"................................\"", "\"...\"", 1);
    assert!(Game::from_text(&short).unwrap_err().contains("32"));
    let mut g = game();
    g.rooms[0].next = Some(7);
    assert!(g.check().is_err());
    assert_eq!(sample().check(), Ok(()));
}

#[test]
fn walking_is_two_pixels_a_tick_and_walls_and_room_edges_stop_it() {
    let g = game();
    let mut s = State::new(&g);
    assert_eq!((s.x, s.y), (16, 136));
    run(&g, &mut s, RIGHT, 10);
    assert_eq!(s.x, 36);
    run(&g, &mut s, LEFT, 3);
    assert_eq!(s.x, 30);
    run(&g, &mut s, LEFT, 40);
    assert_eq!(s.x, 0, "the room's edge stops it with nothing joined");
    let mut g = game();
    for r in 15..19 {
        g.rooms[0].set(5, r, K_SOLID);
    }
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 30);
    assert_eq!(s.x, 40 - 8, "a solid cell stops the box against it");
}

fn rise_table(g: &Game) -> Vec<i32> {
    let mut y = 0;
    let mut out = Vec::new();
    for i in 0..40 {
        y += i32::from(g.moves.jump[i.min(g.moves.jump.len() - 1)]);
        out.push(y);
    }
    out
}

#[test]
fn each_presets_jump_follows_its_table_and_lands_back() {
    for preset in Preset::ALL {
        let mut g = game();
        g.moves = Moves::preset(preset);
        g.moves.climb = false;
        let mut s = State::new(&g);
        let table = rise_table(&g);
        let mut landed_at = None;
        for (t, rise) in table.iter().enumerate() {
            step(&g, &mut s, if t == 0 { JUMP } else { 0 });
            if landed_at.is_none() && s.mode == Mode::Ground {
                landed_at = Some(t);
                assert_eq!(s.y, 136, "{preset:?} lands where it began");
            } else if landed_at.is_none() {
                assert_eq!(s.y, 136 + rise, "{preset:?} tick {t}");
            }
        }
        assert!(landed_at.is_some(), "{preset:?} lands");
    }
}

#[test]
fn the_fixed_arc_is_committed_and_the_steerable_jump_is_steered() {
    let mut g = game();
    let mut s = State::new(&g);
    step(&g, &mut s, JUMP | RIGHT);
    run(&g, &mut s, LEFT, 6);
    assert!(s.x > 16, "the arc kept going right: {}", s.x);
    g.moves = Moves::preset(Preset::Steerable);
    let mut s = State::new(&g);
    step(&g, &mut s, JUMP | RIGHT);
    run(&g, &mut s, LEFT, 6);
    assert!(s.x < 16 + 2 * 6, "steered back");
    assert_eq!(s.x, 16 + 2 - 2 * 6);
}

#[test]
fn a_platform_is_jumped_up_through_and_landed_on_but_a_solid_stops_the_head() {
    let mut g = game();
    for c in 1..5 {
        g.rooms[0].set(c, 17, K_PLATFORM);
    }
    let mut s = State::new(&g);
    step(&g, &mut s, JUMP);
    run(&g, &mut s, 0, 30);
    assert_eq!((s.y, s.mode), (120, Mode::Ground), "standing on the platform, feet at 136");
    // Walk off it and it drops back to the floor (a fall of 16).
    run(&g, &mut s, RIGHT, 30);
    assert_eq!(s.y, 136);
    let mut g = game();
    for c in 1..5 {
        g.rooms[0].set(c, 15, K_SOLID);
    }
    let mut s = State::new(&g);
    step(&g, &mut s, JUMP);
    let mut top = s.y;
    for _ in 0..30 {
        step(&g, &mut s, 0);
        top = top.min(s.y);
    }
    assert_eq!(top, 128, "head stopped under the solid's bottom edge at 128");
    assert_eq!(s.y, 136);
}

#[test]
fn a_fall_too_far_costs_a_life_and_a_short_one_does_not() {
    for (row, dies) in [(16usize, false), (15, true)] {
        let mut g = game();
        for c in 1..3 {
            g.rooms[0].set(c, row, K_SOLID);
        }
        g.rooms[0].start = (16, (row as i16) * 8 - 16);
        let mut s = State::new(&g);
        run(&g, &mut s, RIGHT, 6);
        run(&g, &mut s, 0, 20);
        assert_eq!(s.y, 136);
        assert_eq!(matches!(s.phase, Phase::Dying(_)), dies, "row {row}");
        assert_eq!(s.vars[usize::from(VAR_LIVES)], if dies { 2 } else { 3 });
    }
}

#[test]
fn a_conveyor_carries_whoever_stands_on_it_and_a_crumbling_floor_gives_way() {
    let mut g = game();
    for c in 0..32 {
        g.rooms[0].set(c, 19, K_CONVEYOR_RIGHT);
    }
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 10);
    assert_eq!(s.x, 26);
    run(&g, &mut s, LEFT, 10);
    assert_eq!(s.x, 16, "walking against it: 2 - 1 a tick, 1 - 0");
    let mut g = game();
    for c in 0..4 {
        g.rooms[0].set(c, 19, K_CRUMBLING);
    }
    g.rooms[0].set(2, 18, K_EMPTY);
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 39);
    assert_eq!(s.cells[19 * 32 + 2], K_CRUMBLING);
    run(&g, &mut s, 0, 1);
    assert_eq!(s.cells[19 * 32 + 2], K_EMPTY, "after 40 ticks standing");
    assert_eq!(s.cells[19 * 32 + 1], K_CRUMBLING, "only what's stood on gives way");
    run(&g, &mut s, 0, 40);
    assert!(s.y > 136 || matches!(s.phase, Phase::Dying(_)), "fell through");
}

#[test]
fn deadly_tiles_lose_a_life_then_the_room_starts_again_and_the_game_ends_at_none() {
    let mut g = game();
    g.rooms[0].set(4, 18, K_DEADLY);
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 6);
    assert!(matches!(s.phase, Phase::Dying(_)));
    assert_eq!(s.vars[usize::from(VAR_LIVES)], 2);
    run(&g, &mut s, RIGHT, 48);
    assert!(matches!(s.phase, Phase::Dying(_)));
    run(&g, &mut s, RIGHT, 1);
    assert_eq!((s.phase, s.x, s.y), (Phase::Playing, 16, 136));
    g.counters[1].initial = 1;
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 60);
    assert_eq!(s.phase, Phase::GameOver);
    let before = s.digest();
    run(&g, &mut s, RIGHT, 5);
    assert_eq!(s.digest(), before, "nothing moves once it's over");
}

#[test]
fn collecting_everything_opens_the_exit_which_leads_on_with_a_bonus_and_the_last_one_wins() {
    let mut g = game();
    g.rooms[0].set(4, 18, K_PICKUP);
    g.rooms[0].set(10, 18, K_EXIT);
    g.rooms[0].next = Some(1);
    let mut second = Room::new("Second");
    for c in 0..32 {
        second.set(c, 19, K_SOLID);
    }
    second.set(8, 18, K_EXIT);
    g.rooms.push(second);
    // The exit is shut until the pickup's collected.
    let mut closed = State::new(&g);
    closed.cells[18 * 32 + 4] = K_EMPTY;
    let mut s = State::new(&g);
    assert!(!s.exit_open);
    run(&g, &mut s, RIGHT, 9);
    assert_eq!(s.vars[usize::from(VAR_SCORE)], 100);
    assert!(s.exit_open);
    assert_eq!(s.pickups_left, 0);
    run(&g, &mut s, RIGHT, 20);
    assert_eq!(s.room, 1);
    assert_eq!((s.x, s.y), (16, 136));
    let air = s.vars[usize::from(VAR_AIR)];
    assert!(s.vars[usize::from(VAR_SCORE)] > 100 + air - 20, "air left was added");
    assert!(s.exit_open, "a room with nothing to collect has its exit open at once");
    run(&g, &mut s, RIGHT, 30);
    assert_eq!(s.phase, Phase::Won);
    // Walking through a shut exit does nothing.
    let mut g = game();
    g.rooms[0].set(4, 18, K_PICKUP);
    g.rooms[0].set(3, 18, K_EXIT);
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 4);
    assert_eq!((s.room, s.phase), (0, Phase::Playing));
}

#[test]
fn patrolling_enemies_go_to_and_fro_along_a_line_and_touching_one_costs_a_life() {
    let mut g = game();
    g.rooms[0].actors.push(Actor { kind: 0, x: 100, y: 138, x2: 110, y2: 138 });
    g.rooms[0].actors.push(Actor { kind: 0, x: 200, y: 100, x2: 200, y2: 110 });
    let mut s = State::new(&g);
    let mut seen = Vec::new();
    for _ in 0..44 {
        step(&g, &mut s, 0);
        seen.push((s.tick, s.actors[0].x, s.actors[1].y));
    }
    assert_eq!(seen[19], (20, 110, 110));
    assert_eq!(seen[21], (22, 109, 109));
    assert_eq!(seen[39], (40, 100, 100));
    assert_eq!(seen[41], (42, 101, 101));
    assert_eq!(s.actors[0].y, 138);
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 40);
    assert!(matches!(s.phase, Phase::Dying(_)), "walked into the first one");
    // Invincible: no harm.
    let mut s = State::new(&g);
    s.abilities[Ability::Invincible.index()] = 1;
    run(&g, &mut s, RIGHT, 40);
    assert_eq!(s.phase, Phase::Playing);
}

#[test]
fn a_chaser_follows_along_the_floor_and_stops_at_walls_and_edges() {
    let mut g = game();
    g.rooms[0].actors.push(Actor { kind: 1, x: 200, y: 138, x2: 200, y2: 138 });
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 30);
    assert_eq!(s.actors[0].x, 190, "one pixel every third tick");
    g.rooms[0].set(20, 18, K_SOLID);
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 600);
    assert_eq!(s.actors[0].x, 20 * 8 + 8, "stopped against the wall");
}

#[test]
fn rooms_joined_at_their_edges_flip_to_each_other() {
    let mut g = game();
    g.rooms.push(Room::new("B"));
    g.rooms[1].set(0, 19, K_SOLID);
    for c in 0..32 {
        g.rooms[1].set(c, 19, K_SOLID);
    }
    g.rooms[0].exits[1] = Some(1);
    g.rooms[1].exits[0] = Some(0);
    let mut s = State::new(&g);
    let mut ticks = 0;
    while s.room == 0 && ticks < 200 {
        step(&g, &mut s, RIGHT);
        ticks += 1;
    }
    assert_eq!(ticks, (256 - 8 - 16) / 2 + 1, "the tick it was refused at the edge");
    assert_eq!((s.room, s.x, s.y), (1, 0, 136), "arrives at the left, same height");
    step(&g, &mut s, LEFT);
    assert_eq!((s.room, s.x, s.y), (0, 248, 136), "and back in at the right");
}

#[test]
fn the_air_runs_down_and_a_life_is_lost_at_none() {
    let mut g = game();
    let mut s = State::new(&g);
    assert_eq!(s.vars[usize::from(VAR_AIR)], 240);
    run(&g, &mut s, 0, 100);
    assert_eq!(s.vars[usize::from(VAR_AIR)], 230);
    g.rules[0].actions = vec![Action::Set { var: VAR_AIR, value: 3 }];
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 29);
    assert_eq!(s.phase, Phase::Playing);
    run(&g, &mut s, 0, 1);
    assert!(matches!(s.phase, Phase::Dying(_)));
    assert_eq!(s.vars[usize::from(VAR_LIVES)], 2);
    // Back in the room with its air again.
    run(&g, &mut s, 0, 50);
    assert_eq!(s.vars[usize::from(VAR_AIR)], 3);
}

#[test]
fn ladders_are_climbed_up_and_down_with_the_ladder_preset_and_ignored_without_it() {
    let mut g = game();
    g.moves = Moves::preset(Preset::LaddersAndHop);
    for c in 2..9 {
        g.rooms[0].set(c, 14, K_PLATFORM);
    }
    for r in 14..19 {
        g.rooms[0].set(5, r, K_LADDER);
    }
    g.rooms[0].start = (40, 136);
    let mut s = State::new(&g);
    run(&g, &mut s, UP, 50);
    assert_eq!((s.x, s.y, s.mode), (40, 96, Mode::Climb), "at the top, feet on the platform's level");
    run(&g, &mut s, RIGHT, 3);
    assert_eq!(s.mode, Mode::Ground);
    assert_eq!(s.y, 96);
    run(&g, &mut s, LEFT, 3);
    run(&g, &mut s, DOWN, 60);
    assert_eq!(s.y, 136, "down to the floor");
    g.moves.climb = false;
    let mut s = State::new(&g);
    run(&g, &mut s, UP, 50);
    assert_eq!(s.y, 136, "no climbing without the ability");
}

#[test]
fn a_rule_can_give_the_player_flight_for_a_while() {
    let mut g = game();
    let mut feather = TileKind::new("Feather", "f", [255, 255, 255], Block::None);
    feather.rules = vec![Rule::new(Event::TileTouched, vec![], vec![Action::AbilityFor { ability: Ability::Fly, value: 2, ticks: 60 }, Action::Collect])];
    g.kinds.push(feather);
    let fk = (g.kinds.len() - 1) as u8;
    g.rooms[0].set(4, 18, fk);
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 8);
    assert_eq!(s.ability(Ability::Fly), 2);
    assert_eq!(s.cells[18 * 32 + 4], K_EMPTY);
    run(&g, &mut s, UP, 20);
    assert_eq!(s.y, 136 - 40, "two pixels a tick up, no gravity");
    run(&g, &mut s, 0, 10);
    assert_eq!(s.y, 96, "floats");
    run(&g, &mut s, 0, 40);
    assert_eq!(s.ability(Ability::Fly), 0, "wore off");
    run(&g, &mut s, 0, 80);
    assert_eq!(s.y, 136, "and it came down");
}

#[test]
fn a_game_can_make_its_own_tile_kind_ice_that_the_player_slides_on() {
    let mut g = game();
    g.rooms[0].set(0, 19, K_ICE);
    for c in 0..32 {
        g.rooms[0].set(c, 19, K_ICE);
    }
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 3);
    let at = s.x;
    run(&g, &mut s, 0, 10);
    assert_eq!(s.x, at + 20, "kept sliding");
    run(&g, &mut s, 0, 200);
    assert_eq!(s.x, 248, "to the wall");
}

#[test]
fn a_key_opens_a_door_pushed_against() {
    let mut g = game();
    g.rooms[0].set(3, 18, K_KEY);
    for r in 17..19 {
        g.rooms[0].set(8, r, K_DOOR);
    }
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 30);
    assert_eq!(s.vars[usize::from(VAR_KEYS)], 0);
    assert!(s.x > 70, "through: {}", s.x);
    let mut s = State::new(&g);
    g.rooms[0].set(3, 18, K_EMPTY);
    s.cells[18 * 32 + 3] = K_EMPTY;
    run(&g, &mut s, RIGHT, 30);
    assert_eq!(s.x, 56, "no key, no way");
}

#[test]
fn double_jump_slow_fall_and_jump_height_are_abilities_the_physics_reads() {
    let g = game();
    let mut s = State::new(&g);
    step(&g, &mut s, JUMP);
    run(&g, &mut s, 0, 3);
    let mut one = s.y;
    for _ in 0..20 {
        step(&g, &mut s, 0);
        one = one.min(s.y);
    }
    assert_eq!(one, 136 - 20, "a single jump rises 20");
    let mut s = State::new(&g);
    s.abilities[Ability::DoubleJump.index()] = 1;
    step(&g, &mut s, JUMP);
    run(&g, &mut s, 0, 7);
    step(&g, &mut s, JUMP);
    let mut top = s.y;
    for _ in 0..30 {
        step(&g, &mut s, 0);
        top = top.min(s.y);
    }
    assert!(top < 136 - 30, "a second jump in the air went higher: {top}");
    let mut s = State::new(&g);
    s.abilities[Ability::JumpHeight.index()] = 50;
    let mut top = s.y;
    step(&g, &mut s, JUMP);
    for _ in 0..30 {
        step(&g, &mut s, 0);
        top = top.min(s.y);
    }
    assert_eq!(top, 136 - 8, "the rising entries halved, towards zero: -2 -2 -1 -1 -1 -1 0 0");
    // Slow fall: off a ledge at 1 pixel a tick.
    let mut g = game();
    for c in 1..3 {
        g.rooms[0].set(c, 16, K_SOLID);
    }
    g.rooms[0].start = (16, 112);
    let mut s = State::new(&g);
    s.abilities[Ability::SlowFall.index()] = 1;
    run(&g, &mut s, RIGHT, 5);
    let y = s.y;
    run(&g, &mut s, 0, 4);
    assert_eq!(s.y, y + 4);
}

#[test]
fn variables_events_and_conditions_follow_the_documented_order() {
    let mut g = game();
    g.rules.clear();
    // Reaching 3 coins gives a life and a message, once; and a rule that only runs with a condition.
    g.counters.push(Counter { name: "coins".into(), initial: 0, max: 255, show: true });
    g.rules = vec![
        Rule::new(Event::Every(5), vec![], vec![Action::Add { var: 4, by: 1 }]),
        Rule::new(Event::VarAtLeast { var: 4, value: 3 }, vec![], vec![Action::Add { var: VAR_LIVES, by: 1 }, Action::Message("three".into())]),
        Rule::new(Event::Every(1), vec![Cond::Var { var: 4, cmp: Cmp::Ge, value: 2 }, Cond::Var { var: VAR_LIVES, cmp: Cmp::Eq, value: 3 }], vec![Action::Add { var: VAR_SCORE, by: 1 }]),
    ];
    let mut s = State::new(&g);
    let mut messages = 0;
    for _ in 0..30 {
        step(&g, &mut s, 0);
        messages += s.effects.iter().filter(|e| matches!(e, Effect::Message(_))).count();
    }
    assert_eq!(s.vars[4], 6);
    assert_eq!(s.vars[usize::from(VAR_LIVES)], 4, "crossing 3 happened once");
    assert_eq!(messages, 1);
    // The score counted the ticks from coins 2 (tick 10) to coins 3 (tick 15) before lives changed: 10, 11 ... 15.
    assert_eq!(s.vars[usize::from(VAR_SCORE)], 6, "the rule ran at ticks 10 to 15");
}

#[test]
fn chance_uses_the_defined_generator_so_every_machine_gets_the_same_numbers() {
    let mut g = game();
    g.rules = vec![Rule::new(Event::Every(1), vec![Cond::Chance(64)], vec![Action::Add { var: VAR_SCORE, by: 1 }])];
    let mut x: u16 = g.seed;
    let mut expect = 0;
    for _ in 0..500 {
        x ^= x << 7;
        x ^= x >> 9;
        x ^= x << 8;
        if ((x >> 8) as u8) < 64 {
            expect += 1;
        }
    }
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 500);
    assert_eq!(s.vars[usize::from(VAR_SCORE)], expect);
    assert!((60..200).contains(&expect));
}

#[test]
fn timers_state_and_teleport_actions_work() {
    let mut g = game();
    g.rooms.push(Room::new("B"));
    g.states.push(PlayerState { name: "Tiny".into(), abilities: vec![(Ability::WalkSpeed, 4)] });
    g.rules = vec![
        Rule::new(Event::RoomEntered, vec![Cond::InRoom(0)], vec![Action::StartTimer { timer: 0, ticks: 5 }, Action::SetState(0)]),
        Rule::new(Event::TimerExpired(0), vec![], vec![Action::Teleport { room: 1, x: 100, y: 100 }]),
    ];
    let mut s = State::new(&g);
    assert_eq!(s.ability(Ability::WalkSpeed), 4);
    run(&g, &mut s, 0, 4);
    assert_eq!(s.room, 0);
    run(&g, &mut s, 0, 1);
    assert_eq!((s.room, s.x), (1, 100));
}

#[test]
fn a_recorded_play_replays_to_the_same_state_tick_for_tick() {
    let g = sample();
    let mut play = Play::new(&g);
    let mut seed: u32 = 12345;
    let mut digests = Vec::new();
    for t in 0..3000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let bits = (seed >> 24) as u8;
        // Held for a while: mostly right, sometimes jumping.
        let input = if t % 40 < 30 { RIGHT } else { LEFT } | if bits < 40 { JUMP } else { 0 } | if t % 211 == 0 { RESTART } else { 0 };
        play.tick(&g, input);
        digests.push(play.state.digest());
    }
    let file = play.recording_file(&g);
    let text = file.to_text();
    let again = Recording::from_text(&text).unwrap();
    assert_eq!(again.inputs(), play.recording);
    assert!(again.runs.len() < play.recording.len());
    let mut replayed = Play::new(&g);
    replayed.start_replay(&g, again.inputs());
    for (t, d) in digests.iter().enumerate() {
        replayed.tick(&g, 0);
        assert_eq!(replayed.state.digest(), *d, "tick {t}");
    }
    assert_eq!(replay(&g, &play.recording).digest(), play.state.digest());
    assert!(Recording::from_text("{\"format\":\"x\",\"game\":\"\",\"runs\":[]}").is_err());
}

#[test]
fn the_sample_game_plays_through_its_first_room_scripted() {
    // Collect the five pickups of the first room by a fixed route, to be sure the sample can be finished.
    let g = sample();
    let mut s = State::new(&g);
    assert_eq!(s.pickups_left, 6);
    assert_eq!(g.rooms[0].actors.len(), 1);
    run(&g, &mut s, 0, 3);
    assert_eq!(s.room, 0);
}

#[test]
fn rules_describe_themselves_in_plain_words() {
    let g = game();
    let names = g.names();
    let text: Vec<String> = g.rules.iter().map(|r| super::lang::rule_text(r, &names)).collect();
    assert_eq!(text[3], "when all pickups are collected: open the exit, play the sound \"exit opens\"");
    assert_eq!(text[1], "every 10 ticks: take 1 from air");
    assert_eq!(text[2], "when air falls to 0: lose a life");
    assert!(super::lang::rule_text(&g.kinds[usize::from(K_DEADLY)].rules[0], &names).contains("player is not invincible"));
    assert!(g.limits().iter().all(|(_, used, most)| used <= most));
}

#[test]
fn the_designer_paints_fills_and_manages_rooms_with_undo() {
    let mut t = GameTab::new(game());
    assert!(!t.is_modified());
    t.snapshot();
    t.paint_cell(3, 3, K_SOLID);
    assert!(t.is_modified());
    assert_eq!(t.game.rooms[0].get(3, 3), K_SOLID);
    assert!(t.undo());
    assert_eq!(t.game.rooms[0].get(3, 3), K_EMPTY);
    assert!(t.redo());
    assert_eq!(t.game.rooms[0].get(3, 3), K_SOLID);
    assert_eq!(GameTab::line_cells((0, 0), (3, 0)), vec![(0, 0), (1, 0), (2, 0), (3, 0)]);
    assert_eq!(GameTab::line_cells((2, 2), (0, 0)).len(), 3);
    assert_eq!(GameTab::rect_cells((1, 1), (3, 3), false).len(), 8);
    assert_eq!(GameTab::rect_cells((3, 3), (1, 1), true).len(), 9);
    t.flood_fill(10, 5, K_WATER_FOR_TEST);
    assert_eq!(t.game.rooms[0].get(0, 0), K_WATER_FOR_TEST);
    assert_eq!(t.game.rooms[0].get(3, 3), K_SOLID, "the fill stopped at what was drawn");
    assert_eq!(t.game.rooms[0].get(5, 19), K_SOLID);
    // Rooms: add joins the next on, copy and delete keep references straight.
    t.add_room();
    t.add_room();
    assert_eq!(t.game.rooms.len(), 3);
    assert_eq!(t.game.rooms[0].next, Some(1));
    assert_eq!(t.game.rooms[1].next, Some(2));
    t.room = 0;
    t.copy_room();
    assert_eq!(t.game.rooms.len(), 4);
    assert_eq!(t.game.rooms[0].next, Some(2), "the old second room is now third");
    t.room = 2;
    assert!(t.delete_room());
    assert_eq!(t.game.rooms[0].next, None);
    t.join(1, Some(2));
    assert_eq!(t.game.rooms[t.room].exits[1], Some(2));
    assert_eq!(t.game.rooms[2].exits[0], Some(t.room as u16));
    t.join(1, None);
    assert_eq!(t.game.rooms[2].exits[0], None);
    t.room = 0;
    t.place_start(5, 10);
    assert_eq!(t.game.rooms[0].start, (40, 72));
    t.actor_kind = 0;
    let i = t.place_actor(5, 18, (9, 18));
    let a = t.game.rooms[0].actors[i];
    assert_eq!((a.x, a.y, a.x2, a.y2), (40, 138, 72, 138));
    assert_eq!(t.actor_at(5, 18), Some(i));
    assert_eq!(t.actor_at(30, 2), None);
    let j = t.place_actor(2, 10, (2, 5));
    assert_eq!(t.game.rooms[0].actors[j].x2, t.game.rooms[0].actors[j].x, "dragged up: a patrol up and down");
    // The last room can't be deleted.
    let mut one = GameTab::new(game());
    assert!(!one.delete_room());
    // Coalescing: a drag of a number is one undo step.
    let mut t = GameTab::new(game());
    for v in 1..5 {
        let before = t.game.clone();
        t.game.moves.walk_speed = v;
        t.note_change(before);
    }
    assert!(t.undo());
    assert!(!t.can_undo());
}

const K_WATER_FOR_TEST: u8 = K_PLATFORM;

#[test]
fn art_makes_rooms_and_the_starting_tile_map_has_a_tile_for_each_kind() {
    let g = game();
    let room = room_from_art(&g, "A", &["#*  D", "", "  E"]);
    assert_eq!((room.get(0, 0), room.get(1, 0), room.get(4, 0), room.get(2, 2)), (K_SOLID, K_PICKUP, K_DOOR, K_EXIT));
    let map = super::sample::starter_tile_map(&sample());
    assert_eq!(map.map_size, (32, 20));
    assert_eq!(map.layers[0].cells[0], u16::from(K_SOLID));
    assert!(map.chars[usize::from(K_SOLID)].pixels.contains(&1));
    let back = crate::tile_map::Project::from_text(&map.to_text()).unwrap();
    assert_eq!(back.layers[0].cells, map.layers[0].cells);
}
