use super::*;
use crate::agent_session::{Command, Event, Handle, Item, Session, Tool};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

fn session() -> (Session, Sender<Event>, Receiver<Command>) {
    let (commands, command_rx) = channel();
    let (event_tx, events) = channel();
    (Session::new(Tool::Claude, Path::new("/p"), Handle { commands, events }), event_tx, command_rx)
}

fn notices(s: &Session) -> Vec<String> {
    s.items.iter().filter_map(|i| if let Item::Notice(n) = i { Some(n.clone()) } else { None }).collect()
}

fn step(events: &Sender<Event>, n: u32) {
    events.send(Event::ToolUse { id: format!("t{n}"), name: "Read".into(), summary: "Read".into(), kind: crate::agent_session::ToolKind::Other, parent: None }).unwrap();
    events.send(Event::ToolResult { id: format!("t{n}"), text: "ok".into(), is_error: false }).unwrap();
}

#[test]
fn a_limit_is_reached_when_what_is_used_gets_to_it() {
    let budget = Budget { rounds: Some(10), minutes: Some(5), spend: Some(1.0) };
    assert_eq!(budget.reached(&Used { rounds: 9, seconds: 299, spend: 0.99 }), None);
    assert_eq!(budget.reached(&Used { rounds: 10, ..Used::default() }), Some(Which::Rounds));
    assert_eq!(budget.reached(&Used { seconds: 300, ..Used::default() }), Some(Which::Minutes));
    assert_eq!(budget.reached(&Used { spend: 1.0, ..Used::default() }), Some(Which::Spend));
    assert_eq!(Budget::default().reached(&Used { rounds: 999, seconds: 99999, spend: 99.0 }), None, "no limit set is no limit");
}

#[test]
fn the_ledger_and_the_budget_read_back() {
    let mut ledger = Ledger::default();
    ledger.set("abc", Used { rounds: 4, seconds: 90, spend: 0.25 });
    ledger.set("def", Used { rounds: 1, seconds: 2, spend: 0.0 });
    ledger.set("abc", Used { rounds: 5, seconds: 100, spend: 0.5 });
    let back = Ledger::from_text(&ledger.to_text());
    assert_eq!(back.get("abc"), Used { rounds: 5, seconds: 100, spend: 0.5 });
    assert_eq!(back.get("nobody"), Used::default());
    let mut budget = Budget::default();
    for line in (Budget { rounds: Some(3), minutes: None, spend: Some(0.75) }).to_text().lines() {
        let (key, value) = line.split_once('=').unwrap();
        budget.read(key, value);
    }
    assert_eq!(budget, Budget { rounds: Some(3), minutes: None, spend: Some(0.75) });
    budget.read("rounds", "0");
    assert_eq!(budget.rounds, None, "zero means no limit");
}

#[test]
fn a_session_at_its_round_limit_is_stopped_after_the_step_it_is_on() {
    let (mut s, events, rx) = session();
    s.budget.rounds = Some(3);
    s.say("go");
    rx.try_iter().for_each(drop);
    step(&events, 1);
    step(&events, 2);
    s.pump();
    assert_eq!(s.used().rounds, 2);
    assert!(s.limit_hit.is_none() && rx.try_iter().next().is_none());
    // The third round is the tool's use; the limit is reached, but it's let finish and is stopped once the step has a result.
    events.send(Event::ToolUse { id: "t3".into(), name: "Bash".into(), summary: "Ran".into(), kind: crate::agent_session::ToolKind::Other, parent: None }).unwrap();
    s.pump();
    assert!(s.limit_hit.is_none(), "not in the middle of a step");
    assert!(rx.try_iter().next().is_none());
    events.send(Event::ToolResult { id: "t3".into(), text: "ok".into(), is_error: false }).unwrap();
    s.pump();
    assert_eq!(s.limit_hit, Some(Which::Rounds));
    assert!(rx.try_iter().any(|c| c == Command::Interrupt), "the tool is told to stop");
    let said = notices(&s);
    assert!(said.iter().any(|n| n.contains("limit of 3 rounds") && n.contains("Continue once") && n.contains("raise")), "{said:?}");
    // A subagent's steps aren't the agent's rounds.
    events.send(Event::ToolUse { id: "sub".into(), name: "Read".into(), summary: "Read".into(), kind: crate::agent_session::ToolKind::Other, parent: Some("t3".into()) }).unwrap();
    s.pump();
    assert_eq!(s.used().rounds, 3);
}

#[test]
fn past_a_limit_nothing_new_is_begun_until_it_is_raised_or_continued_once() {
    let (mut s, events, rx) = session();
    s.budget.rounds = Some(1);
    s.say("one");
    step(&events, 1);
    events.send(Event::TurnFinished).unwrap();
    s.pump();
    rx.try_iter().for_each(drop);
    assert!(s.over().is_some() && !s.busy);
    s.say("two");
    assert!(rx.try_iter().next().is_none(), "not sent");
    assert_eq!(s.draft, "two", "what was typed stays in the box");
    assert!(notices(&s).iter().any(|n| n.contains("Continue once")));
    // Raised, it goes.
    s.budget.rounds = Some(50);
    assert!(s.over().is_none());
    s.draft.clear();
    s.say("two");
    assert!(rx.try_iter().any(|c| matches!(c, Command::Prompt(_))));
    events.send(Event::TurnFinished).unwrap();
    s.pump();
    // Continue once lets one turn go with no limits, and then they apply again.
    s.budget.rounds = Some(1);
    assert!(s.over().is_some());
    s.continue_once();
    assert!(s.busy && rx.try_iter().any(|c| matches!(c, Command::Prompt(_))));
    step(&events, 2);
    step(&events, 3);
    s.pump();
    assert!(s.limit_hit.is_none(), "no limits for this turn");
    events.send(Event::TurnFinished).unwrap();
    s.pump();
    assert!(s.over().is_some(), "and then they apply again");
}

#[test]
fn minutes_are_counted_only_while_it_works() {
    let (mut s, events, rx) = session();
    s.budget.minutes = Some(2);
    let start = Instant::now();
    s.tick(start);
    s.tick(start + Duration::from_secs(600));
    assert_eq!(s.used().seconds, 0, "idle time isn't used");
    s.say("work");
    rx.try_iter().for_each(drop);
    s.tick(start + Duration::from_secs(600));
    s.tick(start + Duration::from_secs(660));
    assert_eq!(s.used().seconds, 60);
    s.tick(start + Duration::from_secs(730));
    assert!(s.over().is_some());
    assert!(s.limit_hit.is_none(), "it's stopped at a step's end, not in the middle");
    step(&events, 1);
    s.pump();
    assert_eq!(s.limit_hit, Some(Which::Minutes));
    assert!(rx.try_iter().any(|c| c == Command::Interrupt));
}

#[test]
fn spending_is_what_the_tool_says_and_a_restart_does_not_clear_it() {
    let (mut s, events, rx) = session();
    s.budget.spend = Some(1.0);
    s.say("go");
    rx.try_iter().for_each(drop);
    events.send(Event::Usage { tokens: Default::default(), cost: Some(0.6) }).unwrap();
    s.pump();
    assert!(s.over().is_none());
    // The conversation is known by name, and what it has used is kept.
    let file = std::env::temp_dir().join(format!("limoniter-limits-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&file);
    s.ledger_file = Some(file.clone());
    events.send(Event::Started { session_id: "conv-1".into(), model: "m".into(), mode: crate::agent_session::Mode::Ask }).unwrap();
    events.send(Event::TurnFinished).unwrap();
    s.pump();
    let kept = used_by(Some(&file), "conv-1");
    assert!((kept.spend - 0.6).abs() < 1e-9 && kept.rounds >= 1, "{kept:?}");
    // The same conversation taken up again in a new session starts from there.
    let (mut again, events2, rx2) = session();
    again.budget.spend = Some(1.0);
    again.carry(used_by(Some(&file), "conv-1"));
    assert!((again.used().spend - 0.6).abs() < 1e-9);
    again.say("more");
    rx2.try_iter().for_each(drop);
    events2.send(Event::Usage { tokens: Default::default(), cost: Some(0.45) }).unwrap();
    step(&events2, 1);
    again.pump();
    assert_eq!(again.limit_hit, Some(Which::Spend), "0.6 before and 0.45 now is over $1");
    assert!(notices(&again).iter().any(|n| n.contains("$1.00")));
    let _ = std::fs::remove_file(file);
}

#[test]
fn a_session_without_limits_is_never_stopped() {
    let (mut s, events, rx) = session();
    s.say("go");
    rx.try_iter().for_each(drop);
    for n in 0..50 {
        step(&events, n);
    }
    events.send(Event::Usage { tokens: Default::default(), cost: Some(99.0) }).unwrap();
    s.pump();
    s.tick(Instant::now());
    assert!(s.limit_hit.is_none() && s.over().is_none() && rx.try_iter().next().is_none());
}
