//! AI agents that run as another user of the computer. An account (the usual one, or a profile) can name a user, and
//! then everything that account's sessions run is that user's: the agent can't touch what that user can't.
//!
//! * In WSL it is `wsl.exe -d NAME -u USER ...`, which needs no password.
//! * On Linux and macOS it is `sudo -u USER -H --preserve-env=NAMES -- program args`. If a sudo rule lets the person
//!   do that without a password, nothing is asked. Otherwise Limoniter asks for the password once, keeps it in memory
//!   for this run only, and gives it to sudo on its standard input (`-S`) before anything else. It is never written
//!   to a file, a log, the transcript or the team, and `Debug` hides it.
//! * Windows' own accounts aren't supported yet.
//!
//! Variables are only ever named on the command line (`--preserve-env=NAMES`), never given: their values are set on
//! sudo's own process, as they are on a tool's.
//!
//! This file holds what can be tested without a window: the commands, the checks before a session starts, and the
//! words that tell the person what to do when one fails.

use std::path::Path;
use std::process::Stdio;

/// A password. It has no way to be printed, and nothing but sudo's input is given it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: &str) -> Self {
        Secret(text.to_string())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(hidden)")
    }
}

/// What a session was started as: the user, and the password sudo is to be given first when it needs one. It goes
/// with the options of the session's program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub user: String,
    pub password: Option<Secret>,
}

impl Launch {
    /// What is written to the program's input before anything else: the password, as sudo's `-S` reads it.
    pub fn first_input(&self) -> Option<String> {
        self.password.as_ref().map(|p| format!("{}\n", p.expose()))
    }
}

/// Whether a name can be a user's: letters, digits, `_`, `-` and `.`, not starting with `-` or `.` (which a command
/// would take for an option), and short enough for the systems that have a limit.
pub fn good_user(name: &str) -> bool {
    !name.is_empty() && name.len() <= 32 && !name.starts_with(['-', '.']) && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// How a user is taken on for a session run in the place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Wsl,
    Sudo,
    /// Windows' own accounts, which aren't supported yet.
    No,
}

pub fn way(in_wsl: bool) -> Way {
    if in_wsl {
        Way::Wsl
    } else if cfg!(unix) {
        Way::Sudo
    } else {
        Way::No
    }
}

/// What the setting's hover says.
pub fn setting_hover() -> String {
    crate::i18n::tr("The name of another user of this computer to run this account's sessions as, so the agent can't touch what that user can't. Empty is you. It works for sessions in WSL, and on Linux and macOS (with sudo). Windows' own accounts aren't supported yet.").to_string()
}

/// What is said when a user is named for a session run on Windows itself.
pub fn windows_unsupported() -> String {
    crate::i18n::tr("Running as another user works for sessions in WSL. Windows' own accounts aren't supported yet, so pick a WSL place for this session, or take the user off this account.").to_string()
}

/// The program as a full path, found the way a shell would find it: sudo and its rules go by the full path.
pub fn find_program(name: &str) -> Option<String> {
    let path = Path::new(name);
    if path.components().count() > 1 {
        return path.is_file().then(|| name.to_string());
    }
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(name)).find(|candidate| candidate.is_file()).map(|p| p.to_string_lossy().into_owned())
}

/// The programs sudo and the checks use. Tests put stand-ins here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Programs {
    pub sudo: String,
    pub test: String,
}

impl Default for Programs {
    fn default() -> Self {
        Programs { sudo: "sudo".into(), test: find_program("test").unwrap_or_else(|| "/usr/bin/test".into()) }
    }
}

/// The names of variables that are fit to list for sudo to keep: a name that isn't one would break the list.
pub fn names_of(env: &[(String, String)]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (name, _) in env {
        if crate::agent_env::good_name(name) && !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// The arguments before the command: who to run as, with HOME theirs, and either no question (`-n`) or the password
/// read from the input (`-S`, with an empty prompt so nothing is printed).
fn sudo_front(user: &str, password: bool) -> Vec<String> {
    let mut args: Vec<String> = ["-u", user, "-H"].map(String::from).to_vec();
    if password {
        args.extend(["-S", "-p", ""].map(String::from));
    } else {
        args.push("-n".into());
    }
    args
}

/// What runs a program as the user: `sudo` and what goes before the program's own arguments. The variables are named
/// for sudo to keep, which is all of them that are on the command line.
pub fn sudo_wrap(sudo: &str, user: &str, names: &[String], password: bool, program: &str, prefix: &[String]) -> (String, Vec<String>) {
    let mut args = sudo_front(user, password);
    if !names.is_empty() {
        args.push(format!("--preserve-env={}", names.join(",")));
    }
    args.push("--".into());
    args.push(program.to_string());
    args.extend(prefix.iter().cloned());
    (sudo.to_string(), args)
}

/// The home folder of a user, from the text of the system's user list (`/etc/passwd`).
pub fn home_in(passwd: &str, user: &str) -> Option<String> {
    passwd.lines().filter(|l| !l.starts_with('#')).map(|l| l.split(':').collect::<Vec<_>>()).find(|f| f.len() >= 6 && f[0] == user).map(|f| f[5].to_string()).filter(|h| !h.is_empty())
}

/// The user's home folder here: from the user list on Linux, from the directory service on macOS, and the usual place
/// when neither says.
pub fn home_of(user: &str) -> String {
    if let Some(home) = std::fs::read_to_string("/etc/passwd").ok().and_then(|text| home_in(&text, user)) {
        return home;
    }
    if cfg!(target_os = "macos")
        && let Ok(out) = crate::platform::command("dscl").args([".", "-read", &format!("/Users/{user}"), "NFSHomeDirectory"]).output()
        && let Some(home) = String::from_utf8_lossy(&out.stdout).split_whitespace().last().filter(|h| h.starts_with('/'))
    {
        return home.to_string();
    }
    if cfg!(target_os = "macos") { format!("/Users/{user}") } else { format!("/home/{user}") }
}

/// A value written `~/...` (an account's folder, which has to be the user's) made a full path in the user's home.
pub fn in_home(env: &[(String, String)], home: &str) -> Vec<(String, String)> {
    env.iter().map(|(name, value)| (name.clone(), value.strip_prefix("~/").map_or_else(|| value.clone(), |rest| format!("{}/{rest}", home.trim_end_matches('/'))))).collect()
}

// ---------- Checks before a session starts ----------

/// Why a session can't start as the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No sudo rule lets it be done without one: the person is to be asked.
    NeedsPassword,
    WrongPassword,
    /// The user can't read and write the session's folder.
    FolderNotWritable(String),
    /// Anything else, as the system said it.
    Cannot(String),
}

impl Problem {
    pub fn say(&self, user: &str) -> String {
        match self {
            Problem::NeedsPassword => crate::i18n::tf!("Running as {} needs your password, or a sudo rule that lets you do it without.", user),
            Problem::WrongPassword => crate::i18n::tr("That password didn't work.").to_string(),
            Problem::FolderNotWritable(folder) => crate::i18n::tf!("The user {} can't read and write the folder {}, so the agent couldn't work in it. Give that user access to it (a shared group is the usual way; for a folder on a Windows drive in WSL, the mount's umask and metadata options in /etc/wsl.conf), or use a folder they can write to.", user, folder),
            Problem::Cannot(said) if said.is_empty() => crate::i18n::tf!("Couldn't run as {}.", user),
            Problem::Cannot(said) => crate::i18n::tf!("Couldn't run as {}: {}", user, said),
        }
    }
}

struct Done {
    ok: bool,
    code: Option<i32>,
    said: String,
}

/// Runs sudo with the command, giving it the password first when there is one. Only the password is written to its
/// input, which is then closed.
fn run_sudo(programs: &Programs, user: &str, password: Option<&Secret>, command: &[&str]) -> Done {
    use std::io::Write;
    let mut args = sudo_front(user, password.is_some());
    args.push("--".into());
    args.extend(command.iter().map(|s| s.to_string()));
    let spawned = crate::platform::command(&programs.sudo).args(&args).env("LC_ALL", "C").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => return Done { ok: false, code: None, said: format!("{}: {e}", programs.sudo) },
    };
    if let Some(mut input) = child.stdin.take()
        && let Some(password) = password
    {
        let _ = writeln!(input, "{}", password.expose());
    }
    match child.wait_with_output() {
        Ok(out) => Done { ok: out.status.success(), code: out.status.code(), said: String::from_utf8_lossy(&out.stderr).trim().to_string() },
        Err(e) => Done { ok: false, code: None, said: e.to_string() },
    }
}

fn wrong_password(said: &str) -> bool {
    let said = said.to_ascii_lowercase();
    said.contains("incorrect password") || said.contains("try again") || said.contains("authentication failure")
}

/// Whether sudo asks for a password to run the program as the user: it is run with `-n`, so it never waits. A rule
/// that lets the program be run without a password is what makes this false.
pub fn needs_password(programs: &Programs, user: &str, program: &str) -> bool {
    !run_sudo(programs, user, None, &[program, "--version"]).ok
}

/// The checks before a session starts as the user, with the password if one was needed: the program can be run as
/// them, and they can read and write the folder it works in.
pub fn check(programs: &Programs, user: &str, program: &str, folder: &Path, password: Option<&Secret>) -> Result<(), Problem> {
    let ran = run_sudo(programs, user, password, &[program, "--version"]);
    if !ran.ok {
        return Err(match password {
            None => Problem::NeedsPassword,
            Some(_) if wrong_password(&ran.said) => Problem::WrongPassword,
            Some(_) => Problem::Cannot(ran.said),
        });
    }
    let folder = folder.to_string_lossy();
    let tested = run_sudo(programs, user, password, &[&programs.test, "-w", &folder, "-a", "-x", &folder]);
    if tested.ok {
        Ok(())
    } else if tested.code == Some(1) && tested.said.is_empty() {
        Err(Problem::FolderNotWritable(folder.into_owned()))
    } else {
        Err(Problem::Cannot(tested.said))
    }
}

/// The same check in WSL, which needs no password: `wsl.exe -d NAME -u USER --exec test -w FOLDER`.
pub fn check_wsl(wsl: &(String, Vec<String>), distribution: &str, user: &str, linux_folder: &str) -> Result<(), Problem> {
    let mut args = wsl.1.clone();
    args.extend(["-d", distribution, "-u", user, "--exec", "test", "-w", linux_folder, "-a", "-x", linux_folder].map(String::from));
    match crate::platform::command(&wsl.0).args(&args).stdin(Stdio::null()).output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            // wsl.exe says its own errors in UTF-16, which shows here as text with a zero between the letters.
            let said: String = String::from_utf8_lossy(&out.stderr).chars().filter(|c| *c != '\0').collect::<String>().trim().to_string();
            if out.status.code() == Some(1) && said.is_empty() { Err(Problem::FolderNotWritable(linux_folder.to_string())) } else { Err(Problem::Cannot(said)) }
        }
        Err(e) => Err(Problem::Cannot(e.to_string())),
    }
}

// ---------- What to tell the person about sudo ----------

/// The sudoers line that lets the person run the programs as the user without a password. `SETENV` is what lets
/// `--preserve-env` name the variables the session needs.
pub fn sudoers_line(person: &str, user: &str, programs: &[String]) -> String {
    format!("{person} ALL=({user}) NOPASSWD:SETENV: {}", programs.join(", "))
}

/// Where the line is put, and how.
pub const SUDOERS_FILE: &str = "/etc/sudoers.d/limoniter-agents";

pub fn how_to_add() -> String {
    crate::i18n::tf!("To stop being asked, add the line with: sudo visudo -f {}", SUDOERS_FILE)
}

/// The programs a rule is to name: the tool, and the two small ones the checks and the account's folder use.
pub fn rule_programs(tool_path: &str) -> Vec<String> {
    let mut list = vec![tool_path.to_string()];
    for name in ["test", "mkdir"] {
        if let Some(path) = find_program(name)
            && !list.contains(&path)
        {
            list.push(path);
        }
    }
    list
}

/// The person's own user name, for the line.
pub fn person() -> String {
    std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_else(|_| "YOU".into())
}

/// Makes the account's folder as the user (a tool such as Codex wants it there already): `mkdir -p` run as them.
pub fn make_folder(programs: &Programs, user: &str, password: Option<&Secret>, folder: &str) -> Result<(), Problem> {
    let mkdir = find_program("mkdir").unwrap_or_else(|| "/bin/mkdir".into());
    let done = run_sudo(programs, user, password, &[&mkdir, "-p", folder]);
    if done.ok { Ok(()) } else { Err(Problem::Cannot(done.said)) }
}

/// What a terminal is typed to run a tool's own command (its sign-in) as the user. sudo asks for the password
/// itself, in the terminal, where Limoniter never sees it. The account's folder, written `~/...`, is made and
/// expanded by the user's own shell.
pub fn typed_as(user: &str, env: &[(String, String)], program: &str, args: &str) -> String {
    let script = crate::agent_wsl::wsl_script(env);
    format!("sudo -u {user} -H sh -c {} sh {} {args}", crate::terminal::shell_quote(&script), crate::terminal::shell_quote(program))
}

#[cfg(test)]
#[path = "agent_runas_tests.rs"]
pub(crate) mod agent_runas_tests;
