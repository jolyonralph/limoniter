//! The window's side of questions, plans and rewinding: a long plan opened in a tab to edit, the checkpoints of
//! the project's files kept for each session, and the box that asks before the files (and the conversation) are
//! taken back.

use super::*;
use crate::agent_checkpoint::{Checkpoints, Plan};
use crate::agent_flow::{Snap, TurnMark};
use crate::agent_logs::Past;
use super::agent_host::Choice;
use crate::agent_session::{Command, Event, Item, Session, Tool};
use crate::review::Decision;
use std::sync::mpsc::Receiver;

type Answer<T> = Receiver<Result<T, String>>;

#[derive(Default)]
pub(super) struct FlowState {
    plan_reviews: Vec<PlanReview>,
    /// Working out what a rewind would change.
    looking: Option<Rewind<Answer<Plan>>>,
    /// Waiting for the person to say yes.
    confirm: Option<Rewind<Plan>>,
    /// Putting the files back.
    working: Option<Rewind<Answer<Plan>>>,
    /// What a session that's being started again from earlier is given (see `agent_start`).
    pub(super) restart: Option<Restart>,
    cleaned: bool,
    /// What a screenshot's form is filled in with.
    pub(super) screenshot_drafts: Option<(String, Vec<crate::agent_flow::Reply>)>,
}

struct PlanReview {
    session: u64,
    request: String,
    tab: u64,
    decisions: Receiver<Decision>,
}

/// A rewind in its stages; `S` is what the stage has.
struct Rewind<S> {
    session: u64,
    item: usize,
    conversation: bool,
    commit: Option<String>,
    stage: S,
}

/// What a session started again from before a turn starts with.
pub(super) struct Restart {
    pub more: Vec<String>,
    pub items: Vec<Item>,
    pub draft: String,
    pub marks: Vec<TurnMark>,
}

/// How many files a list shows before it says "and so many more".
const SHOWN: usize = 12;

impl Limoniter {
    /// A new session keeps checkpoints of its project's files; old projects' checkpoints are cleaned up, once.
    pub(super) fn flow_attach(&mut self, session: &mut Session, folder: &Path) {
        session.checkpoints = Checkpoints::for_project(folder).map(Arc::new);
        if !self.agents.flow.cleaned
            && let Some(root) = crate::agent_checkpoint::root()
        {
            self.agents.flow.cleaned = true;
            std::thread::spawn(move || {
                crate::agent_checkpoint::clean_up(&root, crate::agent_checkpoint::KEEP);
            });
        }
    }

    /// Hands a session that's starting again from earlier what it keeps of the transcript.
    pub(super) fn flow_restarted(&mut self, session: &mut Session) {
        if let Some(restart) = self.agents.flow.restart.take() {
            session.items = restart.items;
            session.draft = restart.draft;
            session.marks = restart.marks;
        }
    }

    /// The arguments for starting Claude Code from earlier, if that's what's being done.
    pub(super) fn flow_more_arguments(&self) -> Vec<String> {
        self.agents.flow.restart.as_ref().map(|r| r.more.clone()).unwrap_or_default()
    }

    fn flow_tab(&mut self, number: u64) -> Option<&mut crate::agent_panel::Tab> {
        self.agents.tabs.iter_mut().find(|t| t.number == number)
    }

    /// A plan opened in a tab, to edit at length. Accepting it there brings it back to the card.
    pub(super) fn flow_plan_in_tab(&mut self, request: String, text: String) {
        let Some(number) = self.agents.tabs.get(self.agents.active).map(|t| t.number) else { return };
        let safe: String = request.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let path = std::env::temp_dir().join(format!("limoniter-plan-{safe}.md"));
        match self.open_review(&path, &text, crate::i18n::tr("Plan")) {
            Ok((tab, decisions)) => self.agents.flow.plan_reviews.push(PlanReview { session: number, request, tab, decisions }),
            Err(why) => {
                if let Some(tab) = self.flow_tab(number) {
                    tab.flow.plan_tabs.retain(|p| *p != request);
                    tab.session.apply(&Event::Notice(why));
                }
            }
        }
    }

    /// The person asked to rewind to the message at `item` of the session in front.
    pub(super) fn flow_rewind_ask(&mut self, item: usize, conversation: bool) {
        let Some(tab) = self.agents.tabs.get(self.agents.active) else { return };
        let session = tab.number;
        let (commit, checkpoints) = match tab.session.mark_at(item).map(|m| m.files.clone()) {
            Some(Snap::Made(commit)) => (Some(commit), tab.session.checkpoints.clone()),
            _ => (None, None),
        };
        match (commit, checkpoints) {
            (Some(commit), Some(checkpoints)) => {
                let (tx, stage) = std::sync::mpsc::channel();
                let asked = commit.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(checkpoints.plan(&asked));
                });
                self.agents.flow.looking = Some(Rewind { session, item, conversation, commit: Some(commit), stage });
            }
            _ => self.agents.flow.confirm = Some(Rewind { session, item, conversation, commit: None, stage: Plan::default() }),
        }
    }

    /// Each time round: plans coming back from their tabs, and a rewind moving on a stage.
    pub(super) fn flow_tick(&mut self, ctx: &Context) {
        let mut decided = Vec::new();
        self.agents.flow.plan_reviews.retain(|r| match r.decisions.try_recv() {
            Ok(decision) => {
                decided.push((r.session, r.request.clone(), decision));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                decided.push((r.session, r.request.clone(), Decision::Closed));
                false
            }
        });
        for (session, request, decision) in decided {
            let index = self.agents.tabs.iter().position(|t| t.number == session);
            let Some(index) = index else { continue };
            let tab = &mut self.agents.tabs[index];
            tab.flow.plan_tabs.retain(|p| *p != request);
            if let Decision::Accepted(text) = decision {
                tab.flow.plans.insert(request, text);
                self.agents.active = index;
                self.panels.agents = true;
            }
        }
        // A plan refused or started in the panel, while it was open in a tab: the tab goes.
        let gone: Vec<(u64, String)> = self.agents.flow.plan_reviews.iter().filter(|r| self.agents.tabs.iter().find(|t| t.number == r.session).is_none_or(|t| !t.session.waiting().iter().any(|p| p.id == r.request))).map(|r| (r.tab, r.request.clone())).collect();
        for (tab, request) in gone {
            self.agents.flow.plan_reviews.retain(|r| r.request != request);
            self.close_review(tab);
        }
        if let Some(looking) = &self.agents.flow.looking {
            match looking.stage.try_recv() {
                Ok(Ok(plan)) => {
                    if let Some(looking) = self.agents.flow.looking.take() {
                        self.agents.flow.confirm = Some(Rewind { session: looking.session, item: looking.item, conversation: looking.conversation, commit: looking.commit, stage: plan });
                    }
                }
                Ok(Err(why)) => {
                    if let Some(looking) = self.agents.flow.looking.take()
                        && let Some(tab) = self.flow_tab(looking.session)
                    {
                        tab.session.apply(&Event::Error(why));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.agents.flow.looking = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        if let Some(working) = &self.agents.flow.working {
            match working.stage.try_recv() {
                Ok(result) => {
                    if let Some(working) = self.agents.flow.working.take() {
                        self.flow_finish(ctx, working.session, working.item, working.conversation, result);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.agents.flow.working = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
    }

    /// The files are back (or couldn't be): the conversation goes back too, if that was asked.
    pub(super) fn flow_finish(&mut self, ctx: &Context, session: u64, item: usize, conversation: bool, result: Result<Plan, String>) {
        let Some(index) = self.agents.tabs.iter().position(|t| t.number == session) else { return };
        let plan = match result {
            Ok(plan) => plan,
            Err(why) => {
                self.agents.tabs[index].session.apply(&Event::Error(why));
                return;
            }
        };
        let said = crate::i18n::tf!("The files are back as they were before that message ({} put back, {} made again, {} deleted).", plan.change.len(), plan.create.len(), plan.delete.len());
        let (tool, mark, folder, session_id) = {
            let s = &self.agents.tabs[index].session;
            (s.tool, s.mark_at(item).cloned(), s.folder.clone(), s.session_id.clone())
        };
        if !conversation {
            if !plan.is_empty() || mark.as_ref().is_some_and(|m| matches!(m.files, Snap::Made(_))) {
                self.agents.tabs[index].session.apply(&Event::Notice(said));
            }
            return;
        }
        let Some(mark) = mark else { return };
        match tool {
            Tool::Codex => {
                let tab = &mut self.agents.tabs[index];
                if let Some(prompt) = mark.prompt.clone() {
                    tab.session.send_command(Command::Rewind { prompt });
                }
                if let Some(text) = tab.session.forget_from(item) {
                    tab.session.draft = text;
                }
                tab.session.apply(&Event::Notice(said));
            }
            Tool::Claude => {
                let Some(dropped) = mark.prompt.clone() else { return };
                let resume = match (&mark.kept, session_id) {
                    (Some(_), Some(id)) => Some(Past { id, title: self.agents.tabs[index].session.title.clone(), first_message: String::new(), when: std::time::SystemTime::now(), path: PathBuf::new(), tool: Tool::Claude, wsl: None }),
                    (Some(_), None) => {
                        self.message("AI agents", crate::i18n::tr("This session has no name yet to start it again from, so the conversation can't be taken back.").to_string());
                        return;
                    }
                    (None, _) => None,
                };
                let more = mark.kept.as_deref().map(|kept| crate::agent_claude::rewind_arguments(kept, &dropped)).unwrap_or_default();
                let Some(draft) = self.agents.tabs[index].session.forget_from(item) else { return };
                let mut items = self.agents.tabs[index].session.items.clone();
                items.push(Item::Notice(said));
                // Older turns can still have their files put back, but their names in the new conversation aren't known.
                let marks = self.agents.tabs[index].session.marks.iter().cloned().map(|m| TurnMark { prompt: None, kept: None, ..m }).collect();
                self.agents.flow.restart = Some(Restart { more, items, draft, marks });
                let worktree = self.agents.tabs[index].worktree.take();
                let last = self.agents.last.clone();
                let session_ref = &self.agents.tabs[index].session;
                let choice = Choice { tool: Tool::Claude, mode: session_ref.mode, model: session_ref.chosen_model.clone().unwrap_or_else(|| "default".into()), effort: session_ref.effort.clone().unwrap_or_default(), separate: false, task: String::new(), place: if last.tool == Tool::Claude { last.place.clone() } else { None }, ..last };
                match self.agent_start(ctx, &folder, &choice, resume.as_ref()) {
                    Ok(()) => {
                        if let Some(tab) = self.agents.tabs.last_mut() {
                            tab.worktree = worktree;
                        }
                        self.agent_close(index);
                        self.agents.active = self.agents.tabs.len().saturating_sub(1);
                    }
                    Err(why) => {
                        self.agents.flow.restart = None;
                        self.agents.tabs[index].worktree = worktree;
                        self.message("AI agents", why);
                    }
                }
            }
        }
    }

    /// The box that says what a rewind will do, and asks.
    pub(super) fn flow_dialog(&mut self, ctx: &Context) {
        let Some(ask) = &self.agents.flow.confirm else { return };
        let plan = ask.stage.clone();
        let conversation = ask.conversation;
        let text = self.agents.tabs.iter().find(|t| t.number == ask.session).and_then(|t| match t.session.items.get(ask.item) {
            Some(Item::You(text)) => Some(text.chars().take(80).collect::<String>()),
            _ => None,
        });
        let Some(text) = text else {
            self.agents.flow.confirm = None;
            return;
        };
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        crate::fit::Dialog::new(crate::i18n::tr("Rewind")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(crate::i18n::tf!("Go back to before: {}", text));
            ui.add_space(4.0);
            if plan.is_empty() {
                ui.label(egui::RichText::new(crate::i18n::tr("No file is different from how it was then.")).color(theme::text_dim()));
            }
            let list = |ui: &mut Ui, title: &str, files: &[String]| {
                if files.is_empty() {
                    return;
                }
                ui.label(egui::RichText::new(title).strong());
                for file in files.iter().take(SHOWN) {
                    ui.label(egui::RichText::new(file).monospace().size(11.5).color(theme::text_dim()));
                }
                if files.len() > SHOWN {
                    ui.label(egui::RichText::new(crate::i18n::tf!("and {} more", files.len() - SHOWN)).color(theme::text_faint()));
                }
            };
            list(ui, crate::i18n::tr("These files will be put back as they were:"), &plan.change);
            list(ui, crate::i18n::tr("These files will be made again:"), &plan.create);
            list(ui, crate::i18n::tr("These files will be deleted:"), &plan.delete);
            if conversation {
                ui.add_space(4.0);
                ui.label(crate::i18n::tr("The conversation goes back to before that message too, and the message returns to the box for you to change."));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Rewind")).clicked() {
                    go = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        if go && let Some(ask) = self.agents.flow.confirm.take() {
            let checkpoints = self.agents.tabs.iter().find(|t| t.number == ask.session).and_then(|t| t.session.checkpoints.clone());
            let (tx, stage) = std::sync::mpsc::channel();
            match (&ask.commit, checkpoints) {
                (Some(commit), Some(checkpoints)) => {
                    let commit = commit.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(checkpoints.restore(&commit));
                    });
                }
                _ => {
                    let _ = tx.send(Ok(Plan::default()));
                }
            }
            self.agents.flow.working = Some(Rewind { session: ask.session, item: ask.item, conversation: ask.conversation, commit: ask.commit, stage });
            ctx.request_repaint();
        } else if cancel || !open {
            self.agents.flow.confirm = None;
        }
    }

    /// For the screenshot: a form of questions, waiting (or answered).
    pub(super) fn flow_screenshot_question(&mut self, session: &mut Session, answered: bool) {
        let input = serde_json::json!({"questions": [
            {"question": "Which parsing approach should I use for the last line?", "header": "Approach", "multiSelect": false, "options": [
                {"label": "Fix read_lines", "description": "Keep the current design and stop it dropping the last line."},
                {"label": "Rewrite with split_inclusive", "description": "Simpler, but changes how line endings are kept."}]},
            {"question": "Which extras do you want?", "header": "Extras", "multiSelect": true, "options": [
                {"label": "A regression test", "description": "A test for a file with no final newline."},
                {"label": "A changelog line", "description": "Add a line to WHATS-NEW.md."}]},
        ]});
        if let Some(ask) = crate::agent_flow::from_claude("q1", &input) {
            session.apply(&Event::Ask(ask));
            let tab_drafts = vec![crate::agent_flow::Reply { picked: vec![0], ..Default::default() }, crate::agent_flow::Reply { picked: vec![0], other_on: true, other: "Update the docs".into() }];
            if answered {
                session.answer_ask("q1", Some(tab_drafts));
            } else {
                self.agents.flow.screenshot_drafts = Some(("q1".into(), tab_drafts));
            }
        }
    }
}
