//! `ask_the_person`: a tool on Limoniter's own MCP server through which any agent can put a question to the person,
//! with up to four choices and perhaps a place to type, and wait for the answer. It shows in the session's panel as
//! the same form Claude Code's own questions are, so it works for Codex too, which has no form of its own.
//!
//! The server's thread takes the question and waits; the session it came from (named by the request) finds it on
//! its next look, shows the form, and gives the person's answer back to the thread. Claude Code's own
//! `AskUserQuestion` is left as it was.

use crate::agent_flow::{Ask, Choice, Question, Reply};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

/// The most choices a question has.
pub const MOST_CHOICES: usize = 4;

/// A question waiting for its session to show it.
pub struct Request {
    pub who: String,
    pub ask: Ask,
    /// What the tool answers the agent with, once the person has answered.
    pub reply: Sender<Vec<String>>,
}

static WAITING: Mutex<Vec<Request>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// The tool, as `tools/list` gives it.
pub fn tool() -> Value {
    json!({
        "name": "ask_the_person",
        "description": "Ask the person you work for a question and wait for the answer, shown to them as a form in Limoniter's panel. Give up to four choices, and say whether they may type an answer of their own. Use it when you need a decision only they can make; don't use it for what you can find out yourself. It can take a long time to be answered.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "question": { "type": "string", "description": "The question, in a sentence or two" },
                "choices": { "type": "array", "maxItems": MOST_CHOICES, "items": { "type": "string" }, "description": "Up to four short choices, each worded as the answer" },
                "allow_typed": { "type": "boolean", "description": "Whether the person may type their own answer as well (true if not said; it must be true when there are no choices)" }
            },
            "required": ["question"],
            "additionalProperties": false
        },
        "annotations": { "readOnlyHint": true, "destructiveHint": false, "openWorldHint": false }
    })
}

/// Whether a tool name is this one.
pub fn is_tool(name: &str) -> bool {
    name == "ask_the_person"
}

/// The form for a call's arguments, or what is wrong with them.
pub fn ask_from(args: &Value) -> Result<Ask, String> {
    let question = args.get("question").and_then(Value::as_str).map(str::trim).filter(|q| !q.is_empty()).ok_or("Give the question.")?;
    let choices: Vec<String> = match args.get("choices") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => list.iter().filter_map(|c| c.as_str().map(|c| c.trim().to_string())).filter(|c| !c.is_empty()).collect(),
        Some(_) => return Err("choices is a list of short texts.".into()),
    };
    if choices.len() > MOST_CHOICES {
        return Err(format!("Give at most {MOST_CHOICES} choices."));
    }
    let typed = args.get("allow_typed").and_then(Value::as_bool).unwrap_or(true);
    if choices.is_empty() && !typed {
        return Err("With no choices the person has to be allowed to type an answer.".into());
    }
    let id = format!("ask-tool-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    Ok(Ask { id, questions: vec![Question { id: question.to_string(), header: String::new(), question: question.to_string(), options: choices.into_iter().map(|label| Choice { label, description: String::new() }).collect(), multi: false, secret: false, typed }] })
}

/// Puts a question to the session `who`; the answer comes on the channel.
pub fn post(who: Option<&str>, args: &Value) -> Result<Receiver<Vec<String>>, String> {
    let who = who.filter(|w| !w.is_empty()).ok_or("This session isn't one Limoniter started, so there's no panel to show the question in. Ask in your reply instead.")?;
    let ask = ask_from(args)?;
    let (reply, wait) = channel();
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).push(Request { who: who.to_string(), ask, reply });
    Ok(wait)
}

/// The questions waiting for the session `who`, taken.
pub fn take_for(who: &str) -> Vec<Request> {
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut mine = Vec::new();
    let mut index = 0;
    while index < waiting.len() {
        if waiting[index].who == who { mine.push(waiting.remove(index)) } else { index += 1 }
    }
    mine
}

/// What the agent reads when the person answered.
pub fn answer_text(ask: &Ask, replies: &[Reply]) -> String {
    ask.questions
        .iter()
        .zip(replies)
        .map(|(q, r)| format!("The person answered: {}", crate::agent_flow::answer_text(q, r)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the agent reads when the form was closed or the session ended.
pub fn cancelled_text() -> String {
    "The person closed the question without answering. Carry on with what you can do without it, or ask again in your reply.".to_string()
}

#[cfg(test)]
#[path = "agent_ask_tool_tests.rs"]
mod tests;
