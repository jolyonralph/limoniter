use super::bytecode::*;
use super::game::*;
use super::lang::*;
use super::rules::*;
use super::sample::sample;
use super::sim::*;

fn game() -> Game {
    let mut g = Game::new_platformer("test");
    g.rooms[0].name = "Cellar".into();
    g.rooms.push(Room::new("Attic"));
    g.counters.push(Counter { name: "fuel".into(), initial: 20, max: 99, show: true });
    g.states.push(PlayerState { name: "Big".into(), abilities: vec![(Ability::JumpHeight, 130)] });
    g
}

fn rules_of(text: &str) -> Vec<Rule> {
    let g = game();
    let (set, diags) = parse(text, &Context::of(&g));
    assert!(diags.iter().all(|d| d.warning), "unexpected problems: {diags:?}");
    set.game
}

fn problems(text: &str) -> Vec<String> {
    let g = game();
    parse(text, &Context::of(&g)).1.into_iter().map(|d| d.message).collect()
}

/// The game with no rules but the ones a test gives it.
fn bare(g: &mut Game) {
    g.rules.clear();
    g.rooms.iter_mut().for_each(|r| r.rules.clear());
    g.kinds.iter_mut().for_each(|k| k.rules.clear());
    g.actor_kinds.iter_mut().for_each(|k| k.rules.clear());
}

fn run(g: &Game, s: &mut State, input: u8, n: usize) {
    for _ in 0..n {
        step(g, s, input);
    }
}

#[test]
fn every_kind_of_event_is_read() {
    let events = [
        ("when the game starts", Event::GameStart),
        ("when a room is entered", Event::RoomEntered),
        ("when a room is completed", Event::RoomComplete),
        ("every 10 ticks", Event::Every(10)),
        ("every 2 seconds", Event::Every(100)),
        ("every second", Event::Every(50)),
        ("every tick", Event::Every(1)),
        ("when fuel reaches 5", Event::VarAtLeast { var: 4, value: 5 }),
        ("when fuel falls to 0", Event::VarAtMost { var: 4, value: 0 }),
        ("when score reaches 100", Event::VarAtLeast { var: 0, value: 100 }),
        ("when all pickups are collected", Event::AllPickupsCollected),
        ("when the player lands", Event::Landed),
        ("when the player falls too far", Event::FellTooFar),
        ("when the player jumps", Event::Jumped),
        ("when the player dies", Event::Died),
        ("when timer 2 runs out", Event::TimerExpired(1)),
    ];
    for (head, ev) in events {
        let rules = rules_of(&format!("{head}: lose a life"));
        assert_eq!(rules, vec![Rule::new(ev, vec![], vec![Action::LoseLife])], "{head}");
    }
    // 'touched' depends on the section it is in.
    let g = game();
    let (set, diags) = parse("tile \"Key\"\n  when touched: collect it\nactor \"Hunter\"\n  when touched: lose a life", &Context::of(&g));
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(set.tiles[usize::from(K_KEY)][0].event, Event::TileTouched);
    assert_eq!(set.actors[1][0].event, Event::ActorTouched);
}

#[test]
fn every_kind_of_condition_and_action_is_read() {
    let text = r#"
when a room is entered if fuel is at least 3 and keys is below 2 and score is not 7 and lives is above 1 and air is at most 9 and air = 4:
    set fuel to 20, add 5 to score, take 1 from fuel, add air to score
when a room is entered if the exit is open and the exit is closed and in room "Attic" and player is "Big" and 25% chance and a chance of 7 in 256:
    open the exit, close the exit, open the doors
when a room is entered if player can fly and player can't fly and player is invincible and player is not invincible and player can double jump:
    player can fly at speed 3, player can't climb, player's jump height is 120, player is invincible for 10 seconds
    player can double jump for 90 ticks, player becomes "Big"
when a room is entered:
    change cell 3,4 to "Solid", add a "Hunter" at 100,40, send the player to "Attic" at 16,136
    play the sound "jump", play the music "tune", show "Hello there", start timer 1 for 5 seconds, stop timer 2
    flash the border colour 3, lose a life, complete the room, win the game, lose the game
"#;
    let rules = rules_of(text);
    assert_eq!(rules.len(), 4);
    assert_eq!(
        rules[0].conds,
        vec![
            Cond::Var { var: 4, cmp: Cmp::Ge, value: 3 },
            Cond::Var { var: VAR_KEYS, cmp: Cmp::Lt, value: 2 },
            Cond::Var { var: VAR_SCORE, cmp: Cmp::Ne, value: 7 },
            Cond::Var { var: VAR_LIVES, cmp: Cmp::Gt, value: 1 },
            Cond::Var { var: VAR_AIR, cmp: Cmp::Le, value: 9 },
            Cond::Var { var: VAR_AIR, cmp: Cmp::Eq, value: 4 },
        ]
    );
    assert_eq!(rules[0].actions, vec![Action::Set { var: 4, value: 20 }, Action::Add { var: VAR_SCORE, by: 5 }, Action::Add { var: 4, by: -1 }, Action::AddVar { to: VAR_SCORE, from: VAR_AIR }]);
    assert_eq!(rules[1].conds, vec![Cond::ExitOpen, Cond::ExitClosed, Cond::InRoom(1), Cond::InState(0), Cond::Chance(64), Cond::Chance(7)]);
    assert_eq!(rules[1].actions, vec![Action::OpenExit, Action::CloseExit, Action::OpenDoors]);
    assert_eq!(rules[2].conds, vec![Cond::AbilityOn(Ability::Fly), Cond::AbilityOff(Ability::Fly), Cond::AbilityOn(Ability::Invincible), Cond::AbilityOff(Ability::Invincible), Cond::AbilityOn(Ability::DoubleJump)]);
    assert_eq!(
        rules[2].actions,
        vec![
            Action::SetAbility { ability: Ability::Fly, value: 3 },
            Action::SetAbility { ability: Ability::Climb, value: 0 },
            Action::SetAbility { ability: Ability::JumpHeight, value: 120 },
            Action::AbilityFor { ability: Ability::Invincible, value: 1, ticks: 500 },
            Action::AbilityFor { ability: Ability::DoubleJump, value: 1, ticks: 90 },
            Action::SetState(0),
        ]
    );
    assert_eq!(
        rules[3].actions,
        vec![
            Action::ChangeTile { at: Where::At { col: 3, row: 4 }, kind: K_SOLID },
            Action::AddActor { kind: 1, x: 100, y: 40 },
            Action::Teleport { room: 1, x: 16, y: 136 },
            Action::PlaySound("jump".into()),
            Action::PlayMusic("tune".into()),
            Action::Message("Hello there".into()),
            Action::StartTimer { timer: 0, ticks: 250 },
            Action::StopTimer(1),
            Action::FlashBorder(3),
            Action::LoseLife,
            Action::CompleteRoom,
            Action::WinGame,
            Action::LoseGame,
        ]
    );
}

#[test]
fn while_is_every_tick_while_it_holds_and_a_state_section_asks_for_its_state() {
    let rules = rules_of("while player can fly and fuel is above 0: take 1 from fuel\nstate \"Big\"\n  every second: add 1 to score");
    assert_eq!(rules[0], Rule::new(Event::Every(1), vec![Cond::AbilityOn(Ability::Fly), Cond::Var { var: 4, cmp: Cmp::Gt, value: 0 }], vec![Action::Add { var: 4, by: -1 }]));
    assert_eq!(rules[1].conds, vec![Cond::InState(0)]);
}

#[test]
fn comments_blank_lines_and_capitals_do_not_matter() {
    let a = rules_of("# a comment\n\nWHEN a room is entered:   Set Air To 240   # and this\n");
    assert_eq!(a, vec![Rule::new(Event::RoomEntered, vec![], vec![Action::Set { var: VAR_AIR, value: 240 }])]);
}

#[test]
fn problems_are_said_in_plain_english_at_the_place() {
    let g = game();
    let cx = Context::of(&g);
    let (_, d) = parse("when a room is entered if in room \"Celar\": lose a life", &cx);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].message, "There's no room called 'Celar'. Did you mean 'Cellar'?");
    assert_eq!((d[0].line, d[0].start), (0, 34), "points at the name");
    assert!(problems("when fuell reaches 3: lose a life")[0].contains("Did you mean 'fuel'"), "{:?}", problems("when fuell reaches 3: lose a life"));
    assert!(problems("when a room is entered: set fuell to 3")[0].contains("There's no counter called 'fuell'"));
    assert!(problems("when a room is entered: lose a lif")[0].contains("I don't know the action"));
    assert!(problems("when a room is entered lose a life")[0].contains("needs a ':'"));
    assert!(problems("when a room is entered: set score to 70000")[0].contains("too big"));
    assert!(problems("when a room is entered: show \"oops")[0].contains("closing quote"));
    assert!(problems("when touched: collect it")[0].contains("tile or an actor"));
    assert!(problems("every 3 days: lose a life")[0].contains("Say how often"));
    assert!(problems("when timer 9 runs out: lose a life")[0].contains("timers 1 to 4"));
    assert!(problems("room \"Atic\"\n  when a room is entered: lose a life")[0].contains("Did you mean 'Attic'"));
    assert!(problems("lose a life")[0].contains("A rule starts with"));
    assert!(problems("when a room is entered if fuel: lose a life")[0].contains("After a counter"));
    assert!(!problems("when a room is entered: play the sound \"jmp\"").is_empty(), "a sound that isn't there is warned about");
    // Every problem is found, not just the first.
    assert_eq!(problems("when foo: lose a life\nwhen bar: win the game").len(), 2);
}

#[test]
fn collecting_in_the_games_own_rules_is_warned_about() {
    let g = game();
    let (_, d) = parse("when a room is entered: collect it", &Context::of(&g));
    assert!(d[0].warning && d[0].message.contains("tile or actor section"));
    assert!(read("when a room is entered: collect it", &Context::of(&g)).is_ok(), "a warning still lets the rules be used");
}

#[test]
fn the_ready_made_rules_print_and_read_back_to_the_same_rules() {
    for g in [game(), sample(), Game::new_platformer("x")] {
        let text = print(&g);
        let (set, diags) = parse(&text, &Context::of(&g));
        assert!(diags.iter().all(|d| d.warning), "{diags:?}\n{text}");
        assert_eq!(set, RuleSet::of(&g), "{text}");
    }
    let text = print(&Game::new_platformer("x"));
    assert!(text.contains("when a room is entered: set air to 240"), "{text}");
    assert!(text.contains("every second") || text.contains("every 10 ticks: take 1 from air"), "{text}");
    assert!(text.contains("tile \"Deadly\""), "{text}");
}

#[test]
fn rules_text_is_kept_with_the_game_and_made_again_when_it_no_longer_fits() {
    let mut g = game();
    let before = g.rules.clone();
    let mut text = print(&g);
    text.push_str("\n# my note\ngame\n  every 5 seconds: add 1 to score\n");
    assert!(g.set_rules_text(&text).is_empty());
    assert_eq!(g.rules.len(), before.len() + 1);
    assert_eq!(g.rules_source(), text, "comments are kept");
    let back = Game::from_text(&g.to_text()).unwrap();
    assert_eq!(back.rules_source(), text);
    // A text with an error changes nothing.
    let bad = g.set_rules_text("when a room is entered: nonsense");
    assert_eq!(bad.len(), 1);
    assert_eq!(g.rules_source(), text);
    // A renamed room: the old text names a room that isn't there, so it is written again.
    let mut g2 = game();
    let mut t2 = print(&g2);
    t2.push_str("\nroom \"Attic\"\n  when a room is entered: show \"up here\"\n");
    assert!(g2.set_rules_text(&t2).is_empty());
    g2.rooms[1].name = "Loft".into();
    assert!(g2.rules_source().contains("room \"Loft\""));
}

#[test]
fn the_compiler_output_for_known_rules() {
    let mut g = game();
    bare(&mut g);
    g.rules = rules_of("when all pickups are collected: open the exit, play the sound \"exit opens\"\nwhen fuel reaches 300 if fuel is below 500 and player can fly: take 2 from fuel, set air to 1000");
    let p = compile(&g).unwrap();
    assert_eq!(p.strings, vec!["exit opens".to_string()]);
    assert_eq!(p.rules.len(), 2);
    assert_eq!(p.rules[0], RuleEntry { scope: SCOPE_GAME, scope_id: 0, event: EV_ALL_PICKUPS, arg_a: 0, arg_b: 0, code: 0 });
    assert_eq!(p.rules[1], RuleEntry { scope: SCOPE_GAME, scope_id: 0, event: EV_VAR_AT_LEAST, arg_a: 4, arg_b: 300, code: 4 });
    assert_eq!(&p.code[..4], &[op::EXITOPEN, op::SOUND, 0, op::END]);
    assert_eq!(
        &p.code[4..],
        &[
            op::VAR, 4, op::PUSH16, 0xF4, 0x01, op::LT, op::REQ, // fuel is below 500
            op::ABIL, 0, op::REQ, // player can fly
            op::VAR, 4, op::PUSH8, 2, op::SUB, op::SETV, 4, // take 2 from fuel
            op::PUSH16, 0xE8, 0x03, op::SETV, VAR_AIR, // set air to 1000
            op::END
        ]
    );
    let listing = p.listing();
    assert!(listing.contains("EXITOPEN") && listing.contains("PUSH16 500") && listing.contains("SUB"), "{listing}");
    assert_eq!(p.to_bytes()[0], 2);
}

#[test]
fn the_limits_are_enforced_and_say_what_went_wrong() {
    let mut g = game();
    bare(&mut g);
    g.rules = (0..MAX_RULES + 1).map(|_| Rule::new(Event::Every(5), vec![], vec![Action::LoseLife])).collect();
    assert!(compile(&g).unwrap_err()[0].contains("64 rules"));
    g.rules.truncate(MAX_RULES);
    assert!(compile(&g).is_ok());
    g.rules = vec![Rule::new(Event::Every(5), vec![], vec![Action::Set { var: 0, value: 70000 }])];
    assert!(compile(&g).unwrap_err()[0].contains("doesn't fit"));
    g.rules = vec![Rule::new(Event::Every(5), vec![], vec![Action::Message("x".repeat(61))])];
    assert!(compile(&g).unwrap_err()[0].contains("60 letters"));
    g.rules = vec![Rule::new(Event::Every(5), vec![], (0..MAX_STRINGS + 1).map(|i| Action::PlaySound(format!("s{i}"))).collect())];
    assert!(compile(&g).unwrap_err()[0].contains("48 different"));
    g.rules = vec![Rule::new(Event::Every(5), vec![], vec![Action::Add { var: 12, by: 1 }])];
    assert!(compile(&g).unwrap_err()[0].contains("counter number 12"));
    g.rules = vec![Rule::new(Event::Every(5), vec![], vec![Action::LoseLife; 5000])];
    assert!(compile(&g).unwrap_err()[0].contains("4096"));
    // The text route says the same through the checker.
    let mut g = game();
    let long = format!("every 5 ticks: {}", (0..49).map(|i| format!("play the sound \"s{i}\"")).collect::<Vec<_>>().join(", "));
    assert!(!g.set_rules_text(&long).is_empty());
}

#[test]
fn the_random_generator_is_the_same_numbers_on_every_machine() {
    // The generator in GAMEKIT-BYTECODE.md: x ^= x << 7; x ^= x >> 9; x ^= x << 8 on 16 bits; the high byte is the number.
    let mut g = game();
    g.rules = rules_of("every tick if 50% chance: add 1 to score");
    g.seed = 1;
    let mut s = State::new(&g);
    run(&g, &mut s, 0, 20);
    let mut x: u16 = 1;
    let mut expect = 0;
    for _ in 0..20 {
        x ^= x << 7;
        x ^= x >> 9;
        x ^= x << 8;
        if ((x >> 8) as u8) < 128 {
            expect += 1;
        }
    }
    // The first rule in the default text also draws nothing, so only this rule's draws are seen.
    assert_eq!(s.vars[usize::from(VAR_SCORE)], expect);
}

#[test]
fn a_power_up_makes_the_player_invincible_for_ten_seconds() {
    let mut g = game();
    let (set, d) = parse("tile \"Lemon\"\n  when touched: player is invincible for 10 seconds, collect it", &{
        let mut g2 = g.clone();
        g2.kinds.push(TileKind::new("Lemon", "l", [255, 255, 0], Block::None));
        Context::of(&g2)
    });
    assert!(d.is_empty(), "{d:?}");
    g.kinds.push(TileKind::new("Lemon", "l", [255, 255, 0], Block::None));
    let mut set = set;
    set.tiles.resize(g.kinds.len(), Vec::new());
    let lemon = (g.kinds.len() - 1) as u8;
    set.apply(&mut g);
    g.rooms[0].set(4, 18, lemon);
    let mut s = State::new(&g);
    run(&g, &mut s, RIGHT, 8);
    assert_eq!(s.ability(Ability::Invincible), 1);
    run(&g, &mut s, 0, 480);
    assert_eq!(s.ability(Ability::Invincible), 1, "still for nine seconds and more");
    run(&g, &mut s, 0, 20);
    assert_eq!(s.ability(Ability::Invincible), 0, "and then not");
}

#[test]
fn a_jetpack_uses_fuel_and_stops_when_it_is_gone() {
    let mut g = game();
    assert!(g.set_rules_text(&format!("{}\ngame\n  when a room is entered: player can fly\n  while player can fly and fuel is above 0: take 1 from fuel\n  when fuel falls to 0: player can't fly, show \"Out of fuel\"\n", print(&g))).is_empty());
    let mut s = State::new(&g);
    assert_eq!(s.ability(Ability::Fly), 2);
    run(&g, &mut s, UP, 19);
    assert_eq!(s.vars[4], 1);
    assert_eq!(s.ability(Ability::Fly), 2);
    run(&g, &mut s, UP, 1);
    assert_eq!(s.vars[4], 0);
    assert_eq!(s.ability(Ability::Fly), 0);
    assert!(s.effects.contains(&Effect::Message("Out of fuel".into())));
}

#[test]
fn a_key_and_door_room_in_the_language() {
    let mut g = game();
    let text = "tile \"Key\"\n  when touched: change the cell to \"Empty\", add 1 to keys, play the sound \"collect\"\ntile \"Exit\"\n  when touched if the exit is open: complete the room\ngame\n  when keys reaches 1: open the doors, show \"The door opens\"\n";
    assert!(g.set_rules_text(text).is_empty());
    g.rooms[0].set(4, 18, K_KEY);
    g.rooms[0].set(10, 18, K_DOOR);
    g.rooms[0].set(10, 17, K_DOOR);
    let mut s = State::new(&g);
    for _ in 0..8 {
        step(&g, &mut s, RIGHT);
        if s.vars[usize::from(VAR_KEYS)] == 1 {
            break;
        }
    }
    assert_eq!(s.vars[usize::from(VAR_KEYS)], 1);
    assert_eq!(s.cells[18 * 32 + 10], K_EMPTY, "the door went");
    assert!(s.effects.contains(&Effect::Message("The door opens".into())));
}

#[test]
fn an_enemy_that_waits_then_follows_uses_a_timer_and_its_own_state() {
    // The actor kind's rule starts a timer on touch; the game's rule reacts when it runs out.
    let mut g = game();
    let text = "game\n  when timer 1 runs out: show \"Now it follows\", add 1 to score\nactor \"Hunter\"\n  when touched: start timer 1 for 1 second\n";
    assert!(g.set_rules_text(text).is_empty());
    let p = compile(&g).unwrap();
    assert!(p.rules.iter().any(|r| r.event == EV_TIMER && r.arg_a == 0));
    assert!(p.rules.iter().any(|r| r.scope == SCOPE_ACTOR && r.scope_id == 1 && r.event == EV_ACTOR_TOUCHED));
}

#[test]
fn ice_is_a_tile_kind_with_a_rule_and_the_player_slides() {
    let mut g = game();
    let text = "tile \"Ice\"\n  when touched: add 1 to score\n";
    assert!(g.set_rules_text(text).is_empty());
    assert_eq!(g.kinds[usize::from(K_ICE)].rules.len(), 1);
    assert!(g.kinds[usize::from(K_ICE)].slippery);
}

#[test]
fn help_and_completion_and_colours_serve_the_editor() {
    assert!(help("when").unwrap().contains("event"));
    assert!(help("zzz").is_none());
    let g = game();
    let cx = Context::of(&g);
    assert!(completions("fu", false, &cx).contains(&"fuel".to_string()));
    assert!(completions("Cel", true, &cx).contains(&"Cellar".to_string()));
    assert!(completions("", false, &cx).is_empty());
    let colours = colours("when touched: add 5 to score # hi", &cx);
    assert!(colours.iter().any(|c| c.2 == Colour::Keyword));
    assert!(colours.iter().any(|c| c.2 == Colour::Number));
    assert!(colours.iter().any(|c| c.2 == Colour::Comment));
    assert_eq!(word_at("when touched", 6).as_deref(), Some("touched"));
}
