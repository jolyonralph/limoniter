//! Small things the rest of the relay shares: hex and Base64, the time, writing a file safely, and the log.

use std::collections::VecDeque;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

/// Base64 in its web-safe form (`-` and `_`, no padding), which goes into a link without escaping.
pub fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// Ordinary Base64 (with `+`, `/` and padding) read back, as minisign's files hold it.
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in text.trim().bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return Err("That isn't Base64.".into()),
        };
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A time as people read it, in UTC: "9 Dec 2026 14:02".
pub fn when(secs: u64) -> String {
    let (y, m, d, hh, mm, _) = civil(secs);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {y} {hh:02}:{mm:02} UTC", MONTHS[(m - 1) as usize])
}

/// Year, month, day, hour, minute and second of a time, in UTC (Howard Hinnant's days-to-civil).
pub fn civil(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, (rest / 3600) as u32, (rest % 3600 / 60) as u32, (rest % 60) as u32)
}

/// Writes a file whole or not at all (a temporary file renamed over it), so a reader never sees half of one.
/// `private` files (passes, keys) can be read by their owner only. When the relay's commands are run as root in a
/// folder that belongs to the relay's own user, the file is given to that user, so the service can still read it.
pub fn write_atomic(path: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    {
        let mut file = std::fs::File::create(&temp)?;
        set_private(&temp, private);
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    give_to_folder_owner(&temp, dir);
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

#[cfg(unix)]
pub fn set_private(path: &Path, private: bool) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(if private { 0o600 } else { 0o644 }));
}

#[cfg(not(unix))]
pub fn set_private(_path: &Path, _private: bool) {}

/// Gives a file to whoever owns the folder it's in (when the relay's commands run as root, its own user).
#[cfg(unix)]
pub fn give_to_folder_owner(path: &Path, dir: &Path) {
    use std::os::unix::fs::MetadataExt;
    if let (Ok(folder), Ok(file)) = (std::fs::metadata(dir), std::fs::metadata(path))
        && (folder.uid(), folder.gid()) != (file.uid(), file.gid())
    {
        let _ = std::os::unix::fs::chown(path, Some(folder.uid()), Some(folder.gid()));
    }
}

#[cfg(not(unix))]
pub fn give_to_folder_owner(_path: &Path, _dir: &Path) {}

/// Makes a folder (and those above it), given to the owner of the folder it's made in.
pub fn make_folder(dir: &Path, private: bool) -> std::io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(if private { 0o700 } else { 0o755 }));
        if let Some(parent) = dir.parent() {
            give_to_folder_owner(dir, parent);
        }
    }
    #[cfg(not(unix))]
    let _ = private;
    Ok(())
}

/// What the relay has done, kept for Limoniter's window (the last few hundred lines) and, for the program, printed
/// to stdout, where systemd's journal or Docker's log picks it up. Nothing secret is ever written here: passes and
/// envelopes never are, only names, sizes and addresses.
#[derive(Clone)]
pub struct Log {
    inner: Arc<Mutex<LogInner>>,
}

struct LogInner {
    lines: VecDeque<String>,
    print: bool,
}

const LOG_KEPT: usize = 300;

impl Log {
    pub fn new(print: bool) -> Log {
        Log { inner: Arc::new(Mutex::new(LogInner { lines: VecDeque::new(), print })) }
    }

    pub fn info(&self, text: impl Into<String>) {
        self.add(6, text.into());
    }

    pub fn warn(&self, text: impl Into<String>) {
        self.add(4, text.into());
    }

    fn add(&self, priority: u8, text: String) {
        let stamped = format!("{} {text}", when(now()));
        let Ok(mut inner) = self.inner.lock() else { return };
        if inner.print {
            // Under systemd the journal stamps each line itself, and reads the <N> at the start as its priority.
            if std::env::var_os("JOURNAL_STREAM").is_some() {
                println!("<{priority}>{text}");
            } else {
                println!("{stamped}");
            }
        }
        if inner.lines.len() >= LOG_KEPT {
            inner.lines.pop_front();
        }
        inner.lines.push_back(stamped);
    }

    pub fn lines(&self) -> Vec<String> {
        self.inner.lock().map(|i| i.lines.iter().cloned().collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_matches_the_standard() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(base64_decode("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(base64_decode("Zm8=").unwrap(), b"fo");
    }

    #[test]
    fn a_time_reads_as_a_date() {
        assert_eq!(civil(0), (1970, 1, 1, 0, 0, 0));
        // 9 December 2026, 14:02:03 UTC.
        assert_eq!(civil(1_796_824_923), (2026, 12, 9, 14, 2, 3));
        assert_eq!(when(1_796_824_923), "9 Dec 2026 14:02 UTC");
        assert_eq!(civil(951_782_400), (2000, 2, 29, 0, 0, 0));
    }
}
