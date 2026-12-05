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
    login: Option<DeviceLogin>,
    code: Option<DeviceCode>,
    /// How it went, when it ended, until the person has seen it.
    login_said: Option<String>,
    /// A sign-out waiting to be confirmed.
    confirm_out: Option<Tool>,
    /// A sign-out that's running.
    signing_out: Option<(Tool, Receiver<Result<String, String>>)>,
}

/// What to type to a shell to run a tool's own command: its name if that's plain, otherwise quoted.
pub(super) fn typed_command(program: &str, args: &str) -> String {
    let plain = program.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if plain {
        format!("{program} {args}")
    } else if cfg!(windows) {
        format!("& '{}' {args}", program.replace('\'', "''"))
    } else {
        format!("{} {args}", crate::terminal::shell_quote(program))
    }
}

impl Limoniter {
    /// The session in front, for where the tool runs and the folder it works in.
    fn account_session(&self, tool: Tool) -> (Option<String>, PathBuf) {
        let tab = self.agents.tabs.get(self.agents.active).filter(|t| t.session.tool == tool).or_else(|| self.agents.tabs.iter().find(|t| t.session.tool == tool));
        let folder = tab.map(|t| t.session.folder.clone()).or_else(|| self.agent_folder()).unwrap_or_else(|| PathBuf::from("."));
        (tab.and_then(|t| t.session.place.clone()), folder)
    }

    /// Does what the panel's account menu or its offer to sign in asked.
    pub(super) fn account_ask(&mut self, ctx: &Context, ask: Ask) {
        match ask {
            Ask::SignOut(tool) => self.agents.account.confirm_out = Some(tool),
            Ask::SignIn(Tool::Claude) => self.claude_sign_in(),
            Ask::SignIn(Tool::Codex) => self.codex_sign_in(ctx),
        }
    }

    fn claude_sign_in(&mut self) {
        let (place, folder) = self.account_session(Tool::Claude);
        let (shell, program) = match &place {
            Some(distribution) => (crate::terminal::Shell::Wsl(distribution.clone()), self.agent_places(Tool::Claude).into_iter().find(|p| p.distribution.as_deref() == Some(distribution)).map(|p| p.program).unwrap_or_else(|| "claude".to_string())),
            None => (crate::terminal::Shell::from_id(&self.terminal_shell), self.agents.program.0.clone()),
        };
        let extras = crate::terminal_kept::Extras { start: typed_command(&program, "auth login"), run: true, ..Default::default() };
        self.new_terminal_full(Some(folder), &shell, &extras);
    }

    fn codex_sign_in(&mut self, ctx: &Context) {
        if self.agents.account.login.is_some() {
            return;
        }
        let (place, folder) = self.account_session(Tool::Codex);
        let wake = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake.request_repaint());
        let started = self.agent_command(Tool::Codex, place.as_deref(), &folder).and_then(|(program, prefix, _)| agent_account::start_device_login(&program, &prefix, &["login", "--device-auth"], wake));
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
            let (place, folder) = self.account_session(tool);
            match self.agent_command(tool, place.as_deref(), &folder) {
                Ok((program, prefix, _)) => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let args: Vec<&'static str> = if tool == Tool::Claude { vec!["auth", "logout"] } else { vec!["logout"] };
                    let wake = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(agent_account::run_short(&program, &prefix, &args));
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
