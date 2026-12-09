//! F9 on a Rust project: the Cargo project the file is in is built in release, and once that has gone well its
//! program is started, apart from Limoniter, as `cargo run --release` would but without waiting on it. The build is a
//! task like any other, so what it prints is in the Output panel and its problems are marked in the files open.
//!
//! Limoniter built from its own source is the case this was made for: the copy being worked on starts in a window
//! of its own and with settings of its own (a `portable` file beside it), so it never takes over the installed
//! Limoniter's window or settings. On Windows a program can't be written over while it runs, so a test copy still
//! open from last time is moved aside under another name first, and the build goes ahead; it can be closed when
//! convenient, and what's moved aside is cleared away on a later run once nothing is using it.

use super::*;
use crate::tasks::{Kind, Task};

/// A program to start once its build has finished well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Start {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub folder: PathBuf,
}

/// Whether F9 on this file means the Cargo project's program: Rust source and Cargo's own files. Anything else in
/// the same folders (assembly, BASIC, pictures) keeps F9's usual meaning.
pub(crate) fn is_cargo_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rs")) || matches!(name, "Cargo.toml" | "Cargo.lock")
}

/// The nearest folder above the file (or the file's own) whose Cargo.toml has a `[package]`: the crate it belongs to.
pub(crate) fn crate_folder(file: &Path) -> Option<PathBuf> {
    file.ancestors().skip(1).find(|folder| std::fs::read_to_string(folder.join("Cargo.toml")).is_ok_and(|text| text.parse::<toml::Table>().is_ok_and(|t| t.contains_key("package")))).map(Path::to_path_buf)
}

/// Where Cargo puts what it builds for a crate: `CARGO_TARGET_DIR` if that's set, or else `target` in the topmost
/// folder above it whose Cargo.toml is a `[workspace]`, or else the crate's own `target`.
pub(crate) fn target_folder(crate_folder: &Path, target_dir: Option<&str>) -> PathBuf {
    if let Some(dir) = target_dir.filter(|d| !d.is_empty()) {
        let dir = PathBuf::from(dir);
        return if dir.is_absolute() { dir } else { crate_folder.join(dir) };
    }
    let workspace = crate_folder.ancestors().filter(|folder| std::fs::read_to_string(folder.join("Cargo.toml")).is_ok_and(|text| text.parse::<toml::Table>().is_ok_and(|t| t.contains_key("workspace")))).last();
    workspace.unwrap_or(crate_folder).join("target")
}

/// The name of the program a crate's Cargo.toml builds: its first `[[bin]]`'s name, or the package's. None for a
/// library with nothing to run.
pub(crate) fn program_name(cargo_toml: &str) -> Option<String> {
    let table: toml::Table = cargo_toml.parse().ok()?;
    if let Some(name) = table.get("bin").and_then(|b| b.as_array()).and_then(|bins| bins.first()).and_then(|b| b.get("name")).and_then(|n| n.as_str()) {
        return Some(name.to_string());
    }
    table.get("package").and_then(|p| p.get("name")).and_then(|n| n.as_str()).map(str::to_string)
}

/// The program's file in `target/release`, as this system names it.
pub(crate) fn program_path(target: &Path, name: &str) -> PathBuf {
    target.join("release").join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// What the program is started with: Limoniter built from its own source opens a window of its own rather than
/// handing itself to the installed one's.
pub(crate) fn start_args(name: &str) -> Vec<String> {
    if name == "limoniter" { vec!["--new-window".to_string()] } else { Vec::new() }
}

/// The name a program still running is moved aside to: beside it, numbered so that an older one still open isn't
/// in the way.
pub(crate) fn aside_name(program: &Path, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let stem = program.file_stem().and_then(|s| s.to_str()).unwrap_or("program");
    let suffix = program.extension().and_then(|e| e.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    (1..).map(|n| program.with_file_name(format!("{stem}-still-running-{n}{suffix}"))).find(|p| !taken(p)).expect("a free name")
}

/// Programs moved aside before, beside this one, which may now be gone.
fn moved_aside(program: &Path) -> Vec<PathBuf> {
    let (Some(folder), Some(stem)) = (program.parent(), program.file_stem().and_then(|s| s.to_str())) else {
        return Vec::new();
    };
    let start = format!("{stem}-still-running-");
    std::fs::read_dir(folder).map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&start))).collect()).unwrap_or_default()
}

/// On Windows, whether the program is running now: a running program can't be opened to be written.
fn in_use(program: &Path) -> bool {
    cfg!(windows) && program.is_file() && std::fs::OpenOptions::new().write(true).open(program).is_err()
}

impl Limoniter {
    /// F9 on Rust source or Cargo's own files: builds the crate in release and starts its program. False when the
    /// file in front isn't one, so F9 goes on as usual.
    pub(super) fn run_cargo_project(&mut self) -> bool {
        let Some(path) = self.docs.get(self.active).and_then(|d| d.path.clone()) else {
            return false;
        };
        if !is_cargo_file(&path) {
            return false;
        }
        let Some(folder) = crate_folder(&path) else {
            return false;
        };
        let Some(name) = std::fs::read_to_string(folder.join("Cargo.toml")).ok().as_deref().and_then(program_name) else {
            self.message("Run", crate::i18n::tf!("{} has no program to run: its Cargo.toml names no package or [[bin]].", folder.display()));
            return true;
        };
        let target = target_folder(&folder, std::env::var("CARGO_TARGET_DIR").ok().as_deref());
        let program = program_path(&target, &name);
        // Said in the Output panel after the build's own first line, which clears what was there.
        let mut notes = Vec::new();
        // What was moved aside before and has since been closed is cleared away.
        for old in moved_aside(&program) {
            let _ = std::fs::remove_file(old);
        }
        if in_use(&program) {
            let aside = aside_name(&program, Path::exists);
            match std::fs::rename(&program, &aside) {
                Ok(()) => notes.push(crate::i18n::tf!("{} is still running, so it was moved aside as {} for the build to go ahead. Close it when you like.", program.display(), aside.display())),
                Err(e) => {
                    self.message("Run", crate::i18n::tf!("{} is still running and couldn't be moved aside, so it can't be built again until it's closed.\n\n{e}", program.display()));
                    return true;
                }
            }
        }
        if name == "limoniter" {
            // Its own settings, beside it, so the copy being tested never changes the installed Limoniter's.
            let portable = program.with_file_name(crate::settings::PORTABLE_FILE);
            if !portable.exists() && std::fs::create_dir_all(program.with_file_name("")).and_then(|()| std::fs::write(&portable, b"")).is_ok() {
                notes.push(crate::i18n::tf!("Made {}, so the Limoniter being built keeps settings of its own.", portable.display()));
            }
        }
        let start = Start { program, args: start_args(&name), folder: folder.clone() };
        self.run_task_in(Task { name: "cargo build --release".into(), command: "cargo build --release".into(), kind: Kind::Build }, folder, Some(start));
        for note in notes {
            self.script_print(note, false);
        }
        true
    }

    /// Starts what a build made, apart from Limoniter (not waited on), saying so in the Output panel.
    pub(super) fn start_built_program(&mut self, start: &Start) {
        let started = crate::platform::command(&start.program).args(&start.args).current_dir(&start.folder).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
        match started {
            Ok(_) => self.script_print(crate::i18n::tf!("Started {}.", start.program.display()), false),
            Err(e) => self.script_print(crate::i18n::tf!("Couldn't start {}: {e}", start.program.display()), false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-cargo-run-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rust_files_and_cargos_own_mean_the_project_and_nothing_else_does() {
        for yes in ["src/main.rs", "build.rs", "Cargo.toml", "Cargo.lock", "x/LIB.RS"] {
            assert!(is_cargo_file(Path::new(yes)), "{yes}");
        }
        for no in ["demo.asm", "game.bas", "notes.md", "rustfmt.toml", "picture.iff"] {
            assert!(!is_cargo_file(Path::new(no)), "{no}");
        }
    }

    #[test]
    fn the_crate_is_the_nearest_folder_with_a_package() {
        let root = scratch("crate");
        std::fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = [\"app\"]\n").unwrap();
        std::fs::create_dir_all(root.join("app/src/deep")).unwrap();
        std::fs::write(root.join("app/Cargo.toml"), "[package]\nname = \"thing\"\n").unwrap();
        let file = root.join("app/src/deep/mod.rs");
        assert_eq!(crate_folder(&file), Some(root.join("app")));
        // A workspace's builds go in the workspace's target, unless CARGO_TARGET_DIR says otherwise.
        assert_eq!(target_folder(&root.join("app"), None), root.join("target"));
        assert_eq!(target_folder(&root.join("app"), Some("out")), root.join("app/out"));
        assert_eq!(target_folder(&root.join("app"), Some("")), root.join("target"));
        // Outside any crate, nothing.
        assert_eq!(crate_folder(&root.join("loose.rs")), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_crate_on_its_own_builds_into_its_own_target() {
        let root = scratch("alone");
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"alone\"\n").unwrap();
        assert_eq!(target_folder(&root, None), root.join("target"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_program_is_the_first_bin_or_the_package() {
        assert_eq!(program_name("[package]\nname = \"limoniter\"\n").as_deref(), Some("limoniter"));
        assert_eq!(program_name("[package]\nname = \"pkg\"\n\n[[bin]]\nname = \"tool\"\npath = \"src/tool.rs\"\n").as_deref(), Some("tool"));
        assert_eq!(program_name("[workspace]\nmembers = []\n"), None);
        assert_eq!(program_name("not toml ["), None);
        let path = program_path(Path::new("t"), "limoniter");
        assert_eq!(path, Path::new("t").join("release").join(format!("limoniter{}", std::env::consts::EXE_SUFFIX)));
    }

    #[test]
    fn limoniter_itself_opens_a_window_of_its_own_and_others_start_plainly() {
        assert_eq!(start_args("limoniter"), ["--new-window"]);
        assert!(start_args("tool").is_empty());
    }

    #[test]
    fn a_program_still_running_is_moved_aside_to_a_free_name() {
        let taken = [PathBuf::from("rel/limoniter-still-running-1.exe")];
        let aside = aside_name(Path::new("rel/limoniter.exe"), |p| taken.iter().any(|t| t == p));
        assert_eq!(aside, Path::new("rel/limoniter-still-running-2.exe"));
        assert_eq!(aside_name(Path::new("rel/tool"), |_| false), Path::new("rel/tool-still-running-1"));
    }

    #[test]
    fn what_was_moved_aside_is_found_for_clearing_away() {
        let root = scratch("aside");
        for name in ["limoniter-still-running-1.exe", "limoniter-still-running-2.exe", "limoniter.exe", "other.exe"] {
            std::fs::write(root.join(name), b"").unwrap();
        }
        let mut found: Vec<String> = moved_aside(&root.join("limoniter.exe")).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        found.sort();
        assert_eq!(found, ["limoniter-still-running-1.exe", "limoniter-still-running-2.exe"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn f9_on_rust_source_builds_in_release_and_starts_the_program_after() {
        let root = scratch("f9");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
        let file = root.join("src/main.rs");
        std::fs::write(&file, "fn main() {}\n").unwrap();
        let (mut app, _ctx) = app_with("");
        assert!(app.open_path(&file));
        assert!(app.run_cargo_project(), "a Rust file in a crate is the project's");
        let run = app.task_run.as_ref().expect("the build runs as a task");
        assert_eq!(run.task.command, "cargo build --release");
        assert_eq!(run.folder, root);
        let start = run.then.as_ref().expect("the program waits for the build");
        assert_eq!(start.program, program_path(&root.join("target"), "demo"));
        assert!(start.args.is_empty());
        app.stop_tool();
        let _ = std::fs::remove_dir_all(&root);
    }
}
