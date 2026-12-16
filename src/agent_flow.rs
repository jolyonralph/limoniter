//! Questions with choices, edited plans and rewinding, for an agent session: what an agent asks of the person
//! besides "may I?", and taking a turn back.
//!
//! This is the part with no window in it: the form's questions and the person's replies, how the replies are said
//! to each tool (Claude Code takes them as `answers` in the tool's input; Codex as a list for each question's id),
//! and the marks that say where each of the person's messages began, so that the project's files (and the tool's
//! own conversation) can be put back to that point. Drawing the cards is in [`draw_ask`] and [`draw_plan`].

use crate::theme;
use eframe::egui::{self, RichText, Ui};
use serde_json::{Value, json};
use std::collections::HashMap;

// ---------- Questions ----------

/// One choice in a question.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub label: String,
    pub description: String,
}

/// One question: what's asked, a short heading for it, and what can be picked.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// Codex names its questions; Claude Code goes by the question's words, which is also its id here.
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<Choice>,
    /// More than one may be picked.
    pub multi: bool,
    /// Whatever is typed is a secret (Codex says so): it's hidden as it's typed, and not shown afterwards.
    pub secret: bool,
    /// The person may type an answer of their own (Other). False only for a question an agent asked through
    /// Limoniter's `ask_the_person` tool, saying it wants one of its choices.
    pub typed: bool,
}

/// What the agent asked, all at once.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub id: String,
    pub questions: Vec<Question>,
}

/// What the person has chosen for one question so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    /// Indexes into the question's options.
    pub picked: Vec<usize>,
    /// "Other" is the answer (or one of them, when more than one may be picked).
    pub other_on: bool,
    pub other: String,
}

/// How a form was left.
#[derive(Clone, Debug, PartialEq)]
pub enum AskState {
    Waiting,
    /// The answers, as lines to show: the heading and what was said.
    Answered(Vec<(String, String)>),
    Cancelled,
}

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The questions in Claude Code's `AskUserQuestion` input.
pub fn from_claude(id: &str, input: &Value) -> Option<Ask> {
    let questions: Vec<Question> = input
        .get("questions")?
        .as_array()?
        .iter()
        .filter(|q| !text_of(q, "question").is_empty())
        .map(|q| Question {
            id: text_of(q, "question").to_string(),
            header: text_of(q, "header").to_string(),
            question: text_of(q, "question").to_string(),
            options: q.get("options").and_then(Value::as_array).map(|o| o.iter().map(|o| Choice { label: text_of(o, "label").to_string(), description: text_of(o, "description").to_string() }).collect()).unwrap_or_default(),
            multi: q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
            secret: false,
            typed: true,
        })
        .collect();
    (!questions.is_empty()).then(|| Ask { id: id.to_string(), questions })
}

/// The questions in Codex's `item/tool/requestUserInput`. A question with no options is a text box.
pub fn from_codex(id: &str, params: &Value) -> Option<Ask> {
    let questions: Vec<Question> = params
        .get("questions")?
        .as_array()?
        .iter()
        .map(|q| Question {
            id: text_of(q, "id").to_string(),
            header: text_of(q, "header").to_string(),
            question: text_of(q, "question").to_string(),
            options: q.get("options").and_then(Value::as_array).map(|o| o.iter().map(|o| Choice { label: text_of(o, "label").to_string(), description: text_of(o, "description").to_string() }).collect()).unwrap_or_default(),
            multi: false,
            secret: q.get("isSecret").and_then(Value::as_bool).unwrap_or(false),
            typed: true,
        })
        .collect();
    (!questions.is_empty()).then(|| Ask { id: id.to_string(), questions })
}

/// What a question's reply says, in words: the labels picked, then what was typed for Other. For a question
/// that takes one answer, typing in Other instead of picking is the answer.
pub fn answer_parts(question: &Question, reply: &Reply) -> Vec<String> {
    let typed = reply.other.trim();
    let other = reply.other_on || question.options.is_empty();
    if !question.multi && other && !typed.is_empty() {
        return vec![typed.to_string()];
    }
    // (A single answer that was typed has been dealt with above, so what's picked is all there is.)
    let mut parts: Vec<String> = reply.picked.iter().filter_map(|&n| question.options.get(n)).map(|o| o.label.clone()).collect();
    if other && !typed.is_empty() {
        parts.push(typed.to_string());
    }
    parts
}

/// The same as one line: more than one answer is separated by commas, as Claude Code's own form does.
pub fn answer_text(question: &Question, reply: &Reply) -> String {
    answer_parts(question, reply).join(", ")
}

/// Whether every question has an answer, so that Submit can be pressed.
pub fn complete(ask: &Ask, replies: &[Reply]) -> bool {
    ask.questions.iter().enumerate().all(|(n, q)| replies.get(n).is_some_and(|r| !answer_parts(q, r).is_empty()))
}

/// What to show once it's answered: each heading and the answer (not for a secret).
pub fn summary(ask: &Ask, replies: &[Reply]) -> Vec<(String, String)> {
    ask.questions
        .iter()
        .zip(replies)
        .map(|(q, r)| {
            let head = if q.header.is_empty() { q.question.clone() } else { q.header.clone() };
            (head, if q.secret { "\u{2022}\u{2022}\u{2022}\u{2022}".to_string() } else { answer_text(q, r) })
        })
        .collect()
}

/// What Claude Code's `AskUserQuestion` is allowed with: its own input, and `answers` from question to answer.
pub fn claude_input(input: &Value, ask: &Ask, replies: &[Reply]) -> Value {
    let mut answers = serde_json::Map::new();
    for (q, r) in ask.questions.iter().zip(replies) {
        answers.insert(q.question.clone(), Value::String(answer_text(q, r)));
    }
    let mut input = input.clone();
    if let Some(object) = input.as_object_mut() {
        object.insert("answers".into(), Value::Object(answers));
    }
    input
}

/// What Codex is answered with: for each question's id, the list of answers.
pub fn codex_answers(ask: &Ask, replies: &[Reply]) -> Value {
    let mut answers = serde_json::Map::new();
    for (q, r) in ask.questions.iter().zip(replies) {
        answers.insert(q.id.clone(), json!({"answers": answer_parts(q, r)}));
    }
    json!({"answers": answers})
}

/// The window's memory of forms and plans being worked on, for one session.
#[derive(Default)]
pub struct Drafts {
    pub asks: HashMap<String, Vec<Reply>>,
    /// Plans being edited, by the request's id.
    pub plans: HashMap<String, String>,
    /// The plans that are open in a tab of their own.
    pub plan_tabs: Vec<String>,
}

/// What the form asks the panel to do.
pub enum AskAct {
    Submit(Vec<Reply>),
    Cancel,
}

/// The form for a question with choices: each question with its heading, its choices as radio buttons (boxes when
/// more than one may be picked) with what each means, and Other with a place to type.
pub fn draw_ask(ui: &mut Ui, ask: &Ask, state: &AskState, drafts: &mut Drafts) -> Option<AskAct> {
    let mut act = None;
    crate::agent_panel::question_frame(ui, &ask.id, matches!(state, AskState::Waiting), |ui| {
        ui.set_width(ui.available_width());
        match state {
            AskState::Answered(lines) => {
                ui.label(RichText::new(crate::i18n::tr("Answered")).strong().color(theme::strong_text()).size(12.5));
                for (head, answer) in lines {
                    ui.label(RichText::new(format!("{head}: {answer}")).color(theme::text_dim()).size(11.5));
                }
                return;
            }
            AskState::Cancelled => {
                ui.label(RichText::new(crate::i18n::tr("Questions not answered")).color(theme::text_faint()).size(11.5));
                return;
            }
            AskState::Waiting => {}
        }
        let replies = drafts.asks.entry(ask.id.clone()).or_insert_with(|| vec![Reply::default(); ask.questions.len()]);
        replies.resize(ask.questions.len(), Reply::default());
        for (n, q) in ask.questions.iter().enumerate() {
            let reply = &mut replies[n];
            if !q.header.is_empty() {
                ui.label(RichText::new(&q.header).strong().color(theme::strong_text()).size(11.5));
            }
            ui.label(RichText::new(&q.question).color(theme::text()).size(12.5));
            for (m, option) in q.options.iter().enumerate() {
                let on = reply.picked.contains(&m) && (q.multi || !reply.other_on);
                let mut now = on;
                let response = if q.multi { ui.checkbox(&mut now, &option.label) } else { ui.radio(on, &option.label) };
                if q.multi && response.changed() {
                    if now { reply.picked.push(m) } else { reply.picked.retain(|&p| p != m) }
                } else if !q.multi && response.clicked() {
                    reply.picked = vec![m];
                    reply.other_on = false;
                }
                if !option.description.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(22.0);
                        ui.label(RichText::new(&option.description).color(theme::text_dim()).size(11.0));
                    });
                }
            }
            if q.options.is_empty() {
                let edit = egui::TextEdit::singleline(&mut reply.other).password(q.secret).desired_width(ui.available_width() - 8.0);
                ui.add(edit);
            } else if q.typed {
                ui.horizontal(|ui| {
                    let mut now = reply.other_on;
                    let response = if q.multi { ui.checkbox(&mut now, crate::i18n::tr("Other")) } else { ui.radio(reply.other_on, crate::i18n::tr("Other")) };
                    if q.multi && response.changed() {
                        reply.other_on = now;
                    } else if !q.multi && response.clicked() {
                        reply.other_on = true;
                    }
                    let edit = egui::TextEdit::singleline(&mut reply.other).password(q.secret).desired_width(ui.available_width() - 8.0).hint_text(crate::i18n::tr("Your own answer"));
                    if ui.add(edit).changed() && !reply.other.is_empty() {
                        reply.other_on = true;
                    }
                });
            }
            ui.add_space(4.0);
        }
        let ready = complete(ask, replies);
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Submit"))).clicked() {
                act = Some(AskAct::Submit(replies.clone()));
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                act = Some(AskAct::Cancel);
            }
        });
    });
    act
}

// ---------- Plans ----------

/// What the plan card asks the panel to do.
pub enum PlanAct {
    /// Start with this plan (`None` when it's as the agent made it).
    Start(Option<String>),
    Refuse,
    /// Open it in a tab of its own to edit.
    InTab(String),
}

/// The buttons under a plan waiting to be agreed to, and the plan as editable text once Edit is pressed.
pub fn draw_plan(ui: &mut Ui, id: &str, plan: &str, drafts: &mut Drafts) -> Option<PlanAct> {
    let mut act = None;
    let in_tab = drafts.plan_tabs.iter().any(|p| p == id);
    if in_tab {
        ui.label(RichText::new(crate::i18n::tr("The plan is open in a tab for you to edit. Accept it there to bring it back here.")).color(theme::text_dim()).size(11.5));
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Refuse")).clicked() {
                act = Some(PlanAct::Refuse);
            }
        });
        return act;
    }
    match drafts.plans.get_mut(id) {
        Some(text) => {
            egui::ScrollArea::vertical().max_height(260.0).id_salt(("agent-plan-edit", id)).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(text).desired_width(f32::INFINITY).desired_rows(8).font(egui::TextStyle::Monospace));
            });
            let edited = text.clone();
            ui.horizontal_wrapped(|ui| {
                if ui.button(crate::i18n::tr("Start on this plan")).clicked() {
                    act = Some(PlanAct::Start(Some(edited.clone())));
                }
                if ui.button(crate::i18n::tr("Open in a tab")).clicked() {
                    act = Some(PlanAct::InTab(edited.clone()));
                }
                if ui.button(crate::i18n::tr("Stop editing")).clicked() {
                    drafts.plans.remove(id);
                }
                if ui.button(crate::i18n::tr("Refuse")).clicked() {
                    act = Some(PlanAct::Refuse);
                }
            });
        }
        None => {
            ui.horizontal_wrapped(|ui| {
                if ui.button(crate::i18n::tr("Start on this plan")).clicked() {
                    act = Some(PlanAct::Start(None));
                }
                if ui.button(crate::i18n::tr("Edit")).clicked() {
                    drafts.plans.insert(id.to_string(), plan.to_string());
                }
                if plan.len() > 1500 && ui.button(crate::i18n::tr("Open in a tab")).clicked() {
                    act = Some(PlanAct::InTab(plan.to_string()));
                }
                if ui.button(crate::i18n::tr("Refuse")).clicked() {
                    act = Some(PlanAct::Refuse);
                }
            });
        }
    }
    act
}

/// What Claude Code's `ExitPlanMode` is allowed with when the plan was edited: its own input with the new plan.
pub fn claude_plan_input(input: &Value, plan: &str) -> Value {
    let mut input = input.clone();
    if let Some(object) = input.as_object_mut() {
        object.insert("plan".into(), Value::String(plan.to_string()));
    }
    input
}

// ---------- Rewinding ----------

/// Where the project's files stood when a turn began.
#[derive(Clone, Debug, PartialEq)]
pub enum Snap {
    /// Being made.
    Pending,
    /// A commit in the checkpoint repository.
    Made(String),
    /// Not made, and why (in words for the person).
    Skipped(String),
}

/// What's known of one of the person's messages, for rewinding to it.
#[derive(Clone, Debug, PartialEq)]
pub struct TurnMark {
    /// The message's place in the transcript.
    pub item: usize,
    pub files: Snap,
    /// The tool's own name for the turn (Claude Code's id for the message, Codex's turn), once it has said.
    pub prompt: Option<String>,
    /// Claude Code's last entry of the conversation before this turn: what a resume keeps up to.
    pub kept: Option<String>,
}

impl TurnMark {
    pub fn new(item: usize, files: Snap) -> Self {
        TurnMark { item, files, prompt: None, kept: None }
    }
}

#[cfg(test)]
#[path = "agent_flow_tests.rs"]
mod tests;
