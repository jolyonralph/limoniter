use super::*;
use crate::agent_session::{Command, Event, Handle, Item, Session, Tool};
use std::path::Path;
use std::time::Duration;

fn session(key: &str) -> Session {
    let (commands, _rx) = channel();
    let (_tx, events) = channel();
    let mut s = Session::new(Tool::Codex, Path::new("/p"), Handle { commands, events });
    s.key = key.into();
    s
}

#[test]
fn a_question_with_choices_becomes_a_form() {
    let ask = ask_from(&json!({"question": "Which way?", "choices": ["Left", "Right"]})).unwrap();
    assert_eq!(ask.questions.len(), 1);
    let q = &ask.questions[0];
    assert_eq!((q.question.as_str(), q.options.len(), q.typed, q.multi), ("Which way?", 2, true, false));
    assert_eq!(q.options[1].label, "Right");
    let strict = ask_from(&json!({"question": "Which?", "choices": ["A"], "allow_typed": false})).unwrap();
    assert!(!strict.questions[0].typed);
    let free = ask_from(&json!({"question": "Name it"})).unwrap();
    assert!(free.questions[0].options.is_empty() && free.questions[0].typed, "a question with no choices is a place to type");
}

#[test]
fn a_question_that_cannot_be_answered_is_refused() {
    assert!(ask_from(&json!({})).is_err());
    assert!(ask_from(&json!({"question": "  "})).is_err());
    assert!(ask_from(&json!({"question": "q", "choices": ["1", "2", "3", "4", "5"]})).unwrap_err().contains("at most 4"));
    assert!(ask_from(&json!({"question": "q", "allow_typed": false})).is_err(), "no choices and no typing leaves nothing to answer");
    assert!(ask_from(&json!({"question": "q", "choices": "x"})).is_err());
    assert!(post(None, &json!({"question": "q"})).is_err(), "a client Limoniter didn't start has no panel");
    assert!(post(Some(""), &json!({"question": "q"})).is_err());
}

#[test]
fn the_tool_is_listed_with_its_choices_limited_to_four() {
    let listed = tool();
    assert_eq!(listed["name"], "ask_the_person");
    assert_eq!(listed["inputSchema"]["properties"]["choices"]["maxItems"], 4);
    assert!(is_tool("ask_the_person") && !is_tool("AskUserQuestion"));
    assert!(crate::agent_team::tools().as_array().unwrap().iter().any(|t| t["name"] == "ask_the_person"), "offered to every session");
}

#[test]
fn the_answer_goes_back_to_the_agent_that_asked_and_only_that_one() {
    let wait = post(Some("Codex 7"), &json!({"question": "Ship it?", "choices": ["Yes", "No"]})).unwrap();
    let mut other = session("Codex 8");
    other.pump();
    assert!(other.items.iter().all(|i| !matches!(i, Item::Ask { .. })), "another session doesn't see it");
    let mut mine = session("Codex 7");
    mine.pump();
    let id = mine.items.iter().find_map(|i| if let Item::Ask { ask, state } = i { assert_eq!(*state, crate::agent_flow::AskState::Waiting); Some(ask.id.clone()) } else { None }).expect("the form is in the transcript");
    assert!(wait.try_recv().is_err(), "it waits for the person");
    mine.answer_ask(&id, Some(vec![Reply { picked: vec![1], ..Reply::default() }]));
    let got = wait.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(got, ["The person answered: No"]);
    assert!(matches!(mine.items.iter().find(|i| matches!(i, Item::Ask { .. })), Some(Item::Ask { state: crate::agent_flow::AskState::Answered(_), .. })));
}

#[test]
fn a_typed_answer_and_a_closed_form_both_reach_the_agent() {
    let wait = post(Some("Codex 9"), &json!({"question": "Name?"})).unwrap();
    let mut s = session("Codex 9");
    s.pump();
    let id = s.items.iter().find_map(|i| if let Item::Ask { ask, .. } = i { Some(ask.id.clone()) } else { None }).unwrap();
    s.answer_ask(&id, Some(vec![Reply { other_on: true, other: "Bob".into(), ..Reply::default() }]));
    assert_eq!(wait.recv_timeout(Duration::from_secs(2)).unwrap(), ["The person answered: Bob"]);
    let wait = post(Some("Codex 9"), &json!({"question": "Again?", "choices": ["a"]})).unwrap();
    s.pump();
    let id = s.items.iter().rev().find_map(|i| if let Item::Ask { ask, .. } = i { Some(ask.id.clone()) } else { None }).unwrap();
    s.answer_ask(&id, None);
    assert!(wait.recv_timeout(Duration::from_secs(2)).unwrap()[0].contains("closed the question"));
    // A session that ends with a question waiting answers it as closed.
    let wait = post(Some("Codex 9"), &json!({"question": "Last?", "choices": ["a"]})).unwrap();
    s.pump();
    s.apply(&Event::Finished("gone".into()));
    assert!(wait.recv_timeout(Duration::from_secs(2)).unwrap()[0].contains("closed the question"));
}

#[test]
fn the_form_for_claude_keeps_working_as_it_did() {
    // Claude's own AskUserQuestion isn't touched: its questions can still be typed in.
    let ask = crate::agent_flow::from_claude("q", &json!({"questions": [{"question": "Which?", "header": "H", "multiSelect": false, "options": [{"label": "a", "description": ""}]}]})).unwrap();
    assert!(ask.questions[0].typed);
    let _ = Command::Interrupt;
}
