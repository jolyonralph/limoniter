//! The window's side of signing in and out of the agent tools. Claude Code's sign-in is interactive (a browser,
//! maybe a code to paste back), so it runs in Limoniter's own Terminal panel, where that works. Codex's is
//! `codex login --device-auth`: its address and one-time code are read from what it prints and shown large in the
//! AI agents panel with Copy and Open, and it ends by itself when the person has signed in. Signing out asks first.

use super::*;
use crate::agent_account::{self, DeviceCode, DeviceLogin, LoginEvent};
use crate::agent_account_ui::Ask;
use crate::agent_session::{Command, Tool};
use std::sync::mpsc::Receiver;

#[derive(Default)]
pub(super) struct AccountState {
    /// A Codex sign-in that's running, and the code it has given.
    pub(super) login: Option<DeviceLogin>,
    pub(super) code: Option<DeviceCode>,
    /// How it went, when it ended, until the person has seen it.
    pub(super) login_said: Option<String>,
    /// A sign-out waiting to be confirmed.
    pub(super) confirm_out: Option<Tool>,
    /// A sign-out that's running.
    pub(super) signing_out: Option<(Tool, Receiver<Result<String, String>>)>,
    /// The box asking the name of a new account: the tool, what's typed, and what's wrong with it.
    pub(super) adding: Option<(Tool, String, Option<String>)>,
    /// An account waiting to be forgotten, once agreed to.
    pub(super) forget: Option<(Tool, String)>,
    /// The box for an account's environment variables: the tool, the account, and the rows as they're being changed.
    pub(super) env_edit: Option<(Tool, String, Vec<crate::agent_env::Var>)>,
}

/// What to type to a shell to run a tool's own command: its name if that's plain, otherwise quoted as that shell
/// quotes (PowerShell, the usual shell on Windows, runs a quoted path with `&`; cmd takes double quotes; bash, in WSL,
/// Git Bash or the usual shell elsewhere, single quotes and no `&`, which it would refuse).
pub(super) fn typed_command(shell: &crate::terminal::Shell, program: &str, args: &str) -> String {
    use crate::terminal::Shell;
    let plain = program.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if plain {
        return format!("{program} {args}");
    }
    match shell {
        Shell::Usual if cfg!(windows) => format!("& '{}' {args}", program.replace('\'', "''")),
        Shell::Cmd => format!("\"{program}\" {args}"),
        _ => format!("{} {args}", crate::terminal::shell_quote(program)),
    }
}

impl Limoniter {
    /// The session in front, for where the tool runs and the folder it works in.
    fn account_session(&self, tool: Tool) -> (Option<String>, PathBuf, String) {
        let tab = self.agents.tabs.get(self.agents.active).filter(|t| t.session.tool == tool).or_else(|| self.agents.tabs.iter().find(|t| t.session.tool == tool));
        let folder = tab.map(|t| t.session.folder.clone()).or_else(|| self.agent_folder()).unwrap_or_else(|| PathBuf::from("."));
        (tab.and_then(|t| t.session.place.clone()), folder, tab.map(|t| t.session.profile.clone()).unwrap_or_default())
    }

    /// Does what the panel's account menu or its offer to sign in asked.
    pub(super) fn account_ask(&mut self, ctx: &Context, ask: Ask) {
        match ask {
            Ask::SignOut(tool) => self.agents.account.confirm_out = Some(tool),
            Ask::SignIn(tool) => {
                let (_, _, profile) = self.account_session(tool);
                self.account_sign_in(ctx, tool, &profile);
            }
            Ask::AddAccount(tool) => self.agents.account.adding = Some((tool, String::new(), None)),
            Ask::UseForNew(tool, name) => {
                self.agents.profiles.choose(tool, &name);
                self.agents.profiles.save();
            }
            Ask::Forget(tool, name) => self.agents.account.forget = Some((tool, name)),
            Ask::RunAs(tool, name) => {
                let user = self.agents.profiles.user_of(tool, &name).unwrap_or("").to_string();
                self.agents.runas.edit = Some((tool, name, user, None));
            }
            Ask::Environment(tool, name) => {
                let vars = self.agents.env.account(tool, &name).to_vec();
                self.agents.account.env_edit = Some((tool, name, vars));
            }
            Ask::StartWith(tool, name) => {
                self.agent_new_session_box();
                if let Some(choice) = self.agents.dialog.as_mut() {
                    if choice.tool != tool {
                        choice.tool = tool;
                        choice.model = "default".into();
                        choice.effort = String::new();
                        choice.place = None;
                    }
                    choice.profile = name;
                }
            }
        }
    }

    /// Signs in to the tool on an account (a profile, or "" for the usual one).
    pub(super) fn account_sign_in(&mut self, ctx: &Context, tool: Tool, profile: &str) {
        match tool {
            Tool::Claude => self.claude_sign_in(profile),
            Tool::Codex => self.codex_sign_in(ctx, profile),
        }
    }

    fn claude_sign_in(&mut self, profile: &str) {
        let (place, folder, _) = self.account_session(Tool::Claude);
        let (shell, program) = match &place {
            Some(distribution) => (crate::terminal::Shell::Wsl(distribution.clone()), self.agent_places(Tool::Claude).into_iter().find(|p| p.distribution.as_deref() == Some(distribution)).map(|p| p.program).unwrap_or_else(|| "claude".to_string())),
            None => (crate::terminal::Shell::from_id(&self.terminal_shell), self.agents.program.0.clone()),
        };
        // A new account is signed in to in its own folder, which the variable names; the person's usual one isn't set.
        let env = self.profile_env(Tool::Claude, place.as_deref(), profile);
        // An account that runs as another user signs in as that user, so the sign-in is theirs.
        let start = match self.runas_user(Tool::Claude, profile) {
            Some(_) if place.is_none() && crate::agent_runas::way(false) == crate::agent_runas::Way::No => return self.message("AI agents", crate::agent_runas::windows_unsupported()),
            Some(_) => self.runas_typed_sign_in(Tool::Claude, profile, &program, "auth login", &env).unwrap_or_default(),
            None => format!("{}{}", crate::agent_profile::typed_prefix(&shell, &env), typed_command(&shell, &program, "auth login")),
        };
        let extras = crate::terminal_kept::Extras { start, run: true, ..Default::default() };
        self.new_terminal_full(Some(folder), &shell, &extras);
    }

    fn codex_sign_in(&mut self, ctx: &Context, profile: &str) {
        if self.agents.account.login.is_some() {
            return;
        }
        let (place, folder, _) = self.account_session(Tool::Codex);
        let env = self.profile_env(Tool::Codex, place.as_deref(), profile);
        let wake = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake.request_repaint());
        let started = match self.runas_launch(Tool::Codex, profile, place.as_deref(), &folder, &[]) {
            Some(ready) => ready.and_then(|r| agent_account::start_device_login_as(&r.program, &r.prefix, &["login", "--device-auth"], &r.env, r.launch.first_input().as_deref(), wake)),
            None => self.agent_command_env(Tool::Codex, place.as_deref(), &folder, &env).and_then(|(program, prefix, wsl)| {
                let env = if wsl.is_some() { Vec::new() } else { env };
                crate::agent_profile::prepare(&env);
                agent_account::start_device_login_with(&program, &prefix, &["login", "--device-auth"], &env, wake)
            }),
        };
        match started {
            Ok(login) => {
                self.agents.account.login = Some(login);
                self.agents.account.code = None;
                self.agents.account.login_said = None;
                self.panels.agents = true;
            }
            Err(why) => self.message("AI agents", why),
        }
    }

    /// Each time round: what a running sign-in has printed, a sign-out's end, and the question before one.
    pub(super) fn account_tick(&mut self, ctx: &Context) {
        let mut ended = None;
        if let Some(login) = &self.agents.account.login {
            while let Ok(event) = login.events.try_recv() {
                match event {
                    LoginEvent::Code(code) => self.agents.account.code = Some(code),
                    LoginEvent::Done(result) => ended = Some(result),
                }
            }
        }
        if let Some(result) = ended {
            self.agents.account.login = None;
            self.agents.account.code = None;
            match result {
                Ok(()) => {
                    self.agents.account.login_said = Some(crate::i18n::tr("Signed in to Codex.").to_string());
                    // The sessions are told to look again at who they're signed in as.
                    for tab in self.agents.tabs.iter_mut().filter(|t| t.session.tool == Tool::Codex) {
                        tab.session.sign_in_needed = false;
                        tab.session.send_command(Command::AskAccount);
                    }
                }
                Err(why) => self.agents.account.login_said = Some(why),
            }
        }
        if let Some((tool, done)) = &self.agents.account.signing_out
            && let Ok(result) = done.try_recv()
        {
            let tool = *tool;
            self.agents.account.signing_out = None;
            match result {
                Ok(_) => {
                    for tab in self.agents.tabs.iter_mut().filter(|t| t.session.tool == tool) {
                        tab.session.account = Some(agent_account::Account::signed_out());
                        tab.session.sign_in_needed = true;
                    }
                }
                Err(why) => self.message("AI agents", crate::i18n::tf!("{} couldn't sign out: {}", tool.name(), why)),
            }
        }
        if self.agents.account.login.is_some() || self.agents.account.signing_out.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        self.account_confirm(ctx);
        self.account_names(ctx);
        self.runas_boxes(ctx);
    }

    /// "Sign out of Claude Code?", before it's done.
    fn account_confirm(&mut self, ctx: &Context) {
        let Some(tool) = self.agents.account.confirm_out else { return };
        let (mut open, mut yes, mut no) = (true, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Sign out")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(crate::i18n::tf!("Sign out of {}? Its sessions here, and any in a terminal, can't work until you sign in again.", tool.name()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Sign out")).clicked() {
                    yes = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    no = true;
                }
            });
        });
        if yes {
            let (place, folder, profile) = self.account_session(tool);
            let env = self.profile_env(tool, place.as_deref(), &profile);
            let command = match self.runas_launch(tool, &profile, place.as_deref(), &folder, &[]) {
                Some(ready) => ready.map(|r| (r.program, r.prefix, r.env, r.launch.first_input())),
                None => self.agent_command_env(tool, place.as_deref(), &folder, &env).map(|(program, prefix, wsl)| (program, prefix, if wsl.is_some() { Vec::new() } else { env }, None)),
            };
            match command {
                Ok((program, prefix, env, input)) => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let args: Vec<&'static str> = if tool == Tool::Claude { vec!["auth", "logout"] } else { vec!["logout"] };
                    let wake = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(agent_account::run_short_as(&program, &prefix, &args, None, &env, input.as_deref()));
                        wake.request_repaint();
                    });
                    self.agents.account.signing_out = Some((tool, rx));
                }
                Err(why) => self.message("AI agents", why),
            }
        }
        if yes || no || !open {
            self.agents.account.confirm_out = None;
        }
    }

    /// The boxes of the accounts: the name of a new one, and forgetting one.
    fn account_names(&mut self, ctx: &Context) {
        if let Some((tool, mut name, _)) = self.agents.account.adding.clone() {
            let (mut open, mut go, mut cancel) = (true, false, false);
            let problem = if name.trim().is_empty() { None } else { crate::agent_profile::Profiles::default().add(tool, &name).err().or_else(|| self.agents.profiles.list(tool).iter().any(|n| n.eq_ignore_ascii_case(name.trim())).then(|| crate::i18n::tf!("There is an account called {} already.", name.trim()))) };
            crate::fit::Dialog::new(crate::i18n::tf!("Add a {} account", tool.name())).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(crate::i18n::tf!("Give the account a short name. It gets a folder of its own, and you sign in to it with {}'s own sign-in.", tool.name()));
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Name:"));
                    let edit = ui.add(egui::TextEdit::singleline(&mut name).desired_width(200.0));
                    edit.request_focus();
                });
                if let Some(problem) = &problem {
                    ui.label(RichText::new(problem).color(theme::rainbow_mistake()).size(12.0));
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(problem.is_none() && !name.trim().is_empty(), egui::Button::new(crate::i18n::tr("Add and sign in"))).clicked() {
                        go = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
            if go {
                let name = name.trim().to_string();
                match self.agents.profiles.add(tool, &name) {
                    Ok(()) => {
                        self.agents.profiles.save();
                        self.agents.account.adding = None;
                        self.account_sign_in(ctx, tool, &name);
                    }
                    Err(why) => self.agents.account.adding = Some((tool, name, Some(why))),
                }
            } else if open && !cancel {
                self.agents.account.adding = Some((tool, name, None));
            } else {
                self.agents.account.adding = None;
            }
        }
        if let Some((tool, name, mut vars)) = self.agents.account.env_edit.take() {
            let (mut open, mut ok, mut cancel) = (true, false, false);
            let which = if name.is_empty() { crate::i18n::tf!("{} \u{b7} usual account", tool.name()) } else { crate::i18n::tf!("{} \u{b7} account {}", tool.name(), name) };
            crate::fit::Dialog::new(crate::i18n::tr("Environment for AI agents")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(560.0);
                ui.label(RichText::new(which).strong());
                crate::agent_env::editor(ui, "account", &mut vars);
                ui.horizontal(|ui| {
                    ok = ui.button(crate::i18n::tr("OK")).clicked();
                    cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            });
            if ok {
                self.agents.env.set_account(tool, &name, &vars);
                self.agents.env.save();
            } else if open && !cancel {
                self.agents.account.env_edit = Some((tool, name, vars));
            }
        }
        if let Some((tool, name)) = self.agents.account.forget.clone() {
            let (mut open, mut yes, mut no) = (true, false, false);
            crate::fit::Dialog::new(crate::i18n::tr("Forget an account")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(crate::i18n::tf!("Forget the {} account {}? It is only taken off this list. Its folder, with its sign-in and conversations, is left where it is, and sessions already running on it carry on.", tool.name(), name));
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Forget it")).clicked() {
                        yes = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        no = true;
                    }
                });
            });
            if yes {
                self.agents.profiles.remove(tool, &name);
                self.agents.profiles.save();
            }
            if yes || no || !open {
                self.agents.account.forget = None;
            }
        }
    }

    /// Codex's address and code, large, at the top of the panel while the sign-in waits; or how it ended.
    pub(super) fn account_strip(&mut self, ui: &mut Ui) {
        let account = &mut self.agents.account;
        if account.login.is_none() && account.login_said.is_none() {
            return;
        }
        let mut cancel = false;
        let mut dismiss = false;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            match (&account.code, &account.login_said) {
                (_, Some(said)) => {
                    ui.label(said.as_str());
                    if ui.small_button(crate::i18n::tr("Close")).clicked() {
                        dismiss = true;
                    }
                }
                (Some(code), None) => {
                    ui.label(RichText::new(crate::i18n::tr("Sign in to Codex")).strong());
                    ui.label(crate::i18n::tr("1. Open this address and sign in:"));
                    ui.label(RichText::new(&code.url).monospace().size(15.0).color(theme::accent()));
                    ui.label(crate::i18n::tr("2. Enter this one-time code there:"));
                    ui.label(RichText::new(&code.code).monospace().size(30.0).strong());
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Open the address")).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(code.url.clone()));
                        }
                        if ui.button(crate::i18n::tr("Copy the code")).clicked() {
                            ui.ctx().copy_text(code.code.clone());
                        }
                        if ui.button(crate::i18n::tr("Copy the address")).clicked() {
                            ui.ctx().copy_text(code.url.clone());
                        }
                        if ui.button(crate::i18n::tr("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr("Waiting for you to sign in. The code works for 15 minutes. Only enter it if you started this.")).color(theme::text_faint()).size(11.0));
                }
                (None, None) => {
                    ui.label(crate::i18n::tr("Asking Codex for a code\u{2026}"));
                    if ui.small_button(crate::i18n::tr("Cancel")).clicked() {
                        cancel = true;
                    }
                }
            }
        });
        if cancel {
            account.login = None;
            account.code = None;
        }
        if dismiss {
            account.login_said = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::typed_command;
    use crate::terminal::Shell;

    #[test]
    fn the_sign_in_command_is_quoted_as_the_shell_it_is_typed_into_quotes() {
        assert_eq!(typed_command(&Shell::Wsl("Ubuntu".into()), "claude", "auth login"), "claude auth login");
        // bash in WSL, the one that was given PowerShell's & and refused it.
        assert_eq!(typed_command(&Shell::Wsl("Ubuntu".into()), "/home/me/.local/bin/claude", "auth login"), "'/home/me/.local/bin/claude' auth login");
        assert_eq!(typed_command(&Shell::GitBash("bash.exe".into()), "C:\\Tools\\claude.exe", "auth login"), "'C:\\Tools\\claude.exe' auth login");
        assert_eq!(typed_command(&Shell::Cmd, "C:\\Program Files\\claude.exe", "auth login"), "\"C:\\Program Files\\claude.exe\" auth login");
        let usual = typed_command(&Shell::Usual, "/opt/it's/claude", "auth login");
        if cfg!(windows) {
            assert_eq!(usual, "& '/opt/it''s/claude' auth login");
        } else {
            assert_eq!(usual, "'/opt/it'\\''s/claude' auth login");
        }
    }
}
