//! The window's side of running the AI agents as another user (`agent_runas.rs` has the commands and the checks):
//! what is run for an account that names a user, the box where the person names one, and the box that asks for
//! sudo's password when no rule makes that unnecessary. The password is kept in memory for this run only.

use super::*;
use crate::agent_runas::{self, Launch, Problem, Programs, Secret, Way};
use crate::agent_logs::Past;
use crate::agent_profile::Profiles;
use crate::agent_session::Tool;
use crate::agent_wsl::{self, Paths};
use super::agent_host::Choice;

/// What the window keeps for it.
#[derive(Default)]
pub(super) struct RunasState {
    /// The password sudo was given for a user, kept for this run only: never written, never logged.
    passwords: Vec<(String, Secret)>,
    /// The box asking for a password, with the session it was for.
    pub(super) ask: Option<PasswordAsk>,
    /// The box naming the user of an account: the tool, the account, the name as typed, and what is wrong with it.
    pub(super) edit: Option<(Tool, String, String, Option<String>)>,
    /// sudo and `test`; a test puts stand-ins here.
    pub(super) programs: Programs,
}

impl RunasState {
    fn password_for(&self, user: &str) -> Option<Secret> {
        self.passwords.iter().find(|(u, _)| u == user).map(|(_, p)| p.clone())
    }

    fn remember(&mut self, user: &str, password: Secret) {
        self.passwords.retain(|(u, _)| u != user);
        self.passwords.push((user.to_string(), password));
    }

    fn forget(&mut self, user: &str) {
        self.passwords.retain(|(u, _)| u != user);
    }

    /// Whether a password is held for the user (a test asks).
    #[cfg(all(test, unix))]
    pub(super) fn holds(&self, user: &str) -> bool {
        self.password_for(user).is_some()
    }
}

/// The question, and the session it is to start once answered.
pub(super) struct PasswordAsk {
    tool: Tool,
    user: String,
    program: String,
    folder: PathBuf,
    choice: Choice,
    resume: Option<Past>,
    typed: String,
    problem: Option<String>,
}

/// What a session as another user is started with.
pub(super) struct Ready {
    pub program: String,
    pub prefix: Vec<String>,
    pub wsl: Option<Paths>,
    /// The environment for the process: its variables are only named to sudo, or to WSL through WSLENV.
    pub env: Vec<(String, String)>,
    pub launch: Launch,
}

impl Limoniter {
    /// The user an account runs as, if one is named.
    pub(super) fn runas_user(&self, tool: Tool, profile: &str) -> Option<String> {
        self.agents.profiles.user_of(tool, profile).map(str::to_string)
    }

    /// The key to Limoniter's server, to give a Claude session run as another user in its environment (its settings
    /// name it, so no file of the person's and no command line holds it).
    pub(super) fn runas_mcp_token(&self, choice: &Choice) -> Option<String> {
        let user_here = self.runas_user(choice.tool, &choice.profile).is_some() && choice.place.is_none();
        (user_here && choice.tool == Tool::Claude).then(|| self.claude_ide.server.as_ref().filter(|_| self.prefs.claude_ide).map(|s| s.token.clone())).flatten()
    }

    /// The tool's program here as a full path, which is what sudo's rules name.
    fn runas_program(&self, tool: Tool) -> Result<(String, Vec<String>), String> {
        let (program, prefix) = match tool {
            Tool::Claude => self.agents.program.clone(),
            Tool::Codex => self.agents.codex_program.clone(),
        };
        let full = agent_runas::find_program(&program).ok_or_else(|| crate::i18n::tf!("Couldn't find {} to run it as another user.", program))?;
        Ok((full, prefix))
    }

    /// What runs a tool for an account that names a user, and what it is given: None for an account that doesn't (the
    /// caller does what it always did). The checks are made here: that the user can run the tool and read and write
    /// the folder, and that sudo can be given what it needs. `extra` is the person's own variables, which are only
    /// named on the command line.
    pub(super) fn runas_launch(&self, tool: Tool, profile: &str, distribution: Option<&str>, folder: &Path, extra: &[(String, String)]) -> Option<Result<Ready, String>> {
        let user = self.runas_user(tool, profile)?;
        Some(self.runas_ready(tool, profile, distribution, folder, extra, user))
    }

    fn runas_ready(&self, tool: Tool, profile: &str, distribution: Option<&str>, folder: &Path, extra: &[(String, String)], user: String) -> Result<Ready, String> {
        let env = self.profile_env(tool, distribution, profile);
        if let Some(distribution) = distribution {
            let place = self.agent_places(tool).into_iter().find(|p| p.distribution.as_deref() == Some(distribution)).ok_or_else(|| crate::i18n::tf!("{} wasn't found in WSL: {}", tool.name(), distribution))?;
            let paths = Paths::new(distribution, folder);
            agent_runas::check_wsl(&self.agents.wsl_program, distribution, &user, paths.linux_folder()).map_err(|p| p.say(&user))?;
            let (program, prefix) = agent_wsl::runner_as(&self.agents.wsl_program, distribution, Some(&user), paths.linux_folder(), &place.program, &env);
            let env = agent_wsl::through_wslenv(extra, std::env::var("WSLENV").ok().as_deref());
            return Ok(Ready { program, prefix, wsl: Some(paths), env, launch: Launch { user, password: None } });
        }
        if agent_runas::way(false) == Way::No {
            return Err(agent_runas::windows_unsupported());
        }
        let programs = &self.agents.runas.programs;
        let (full, tool_prefix) = self.runas_program(tool)?;
        // Without a rule for it, sudo wants the password, which has to have been asked for already.
        let password = if agent_runas::needs_password(programs, &user, &full) {
            Some(self.agents.runas.password_for(&user).ok_or_else(|| crate::i18n::tf!("Running as {} needs your password. Start the session from the New session box, which asks for it.", user))?)
        } else {
            None
        };
        agent_runas::check(programs, &user, &full, folder, password.as_ref()).map_err(|p| p.say(&user))?;
        // The account's folder is the user's own, so it is made as them.
        let env = agent_runas::in_home(&env, &agent_runas::home_of(&user));
        for (_, account_folder) in &env {
            agent_runas::make_folder(programs, &user, password.as_ref(), account_folder).map_err(|p| p.say(&user))?;
        }
        let all: Vec<(String, String)> = env.into_iter().chain(extra.iter().cloned()).collect();
        let names = agent_runas::names_of(&all);
        let (program, prefix) = agent_runas::sudo_wrap(&programs.sudo, &user, &names, password.is_some(), &full, &tool_prefix);
        Ok(Ready { program, prefix, wsl: None, env: all, launch: Launch { user, password } })
    }

    /// Before a session the person asked for is started: if it runs as a user here and sudo needs a password that
    /// isn't known (or isn't right any more), the box that asks for it is opened and the start waits for it. Returns
    /// true when it was opened, and the caller starts nothing now.
    pub(super) fn runas_gate(&mut self, folder: &Path, choice: &Choice, resume: Option<&Past>) -> bool {
        let Some(user) = self.runas_user(choice.tool, &choice.profile) else { return false };
        if choice.place.is_some() || agent_runas::way(false) != Way::Sudo {
            return false;
        }
        let Ok((program, _)) = self.runas_program(choice.tool) else { return false };
        let programs = self.agents.runas.programs.clone();
        if !agent_runas::needs_password(&programs, &user, &program) {
            return false;
        }
        if let Some(known) = self.agents.runas.password_for(&user) {
            if agent_runas::check(&programs, &user, &program, folder, Some(&known)) != Err(Problem::WrongPassword) {
                return false;
            }
            self.agents.runas.forget(&user);
        }
        self.agents.runas.ask = Some(PasswordAsk { tool: choice.tool, user, program, folder: folder.to_path_buf(), choice: choice.clone(), resume: resume.cloned(), typed: String::new(), problem: None });
        true
    }

    /// The boxes: the user of an account, and sudo's password.
    pub(super) fn runas_boxes(&mut self, ctx: &Context) {
        if let Some((tool, name, mut typed, _)) = self.agents.runas.edit.take() {
            let (mut open, mut ok, mut cancel) = (true, false, false);
            let problem = Profiles::default().set_user(tool, &name, &typed).err();
            let which = if name.is_empty() { crate::i18n::tf!("{} \u{b7} usual account", tool.name()) } else { crate::i18n::tf!("{} \u{b7} account {}", tool.name(), name) };
            crate::fit::Dialog::new(crate::i18n::tr("Run as another user")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.label(RichText::new(which).strong());
                ui.label(agent_runas::setting_hover());
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("User:"));
                    ui.add(egui::TextEdit::singleline(&mut typed).desired_width(200.0).hint_text(crate::i18n::tr("empty is you"))).on_hover_text(agent_runas::setting_hover());
                });
                if cfg!(windows) {
                    ui.label(RichText::new(agent_runas::windows_unsupported()).color(theme::text_faint()).size(11.5));
                }
                if let Some(problem) = &problem {
                    ui.label(RichText::new(problem).color(theme::rainbow_mistake()).size(12.0));
                }
                ui.horizontal(|ui| {
                    ok = ui.add_enabled(problem.is_none(), egui::Button::new(crate::i18n::tr("OK"))).clicked();
                    cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            });
            if ok {
                if self.agents.profiles.set_user(tool, &name, &typed).is_ok() {
                    self.agents.profiles.save();
                }
            } else if open && !cancel {
                self.agents.runas.edit = Some((tool, name, typed, problem));
            }
        }
        if let Some(mut ask) = self.agents.runas.ask.take() {
            let (mut open, mut go, mut cancel) = (true, false, false);
            let line = agent_runas::sudoers_line(&agent_runas::person(), &ask.user, &agent_runas::rule_programs(&ask.program));
            crate::fit::Dialog::new(crate::i18n::tr("Password for sudo")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(crate::i18n::tf!("{} is to run as the user {}, which sudo needs your password for. It is kept in memory until Limoniter closes, and never written anywhere.", ask.tool.name(), ask.user));
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Your password:"));
                    let edit = ui.add(egui::TextEdit::singleline(&mut ask.typed).password(true).desired_width(220.0));
                    edit.request_focus();
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        go = true;
                    }
                });
                if let Some(problem) = &ask.problem {
                    ui.label(RichText::new(problem).color(theme::rainbow_mistake()).size(12.0));
                }
                ui.add_space(4.0);
                ui.label(crate::i18n::tr("To stop being asked, add this line to sudo's rules:"));
                ui.label(RichText::new(&line).monospace().size(12.0));
                ui.label(RichText::new(agent_runas::how_to_add()).color(theme::text_dim()).size(11.5));
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Copy the line")).clicked() {
                        ui.ctx().copy_text(line.clone());
                    }
                    if ui.add_enabled(!ask.typed.is_empty(), egui::Button::new(crate::i18n::tr("Start"))).clicked() {
                        go = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
            if go && !ask.typed.is_empty() {
                let password = Secret::new(&ask.typed);
                let programs = self.agents.runas.programs.clone();
                match agent_runas::check(&programs, &ask.user, &ask.program, &ask.folder, Some(&password)) {
                    Ok(()) => {
                        self.agents.runas.remember(&ask.user, password);
                        let PasswordAsk { folder, choice, resume, .. } = ask;
                        if let Err(why) = self.agent_start(ctx, &folder, &choice, resume.as_ref()) {
                            self.message("AI agents", why);
                        }
                        return;
                    }
                    Err(problem) => {
                        ask.typed.clear();
                        ask.problem = Some(problem.say(&ask.user));
                    }
                }
            }
            if open && !cancel {
                self.agents.runas.ask = Some(ask);
            }
        }
    }

    /// Signs in on an account that runs as a user, in the terminal: sudo asks for its password there, where
    /// Limoniter never sees it, and the program is run as that user, so the sign-in is theirs.
    pub(super) fn runas_typed_sign_in(&self, tool: Tool, profile: &str, program: &str, args: &str, env: &[(String, String)]) -> Option<String> {
        let user = self.runas_user(tool, profile)?;
        Some(agent_runas::typed_as(&user, env, program, args))
    }
}

#[cfg(all(test, unix))]
#[path = "agent_runas_host_tests.rs"]
mod tests;
