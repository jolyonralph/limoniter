//! My uncommitted changes as line ranges, for the team: worked out from `git diff -U0 HEAD`, sent so the others see
//! which files I'm changing (automatic flags) and where their changes and mine overlap, before anyone pushes. Only
//! the line numbers travel, never the text.
//!
//! The ranges are in the file as it was at my `HEAD`, so two people's can be compared. To mark someone else's
//! ranges in my copy (which has my own changes in it), they're moved by my own hunks: `to_mine`.

use crate::team::Changed;
use std::collections::BTreeMap;
use std::path::Path;

/// One hunk of a diff with no context: lines `old_start..` (`old_len` of them) at `HEAD` became `new_len` lines at
/// `new_start` in the working copy. A length of 0 means lines were put in after `old_start`, or taken out before
/// `new_start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
}

/// "12,3" or "12" (one line).
fn start_and_len(text: &str) -> Option<(u32, u32)> {
    let text = text.trim_start_matches(['-', '+']);
    match text.split_once(',') {
        Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

/// A path as `git diff` writes it after `a/` or `b/`, quoted when it has unusual characters.
fn diff_path(text: &str, prefix: &str) -> Option<String> {
    let text = text.trim_end();
    if text == "/dev/null" {
        return None;
    }
    let unquoted = match text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(inner) => inner.replace("\\\"", "\"").replace("\\\\", "\\").replace("\\t", "\t"),
        None => text.to_string(),
    };
    Some(unquoted.strip_prefix(prefix).unwrap_or(&unquoted).to_string())
}

/// Reads `git diff -U0` output: each file's hunks, by its path (the new one, or the old for a file deleted). A
/// binary file, or one only renamed or changed in mode, has no hunks but is still listed.
pub fn parse_diff(text: &str) -> BTreeMap<String, Vec<Hunk>> {
    let mut files: BTreeMap<String, Vec<Hunk>> = BTreeMap::new();
    let mut old_path: Option<String> = None;
    let mut current: Option<String> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            // The b/ side, as a start, in case there's no --- and +++ (a binary file).
            let b = rest.rfind(" b/").map(|at| &rest[at + 1..]).or_else(|| rest.rfind(" \"b/").map(|at| &rest[at + 1..]));
            current = b.and_then(|b| diff_path(b, "b/"));
            old_path = None;
            if let Some(path) = &current {
                files.entry(path.clone()).or_default();
            }
        } else if let Some(rest) = line.strip_prefix("--- ") {
            old_path = diff_path(rest, "a/");
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            let new = diff_path(rest, "b/").or_else(|| old_path.clone());
            if let (Some(before), Some(after)) = (&current, &new)
                && before != after
            {
                if files.get(before).is_some_and(Vec::is_empty) {
                    files.remove(before);
                }
                files.entry(after.clone()).or_default();
            }
            current = new;
        } else if let Some(rest) = line.strip_prefix("@@ ") {
            let mut parts = rest.split_whitespace();
            let (Some(old), Some(new)) = (parts.next().and_then(start_and_len), parts.next().and_then(start_and_len)) else { continue };
            if let Some(path) = &current {
                files.entry(path.clone()).or_default().push(Hunk { old_start: old.0, old_len: old.1, new_start: new.0, new_len: new.1 });
            }
        }
    }
    files
}

/// The lines at `HEAD` each hunk touches, 1-based and inclusive. Lines put in between two lines touch both.
pub fn ranges(hunks: &[Hunk]) -> Vec<(u32, u32)> {
    hunks.iter().map(|h| if h.old_len == 0 { (h.old_start.max(1), (h.old_start + 1).max(1)) } else { (h.old_start, h.old_start + h.old_len - 1) }).collect()
}

/// What's sent to the team: each changed file's ranges, from my `HEAD`.
pub fn to_changed(base: &str, files: &BTreeMap<String, Vec<Hunk>>) -> Vec<Changed> {
    files.iter().map(|(path, hunks)| Changed { path: path.clone(), by: String::new(), lines: ranges(hunks), base: base.to_string() }).collect()
}

/// Where a line at `HEAD` is in my copy now, moved by my own hunks. A line inside one of my hunks goes to the
/// matching place in what I wrote there.
pub fn line_in_mine(line: u32, mine: &[Hunk]) -> u32 {
    let mut shift: i64 = 0;
    let mut sorted = mine.to_vec();
    sorted.sort_by_key(|h| h.old_start);
    for h in sorted {
        if h.old_len == 0 {
            // Lines put in after old_start.
            if line > h.old_start {
                shift += i64::from(h.new_len);
                continue;
            }
            break;
        }
        let old_end = h.old_start + h.old_len - 1;
        if line > old_end {
            shift += i64::from(h.new_len) - i64::from(h.old_len);
        } else if line >= h.old_start {
            let into = (line - h.old_start).min(h.new_len.saturating_sub(1));
            return (h.new_start + into).max(1);
        } else {
            break;
        }
    }
    (i64::from(line) + shift).max(1) as u32
}

/// Someone else's range (at `HEAD`) as lines of my copy.
pub fn to_mine(range: (u32, u32), mine: &[Hunk]) -> (u32, u32) {
    let (a, b) = (line_in_mine(range.0, mine), line_in_mine(range.1, mine));
    (a.min(b), a.max(b))
}

/// The commit my changes are against, and each changed file's hunks.
pub type Mine = (String, BTreeMap<String, Vec<Hunk>>);

/// What my uncommitted changes are now: the commit they're against and each file's hunks. A repository with no
/// commit yet has nothing to compare with, so nothing.
pub fn read(root: &Path) -> Result<Mine, String> {
    let Ok(head) = crate::git::run(root, &["rev-parse", "--verify", "-q", "HEAD"]) else { return Ok((String::new(), BTreeMap::new())) };
    let base = head.trim().to_string();
    if base.is_empty() {
        return Ok((base, BTreeMap::new()));
    }
    let diff = crate::git::run(root, &["diff", "-U0", "--no-ext-diff", "--no-renames", "--src-prefix=a/", "--dst-prefix=b/", "HEAD"])?;
    Ok((base, parse_diff(&diff)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/app.rs b/src/app.rs
index 1111111..2222222 100644
--- a/src/app.rs
+++ b/src/app.rs
@@ -10,0 +11,2 @@ fn a() {
+one
+two
@@ -40,3 +42 @@ fn b() {
-x
-y
-z
+w
@@ -4000,101 +4000,101 @@
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
--- a/gone.txt
+++ /dev/null
@@ -1,2 +0,0 @@
-a
-b
diff --git a/pic.png b/pic.png
index 3..4 100644
Binary files a/pic.png and b/pic.png differ
diff --git \"a/with space.rs\" \"b/with space.rs\"
--- \"a/with space.rs\"
+++ \"b/with space.rs\"
@@ -5 +5 @@
-p
+q
";

    #[test]
    fn a_zero_context_diff_becomes_ranges_at_head() {
        let files = parse_diff(DIFF);
        assert_eq!(files.keys().collect::<Vec<_>>(), ["gone.txt", "pic.png", "src/app.rs", "with space.rs"]);
        let app = &files["src/app.rs"];
        assert_eq!(app[0], Hunk { old_start: 10, old_len: 0, new_start: 11, new_len: 2 });
        assert_eq!(app[1], Hunk { old_start: 40, old_len: 3, new_start: 42, new_len: 1 });
        assert_eq!(ranges(app), [(10, 11), (40, 42), (4000, 4100)]);
        assert_eq!(ranges(&files["gone.txt"]), [(1, 2)]);
        assert!(files["pic.png"].is_empty(), "a binary file is changed, with no lines to say");
        assert_eq!(ranges(&files["with space.rs"]), [(5, 5)]);
        let changed = to_changed("abc", &files);
        assert_eq!(changed.len(), 4);
        assert!(changed.iter().all(|c| c.base == "abc" && c.by.is_empty()));
    }

    #[test]
    fn someone_else_s_lines_are_moved_past_my_own_changes() {
        // I put two lines in after line 10 and made lines 40–42 into one.
        let mine = parse_diff(DIFF)["src/app.rs"].clone();
        assert_eq!(line_in_mine(5, &mine), 5, "before my changes, nothing moves");
        assert_eq!(line_in_mine(20, &mine), 22, "after the two lines put in");
        assert_eq!(line_in_mine(41, &mine), 42, "inside a hunk of mine, to what I wrote there");
        assert_eq!(line_in_mine(50, &mine), 50, "two put in, two taken out");
        assert_eq!(to_mine((20, 41), &mine), (22, 42));
    }

    #[cfg(unix)]
    #[test]
    fn a_real_repository_s_changes_are_read_and_overlaps_found() {
        let root = std::env::temp_dir().join(format!("limoniter-team-changes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| crate::git::run(&root, args).unwrap();
        // Nothing committed yet: nothing to say.
        git(&["init", "-q"]);
        assert!(read(&root).unwrap().1.is_empty());
        git(&["config", "user.email", "j@example.com"]);
        git(&["config", "user.name", "J"]);
        let lines: Vec<String> = (1..=30).map(|n| format!("line {n}")).collect();
        std::fs::write(root.join("a.txt"), lines.join("\n") + "\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "one"]);
        let mut edited = lines.clone();
        edited[11] = "changed 12".into();
        edited[12] = "changed 13".into();
        std::fs::write(root.join("a.txt"), edited.join("\n") + "\n").unwrap();
        let (base, files) = read(&root).unwrap();
        assert_eq!(base, git(&["rev-parse", "HEAD"]).trim());
        assert_eq!(ranges(&files["a.txt"]), [(12, 13)]);
        // Mine against Pavel's, as the team sees them.
        let mut team = crate::team::Team::loopback("T", crate::team::Member { id: "j".into(), name: "J".into(), colour: 0, utc_offset: 0 }, vec![crate::team::Member { id: "p".into(), name: "Pavel".into(), colour: 0, utc_offset: 0 }]);
        team.act(crate::team::Action::Changed(to_changed(&base, &files)));
        team.pretend("p", crate::team::Action::Changed(vec![Changed { path: "a.txt".into(), by: String::new(), lines: vec![(13, 20)], base: base.clone() }]));
        assert_eq!(team.state.overlaps("a.txt"), vec![("p".to_string(), (13, 20), (12, 13))]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
