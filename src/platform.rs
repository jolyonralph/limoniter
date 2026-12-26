//! The few things done differently on Windows, macOS and Linux: running a command line, stopping it and what it
//! started, and handing a file or folder to the system's own file manager or usual program.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The version as people are shown it: a preview says which it is, from LIMONITER_PREVIEW when it was built.
pub const VERSION_SHOWN: &str = match option_env!("LIMONITER_PREVIEW") {
    Some(name) => name,
    None => env!("CARGO_PKG_VERSION"),
};

/// For tests that run an emulator as a reference: a command whose program can't reach a display, so it opens no
/// window. SDL programs such as MAME open one even with `-video none`, and on a desktop (or under WSLg) each
/// one takes the keyboard focus. Their snapshots and recordings are made all the same.
#[cfg(test)]
pub fn headless(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = command(program);
    command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env("SDL_VIDEODRIVER", "dummy").env("SDL_AUDIODRIVER", "dummy");
    command
}

/// On Windows, a program named without an ending (`intelephense`, `prettier`, `npm`) that's a `.cmd` or `.bat` on
/// the PATH, as npm installs them, is started by its whole path: Windows by itself looks only for an `.exe`, so it
/// said "program not found". The PATH's folders are taken in order, and an `.exe` in a folder wins.
#[cfg(windows)]
fn batch_on_path(program: &std::ffi::OsStr) -> Option<std::path::PathBuf> {
    batch_in(program, &std::env::var_os("PATH")?)
}

/// As `batch_on_path`, in the folders of a PATH given.
#[cfg(windows)]
fn batch_in(program: &std::ffi::OsStr, paths: &std::ffi::OsStr) -> Option<std::path::PathBuf> {
    let named = Path::new(program);
    if named.extension().is_some() || named.components().count() != 1 {
        return None;
    }
    for dir in std::env::split_paths(paths) {
        if dir.join(named).with_extension("exe").is_file() || dir.join(named).with_extension("com").is_file() {
            return None;
        }
        if let Some(found) = ["cmd", "bat"].iter().map(|e| dir.join(named).with_extension(e)).find(|p| p.is_file()) {
            return Some(found);
        }
    }
    None
}

/// Starts making a command to run `program`. On Windows a console program started without a window of its own
/// gets a new console, which flashes on the screen and takes the keyboard focus, so this asks for none. Every
/// program Limoniter starts, apart from those meant to be seen in a console, should be started through this.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg(windows)]
    let program = batch_on_path(program.as_ref()).map_or_else(|| program.as_ref().to_os_string(), std::path::PathBuf::into_os_string);
    #[allow(clippy::disallowed_methods)] // The one place a command is made.
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW. It does nothing to programs with windows of their own.
        command.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = &mut command;
    command
}

/// A command line, run as the system's shell runs one: cmd on Windows, sh elsewhere. No window of its own.
pub fn shell_command(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = command("cmd");
        // /S keeps the line exactly as typed, quotes and all.
        command.raw_arg(format!("/D /S /C \"{line}\""));
        command
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        let mut command = command("sh");
        command.arg("-c").arg(line);
        // A group of its own, so that stopping it stops whatever it started too.
        command.process_group(0);
        command
    }
}

/// Ends a process and everything it started.
pub fn kill_tree(process: u32) {
    #[cfg(windows)]
    let mut command = {
        let mut command = command("taskkill");
        command.args(["/T", "/F", "/PID", &process.to_string()]);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = command("kill");
        command.args(["-KILL", "--", &format!("-{process}")]);
        command
    };
    let _ = command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
}

/// What the system's file manager is called, for menus and messages.
pub const FILE_MANAGER: &str = if cfg!(windows) {
    "Explorer"
} else if cfg!(target_os = "macos") {
    "Finder"
} else {
    "the file manager"
};

/// The menu item that shows the file in the file manager.
pub const SHOW_IN_FILE_MANAGER: &str = if cfg!(windows) {
    "Show in Explorer"
} else if cfg!(target_os = "macos") {
    "Show in Finder"
} else {
    "Show in the file manager"
};

/// Where a kept password goes.
pub const CREDENTIAL_STORE: &str = if cfg!(windows) {
    "Windows Credential Manager"
} else if cfg!(target_os = "macos") {
    "the macOS keychain"
} else {
    "the system's keyring"
};

/// What runs a command line, in words.
pub const SHELL_NAME: &str = if cfg!(windows) { "the Command Prompt" } else { "the shell (sh)" };

/// A path made whole (links followed, `..` gone) in the form other programs take. Windows' own `canonicalize` gives
/// `\\?\C:\…`, which Git and most programs refuse, so that's taken off again.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    Ok(without_verbatim(&std::fs::canonicalize(path)?))
}

/// A path without Windows' `\\?\` (or `\\?\UNC\`) at the start; any other path as it is.
pub fn without_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}


/// Opens a folder in the file manager.
pub fn open_folder(folder: &Path) -> Result<(), String> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    command(program).arg(folder).spawn().map(|_| ()).map_err(|e| crate::i18n::tf!("Couldn't open {FILE_MANAGER}.\n\n{e}"))
}

/// Shows a file in the file manager, selected where it can be.
pub fn reveal(file: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = command("explorer");
        command.raw_arg(format!("/select,\"{}\"", file.display()));
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = command("open");
        command.arg("-R").arg(file);
        command
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut command = {
        // Most Linux file managers can't be asked to select a file, so its folder is opened.
        let mut command = command("xdg-open");
        command.arg(file.parent().unwrap_or(file));
        command
    };
    command.spawn().map(|_| ()).map_err(|e| crate::i18n::tf!("Couldn't open {FILE_MANAGER}.\n\n{e}"))
}

/// Opens a web page in the system's browser.
pub fn open_web_page(address: &str) -> Result<(), String> {
    // A test never opens a browser.
    if cfg!(test) {
        return Ok(());
    }
    #[cfg(windows)]
    let mut command = {
        let mut command = command("rundll32");
        command.args(["url.dll,FileProtocolHandler", address]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = command("open");
        command.arg(address);
        command
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut command = {
        let mut command = command("xdg-open");
        command.arg(address);
        command
    };
    command.spawn().map(|_| ()).map_err(|e| crate::i18n::tf!("Couldn't open the browser.\n\n{e}"))
}

/// Opens a file in the program the system uses for its kind.
#[cfg(not(windows))]
pub fn open_with_default(file: &Path) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let status = command(program).arg(file).status().map_err(|e| crate::i18n::tf!("Couldn't ask the system to open it.\n\n{e}"))?;
    if status.success() { Ok(()) } else { Err(crate::i18n::tr("The system has no program set to open this kind of file.").into()) }
}

/// Whether this is the Microsoft Store's Limoniter: a packaged app, installed under WindowsApps. Its file types are
/// declared by its package, and anything it wrote to the registry itself would be kept to the package.
pub fn from_store() -> bool {
    cfg!(windows) && std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().to_lowercase().contains("\\windowsapps\\"))
}

/// Where the mouse is on the screen, in pixels, asked of the system. Windows doesn't tell a window where the mouse is
/// while files from another program are dragged over it, so a drop asks this instead. None where it can't be asked.
pub fn mouse_on_screen() -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        let mut at = windows::Win32::Foundation::POINT::default();
        // SAFETY: GetCursorPos only writes the POINT it's given, which lives on this stack for the whole call.
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut at) }.ok()?;
        Some((at.x, at.y))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// A place on the screen in pixels as a place in the window, in egui's points: the window's inside starts at `inner`
/// (points on the screen, as egui keeps it) and there are `pixels_per_point` pixels to a point.
pub fn screen_to_window(pixels: (i32, i32), inner: eframe::egui::Rect, pixels_per_point: f32) -> eframe::egui::Pos2 {
    let ppp = pixels_per_point.max(0.01);
    eframe::egui::pos2(pixels.0 as f32 / ppp - inner.min.x, pixels.1 as f32 / ppp - inner.min.y)
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_long_path_marks_are_taken_off() {
        use std::path::{Path, PathBuf};
        assert_eq!(super::without_verbatim(Path::new(r"\\?\C:\Users\a\x")), PathBuf::from(r"C:\Users\a\x"));
        assert_eq!(super::without_verbatim(Path::new(r"\\?\UNC\server\share\x")), PathBuf::from(r"\\server\share\x"));
        assert_eq!(super::without_verbatim(Path::new("/home/a/x")), PathBuf::from("/home/a/x"));
    }

    #[test]
    fn a_place_on_the_screen_is_found_in_the_window_at_any_scale() {
        // The window's inside at (100, 50) points; at 1.5 pixels a point, pixel (300, 150) is point (200, 100) on the
        // screen, so (100, 50) in the window.
        use eframe::egui::{Rect, pos2, vec2};
        let inner = Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0));
        assert_eq!(super::screen_to_window((300, 150), inner, 1.5), pos2(100.0, 50.0));
        assert_eq!(super::screen_to_window((100, 50), inner, 1.0), pos2(0.0, 0.0));
    }

    #[cfg(windows)]
    #[test]
    fn a_batch_file_on_the_path_is_found_and_an_exe_wins() {
        let dir = std::env::temp_dir().join(format!("limoniter-batch-{}", std::process::id()));
        let (first, second) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(second.join("tool.cmd"), "@echo off").unwrap();
        let paths = std::env::join_paths([&first, &second]).unwrap();
        assert_eq!(super::batch_in("tool".as_ref(), &paths), Some(second.join("tool.cmd")));
        assert_eq!(super::batch_in("tool.cmd".as_ref(), &paths), None, "a name with its ending is left alone");
        std::fs::write(first.join("tool.exe"), "").unwrap();
        assert_eq!(super::batch_in("tool".as_ref(), &paths), None, "an .exe earlier on the PATH wins");
        let _ = std::fs::remove_dir_all(dir);
    }

    use super::*;

    #[test]
    fn a_command_is_made_for_the_program() {
        let command = command("some-program");
        assert_eq!(command.get_program(), "some-program");
    }

    #[test]
    fn a_command_has_no_console_window_on_windows() {
        // The creation flags can't be read back, so this runs a console program and checks it still works.
        let output = command(if cfg!(windows) { "cmd" } else { "true" }).args(if cfg!(windows) { vec!["/C", "exit 0"] } else { vec![] }).output().unwrap();
        assert!(output.status.success());
    }

    #[test]
    fn a_command_line_runs_in_the_systems_shell() {
        let output = shell_command("echo one && echo two").output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout).replace('\r', "");
        assert_eq!(text.split_whitespace().collect::<Vec<_>>(), ["one", "two"]);
    }

    #[test]
    fn stopping_a_command_stops_what_it_started() {
        let line = if cfg!(windows) { "ping -n 30 127.0.0.1" } else { "sleep 30; sleep 30" };
        let mut child = shell_command(line).stdout(std::process::Stdio::null()).spawn().unwrap();
        let began = std::time::Instant::now();
        kill_tree(child.id());
        child.wait().unwrap();
        assert!(began.elapsed() < std::time::Duration::from_secs(10));
    }
}
