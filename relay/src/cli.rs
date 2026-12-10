//! The `limoniter-relay` program's commands. Everything it says is plain English, as a command-line tool's is.

use crate::certs;
use crate::pass::{PassLink, Passes};
use crate::serve::{STATUS_FILE, Server, Status};
use crate::settings::{self, Settings};
use crate::summary;
use crate::update;
use crate::util::{self, Log};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

const HELP: &str = "limoniter-relay: Limoniter's team relay, the team's own server

Usage: limoniter-relay COMMAND [options]

  serve              Run the relay (the installed service does this for you)
  pass NAME          Make a relay pass for someone, and show it (once: only its hash is kept)
  revoke NAME        Stop someone's pass working, at once
  passes             List the passes
  status             Whether it's running, who's online, and how much is waiting
  logs               What it's been doing (add --follow to keep watching)
  update             Install the newest release, once its signature is checked
  backup [FILE]      Save its settings, passes and mailbox in a .tar.gz
  uninstall          Remove it from this server (asks whether to keep its data)
  setup              Write its settings and certificate (the installer runs this):
                       --address NAME  --domain NAME  --sslip  --port N  --quic-port N  --contact EMAIL
  summary            Show its address, certificate and how to make passes (--first-pass NAME makes one)
  version            Say which version this is

Options for every command:
  --config FILE      Its settings (default /etc/limoniter-relay/config.toml)
  --yes              Answer yes to every question (for scripts)
  --light            Draw QR codes for a terminal with a light background

More: https://limoniter.com/relay/
";

/// The program's command line, read.
#[derive(Debug, Default)]
struct Args {
    command: String,
    words: Vec<String>,
    config: Option<PathBuf>,
    yes: bool,
    light: bool,
    follow: bool,
    options: Vec<(String, String)>,
    flags: Vec<String>,
}

const VALUE_OPTIONS: &[&str] = &["--address", "--domain", "--port", "--quic-port", "--contact", "--data", "--first-pass"];

fn parse(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (arg, None),
        };
        match name {
            "--config" | "-c" => {
                let value = inline.or_else(|| args.get(i + 1).cloned().inspect(|_| i += 1)).ok_or("--config needs a file.")?;
                parsed.config = Some(PathBuf::from(value));
            }
            "--yes" | "-y" => parsed.yes = true,
            "--light" => parsed.light = true,
            "--follow" | "-f" => parsed.follow = true,
            "--help" | "-h" => parsed.command = "help".into(),
            n if VALUE_OPTIONS.contains(&n) => {
                let value = inline.or_else(|| args.get(i + 1).cloned().inspect(|_| i += 1)).ok_or(format!("{n} needs a value."))?;
                parsed.options.push((n.to_string(), value));
            }
            n if n.starts_with("--") => parsed.flags.push(n.to_string()),
            _ if parsed.command.is_empty() => parsed.command = arg.to_string(),
            _ => parsed.words.push(arg.to_string()),
        }
        i += 1;
    }
    Ok(parsed)
}

impl Args {
    fn option(&self, name: &str) -> Option<&str> {
        self.options.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    fn config_path(&self) -> PathBuf {
        self.config.clone().or_else(|| std::env::var_os("LIMONITER_RELAY_CONFIG").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(settings::DEFAULT_CONFIG))
    }

    fn settings(&self) -> Result<Settings, String> {
        Settings::load(&self.config_path())
    }
}

/// Runs the program with its arguments (without the program's own name), giving its exit code.
pub fn main_with(args: &[String]) -> i32 {
    let args = match parse(args) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            return 2;
        }
    };
    let result = match args.command.as_str() {
        "serve" => serve(&args),
        "pass" => make_pass(&args),
        "revoke" => revoke(&args),
        "passes" => list_passes(&args),
        "status" => status(&args),
        "logs" => logs(&args),
        "update" => run_update(&args),
        "backup" => backup(&args),
        "uninstall" => uninstall(&args),
        "setup" => setup(&args),
        "summary" => show_summary(&args),
        "version" | "--version" => {
            println!("limoniter-relay {}", crate::VERSION);
            Ok(())
        }
        "" | "help" => {
            print!("{HELP}");
            Ok(())
        }
        other => Err(format!("There's no command \"{other}\". These are the ones there are:\n\n{HELP}")),
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Says a file problem plainly, with what to do when it's only that the command wasn't run as root.
fn plain_error(e: String) -> String {
    if e.contains("ermission denied") { format!("{e}\nRun it as root: sudo limoniter-relay …") } else { e }
}

/// Asks a yes-or-no question, giving the default when nobody can answer (with --yes, or with no terminal).
fn ask(args: &Args, question: &str, default: bool) -> bool {
    if args.yes {
        return true;
    }
    if !std::io::stdin().is_terminal() {
        return default;
    }
    print!("{question} [{}] ", if default { "Y/n" } else { "y/N" });
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return default;
    }
    match line.trim().to_ascii_lowercase().as_str() {
        "" => default,
        answer => answer.starts_with('y'),
    }
}

/// Runs another program, waiting for it, with what it prints shown.
#[allow(clippy::disallowed_methods)]
fn run(program: &str, args: &[&str]) -> Result<bool, String> {
    // On a Linux server there's no console window to keep from flashing (the reason Limoniter starts programs
    // through its own platform::command), and the relay isn't part of Limoniter's window.
    std::process::Command::new(program).args(args).status().map(|s| s.success()).map_err(|e| format!("{program} couldn't be run: {e}"))
}

/// Whether a program can be found on the PATH.
fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

fn in_container() -> bool {
    Path::new("/.dockerenv").exists() || std::env::var_os("container").is_some()
}

/// How this relay's commands are run, for the summary to say.
fn command_here() -> &'static str {
    if in_container() { "docker exec -it CONTAINER limoniter-relay" } else { "sudo limoniter-relay" }
}

/// The name people reach the relay by: as set, or this computer's address on the way out.
fn host_of(settings: &Settings) -> String {
    let host = settings.public_host();
    if host.is_empty() { settings::outward_address().unwrap_or_else(|| "localhost".into()) } else { host }
}

/// A pass's link, with the certificate's fingerprint when it's self-signed (made now, if it hasn't been yet).
fn link_for(settings: &Settings, pass: &str) -> Result<PassLink, String> {
    let fp = if settings.domain.is_empty() { Some(certs::load_or_make(&settings.data, &[host_of(settings)]).map_err(plain_error)?.fingerprint()) } else { None };
    Ok(PassLink { host: host_of(settings), port: settings.port, pass: pass.to_string(), fp })
}

fn about<'a>(settings: &'a Settings, host: &'a str, fp: Option<&'a str>, config: &'a str, data: &'a str, passes: Vec<String>) -> summary::About<'a> {
    summary::About { host, port: settings.port, quic_port: settings.quic_port, fingerprint: fp, domain: &settings.domain, command: command_here(), config, data, passes, running: true }
}

fn serve(args: &Args) -> Result<(), String> {
    let settings = args.settings()?;
    // In a container, its settings are written into its volume the first time, to be changed there.
    let config = args.config_path();
    if settings.first_start_summary && !config.exists() && config.parent().is_some_and(Path::is_dir) {
        let _ = util::write_atomic(&config, settings.to_file_text().as_bytes(), false);
    }
    let log = Log::new(true);
    let server = Server::start_with_log(settings.clone(), log.clone())?;
    // In a container the log is the only place to see a first pass; the installed service never prints one.
    if settings.first_start_summary {
        let mut passes = Passes::load(&settings.data)?;
        if passes.list.is_empty() {
            let name = std::env::var("LIMONITER_RELAY_FIRST_PASS").ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "first".into());
            let pass = passes.make(&name)?;
            let running = server.running();
            let link = PassLink { host: host_of(&settings), ..running.link(&pass) };
            let host = link.host.clone();
            let (config, data) = (args.config_path().display().to_string(), settings.data.display().to_string());
            let text = summary::summary(&about(&settings, &host, running.fingerprint.as_deref(), &config, &data, Vec::new()), Some((&name, &link)), args.light);
            println!("\n{text}");
            if settings.address.is_empty() {
                println!("The address above is the container's own guess. Set LIMONITER_RELAY_ADDRESS to the address people reach this server by,\nthen make passes again: {} pass NAME\n", command_here());
            }
            println!("This first pass is shown here once, in the container's log; revoke it if anyone else can read the log.\n");
        }
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        #[cfg(unix)]
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        loop {
            #[cfg(unix)]
            let terminated = async {
                match term.as_mut() {
                    Some(t) => {
                        t.recv().await;
                    }
                    None => std::future::pending().await,
                }
            };
            #[cfg(not(unix))]
            let terminated = std::future::pending::<()>();
            tokio::select! {
                _ = tokio::signal::ctrl_c() => break,
                _ = terminated => break,
                _ = tick.tick() => if !server.is_running() { break },
            }
        }
    });
    server.stop();
    Ok(())
}

fn make_pass(args: &Args) -> Result<(), String> {
    let name = args.words.join(" ");
    let name = crate::pass::check_name(&name)?;
    let settings = args.settings()?;
    let mut passes = Passes::load(&settings.data).map_err(plain_error)?;
    if passes.find_name(&name).is_some_and(|p| p.revoked.is_none()) && !ask(args, &format!("{name} has a pass already. A new one replaces it, and the old one stops working. Make a new one?"), false) {
        println!("{name}'s pass is unchanged.");
        return Ok(());
    }
    let pass = passes.make(&name).map_err(plain_error)?;
    let link = link_for(&settings, &pass)?;
    println!("{}", summary::pass_text(&name, &link, args.light));
    Ok(())
}

fn revoke(args: &Args) -> Result<(), String> {
    let name = args.words.join(" ");
    let settings = args.settings()?;
    let mut passes = Passes::load(&settings.data).map_err(plain_error)?;
    let Some(record) = passes.find_name(&name).filter(|p| p.revoked.is_none()) else {
        return Err(if passes.find_name(&name).is_some() { format!("{}'s pass was already revoked.", name.trim()) } else { format!("There's no pass for {}. These are the passes: {}", name.trim(), names(&passes)) });
    };
    let name = record.name.clone();
    if !ask(args, &format!("Revoke {name}'s pass? Their Limoniter will stop reaching this relay at once."), false) {
        println!("{name}'s pass still works.");
        return Ok(());
    }
    passes.revoke(&name).map_err(plain_error)?;
    println!("{name}'s pass is revoked: it stops working at once. To let them back in: {} pass \"{name}\"", command_here());
    Ok(())
}

fn names(passes: &Passes) -> String {
    let list: Vec<&str> = passes.active().map(|p| p.name.as_str()).collect();
    if list.is_empty() { "none yet".into() } else { list.join(", ") }
}

fn list_passes(args: &Args) -> Result<(), String> {
    let settings = args.settings()?;
    let passes = Passes::load(&settings.data).map_err(plain_error)?;
    if passes.list.is_empty() {
        println!("There are no passes yet. Make one: {} pass NAME", command_here());
    }
    for p in &passes.list {
        match p.revoked {
            Some(when) => println!("  {:<24} made {}, revoked {}", p.name, util::when(p.made), util::when(when)),
            None => println!("  {:<24} made {}", p.name, util::when(p.made)),
        }
    }
    Ok(())
}

fn size_text(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / f64::from(1u32 << 30)),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / f64::from(1u32 << 20)),
        b => format!("{} KB", b.div_ceil(1024)),
    }
}

/// What `status` says, from the status file the running relay writes.
pub fn status_text(status: Option<&Status>, now: u64) -> String {
    let Some(status) = status else {
        return "The relay hasn't run yet (it has no status file). Start it: sudo systemctl start limoniter-relay".into();
    };
    if !status.running || now.saturating_sub(status.written) > 30 {
        return format!("The relay isn't running: it last said how it was at {}. Its log may say why: sudo limoniter-relay logs", util::when(status.written));
    }
    let host = if status.address.contains(':') { format!("[{}]", status.address) } else { status.address.clone() };
    let mut out = format!("Limoniter team relay {} is running on {host}:{}, since {}.\n\n", status.version, status.port, util::when(status.started));
    out.push_str(&format!("  Certificate:  {}\n", status.certificate));
    if let Some(fp) = &status.fingerprint {
        out.push_str(&format!("                SHA-256 {}\n", certs::fingerprint_for_people(fp)));
    }
    let discovery = status.quic_port.map_or("off (UDP)".to_string(), |p| format!("on UDP port {p}"));
    out.push_str(&format!("  Discovery:    iroh's address discovery {discovery}\n"));
    out.push_str(&format!("  Passes:       {}\n", status.passes));
    let online: Vec<String> = status
        .online
        .iter()
        .map(|e| {
            let mut text = e.name.clone();
            if e.direct > 0 {
                text.push_str(&format!(" (direct links: {})", e.direct));
            }
            text
        })
        .collect();
    out.push_str(&format!("  Online:       {}\n", if online.is_empty() { "nobody just now".into() } else { online.join(", ") }));
    let m = &status.mailbox;
    out.push_str(&format!("  Mailbox:      {} team{}, {} envelope{}, {}\n", m.teams, if m.teams == 1 { "" } else { "s" }, m.envelopes, if m.envelopes == 1 { "" } else { "s" }, size_text(m.bytes)));
    out
}

fn status(args: &Args) -> Result<(), String> {
    let settings = args.settings()?;
    let status = std::fs::read_to_string(settings.data.join(STATUS_FILE)).ok().and_then(|t| serde_json::from_str::<Status>(&t).ok());
    println!("{}", status_text(status.as_ref(), util::now()));
    if on_path("systemctl") && !in_container() {
        let _ = run("systemctl", &["--no-pager", "--lines=0", "status", "limoniter-relay"]);
    }
    Ok(())
}

fn logs(args: &Args) -> Result<(), String> {
    if !on_path("journalctl") {
        return Err(if in_container() { "In a container, its log is the container's: docker logs CONTAINER".into() } else { "This system has no journal (journalctl) to read the relay's log from.".into() });
    }
    let mut call = vec!["--unit", "limoniter-relay", "--no-pager", "--output", "short-iso", "--lines", "200"];
    if args.follow {
        call.push("--follow");
    }
    run("journalctl", &call)?;
    Ok(())
}

fn run_update(args: &Args) -> Result<(), String> {
    if in_container() {
        return Err("In a container, update by pulling the new image: docker pull ghcr.io/jolyonralph/limoniter-relay, then start a new container with the same volume.".into());
    }
    println!("Looking for a newer release…");
    let latest = update::latest_version()?;
    if !update::newer(&latest, crate::VERSION) && !args.flag("--again") {
        println!("This is the newest version ({}).", crate::VERSION);
        return Ok(());
    }
    if !ask(args, &format!("Update the relay from {} to {latest}?", crate::VERSION), true) {
        return Ok(());
    }
    println!("Fetching {latest} and checking its signature…");
    let program = update::fetch_release(&latest)?;
    let path = std::env::current_exe().and_then(|p| p.canonicalize()).map_err(|e| format!("This program's own file can't be found: {e}"))?;
    update::replace_program(&path, &program).map_err(plain_error)?;
    if on_path("systemctl") && run("systemctl", &["restart", "limoniter-relay"]).unwrap_or(false) {
        println!("Updated to {latest}, and restarted. Its passes and mailbox are as they were.");
    } else {
        println!("Updated to {latest}. Restart the relay to use it: sudo systemctl restart limoniter-relay");
    }
    Ok(())
}

/// Where the archive puts a path: relative, as `tar -xzf FILE -C /` puts it back.
fn archive_name(path: &Path) -> String {
    path.to_string_lossy().trim_start_matches('/').trim_end_matches('/').to_string()
}

fn backup(args: &Args) -> Result<(), String> {
    let settings = args.settings()?;
    let (y, m, d, hh, mm, _) = util::civil(util::now());
    let file = args.words.first().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("limoniter-relay-backup-{y}-{m:02}-{d:02}-{hh:02}{mm:02}.tar.gz")));
    let mut entries = Vec::new();
    let config = args.config_path();
    if let Ok(text) = std::fs::read(&config) {
        if let Some(parent) = config.parent() {
            entries.push(crate::archive::Entry { name: archive_name(parent), data: Vec::new(), mode: 0o755, folder: true });
        }
        entries.push(crate::archive::Entry { name: archive_name(&config), data: text, mode: 0o644, folder: false });
    }
    crate::archive::entries_of(&settings.data, &archive_name(&settings.data), &mut entries).map_err(|e| plain_error(format!("The relay's folder {} can't be read: {e}", settings.data.display())))?;
    let packed = crate::archive::gzip(&crate::archive::tar(&entries, util::now())?);
    util::write_atomic(&file, &packed, true).map_err(|e| plain_error(format!("{} couldn't be written: {e}", file.display())))?;
    println!(
        "The relay's settings, passes and mailbox are saved in {} ({}).\n\
         Keep it private: it holds the passes' hashes and the certificate's key.\n\n\
         To put it back, on this server or a new one with the relay installed:\n\
         \n  sudo systemctl stop limoniter-relay\n  sudo tar -xzf {} -C /\n  sudo chown -R limoniter-relay: {}\n  sudo systemctl start limoniter-relay",
        file.display(),
        size_text(packed.len() as u64),
        file.display(),
        settings.data.display()
    );
    Ok(())
}

/// Where everything is put, under `root` (the whole system normally; a test's own folder in tests).
pub struct Places {
    pub root: PathBuf,
}

impl Places {
    fn under(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    /// Whether this is the real system, where the service and the user are the system's to change too (never in a
    /// test's folder).
    fn system(&self) -> bool {
        self.root == Path::new("/")
    }
}

/// Removes the relay: its service, its program, and (unless kept) its settings, data and user. Gives what was done.
pub fn remove_relay(places: &Places, settings: &Settings, keep_data: bool) -> Vec<String> {
    let mut done = Vec::new();
    let systemctl = places.system() && on_path("systemctl");
    if systemctl {
        let _ = run("systemctl", &["disable", "--now", "limoniter-relay"]);
        done.push("Stopped the service.".to_string());
    }
    let unit = places.under("/etc/systemd/system/limoniter-relay.service");
    if std::fs::remove_file(&unit).is_ok() {
        done.push(format!("Removed {}.", unit.display()));
        if systemctl {
            let _ = run("systemctl", &["daemon-reload"]);
        }
    }
    let link = places.under("/usr/local/bin/limoniter-relay");
    if std::fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()) && std::fs::remove_file(&link).is_ok() {
        done.push(format!("Removed {}.", link.display()));
    }
    let program = places.under("/opt/limoniter-relay");
    if std::fs::remove_dir_all(&program).is_ok() {
        done.push(format!("Removed {}.", program.display()));
    }
    if keep_data {
        done.push(format!("Kept {} and {}, so installing it again carries on where it left off.", places.under("/etc/limoniter-relay").display(), places.under(&settings.data.to_string_lossy()).display()));
    } else {
        for folder in [places.under("/etc/limoniter-relay"), places.under(&settings.data.to_string_lossy())] {
            if std::fs::remove_dir_all(&folder).is_ok() {
                done.push(format!("Removed {}.", folder.display()));
            }
        }
        if places.system() && on_path("userdel") && run("userdel", &["limoniter-relay"]).unwrap_or(false) {
            done.push("Removed the limoniter-relay user.".into());
        }
    }
    done
}

fn uninstall(args: &Args) -> Result<(), String> {
    let settings = args.settings()?;
    if in_container() {
        return Err("In a container, remove the container (and its volume, if you don't want its data): docker rm -f CONTAINER".into());
    }
    if !args.yes && !ask(args, "Remove the Limoniter team relay from this server?", false) {
        println!("Nothing was removed.");
        return Ok(());
    }
    let keep = if args.flag("--remove-data") {
        false
    } else if args.flag("--keep-data") || args.yes {
        true
    } else {
        ask(args, &format!("Keep its passes, settings and mailbox ({} and {}), so installing it again carries on where it left off?", "/etc/limoniter-relay", settings.data.display()), true)
    };
    let root = std::env::var_os("LIMONITER_RELAY_ROOT").map_or_else(|| PathBuf::from("/"), PathBuf::from);
    for line in remove_relay(&Places { root }, &settings, keep) {
        println!("{line}");
    }
    println!(
        "\nIf you opened ports in the firewall for it, close them too (ufw delete allow {port}/tcp; ufw delete allow {quic}/udp,\n\
         or the same with firewall-cmd --remove-port). The Limoniter team relay is removed.",
        port = settings.port,
        quic = settings.quic_port
    );
    Ok(())
}

/// Applies `setup`'s options to the settings.
pub fn apply_setup(settings: &mut Settings, args_options: &[(String, String)], sslip: bool, first_time: bool) -> Result<(), String> {
    let option = |name: &str| args_options.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.trim().to_string());
    if let Some(address) = option("--address") {
        settings.address = address;
    }
    if let Some(domain) = option("--domain") {
        settings.domain = domain.trim_end_matches('.').to_ascii_lowercase();
        if first_time && option("--port").is_none() && !settings.domain.is_empty() {
            settings.port = 443;
        }
    }
    if sslip {
        settings.domain = Settings::sslip_name(&settings.address).ok_or_else(|| format!("An sslip.io name needs the server's IP address, and {} isn't one: give it with --address.", if settings.address.is_empty() { "none was found" } else { settings.address.as_str() }))?;
        if first_time && option("--port").is_none() {
            settings.port = 443;
        }
    }
    if let Some(port) = option("--port") {
        settings.port = port.parse().ok().filter(|p| *p != 0).ok_or_else(|| format!("The port, {port}, isn't a number from 1 to 65535."))?;
    }
    if let Some(port) = option("--quic-port") {
        settings.quic_port = port.parse().map_err(|_| format!("The UDP port, {port}, isn't a number from 0 to 65535."))?;
    }
    if let Some(contact) = option("--contact") {
        settings.contact = contact;
    }
    if let Some(data) = option("--data") {
        settings.data = PathBuf::from(data);
    }
    Ok(())
}

fn setup(args: &Args) -> Result<(), String> {
    let path = args.config_path();
    let first_time = !path.exists();
    let mut settings = args.settings()?;
    // The address is found first, so an sslip.io name can be made from it.
    if settings.address.is_empty() && args.option("--address").is_none() {
        settings.address = settings::outward_address().unwrap_or_default();
    }
    apply_setup(&mut settings, &args.options, args.flag("--sslip"), first_time)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| plain_error(format!("{} couldn't be made: {e}", dir.display())))?;
    }
    util::write_atomic(&path, settings.to_file_text().as_bytes(), false).map_err(|e| plain_error(format!("The settings couldn't be written to {}: {e}", path.display())))?;
    util::make_folder(&settings.data, true).map_err(|e| plain_error(format!("{} couldn't be made: {e}", settings.data.display())))?;
    if settings.domain.is_empty() {
        certs::load_or_make(&settings.data, &[settings.address.clone()]).map_err(plain_error)?;
    }
    println!("The settings are in {}.", path.display());
    if settings.domain.is_empty() && settings::is_private(&settings.address) {
        println!("Its address, {}, is one only a local network can reach. If people reach this server by another, set it with: sudo limoniter-relay setup --address PUBLIC-ADDRESS", settings.address);
    }
    if !settings.domain.is_empty() && settings.port != 443 {
        println!("Let's Encrypt checks {} on port 443, so port 443 must lead to this relay's port {} (forwarded, as Docker does).", settings.domain, settings.port);
    }
    Ok(())
}

fn show_summary(args: &Args) -> Result<(), String> {
    let settings = args.settings()?;
    let mut passes = Passes::load(&settings.data).map_err(plain_error)?;
    let host = host_of(&settings);
    let fp = if settings.domain.is_empty() { Some(certs::load_or_make(&settings.data, std::slice::from_ref(&host)).map_err(plain_error)?.fingerprint()) } else { None };
    let mut first = None;
    if let Some(name) = args.option("--first-pass").map(str::trim).filter(|n| !n.is_empty())
        && passes.find_name(name).is_none()
    {
        let pass = passes.make(name).map_err(plain_error)?;
        first = Some((name.to_string(), PassLink { host: host.clone(), port: settings.port, pass, fp: fp.clone() }));
    }
    let existing: Vec<String> = passes.active().map(|p| p.name.clone()).filter(|n| first.as_ref().is_none_or(|(f, _)| f != n)).collect();
    let (config, data) = (args.config_path().display().to_string(), settings.data.display().to_string());
    let about = summary::About { running: !args.flag("--stopped"), ..about(&settings, &host, fp.as_deref(), &config, &data, existing) };
    print!("{}", summary::summary(&about, first.as_ref().map(|(n, l)| (n.as_str(), l)), args.light));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn the_command_line_is_read() {
        let args = parse(&words("--config /tmp/x.toml pass Pavel Petrov --yes")).unwrap();
        assert_eq!((args.command.as_str(), args.words.join(" "), args.yes), ("pass", "Pavel Petrov".to_string(), true));
        assert_eq!(args.config_path(), PathBuf::from("/tmp/x.toml"));
        let args = parse(&words("setup --domain=relay.example.com --port 8443 --sslip")).unwrap();
        assert_eq!((args.option("--domain"), args.option("--port"), args.flag("--sslip")), (Some("relay.example.com"), Some("8443"), true));
        assert!(parse(&words("setup --port")).is_err());
    }

    #[test]
    fn setup_options_change_the_settings() {
        let options = |text: &str| parse(&words(text)).unwrap().options;
        let mut settings = Settings::default();
        apply_setup(&mut settings, &options("setup --domain Relay.Example.com."), false, true).unwrap();
        assert_eq!((settings.domain.as_str(), settings.port), ("relay.example.com", 443), "a domain means port 443 the first time");
        let mut settings = Settings::default();
        apply_setup(&mut settings, &options("setup --address 203.0.113.7"), true, true).unwrap();
        assert_eq!((settings.domain.as_str(), settings.port), ("203-0-113-7.sslip.io", 443));
        // Run again (an upgrade), a domain given doesn't move the port that was chosen.
        let mut settings = Settings { port: 7457, ..Settings::default() };
        apply_setup(&mut settings, &options("setup --domain relay.example.com"), false, false).unwrap();
        assert_eq!(settings.port, 7457);
        assert!(apply_setup(&mut Settings::default(), &options("setup --port 0"), false, true).is_err());
        assert!(apply_setup(&mut Settings::default(), &options("setup --address relay.example.com"), true, true).unwrap_err().contains("IP address"));
    }

    #[test]
    fn status_says_whether_it_runs_and_who_is_online() {
        assert!(status_text(None, 100).contains("hasn't run yet"));
        let mut status = Status { version: "0.22.0".into(), started: 1_796_824_923, written: 1_796_824_923, running: true, address: "203.0.113.7".into(), port: 7457, quic_port: Some(7842), certificate: "self-signed".into(), passes: 2, ..Status::default() };
        status.online = vec![crate::serve::OnlineEntry { name: "Jolyon".into(), direct: 1, waiting: true, last: 0 }];
        status.mailbox = crate::store::Stats { teams: 1, envelopes: 3, bytes: 5000 };
        let text = status_text(Some(&status), 1_796_824_930);
        assert!(text.contains("is running on 203.0.113.7:7457, since 9 Dec 2026 14:02 UTC"), "{text}");
        assert!(text.contains("Jolyon (direct links: 1)") && text.contains("1 team, 3 envelopes, 5 KB"), "{text}");
        assert!(status_text(Some(&status), 1_796_825_000).contains("isn't running"), "stale");
    }

    #[test]
    fn a_backup_holds_the_settings_passes_and_mailbox() {
        let dir = std::env::temp_dir().join(format!("limoniter-relay-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let data = dir.join("data");
        let config = dir.join("config.toml");
        std::fs::create_dir_all(data.join("teams/team0001")).unwrap();
        std::fs::write(&config, Settings { data: data.clone(), ..Settings::default() }.to_file_text()).unwrap();
        Passes::load(&data).unwrap().make("Jolyon").unwrap();
        std::fs::write(data.join("teams/team0001/00000000000000000001-post-aaaa.json"), "{}").unwrap();
        let file = dir.join("backup.tar.gz");
        let args: Vec<String> = ["backup", file.to_str().unwrap(), "--config", config.to_str().unwrap()].iter().map(|s| s.to_string()).collect();
        assert_eq!(main_with(&args), 0);
        let files = crate::archive::untar(&crate::archive::gunzip(&std::fs::read(&file).unwrap()).unwrap()).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _, _)| n.as_str()).collect();
        let under = |path: &Path| archive_name(path);
        assert!(names.contains(&under(&config).as_str()), "{names:?}");
        assert!(names.contains(&format!("{}/passes.json", under(&data)).as_str()), "{names:?}");
        assert!(names.contains(&format!("{}/teams/team0001/00000000000000000001-post-aaaa.json", under(&data)).as_str()), "{names:?}");
        // The system's own tar reads it as well.
        #[cfg(unix)]
        {
            #[allow(clippy::disallowed_methods)]
            let listed = std::process::Command::new("tar").arg("-tzf").arg(&file).output();
            if let Ok(listed) = listed {
                let text = String::from_utf8_lossy(&listed.stdout);
                assert!(listed.status.success() && text.contains("passes.json"), "{text}");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn uninstall_removes_the_relay_and_keeps_or_removes_its_data() {
        let root = std::env::temp_dir().join(format!("limoniter-relay-uninstall-{}", std::process::id()));
        let make = |keep: bool| {
            let _ = std::fs::remove_dir_all(&root);
            for dir in ["etc/systemd/system", "opt/limoniter-relay", "usr/local/bin", "etc/limoniter-relay", "var/lib/limoniter-relay/teams"] {
                std::fs::create_dir_all(root.join(dir)).unwrap();
            }
            std::fs::write(root.join("etc/systemd/system/limoniter-relay.service"), "[Unit]").unwrap();
            std::fs::write(root.join("opt/limoniter-relay/limoniter-relay"), "program").unwrap();
            std::fs::write(root.join("etc/limoniter-relay/config.toml"), "port = 7457").unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink("/opt/limoniter-relay/limoniter-relay", root.join("usr/local/bin/limoniter-relay")).unwrap();
            // In a folder of its own, not the system's root, only its files are touched: no systemctl, no userdel.
            remove_relay(&Places { root: root.clone() }, &Settings::default(), keep)
        };
        let done = make(true);
        assert!(!root.join("opt/limoniter-relay").exists() && !root.join("etc/systemd/system/limoniter-relay.service").exists());
        assert!(std::fs::symlink_metadata(root.join("usr/local/bin/limoniter-relay")).is_err());
        assert!(root.join("etc/limoniter-relay/config.toml").exists() && root.join("var/lib/limoniter-relay/teams").exists(), "kept: {done:?}");
        make(false);
        assert!(!root.join("etc/limoniter-relay").exists() && !root.join("var/lib/limoniter-relay").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
