//! Actors moved by rules, and lifts (GAMEKIT-RULES.md section 10): the words, the ready-made behaviours as rules, and the
//! reference's exact movement.

use super::bytecode::*;
use super::game::*;
use super::lang::*;
use super::rules::*;
use super::sim::*;

/// A game of one room with a floor, the player's room, and the actor kinds' rules replaced by a text.
fn with_text(mut g: Game, text: &str) -> Game {
    let problems = g.set_rules_text(text);
    assert!(problems.iter().all(|d| d.warning), "{problems:?}");
    g
}

fn blank() -> Game {
    let mut g = Game::new_platformer("Behaviours");
    for k in &mut g.actor_kinds {
        k.rules.clear();
    }
    g.rules.clear();
    g.rules_text.clear();
    g
}

fn run(g: &Game, s: &mut State, input: u8, n: usize) {
    for _ in 0..n {
        step(g, s, input);
    }
}

fn lift_kind() -> ActorKind {
    let mut k = ActorKind::new("Lift", "=", [200, 200, 80]);
    k.w = 16;
    k.h = 4;
    k.lift = true;
    k
}

#[test]
fn the_ready_made_behaviours_are_rules_in_the_actor_kinds_sections() {
    let g = Game::new_platformer("x");
    let text = g.rules_source();
    assert!(text.contains("every 2 ticks: move 1 between its patrol points"), "{text}");
    assert!(text.contains("every 3 ticks: walk 1 towards the player"), "{text}");
    // Spike stays still: it has no rule that moves it.
    assert!(g.actor_kinds[0].patrols() && g.actor_kinds[1].moves() && !g.actor_kinds[1].patrols() && !g.actor_kinds[2].moves());
    // Everything in the text reads back as the same rules.
    let cx = Context::of(&g);
    let (set, diags) = read(&text, &cx).expect("reads");
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(set, RuleSet::of(&g));
    // And compiles: the movement is bytecode like the rest.
    let p = compile(&g).unwrap();
    assert!(p.code.contains(&op::MOVE));
}

#[test]
fn a_game_file_from_before_has_its_ai_speed_and_period_turned_into_rules() {
    let g = Game::new_platformer("old");
    let mut v: serde_json::Value = serde_json::from_str(&g.to_text()).unwrap();
    for (k, (ai, speed, period)) in v["actor_kinds"].as_array_mut().unwrap().iter_mut().zip([("Patrol", 1, 2), ("Chase", 1, 3), ("Still", 0, 1)]) {
        // As the file was before: the touching rule only, and the three fields.
        let rules = k["rules"].as_array().unwrap()[..1].to_vec();
        k["rules"] = serde_json::Value::Array(rules);
        k["ai"] = ai.into();
        k["speed"] = speed.into();
        k["period"] = period.into();
    }
    let old = serde_json::to_string(&v).unwrap();
    let back = Game::from_text(&old).expect("an old file still reads");
    assert_eq!(back.actor_kinds, g.actor_kinds);
    assert!(!back.to_text().contains("\"ai\""), "the old fields are not written again");
}

#[test]
fn walking_forward_turns_round_at_the_ends_of_a_floor_and_at_walls() {
    let mut g = blank();
    // A floor of solid cells 10 to 19 on row 15, and the actor on it.
    for c in 10..20 {
        g.rooms[0].set(c, 15, K_SOLID);
    }
    g.rooms[0].actors.push(Actor { kind: 0, x: 100, y: 15 * 8 - 14, x2: 100, y2: 15 * 8 - 14 });
    let g = with_text(g, "actor \"Walker\"\n  every tick: walk 1 forward\n");
    let mut s = State::new(&g);
    let mut seen = Vec::new();
    for _ in 0..200 {
        step(&g, &mut s, 0);
        seen.push((s.actors[0].x, s.actors[0].face));
    }
    assert_eq!(seen.iter().map(|p| p.0).max(), Some(148), "the box's front stays over the floor: 160 - 12");
    assert_eq!(seen.iter().map(|p| p.0).min(), Some(80));
    assert_eq!(seen[47], (148, 1));
    assert_eq!(seen[48], (148, -1), "it turns on the tick it is refused, and moves on the next");
    assert_eq!(seen[49], (147, -1));
    // `move` ignores floors: it walks off, into the air, and stops at a wall.
    let mut g = blank();
    for r in 8..19 {
        g.rooms[0].set(25, r, K_SOLID);
    }
    g.rooms[0].actors.push(Actor { kind: 0, x: 100, y: 60, x2: 100, y2: 60 });
    let g = with_text(g, "actor \"Walker\"\n  every tick: move 2 forward\n");
    let mut s = State::new(&g);
    let mut most = 0;
    for _ in 0..100 {
        step(&g, &mut s, 0);
        most = most.max(s.actors[0].x);
    }
    assert_eq!(most, 25 * 8 - 12, "it went as far as the wall let it, two pixels at a time");
    assert_eq!(s.actors[0].face, -1, "and turned round there");
    assert_eq!(s.actors[0].y, 60, "no gravity");
}

#[test]
fn moving_towards_and_away_from_the_player() {
    let mut g = blank();
    g.rooms[0].start = (16, 136);
    g.rooms[0].actors.push(Actor { kind: 0, x: 150, y: 60, x2: 150, y2: 60 });
    let toward = with_text(g.clone(), "actor \"Walker\"\n  every tick: move 1 towards the player\n");
    let mut s = State::new(&toward);
    run(&toward, &mut s, 0, 40);
    assert_eq!((s.actors[0].x, s.actors[0].y), (110, 100), "both ways, a pixel each");
    assert_eq!(s.actors[0].face, -1);
    run(&toward, &mut s, 0, 200);
    assert_eq!((s.actors[0].x, s.actors[0].y), (16, 136), "it settles on the player's top left: {:?}", s.actors[0]);
}

#[test]
fn walking_away_stops_at_the_edge_of_the_room() {
    let mut g = blank();
    g.rooms[0].actors.push(Actor { kind: 0, x: 100, y: 19 * 8 - 14, x2: 100, y2: 19 * 8 - 14 });
    let g = with_text(g, "actor \"Walker\"\n  every tick: walk 1 away from the player\n");
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 300);
    assert_eq!(s.actors[0].x, 256 - 12, "pushed to the right-hand wall of the room");
}

#[test]
fn conditions_ask_about_walls_floors_the_player_and_levels() {
    let mut g = blank();
    g.rooms[0].set(22, 18, K_SOLID);
    g.rooms[0].set(22, 17, K_SOLID);
    g.rooms[0].start = (16, 136);
    g.rooms[0].actors.push(Actor { kind: 0, x: 150, y: 19 * 8 - 14 - 8, x2: 150, y2: 19 * 8 - 14 - 8 });
    // It walks right, turning at the wall with `it is blocked ahead`.
    let blocked = with_text(g.clone(), "actor \"Walker\"\n  every tick: move 1 forward\n  every tick if it is blocked ahead: face the player\n");
    let mut s = State::new(&blocked);
    run(&blocked, &mut s, 0, 100);
    assert!(s.actors[0].x < 176, "{:?}", s.actors[0]);
    // Only when the player is near.
    let near = with_text(g.clone(), "actor \"Walker\"\n  every tick if the player is within 40: move 1 towards the player\n");
    let mut s = State::new(&near);
    run(&near, &mut s, 0, 50);
    assert_eq!(s.actors[0].x, 150, "the player is too far");
    run(&near, &mut s, RIGHT, 60);
    assert!(s.actors[0].x < 150, "{:?} with the player at {}", s.actors[0], s.x);
    // Level with it: the player on the floor and the actor standing on it are level; one up on a ledge is not.
    let level = with_text(g.clone(), "actor \"Walker\"\n  every tick if the player is level with it: move 1 left\n");
    let mut s = State::new(&level);
    s.actors[0].y = 40;
    run(&level, &mut s, 0, 10);
    assert_eq!(s.actors[0].x, 150, "not level");
    s.actors[0].y = 130;
    run(&level, &mut s, 0, 10);
    assert_eq!(s.actors[0].x, 140, "level");
    // No floor ahead: it stops at the edge of a ledge by turning round.
    let mut ledge = blank();
    for c in 10..20 {
        ledge.rooms[0].set(c, 15, K_SOLID);
    }
    ledge.rooms[0].actors.push(Actor { kind: 0, x: 100, y: 15 * 8 - 14, x2: 100, y2: 15 * 8 - 14 });
    let ledge = with_text(ledge, "actor \"Walker\"\n  every tick: move 1 forward\n  every tick if there is no floor ahead: turn round\n");
    let mut s = State::new(&ledge);
    let mut xs = Vec::new();
    for _ in 0..120 {
        step(&ledge, &mut s, 0);
        xs.push(s.actors[0].x);
    }
    assert!(xs.iter().all(|x| (80..=148).contains(x)), "{xs:?}");
    assert!(xs.contains(&148) && xs.contains(&80));
}

#[test]
fn the_words_are_only_for_actor_sections_and_read_back_as_written() {
    let g = blank();
    let cx = Context::of(&g);
    let (_, diags) = parse("game\n  every tick: move 1 forward\n", &cx);
    assert!(diags.iter().any(|d| d.message.contains("actor kind's section")), "{diags:?}");
    let (_, diags) = parse("game\n  every tick if it is blocked ahead: show \"x\"\n", &cx);
    assert!(diags.iter().any(|d| d.message.contains("actor kind's section")), "{diags:?}");
    let (_, diags) = parse("actor \"Walker\"\n  every tick: walk 1 between its patrol points\n", &cx);
    assert!(diags.iter().any(|d| d.message.contains("say 'move'")), "{diags:?}");
    let (_, diags) = parse("actor \"Walker\"\n  every tick: move 0 forward\n", &cx);
    assert!(diags.iter().any(|d| d.message.contains("1 to 16")), "{diags:?}");
    let (_, diags) = parse("actor \"Walker\"\n  every tick: move 3 sideways\n", &cx);
    assert!(diags.iter().any(|d| d.message.contains("After 'move 3'")), "{diags:?}");
    // Every form prints and reads back as itself.
    let text = "actor \"Walker\"\n  every tick: walk 1 forward, move 2 towards the player, turn round, face the player, move 3 away from the player\n  every 5 ticks if it is blocked ahead and there is no floor ahead and the player is within 30 and the player is level with it: move 1 left, move 1 right, move 1 up, move 1 down, walk 2 left, move 1 between its patrol points\n";
    let (set, diags) = parse(text, &cx);
    assert!(diags.is_empty(), "{diags:?}");
    let mut again = g.clone();
    set.clone().apply(&mut again);
    let printed = print(&again);
    let (back, diags) = parse(&printed, &cx);
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(back, set);
    // Help and completion know them.
    for w in ["move", "walk", "turn", "face", "towards", "between", "blocked", "floor", "within", "level"] {
        assert!(help(w).is_some(), "{w}");
    }
    assert!(completions("tow", false, &cx).contains(&"towards".to_string()));
    assert!(completions("bet", false, &cx).contains(&"between".to_string()));
}

#[test]
fn an_actor_with_no_moving_rule_stands_still_and_moves_can_be_in_any_actor_rule() {
    let mut g = blank();
    g.rooms[0].actors.push(Actor { kind: 2, x: 100, y: 60, x2: 140, y2: 60 });
    g.rooms[0].actors.push(Actor { kind: 0, x: 50, y: 60, x2: 50, y2: 60 });
    let g = with_text(g, "actor \"Walker\"\n  when touched: turn round\n  every 2 ticks: move 1 right\n");
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 40);
    assert_eq!((s.actors[0].x, s.actors[0].y), (100, 60), "the spike has no rule");
    assert_eq!(s.actors[1].x, 70, "every second tick, one pixel");
}

fn lift_game(rules: &str, actor: Actor, start: (i16, i16)) -> Game {
    let mut g = blank();
    g.actor_kinds.push(lift_kind());
    g.rooms[0].start = start;
    let mut a = actor;
    a.kind = 3;
    g.rooms[0].actors.push(a);
    with_text(g, &format!("actor \"Lift\"\n  {rules}\n"))
}

#[test]
fn a_lift_carries_the_player_up_and_down_and_along() {
    // Up and down between y 120 and y 60; the player starts on it.
    let g = lift_game("every tick: move 1 between its patrol points", Actor { kind: 3, x: 80, y: 120, x2: 80, y2: 60 }, (84, 104));
    let mut s = State::new(&g);
    let mut up = Vec::new();
    for _ in 0..150 {
        step(&g, &mut s, 0);
        assert_eq!(s.y + 16, s.actors[0].y, "the player stays on the lift at tick {}", s.tick);
        assert_eq!(s.mode, Mode::Ground);
        up.push(s.actors[0].y);
    }
    assert_eq!(up[0], 119);
    assert_eq!(up[59], 60);
    assert_eq!(up[60], 61, "it turns at its far point and the player goes down with it");
    // Side to side: walking along it, the player keeps its own walking and is carried.
    let g = lift_game("every tick: move 1 between its patrol points", Actor { kind: 3, x: 40, y: 140, x2: 100, y2: 140 }, (44, 124));
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 30);
    assert_eq!((s.x, s.y), (44 + 30, 124), "carried 30 pixels");
    run(&g, &mut s, RIGHT, 5);
    assert_eq!(s.x, 44 + 35 + 10, "its walking and the lift's together");
    // Jumping off it is a jump: the lift's motion is not added.
    let mut s = State::new(&g);
    run(&g, &mut s, JUMP, 1);
    assert_eq!(s.mode, Mode::Jump);
}

#[test]
fn a_lift_that_goes_up_into_a_ceiling_crushes_the_player_standing_on_it() {
    let mut g = lift_game("every tick: move 1 between its patrol points", Actor { kind: 3, x: 80, y: 120, x2: 80, y2: 60 }, (84, 104));
    g.rooms[0].set(10, 5, K_SOLID);
    let mut s = State::new(&g);
    let lives = s.vars[usize::from(VAR_LIVES)];
    run(&g, &mut s, 0, 60);
    assert!(matches!(s.phase, Phase::Dying(_)), "{:?} at y {}", s.phase, s.y);
    assert_eq!(s.vars[usize::from(VAR_LIVES)], lives - 1);
    assert_eq!(s.y, 48, "it was carried until the ceiling, then no further");
}

#[test]
fn a_lift_that_moves_into_the_player_pushes_it_and_crushes_it_against_a_wall() {
    // A lift at the player's height, going right: the player is pushed along the floor.
    let mut g = lift_game("every tick: move 1 right", Actor { kind: 3, x: 20, y: 140, x2: 20, y2: 140 }, (60, 136));
    for r in 15..19 {
        g.rooms[0].set(25, r, K_SOLID);
    }
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 10);
    assert_eq!(s.x, 60, "the lift's right end is at 20 + 16 + 10 = 46: not reached");
    run(&g, &mut s, 0, 40);
    assert_eq!(s.x, 20 + 16 + 50, "pushed along, a pixel a tick, in front of the lift");
    run(&g, &mut s, 0, 150);
    assert!(matches!(s.phase, Phase::Dying(_) | Phase::GameOver), "crushed against the wall: {:?} at x {}", s.phase, s.x);
    // A lift moving away from the player doesn't push; walking through it is allowed (it is a platform: its top is
    // where the player stands, nothing more).
    let g = lift_game("every tick: move 1 left", Actor { kind: 3, x: 100, y: 140, x2: 100, y2: 140 }, (40, 136));
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 50);
    assert_eq!(s.phase, Phase::Playing);
}

#[test]
fn falling_onto_a_lift_lands_on_its_top() {
    let g = lift_game("every tick: move 1 between its patrol points", Actor { kind: 3, x: 80, y: 120, x2: 80, y2: 120 }, (84, 40));
    let mut s = State::new(&g);
    for _ in 0..60 {
        step(&g, &mut s, 0);
    }
    assert_eq!(s.mode, Mode::Ground);
    assert_eq!(s.y + 16, 120, "stopped on the lift's top, not the floor");
    // Walking off the end drops to the floor.
    run(&g, &mut s, LEFT, 40);
    assert_eq!(s.y, 136);
}

#[test]
fn a_lift_is_not_something_cells_are_checked_under() {
    // Standing on a lift whose top is not on a cell boundary does not make the cell around the feet crumble or slide.
    let mut g = lift_game("every tick: move 1 between its patrol points", Actor { kind: 3, x: 80, y: 123, x2: 80, y2: 123 }, (84, 107));
    g.rooms[0].set(10, 15, K_CRUMBLING);
    g.rooms[0].set(11, 15, K_ICE);
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 100);
    assert_eq!(s.cells[15 * ROOM_W + 10], K_CRUMBLING);
    assert_eq!(s.slide, 0);
}
