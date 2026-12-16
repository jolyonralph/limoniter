//! Questions with choices, edited plans and the marks for rewinding: the replies made into what each tool is
//! told, the lines each driver sends and reads, and whole sessions against the stand-in for Claude Code.

use super::*;
use serde_json::{Value, json};
use crate::agent_claude::agent_claude_tests::{fake_options, wait_for};
use crate::agent_session::{Command, Decided, Event, Handle, Item, Session, Tool};
use std::path::Path;
use std::sync::mpsc::channel;

fn claude_input_with_questions() -> Value {
    json!({"questions": [
        {"question": "Which library?", "header": "Library", "multiSelect": false, "options": [{"label": "serde", "description": "Fast"}, {"label": "miniserde", "description": "Small"}]},
        {"question": "Which extras?", "header": "Extras", "multiSelect": true, "options": [{"label": "logging", "description": "Log it"}, {"label": "tests", "description": "Test it"}]},
    ]})
}

fn ask() -> Ask {
    from_claude("q1", &claude_input_with_questions()).unwrap()
}

#[test]
fn claudes_questions_are_read_with_headers_options_and_multiple_choice() {
    let ask = ask();
    assert_eq!(ask.questions.len(), 2);
    assert_eq!(ask.questions[0].header, "Library");
    assert_eq!(ask.questions[0].options[1], Choice { label: "miniserde".into(), description: "Small".into() });
    assert!(!ask.questions[0].multi && ask.questions[1].multi);
    assert!(from_claude("q", &json!({"questions": []})).is_none());
    assert!(from_claude("q", &json!({})).is_none());
}

#[test]
fn replies_become_the_answer_line_single_multiple_and_other() {
    let ask = ask();
    let (single, multi) = (&ask.questions[0], &ask.questions[1]);
    assert_eq!(answer_text(single, &Reply { picked: vec![1], ..Reply::default() }), "miniserde");
    assert_eq!(answer_text(multi, &Reply { picked: vec![0, 1], ..Reply::default() }), "logging, tests");
    // Other for a single choice replaces what was picked; for a multiple choice it's added.
    assert_eq!(answer_text(single, &Reply { picked: vec![0], other_on: true, other: " my own ".into() }), "my own");
    assert_eq!(answer_text(multi, &Reply { picked: vec![0], other_on: true, other: "docs".into() }), "logging, docs");
    // Other ticked with nothing typed says nothing, so the form isn't complete.
    assert_eq!(answer_text(single, &Reply { picked: vec![], other_on: true, other: "  ".into() }), "");
    assert!(!complete(&ask, &[Reply { picked: vec![0], ..Reply::default() }, Reply::default()]));
    assert!(complete(&ask, &[Reply { picked: vec![0], ..Reply::default() }, Reply { picked: vec![1], ..Reply::default() }]));
}

#[test]
fn claude_is_given_the_answers_in_its_own_input_and_codex_a_list_for_each_id() {
    let ask = ask();
    let replies = vec![Reply { picked: vec![0], ..Reply::default() }, Reply { picked: vec![0, 1], other_on: true, other: "docs".into() }];
    let input = claude_input(&claude_input_with_questions(), &ask, &replies);
    assert_eq!(input["answers"], json!({"Which library?": "serde", "Which extras?": "logging, tests, docs"}));
    assert_eq!(input["questions"], claude_input_with_questions()["questions"], "the questions are as they were");
    let codex = from_codex("c1", &json!({"questions": [{"id": "lib", "header": "Library", "question": "Which?", "options": [{"label": "a", "description": ""}, {"label": "b", "description": ""}]}, {"id": "name", "header": "Name", "question": "Name?", "isSecret": true, "options": null}]})).unwrap();
    assert!(codex.questions[1].options.is_empty() && codex.questions[1].secret);
    let replies = vec![Reply { picked: vec![1], ..Reply::default() }, Reply { other: "Ann".into(), ..Reply::default() }];
    assert_eq!(codex_answers(&codex, &replies), json!({"answers": {"lib": {"answers": ["b"]}, "name": {"answers": ["Ann"]}}}));
    assert_eq!(summary(&codex, &replies), vec![("Library".to_string(), "b".to_string()), ("Name".to_string(), "\u{2022}\u{2022}\u{2022}\u{2022}".to_string())], "a secret isn't shown");
}

#[test]
fn an_edited_plan_replaces_the_plan_and_keeps_the_rest_of_the_input() {
    let input = claude_plan_input(&json!({"plan": "old", "allowedPrompts": []}), "new");
    assert_eq!(input, json!({"plan": "new", "allowedPrompts": []}));
}

// ---------- The lines of each driver ----------

fn claude() -> crate::agent_claude::State {
    crate::agent_claude::State::new(Path::new("/p"))
}

fn request(id: &str, tool: &str, input: Value) -> String {
    json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool", "tool_name": tool, "input": input, "tool_use_id": "tu"}}).to_string()
}

fn response_of(line: &str) -> Value {
    serde_json::from_str::<Value>(line).unwrap()["response"]["response"].clone()
}

#[test]
fn claude_shows_a_question_and_is_answered_with_the_replies() {
    let mut s = claude();
    let (got, replies) = s.line(&request("q1", "AskUserQuestion", claude_input_with_questions()));
    assert!(replies.is_empty(), "it waits for the person");
    let Event::Ask(asked) = &got[0] else { panic!("{got:?}") };
    assert_eq!(asked.id, "q1");
    let replies = vec![Reply { picked: vec![1], ..Reply::default() }, Reply { picked: vec![0], other_on: true, other: "docs".into() }];
    let lines = s.command(Command::AnswerAsk { id: "q1".into(), ask: asked.clone(), replies: Some(replies) });
    let body = response_of(&lines[0]);
    assert_eq!(body["behavior"], "allow");
    assert_eq!(body["updatedInput"]["answers"], json!({"Which library?": "miniserde", "Which extras?": "logging, docs"}));
}

#[test]
fn closing_the_form_tells_claude_the_questions_were_not_answered() {
    let mut s = claude();
    let (got, _) = s.line(&request("q1", "AskUserQuestion", claude_input_with_questions()));
    let Event::Ask(asked) = &got[0] else { panic!() };
    let lines = s.command(Command::AnswerAsk { id: "q1".into(), ask: asked.clone(), replies: None });
    assert_eq!(response_of(&lines[0])["behavior"], "deny");
}

#[test]
fn a_cancelled_request_takes_its_form_away() {
    let mut s = claude();
    s.line(&request("q1", "AskUserQuestion", claude_input_with_questions()));
    let (got, _) = s.line(&json!({"type": "control_cancel_request", "request_id": "q1"}).to_string());
    assert_eq!(got, vec![Event::AskGone { id: "q1".into() }]);
}

#[test]
fn an_edited_plan_is_sent_as_the_plan_in_the_tools_input() {
    let mut s = claude();
    let (got, _) = s.line(&request("p1", "ExitPlanMode", json!({"plan": "1. Read\n2. Write"})));
    let Event::Permission(p) = &got[0] else { panic!() };
    assert_eq!(p.detail, "1. Read\n2. Write");
    let lines = s.command(Command::StartPlan { id: "p1".into(), plan: "1. Read\n2. Think\n3. Write".into() });
    let body = response_of(&lines[0]);
    assert_eq!(body["behavior"], "allow");
    assert_eq!(body["updatedInput"]["plan"], "1. Read\n2. Think\n3. Write");
}

#[test]
fn a_prompt_is_given_an_id_and_the_conversation_before_it_is_remembered() {
    let mut s = claude();
    s.line(&json!({"type": "assistant", "uuid": "entry-1", "parent_tool_use_id": null, "message": {"id": "m1", "content": []}}).to_string());
    // A subagent's entry isn't where the conversation can be taken back to.
    s.line(&json!({"type": "assistant", "uuid": "side-1", "parent_tool_use_id": "tu", "message": {"id": "m2", "content": []}}).to_string());
    let lines = s.command(Command::Prompt("hello".into()));
    let sent: Value = serde_json::from_str(&lines[0]).unwrap();
    let uuid = sent["uuid"].as_str().unwrap().to_string();
    assert_eq!(uuid.len(), 36);
    assert_eq!(s.take_outbox(), vec![Event::TurnMark { prompt: uuid.clone(), kept: Some("entry-1".into()) }]);
    // The next turn comes after this one's prompt, if nothing was said in between.
    s.command(Command::Prompt("again".into()));
    assert!(matches!(&s.take_outbox()[0], Event::TurnMark { kept: Some(k), .. } if *k == uuid));
    let args = crate::agent_claude::rewind_arguments("entry-1", &uuid);
    assert_eq!(args, vec!["--resume-session-at", "entry-1", "--resume-drops-turn", uuid.as_str(), "--fork-session"]);
}

fn codex() -> crate::agent_codex::State {
    let options = crate::agent_codex::Options { program: "codex".into(), prefix: Vec::new(), folder: "/p".into(), mode: crate::agent_session::Mode::Ask, model: None, effort: None, resume: None, mcp: None, wsl: None, env: Vec::new(), mcp_off: Vec::new(), runas: None, wake: std::sync::Arc::new(|| {}) };
    let mut s = crate::agent_codex::State::new(&options);
    s.initialize();
    s.line(r#"{"id":1,"result":{"userAgent":"x","codexHome":"/h","platformFamily":"unix","platformOs":"linux"}}"#);
    s.line(r#"{"id":3,"result":{"thread":{"id":"thread-1"},"model":"m","approvalPolicy":"untrusted","sandbox":{"type":"workspaceWrite"}}}"#);
    s
}

#[test]
fn codexs_questions_are_a_form_and_its_answers_a_list_for_each_id() {
    let mut s = codex();
    let (got, replies) = s.line(r#"{"method":"item/tool/requestUserInput","id":4,"params":{"threadId":"thread-1","turnId":"t","itemId":"i","isBlocking":true,"questions":[{"id":"lib","header":"Library","question":"Which?","options":[{"label":"a","description":"A"},{"label":"b","description":"B"}]}]}}"#);
    assert!(replies.is_empty());
    let Event::Ask(asked) = &got[0] else { panic!("{got:?}") };
    let (_, lines) = s.command(Command::AnswerAsk { id: asked.id.clone(), ask: asked.clone(), replies: Some(vec![Reply { picked: vec![1], ..Reply::default() }]) });
    assert_eq!(serde_json::from_str::<Value>(&lines[0]).unwrap(), json!({"id": 4, "result": {"answers": {"lib": {"answers": ["b"]}}}}));
}

#[test]
fn codex_is_asked_to_take_the_conversation_back_to_before_a_turn() {
    let mut s = codex();
    let (got, _) = s.line(r#"{"method":"turn/started","params":{"threadId":"thread-1","turn":{"id":"turn-5","items":[],"status":"inProgress"}}}"#);
    assert_eq!(got, vec![Event::TurnMark { prompt: "turn-5".into(), kept: None }]);
    let (_, lines) = s.command(Command::Rewind { prompt: "turn-5".into() });
    assert_eq!(serde_json::from_str::<Value>(&lines[0]).unwrap()["method"], "thread/revert");
    assert_eq!(serde_json::from_str::<Value>(&lines[0]).unwrap()["params"], json!({"threadId": "thread-1", "beforeTurnId": "turn-5"}));
    // If it can't, the person is told.
    let id = serde_json::from_str::<Value>(&lines[0]).unwrap()["id"].as_i64().unwrap();
    let (got, _) = s.line(&json!({"id": id, "error": {"code": -1, "message": "not paginated"}}).to_string());
    assert!(matches!(&got[0], Event::Error(why) if why.contains("not paginated")));
}

// ---------- The session ----------

fn session() -> (Session, std::sync::mpsc::Sender<Event>, std::sync::mpsc::Receiver<Command>) {
    let (commands, command_rx) = channel();
    let (event_tx, events) = channel();
    (Session::new(Tool::Claude, Path::new("/p"), Handle { commands, events }), event_tx, command_rx)
}

#[test]
fn answering_a_form_marks_it_answered_and_tells_the_driver() {
    let (mut s, _, rx) = session();
    s.apply(&Event::Ask(ask()));
    s.apply(&Event::Ask(ask()));
    assert_eq!(s.items.len(), 1, "the same form isn't shown twice");
    s.answer_ask("q1", Some(vec![Reply { picked: vec![0], ..Reply::default() }, Reply { picked: vec![1], ..Reply::default() }]));
    assert!(matches!(&s.items[0], Item::Ask { state: AskState::Answered(lines), .. } if lines == &vec![("Library".to_string(), "serde".to_string()), ("Extras".to_string(), "tests".to_string())]));
    assert!(matches!(rx.try_recv().unwrap(), Command::AnswerAsk { id, replies: Some(_), .. } if id == "q1"));
    // Answering again does nothing.
    s.answer_ask("q1", None);
    assert!(rx.try_recv().is_err());
}

#[test]
fn a_session_that_ends_leaves_its_waiting_forms_unanswered() {
    let (mut s, _, _rx) = session();
    s.apply(&Event::Ask(ask()));
    s.apply(&Event::Finished("gone".into()));
    assert!(matches!(&s.items[0], Item::Ask { state: AskState::Cancelled, .. }));
}

#[test]
fn starting_on_an_edited_plan_marks_the_card_and_sends_the_plan() {
    let (mut s, _, rx) = session();
    s.apply(&Event::Permission(crate::agent_session::Permission { id: "p1".into(), tool: "ExitPlanMode".into(), title: "Start on this plan".into(), detail: "plan".into(), kind: crate::agent_session::PermissionKind::Other, can_remember: false }));
    s.start_plan("p1", "better plan");
    assert!(matches!(&s.items[0], Item::Permission { decided: Decided::Allowed { .. }, .. }));
    assert_eq!(rx.try_recv().unwrap(), Command::StartPlan { id: "p1".into(), plan: "better plan".into() });
}

#[test]
fn rewinding_the_transcript_gives_back_the_message_and_forgets_what_came_after() {
    let (mut s, _, rx) = session();
    s.say("first");
    s.apply(&Event::TurnMark { prompt: "u1".into(), kept: None });
    s.apply(&Event::Notice("said".into()));
    s.apply(&Event::TurnFinished);
    s.say("second");
    s.apply(&Event::TurnMark { prompt: "u2".into(), kept: Some("e1".into()) });
    assert_eq!(s.marks.len(), 2);
    assert_eq!(s.mark_at(2).unwrap().kept.as_deref(), Some("e1"));
    assert_eq!(s.forget_from(2).as_deref(), Some("second"));
    assert_eq!(s.items.len(), 2);
    assert_eq!(s.marks.len(), 1);
    assert!(!s.busy);
    assert!(s.forget_from(1).is_none(), "only the person's own messages can be rewound to");
    drop(rx);
}

#[test]
fn a_question_and_a_plan_go_through_a_whole_session() {
    let dir = std::env::temp_dir().join(format!("limoniter-agent-flow-{}-ask", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let Some(options) = fake_options(&dir, &[]) else { return };
    let folder = options.folder.clone();
    let mut s = Session::new(Tool::Claude, &folder, crate::agent_claude::start(options).unwrap());
    s.say("question please");
    wait_for(&mut s, "the form", |s| s.items.iter().any(|i| matches!(i, Item::Ask { .. })));
    let id = s.items.iter().find_map(|i| if let Item::Ask { ask, .. } = i { Some(ask.id.clone()) } else { None }).unwrap();
    s.answer_ask(&id, Some(vec![Reply { picked: vec![0], ..Reply::default() }, Reply { picked: vec![0, 1], ..Reply::default() }]));
    wait_for(&mut s, "the end of the turn", |s| !s.busy);
    let said: Vec<String> = s.items.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None }).collect();
    assert_eq!(said, vec![r#"Answers: {"Which extras?": "logging, tests", "Which library?": "serde"}"#.to_string()]);
    // A plan, edited before it's started.
    s.say("plan please");
    wait_for(&mut s, "the plan", |s| !s.waiting().is_empty());
    let id = s.waiting()[0].id.clone();
    s.start_plan(&id, "1. Read\n2. Think\n3. Write");
    wait_for(&mut s, "the end of the second turn", |s| !s.busy);
    let said: Vec<String> = s.items.iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text.clone()) } else { None }).collect();
    assert_eq!(said[1], "Plan: 1. Read\n2. Think\n3. Write");
    // The prompts were given ids, and the entries before each turn were remembered.
    assert!(s.marks.iter().all(|m| m.prompt.is_some()), "{:?}", s.marks);
    assert_eq!(s.marks[0].kept, None);
    assert!(s.marks[1].kept.as_deref().is_some_and(|k| k.starts_with("entry-")), "{:?}", s.marks);
}

#[test]
fn a_turn_is_checkpointed_before_the_agent_is_told_and_can_be_rewound() {
    let dir = std::env::temp_dir().join(format!("limoniter-agent-flow-{}-cp", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("a.txt"), "one\ntwo\n").unwrap();
    let Some(mut options) = fake_options(&project, &[]) else { return };
    // The stand-in's own log is kept out of the project, so the checkpoint sees only what the agent changed (on
    // Windows its writes came after the snapshot, and Rewind listed it).
    options.prefix[2] = dir.join("log.txt").display().to_string();
    if crate::git::program().is_none() {
        return;
    }
    let mut s = Session::new(Tool::Claude, &project, crate::agent_claude::start(options).unwrap());
    let checkpoints = std::sync::Arc::new(crate::agent_checkpoint::Checkpoints::in_folder(&dir.join("shadow"), &project));
    s.checkpoints = Some(checkpoints.clone());
    s.say(&format!("edit {}", project.join("a.txt").display()));
    wait_for(&mut s, "the edit to be asked", |s| !s.waiting().is_empty());
    let Snap::Made(commit) = s.mark_at(0).unwrap().files.clone() else { panic!("{:?}", s.marks) };
    let id = s.waiting()[0].id.clone();
    s.answer(&id, crate::agent_session::Answer::Allow { text: None, for_session: false });
    wait_for(&mut s, "the end of the turn", |s| !s.busy);
    assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "one\nthree\n");
    let plan = checkpoints.restore(&commit).unwrap();
    assert_eq!(plan.change, vec!["a.txt".to_string()]);
    assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "one\ntwo\n");
}
