//! The window's side of the MCP servers: the box that adds one, the question before removing one, and switching
//! a server for a Codex session. Adding and removing go through each program's own command (`claude mcp add`,
//! `codex mcp remove` and so on), run in the session's folder and on its account, and then the sessions are asked
//! for their list again: Limoniter never writes the programs' own files. Codex can't switch a server off for one
//! session while it runs, so the session is started again (the thread picked up where it was) with the server off
//! on its command line. "Turn off everywhere" is the one that writes Codex's config.toml, and it asks first.

use super::*;
use crate::agent_logs::Past;
use crate::agent_mcp::{self, Ask, Form, Kind, Scope};
use crate::agent_account::McpState;
use crate::agent_session::{Command, Event, Item, Tool};
use std::sync::mpsc::Receiver;

type Done = Receiver<Result<String, String>>;

/// The box for adding a server.
struct AddBox {
    /// The tab whose session's program, folder and account it is for.
    tab: u64,
    tool: Tool,
    form: Form,
    /// What's wrong with the form, or what the program said when it refused.
    problem: Option<String>,
    job: Option<Done>,
}

/// A removal waiting to be agreed to, or under way.
struct Removal {
    tab: u64,
    tool: Tool,
    name: String,
    scope: String,
    job: Option<Done>,
}

#[derive(Default)]
pub(super) struct McpHostState {
    add: Option<AddBox>,
    remove: Option<Removal>,
    /// "Turn off everywhere" waiting to be agreed to: the tab, and the server.
    off_everywhere: Option<(u64, String)>,
    /// A screenshot shows the accounts menu's content in a box of its own, as a menu can't be opened by a step.
    shot_menu: bool,
}

impl Limoniter {
    /// Does what the MCP menu asked, for the session in front.
    pub(super) fn mcp_ask(&mut self, ctx: &Context, ask: Ask) {
        let Some(tab) = self.agents.tabs.get(self.agents.active) else { return };
        let (number, tool) = (tab.number, tab.session.tool);
        match ask {
            Ask::Add => self.agents.mcp.add = Some(AddBox { tab: number, tool, form: Form::default(), problem: None, job: None }),
            Ask::Remove { name, scope } => self.agents.mcp.remove = Some(Removal { tab: number, tool, name, scope, job: None }),
            Ask::OffEverywhere(name) => self.agents.mcp.off_everywhere = Some((number, name)),
            Ask::Switch { name, enabled } => self.mcp_codex_switch(ctx, &name, enabled),
        }
    }

    /// Runs one of the program's `mcp` commands as the tab's session would run it (its place, folder and account).
    fn mcp_run(&self, ctx: &Context, tab: u64, args: Vec<String>) -> Result<Done, String> {
        let tab = self.agents.tabs.iter().find(|t| t.number == tab).ok_or_else(|| crate::i18n::tr("That session has gone.").to_string())?;
        let session = &tab.session;
        let (program, prefix, wsl, env, input) = match self.runas_launch(session.tool, &session.profile, session.place.as_deref(), &session.folder, &[]) {
            Some(ready) => {
                let ready = ready?;
                (ready.program, ready.prefix, ready.wsl, ready.env, ready.launch.first_input())
            }
            None => {
                let env = self.profile_env(session.tool, session.place.as_deref(), &session.profile);
                let (program, prefix, wsl) = self.agent_command_env(session.tool, session.place.as_deref(), &session.folder, &env)?;
                let env = if wsl.is_some() { Vec::new() } else { env };
                crate::agent_profile::prepare(&env);
                (program, prefix, wsl, env, None)
            }
        };
        // The folder matters for a server kept for the project: `claude mcp add` looks at where it's run.
        let folder = wsl.is_none().then(|| session.folder.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::agent_account::run_short_as(&program, &prefix, &args, folder.as_deref(), &env, input.as_deref()));
            wake.request_repaint();
        });
        Ok(rx)
    }

    /// Asks every session of the tool for its servers again, so the menu shows what the command did.
    fn mcp_refresh(&mut self, tool: Tool) {
        for tab in self.agents.tabs.iter_mut().filter(|t| t.session.tool == tool) {
            // Codex is told to read its settings again first, to find a server that was added.
            if tool == Tool::Codex {
                tab.session.send_command(Command::McpReconnect(String::new()));
            }
            tab.session.send_command(Command::McpList);
        }
    }

    fn mcp_notice(&mut self, tab: u64, text: String) {
        if let Some(tab) = self.agents.tabs.iter_mut().find(|t| t.number == tab) {
            tab.session.apply(&Event::Notice(text));
        }
    }

    /// Each time round: commands that have ended, and the boxes.
    pub(super) fn mcp_tick(&mut self, ctx: &Context) {
        // The add and its end.
        let mut finished = None;
        if let Some(add) = self.agents.mcp.add.as_mut()
            && let Some(job) = &add.job
            && let Ok(result) = job.try_recv()
        {
            add.job = None;
            match result {
                Ok(_) => finished = Some((add.tab, add.tool, add.form.name.trim().to_string())),
                Err(why) => add.problem = Some(if why.is_empty() { crate::i18n::tr("The program refused, and said nothing.").to_string() } else { why }),
            }
        }
        if let Some((tab, tool, name)) = finished {
            self.agents.mcp.add = None;
            let said = match tool {
                Tool::Claude => crate::i18n::tf!("Added the MCP server {} to Claude Code. A session that is already running starts using it when it is started again.", name),
                Tool::Codex => crate::i18n::tf!("Added the MCP server {} to Codex.", name),
            };
            self.mcp_notice(tab, said);
            self.mcp_refresh(tool);
        }
        // The removal and its end.
        let mut removed = None;
        if let Some(removal) = self.agents.mcp.remove.as_mut()
            && let Some(job) = &removal.job
            && let Ok(result) = job.try_recv()
        {
            removed = Some((removal.tab, removal.tool, removal.name.clone(), result));
        }
        if let Some((tab, tool, name, result)) = removed {
            self.agents.mcp.remove = None;
            match result {
                Ok(_) => {
                    self.mcp_notice(tab, crate::i18n::tf!("Removed the MCP server {}.", name));
                    self.mcp_refresh(tool);
                }
                Err(why) => self.message("AI agents", crate::i18n::tf!("{} couldn't remove {}: {}", tool.name(), name, why)),
            }
        }
        if self.agents.mcp.add.as_ref().is_some_and(|a| a.job.is_some()) || self.agents.mcp.remove.as_ref().is_some_and(|r| r.job.is_some()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.agents.mcp.shot_menu {
            let tool = self.agents.tabs.first().map_or(Tool::Claude, |t| t.session.tool);
            let profiles = self.agents.profiles.clone();
            crate::fit::Dialog::new("Accounts menu").collapsible(false).resizable(false).anchor(egui::Align2::RIGHT_TOP, [-20.0, 120.0]).show(ctx, |ui| {
                crate::agent_account_ui::accounts_menu(ui, tool, &profiles, &mut Vec::new());
            });
        }
        self.mcp_add_box(ctx);
        self.mcp_remove_box(ctx);
        self.mcp_off_box(ctx);
    }

    fn mcp_add_box(&mut self, ctx: &Context) {
        let Some(mut add) = self.agents.mcp.add.take() else { return };
        let (mut open, mut go, mut cancel) = (true, false, false);
        let tool = add.tool;
        let running = add.job.is_some();
        crate::fit::Dialog::new(crate::i18n::tf!("Add an MCP server to {}", tool.name())).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.add_enabled_ui(!running, |ui| {
                // A server worth knowing of, for what Limoniter itself doesn't take apart. It fills the form in;
                // the person adds it with the button below, and installs the program themselves first.
                ui.group(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("Suggestion: Craft Anything's disassembler")).strong());
                    ui.label(RichText::new(crate::i18n::tr("Takes programs apart with its own decoders, disassembler and decompiler, and serves them as tools to an agent. Useful for x86, ARM and the web, which Limoniter doesn't take apart itself. Licence: MIT or Apache-2.0. Install it yourself first: clone the repository and run cargo install --path apps/craft-anything-cli (Rust is needed), or use a download from its Releases page. Its README doesn't say how the server talks, so it's offered as a program to start; Limoniter installs and downloads nothing.")).color(theme::text_dim()).size(11.5));
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Fill in the form")).clicked() {
                            add.form = agent_mcp::craft_anything_form();
                        }
                        ui.hyperlink_to(crate::i18n::tr("Its page on GitHub"), agent_mcp::CRAFT_ANYTHING_LINK);
                    });
                });
                egui::Grid::new("agent-mcp-add").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Name:"));
                    ui.add(egui::TextEdit::singleline(&mut add.form.name).desired_width(260.0));
                    ui.end_row();
                    ui.label(crate::i18n::tr("It is:"));
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut add.form.kind, Kind::Command, crate::i18n::tr("A program to start"));
                        ui.radio_value(&mut add.form.kind, Kind::Http, crate::i18n::tr("An HTTP address"));
                        if tool == Tool::Claude {
                            ui.radio_value(&mut add.form.kind, Kind::Sse, crate::i18n::tr("An SSE address"));
                        }
                    });
                    ui.end_row();
                    match add.form.kind {
                        Kind::Command => {
                            ui.label(crate::i18n::tr("Command:"));
                            ui.add(egui::TextEdit::singleline(&mut add.form.command).desired_width(360.0).hint_text("npx -y @modelcontextprotocol/server-everything"));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Environment:"));
                            ui.add(egui::TextEdit::multiline(&mut add.form.env).desired_rows(2).desired_width(360.0).hint_text(crate::i18n::tr("NAME=value, one to a line")));
                            ui.end_row();
                        }
                        Kind::Http | Kind::Sse => {
                            ui.label(crate::i18n::tr("Address:"));
                            ui.add(egui::TextEdit::singleline(&mut add.form.address).desired_width(360.0).hint_text("https://example.com/mcp"));
                            ui.end_row();
                            if tool == Tool::Claude {
                                ui.label(crate::i18n::tr("Headers:"));
                                ui.add(egui::TextEdit::multiline(&mut add.form.headers).desired_rows(2).desired_width(360.0).hint_text(crate::i18n::tr("Name: value, one to a line")));
                            } else {
                                ui.label(crate::i18n::tr("Token variable:"));
                                ui.add(egui::TextEdit::singleline(&mut add.form.bearer_env).desired_width(260.0).hint_text(crate::i18n::tr("The environment variable holding a bearer token (optional)")));
                            }
                            ui.end_row();
                        }
                    }
                    ui.label(crate::i18n::tr("Kept in:"));
                    if tool == Tool::Claude {
                        egui::ComboBox::from_id_salt("agent-mcp-scope").selected_text(crate::i18n::tr(add.form.scope.label())).width(300.0).show_ui(ui, |ui| {
                            for scope in Scope::ALL {
                                ui.selectable_value(&mut add.form.scope, scope, crate::i18n::tr(scope.label()));
                            }
                        });
                    } else {
                        ui.label(crate::i18n::tr("Codex's config.toml, for all your projects"));
                    }
                    ui.end_row();
                });
            });
            let live = add.form.problem(tool);
            let shown = add.problem.clone().or(live.clone().filter(|_| !add.form.name.is_empty() || !add.form.command.is_empty() || !add.form.address.is_empty()));
            if let Some(problem) = shown {
                ui.label(RichText::new(problem).color(theme::rainbow_mistake()).size(12.0));
            }
            ui.label(RichText::new(crate::i18n::tf!("It is added by {}'s own command, and the list is read again.", tool.name())).color(theme::text_faint()).size(11.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(live.is_none() && !running, egui::Button::new(crate::i18n::tr("Add"))).clicked() {
                    go = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    cancel = true;
                }
                if running {
                    ui.spinner();
                }
            });
        });
        if go {
            add.problem = None;
            match agent_mcp::add_arguments(tool, &add.form).and_then(|args| self.mcp_run(ctx, add.tab, args)) {
                Ok(job) => add.job = Some(job),
                Err(why) => add.problem = Some(why),
            }
        }
        if open && !cancel {
            self.agents.mcp.add = Some(add);
        }
    }

    fn mcp_remove_box(&mut self, ctx: &Context) {
        let Some(mut removal) = self.agents.mcp.remove.take() else { return };
        if removal.job.is_some() {
            self.agents.mcp.remove = Some(removal);
            return;
        }
        let (mut open, mut yes, mut no) = (true, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Remove an MCP server")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(crate::i18n::tf!("Remove the MCP server {} from {}? It is taken out of {}'s own settings, for every session.", removal.name, removal.tool.name(), removal.tool.name()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Remove")).clicked() {
                    yes = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    no = true;
                }
            });
        });
        if yes {
            let scope = Scope::from_word(&removal.scope);
            match self.mcp_run(ctx, removal.tab, agent_mcp::remove_arguments(removal.tool, &removal.name, scope)) {
                Ok(job) => removal.job = Some(job),
                Err(why) => {
                    self.message("AI agents", why);
                    return;
                }
            }
        }
        if open && !no {
            self.agents.mcp.remove = Some(removal);
        }
    }

    /// "Turn off everywhere": Codex's only way to turn a server off for good is its config.toml, which is the
    /// person's own file, so this asks before writing it.
    fn mcp_off_box(&mut self, ctx: &Context) {
        let Some((tab, name)) = self.agents.mcp.off_everywhere.clone() else { return };
        let (mut open, mut yes, mut no) = (true, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Turn off an MCP server everywhere")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.label(crate::i18n::tf!("Turn off {} in Codex's own config.toml? That changes your file, and the server stays off for every Codex session, here and in a terminal, until you turn it on again there.", name));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Turn it off")).clicked() {
                    yes = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    no = true;
                }
            });
        });
        if yes && let Some(tab) = self.agents.tabs.iter_mut().find(|t| t.number == tab) {
            tab.session.send_command(Command::McpWriteConfig { name: name.clone(), enabled: false });
            tab.session.send_command(Command::McpReconnect(String::new()));
            tab.session.send_command(Command::McpList);
            tab.session.apply(&Event::Notice(crate::i18n::tf!("Turned off {} in Codex's config.toml.", name)));
        }
        if yes || no || !open {
            self.agents.mcp.off_everywhere = None;
        }
    }

    /// With "Open pictures the agent makes as tabs" on: a picture a session writes or names opens once, in a tab behind
    /// the one in front, without taking the focus. Only finished items are looked at (a message still streaming in
    /// may not have its whole path yet, nor a tool its result), and each file is opened once for the session.
    pub(super) fn pictures_tick(&mut self) {
        if !self.prefs.agent_prompt.open_pictures {
            return;
        }
        let mut to_open = Vec::new();
        for tab in &mut self.agents.tabs {
            let (items, busy) = (&tab.session.items, tab.session.busy);
            let mut texts = Vec::new();
            let mut done = tab.auto_seen;
            for (n, item) in items.iter().enumerate().skip(tab.auto_seen) {
                let (text, complete) = match item {
                    Item::Text { text, .. } => (text.clone(), n + 1 < items.len() || !busy),
                    Item::Tool { summary, kind, result, parent: None, .. } => {
                        let mut said = format!("{summary}\n{}", result.as_ref().map_or("", |r| r.text.as_str()));
                        if let crate::agent_session::ToolKind::FileChange(path) = kind {
                            said.push_str(&format!("\n{}", path.display()));
                        }
                        (said, result.is_some())
                    }
                    _ => (String::new(), true),
                };
                texts.push(text);
                if complete && done == n {
                    done = n + 1;
                }
            }
            tab.auto_seen = done;
            to_open.extend(crate::agent_pictures::unopened(&texts, &tab.session.folder, &mut tab.auto_opened));
        }
        for path in to_open {
            // Opened as a tab, and the one in front stays in front.
            let (active, focus) = (self.active, self.pending_focus);
            if self.open_path(&path) {
                self.active = active;
                self.pending_focus = focus;
            }
        }
    }

    /// A step before a screenshot: the add box ("mcp-add", with a form filled in), a server's sign-in under way
    /// ("mcp-signin"), or the accounts ("accounts": two accounts, the session on one, the menu's content shown).
    pub(super) fn mcp_screenshot_step(&mut self, value: &str) {
        let Some(tab) = self.agents.tabs.first_mut() else { return };
        let (number, tool) = (tab.number, tab.session.tool);
        tab.session.mcp = vec![
            crate::agent_account::McpServer { name: "limoniter".into(), state: McpState::Connected, scope: "dynamic".into(), error: None, tools: Some(6) },
            crate::agent_account::McpServer { name: "github".into(), state: McpState::Connected, scope: "user".into(), error: None, tools: Some(12) },
            crate::agent_account::McpServer { name: "crm".into(), state: McpState::NeedsSignIn, scope: if tool == Tool::Claude { "project" } else { "config" }.into(), error: None, tools: None },
        ];
        if value.contains("mcp-add") {
            let form = Form { name: "files".into(), kind: Kind::Command, command: "npx -y @modelcontextprotocol/server-filesystem ~/notes".into(), env: "LOG_LEVEL=info".into(), ..Form::default() };
            self.agents.mcp.add = Some(AddBox { tab: number, tool, form, problem: None, job: None });
        }
        if value.contains("mcp-signin") {
            let mut auth = agent_mcp::SignIn::new("crm");
            auth.step = agent_mcp::SignInStep::Waiting;
            auth.url = Some("https://auth.example.com/authorize?client_id=limoniter&state=3f9a1c&redirect_uri=http%3A%2F%2Flocalhost%3A5555%2Fcallback".into());
            auth.callback = tool == Tool::Claude;
            auth.opened = true;
            self.agents.tabs[0].session.mcp_auth = Some(auth);
        }
        if value.contains("accounts") {
            let _ = self.agents.profiles.add(tool, "Work");
            let _ = self.agents.profiles.add(tool, "Home");
            self.agents.profiles.choose(tool, "Work");
            let session = &mut self.agents.tabs[0].session;
            session.profile = "Work".into();
            session.account = Some(crate::agent_account::Account { signed_in: true, who: Some("ann@work.example".into()), plan: Some("Max".into()), method: None });
            self.agents.mcp.shot_menu = true;
        }
    }

    /// Switches a server off or on for one Codex session by starting Codex again with `-c mcp_servers.NAME.enabled=false`,
    /// picking the thread up where it was. The transcript carries over and the old process is closed.
    fn mcp_codex_switch(&mut self, ctx: &Context, name: &str, enabled: bool) {
        let index = self.agents.active;
        let Some(tab) = self.agents.tabs.get(index) else { return };
        let session = &tab.session;
        if session.tool != Tool::Codex {
            return;
        }
        if session.busy {
            self.mcp_notice(tab.number, crate::i18n::tf!("Wait until Codex has finished what it is doing: switching {} starts Codex again.", name));
            return;
        }
        let Some(thread) = session.session_id.clone() else {
            self.mcp_notice(tab.number, crate::i18n::tf!("This session has no thread yet to start again, so {} can't be switched.", name));
            return;
        };
        let mut off = session.mcp_off.clone();
        off.retain(|n| n != name);
        if !enabled {
            off.push(name.to_string());
        }
        let said = if enabled { crate::i18n::tf!("Codex was started again with {} on.", name) } else { crate::i18n::tf!("Codex was started again with {} off.", name) };
        let mut items = session.items.clone();
        items.push(Item::Notice(said));
        let folder = session.folder.clone();
        let past = Past { id: thread, title: session.title.clone(), first_message: String::new(), when: std::time::SystemTime::now(), path: PathBuf::new(), tool: Tool::Codex, wsl: None };
        let last = self.agents.last.clone();
        let choice = super::agent_host::Choice { tool: Tool::Codex, mode: session.mode, model: session.chosen_model.clone().unwrap_or_else(|| "default".into()), effort: session.effort.clone().unwrap_or_default(), separate: false, task: String::new(), place: session.place.clone(), profile: session.profile.clone(), mcp_off: off, ..last };
        let marks = session.marks.clone();
        let draft = session.draft.clone();
        self.agents.flow.restart = Some(super::agent_flow_host::Restart { more: Vec::new(), items, draft, marks });
        let worktree = self.agents.tabs[index].worktree.take();
        match self.agent_start(ctx, &folder, &choice, Some(&past)) {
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

#[cfg(test)]
#[path = "agent_mcp_host_tests.rs"]
mod tests;
