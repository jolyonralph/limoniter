//! Git for a repository that lives inside WSL, opened from Windows as `\\wsl.localhost\Ubuntu\home\a\site`. Git for
//! Windows is slow over that network path and sees every file as changed, so that distribution's own git is run
//! there instead (`wsl.exe -d Ubuntu --cd /home/a/site git ...`), as the AI agents panel runs its tools. What
//! git prints that is a path is turned back into a Windows path. This part is plain text work and is tested on
//! every computer; only the starting of `wsl.exe` is Windows'.

use std::path::{Path, PathBuf};

/// The distribution and the folder in it (as Linux writes it), when a Windows path is inside WSL.
pub fn place(folder: &str) -> Option<(String, String)> {
    // Either slash: `//wsl.localhost/Ubuntu/...`, as a project file writes it, is the same place, and was once missed,
    // so Windows' own git crawled the repository through the share instead.
    let folder = folder.replace('/', "\\");
    let rest = folder.strip_prefix("\\\\wsl.localhost\\").or_else(|| folder.strip_prefix("\\\\wsl$\\"))?;
    // Windows' own spelling of the prefix for a long path, `\\?\UNC\wsl$\...`, is handled by the caller's path.
    let (distribution, inside) = rest.split_once('\\').unwrap_or((rest, ""));
    if distribution.is_empty() {
        return None;
    }
    let linux = format!("/{}", inside.trim_matches('\\').replace('\\', "/"));
    Some((distribution.to_string(), linux))
}

/// Like `place`, for a path as Windows gives it, which may have the long-path prefix `\\?\UNC\`.
pub fn place_of(path: &Path) -> Option<(String, String)> {
    let text = path.to_string_lossy().replace('/', "\\");
    let plain = text.strip_prefix("\\\\?\\UNC\\").map_or_else(|| text.to_string(), |rest| format!("\\\\{rest}"));
    place(&plain)
}

/// What goes on `wsl.exe`'s command line before git's own arguments: the distribution, the folder, the settings
/// handed over as the environment (WSL doesn't carry Windows' environment variables across), and git itself.
/// `--exec` runs git directly, with no shell between, so no argument is read twice.
pub fn prefix(distribution: &str, linux_folder: &str, environment: &[(&str, &str)]) -> Vec<String> {
    let mut args: Vec<String> = ["-d", distribution, "--cd", linux_folder, "--exec"].map(String::from).to_vec();
    if !environment.is_empty() {
        args.push("env".into());
        args.extend(environment.iter().map(|(key, value)| format!("{key}={value}")));
    }
    args.push("git".into());
    args
}

/// A path git printed in WSL, as Windows writes it. A path that isn't absolute is relative to `root`, so it's
/// joined on as it was.
pub fn windows_path(root: &Path, distribution: &str, printed: &str) -> PathBuf {
    if printed.starts_with('/') {
        PathBuf::from(crate::claude_ide::from_wsl(printed, distribution))
    } else {
        root.join(printed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wsl_folder_is_found_in_either_spelling() {
        assert_eq!(place("\\\\wsl.localhost\\Ubuntu\\home\\a\\site"), Some(("Ubuntu".into(), "/home/a/site".into())));
        assert_eq!(place("\\\\wsl$\\Debian\\srv"), Some(("Debian".into(), "/srv".into())));
        assert_eq!(place("\\\\wsl$\\Debian"), Some(("Debian".into(), "/".into())));
        assert_eq!(place("\\\\wsl.localhost\\Ubuntu\\home\\a\\"), Some(("Ubuntu".into(), "/home/a".into())));
        assert_eq!(place("C:\\Users\\a\\site"), None);
        assert_eq!(place("\\\\server\\share\\x"), None);
        assert_eq!(place("/home/a"), None);
        assert_eq!(place_of(Path::new("\\\\?\\UNC\\wsl.localhost\\Ubuntu\\home\\a")), Some(("Ubuntu".into(), "/home/a".into())));
        // With forward slashes, or both, as a project file writes its root and Windows reads it back.
        assert_eq!(place("//wsl.localhost/Ubuntu/big/www/site"), Some(("Ubuntu".into(), "/big/www/site".into())));
        assert_eq!(place("//wsl.localhost/Ubuntu\\big\\www\\site"), Some(("Ubuntu".into(), "/big/www/site".into())));
        assert_eq!(place_of(Path::new("//wsl$/Debian/srv")), Some(("Debian".into(), "/srv".into())));
        assert_eq!(place("//server/share/x"), None);
    }

    #[test]
    fn the_command_line_runs_that_distributions_git_in_the_folder() {
        assert_eq!(prefix("Ubuntu", "/home/a/site", &[]), ["-d", "Ubuntu", "--cd", "/home/a/site", "--exec", "git"]);
        assert_eq!(
            prefix("Ubuntu", "/srv/my site", &[("GIT_TERMINAL_PROMPT", "0"), ("GIT_OPTIONAL_LOCKS", "0")]),
            ["-d", "Ubuntu", "--cd", "/srv/my site", "--exec", "env", "GIT_TERMINAL_PROMPT=0", "GIT_OPTIONAL_LOCKS=0", "git"],
            "a folder with a space is one argument, as it is not read by a shell"
        );
    }

    #[test]
    fn paths_git_prints_come_back_as_windows_paths() {
        let root = Path::new("\\\\wsl.localhost\\Ubuntu\\home\\a\\site");
        assert_eq!(windows_path(root, "Ubuntu", "/home/a/site/.git"), PathBuf::from("\\\\wsl.localhost\\Ubuntu\\home\\a\\site\\.git"));
        assert_eq!(windows_path(root, "Ubuntu", "/mnt/c/Users/a/x"), PathBuf::from("C:\\Users\\a\\x"));
        assert_eq!(windows_path(root, "Ubuntu", ".git"), root.join(".git"));
    }
}
