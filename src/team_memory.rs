//! A team's shared memory: facts about the project worth every member (and every member's agents) knowing, one a
//! file in `.limoniter/memory/`, committed with the code like anything else.
//!
//! Each fact is a small Markdown file with a few lines of frontmatter (its name, a one-line description, who wrote
//! it and when). `MEMORY.md` beside them is an index, kept in step with them. Claude Code reads it through a line
//! in `CLAUDE.md` that imports it; Codex reads `AGENTS.md` and may not follow imports, so the index is copied into
//! a marked block there instead. Both are added only once the person has agreed.
//!
//! A fact written here travels to the others at once (`Action::Memory`), so they have it before the commit does.
//! One that arrives is written into the folder, unless the person has edited that file themselves and not yet
//! committed it: then theirs is kept apart, beside it, for the person to choose between. Nothing here draws
//! anything; the Memory panel (`team_memory_panel.rs`) and the agents' `remember` tool use it.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Where the facts are, inside the repository.
pub const FOLDER: &str = ".limoniter/memory";
/// The index of them, in the same folder.
pub const INDEX: &str = "MEMORY.md";
/// Where a fact that arrived while the person had their own edits is kept, inside the folder. It ignores itself
/// in Git, so a copy kept apart is never committed by accident.
pub const KEPT_APART: &str = "kept-apart";
/// The line in `CLAUDE.md` that has Claude Code read the index.
pub const CLAUDE_LINE: &str = "@.limoniter/memory/MEMORY.md";
/// The marks round the index in `AGENTS.md`, for Codex.
pub const BLOCK_START: &str = "<!-- limoniter-memory -->";
pub const BLOCK_END: &str = "<!-- /limoniter-memory -->";

/// One fact.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Entry {
    /// Its file's name in the folder ("build-needs-nasm.md").
    pub file: String,
    pub name: String,
    pub description: String,
    pub by: String,
    /// When it was written, as "2026-12-09 18:40".
    pub date: String,
    pub text: String,
}

/// The folder of facts in a repository.
pub fn folder(root: &Path) -> PathBuf {
    root.join(FOLDER)
}

/// A file name from a fact's name: small letters, digits and dashes, and never empty.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 60 {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "memory".to_string() } else { out }
}

/// Whether a name is one a fact's file may have: a plain name in the folder, ending .md, and not the index. A name
/// that came from another computer is checked with this before anything is written, so it can't reach outside.
pub fn is_fact_file(file: &str) -> bool {
    let plain = !file.is_empty() && !file.contains(['/', '\\', ':']) && !file.starts_with('.') && file != ".." && file.chars().all(|c| !c.is_control());
    plain && file.ends_with(".md") && file.len() > 3 && !file.eq_ignore_ascii_case(INDEX)
}

/// A frontmatter value on one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The file's text: frontmatter, then the fact.
pub fn render(entry: &Entry) -> String {
    let body = entry.text.trim_end();
    format!("---\nname: {}\ndescription: {}\nby: {}\ndate: {}\n---\n\n{body}\n", one_line(&entry.name), one_line(&entry.description), one_line(&entry.by), one_line(&entry.date))
}

/// Reads a fact's file. One without frontmatter is all text, named after its file.
pub fn parse(file: &str, text: &str) -> Entry {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text).replace("\r\n", "\n");
    let mut entry = Entry { file: file.to_string(), name: file.trim_end_matches(".md").replace('-', " "), ..Entry::default() };
    let Some(rest) = text.strip_prefix("---\n") else {
        entry.text = text.trim().to_string();
        return entry;
    };
    let Some((head, body)) = rest.split_once("\n---") else {
        entry.text = text.trim().to_string();
        return entry;
    };
    for line in head.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim().to_string();
        match key.trim() {
            "name" if !value.is_empty() => entry.name = value,
            "description" => entry.description = value,
            "by" => entry.by = value,
            "date" => entry.date = value,
            _ => {}
        }
    }
    entry.text = body.trim_start_matches('-').trim().to_string();
    entry
}

/// Every fact in the repository, by name.
pub fn list(root: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(folder(root)) else { return Vec::new() };
    let mut entries: Vec<Entry> = read
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            is_fact_file(&file).then(|| std::fs::read_to_string(e.path()).ok().map(|text| parse(&file, &text))).flatten()
        })
        .collect();
    entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.file.cmp(&b.file)));
    entries
}

/// The file a new fact with this name goes in: its slug, or the slug with a number if another fact has that.
pub fn file_for(root: &Path, name: &str) -> String {
    let base = slug(name);
    let taken = |file: &str| std::fs::read_to_string(folder(root).join(file)).is_ok_and(|text| parse(file, &text).name.trim() != name.trim());
    let mut file = format!("{base}.md");
    let mut n = 2;
    while taken(&file) {
        file = format!("{base}-{n}.md");
        n += 1;
    }
    file
}

/// Writes a fact (its file named in `entry.file`) and brings the index, and the block in `AGENTS.md` if there is
/// one, up to date. Returns the file's text, which is what's sent to the others.
pub fn save(root: &Path, entry: &Entry) -> Result<String, String> {
    if !is_fact_file(&entry.file) {
        return Err(crate::i18n::tf!("\u{201C}{}\u{201D} isn't a name a memory file can have.", entry.file));
    }
    let dir = folder(root);
    std::fs::create_dir_all(&dir).map_err(|e| crate::i18n::tf!("Couldn't make {}: {e}", dir.display()))?;
    let text = render(entry);
    let path = dir.join(&entry.file);
    std::fs::write(&path, &text).map_err(|e| crate::i18n::tf!("Couldn't write {}: {e}", path.display()))?;
    update_index(root)?;
    Ok(text)
}

/// A fact another member took away: removed here too, unless I've changed it myself since it last arrived (then it's
/// left for me to decide, and the commit will show both). True if it was removed.
pub fn removed_elsewhere(root: &Path, file: &str) -> Result<bool, String> {
    if !is_fact_file(file) {
        return Ok(false);
    }
    let path = folder(root).join(file);
    let Ok(here) = std::fs::read_to_string(&path) else { return Ok(false) };
    let ours = last_received(root, file).is_none_or(|d| d != digest(&here));
    if ours && uncommitted(root, file) {
        return Ok(false);
    }
    remove(root, file)?;
    Ok(true)
}

/// Takes a fact away, and out of the index.
pub fn remove(root: &Path, file: &str) -> Result<(), String> {
    if !is_fact_file(file) {
        return Err(crate::i18n::tf!("\u{201C}{file}\u{201D} isn't a memory file."));
    }
    let path = folder(root).join(file);
    std::fs::remove_file(&path).map_err(|e| crate::i18n::tf!("Couldn't remove {}: {e}", path.display()))?;
    update_index(root)?;
    Ok(())
}

/// The index's lines, one a fact, with links that work from where `prefix` says the reader is.
fn index_lines(entries: &[Entry], prefix: &str) -> String {
    entries
        .iter()
        .map(|e| {
            let about = if e.description.trim().is_empty() { String::new() } else { format!(": {}", one_line(&e.description)) };
            let who = match (e.by.trim(), e.date.trim()) {
                ("", "") => String::new(),
                (by, "") => format!(" ({by})"),
                ("", date) => format!(" ({date})"),
                (by, date) => format!(" ({by}, {date})"),
            };
            format!("- [{}]({prefix}{}){about}{who}\n", one_line(&e.name), e.file)
        })
        .collect()
}

/// `MEMORY.md` for these facts. (In the repository, so in English, as the files themselves are.)
pub fn index_text(entries: &[Entry]) -> String {
    let mut text = String::from("# Shared memory\n\nFacts about this project that the team keeps, one a file in this folder. Read a file for the whole of it. Written and kept in step by Limoniter.\n\n");
    if entries.is_empty() {
        text.push_str("(Nothing yet.)\n");
    } else {
        text.push_str(&index_lines(entries, ""));
    }
    text
}

/// The block for `AGENTS.md`, marks and all.
pub fn agents_block(entries: &[Entry]) -> String {
    let lines = if entries.is_empty() { "(Nothing yet.)\n".to_string() } else { index_lines(entries, &format!("{FOLDER}/")) };
    format!("{BLOCK_START}\n## Shared memory\n\nFacts about this project that the team keeps in `{FOLDER}/`, one a file (read a file for the whole of it). Limoniter keeps this list in step; changes made here are written over.\n\n{lines}{BLOCK_END}\n")
}

/// `AGENTS.md`'s text with the block put in: in place of the one there, or at the end.
pub fn with_block(text: &str, block: &str) -> String {
    if let (Some(start), Some(end)) = (text.find(BLOCK_START), text.find(BLOCK_END))
        && end > start
    {
        let after = &text[end + BLOCK_END.len()..];
        let after = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after);
        return format!("{}{block}{after}", &text[..start]);
    }
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(block);
    out
}

/// Writes a file only if what's in it would change. Returns whether it did.
fn write_if_changed(path: &Path, text: &str) -> Result<bool, String> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    std::fs::write(path, text).map_err(|e| crate::i18n::tf!("Couldn't write {}: {e}", path.display()))?;
    Ok(true)
}

/// Brings `MEMORY.md` up to date with the facts, and the block in `AGENTS.md` if the person let it be added.
/// Returns whether anything changed.
pub fn update_index(root: &Path) -> Result<bool, String> {
    let entries = list(root);
    let dir = folder(root);
    if entries.is_empty() && !dir.exists() {
        return Ok(false);
    }
    std::fs::create_dir_all(&dir).map_err(|e| crate::i18n::tf!("Couldn't make {}: {e}", dir.display()))?;
    let mut changed = write_if_changed(&dir.join(INDEX), &index_text(&entries))?;
    let agents = root.join("AGENTS.md");
    if let Ok(text) = std::fs::read_to_string(&agents)
        && text.contains(BLOCK_START)
    {
        changed |= write_if_changed(&agents, &with_block(&text, &agents_block(&entries)))?;
    }
    Ok(changed)
}

/// Whether Claude Code and Codex have been pointed at the memory: the line in `CLAUDE.md`, the block in `AGENTS.md`.
pub fn imported(root: &Path) -> (bool, bool) {
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap_or_default();
    (read("CLAUDE.md").lines().any(|l| l.trim() == CLAUDE_LINE), read("AGENTS.md").contains(BLOCK_START))
}

/// Points Claude Code and Codex at the memory: the line in `CLAUDE.md` and the block in `AGENTS.md`, each made if
/// it isn't there (and the files too). The index is written first, so the line never points at nothing.
pub fn import(root: &Path) -> Result<(), String> {
    let dir = folder(root);
    std::fs::create_dir_all(&dir).map_err(|e| crate::i18n::tf!("Couldn't make {}: {e}", dir.display()))?;
    let entries = list(root);
    write_if_changed(&dir.join(INDEX), &index_text(&entries))?;
    let claude = root.join("CLAUDE.md");
    let text = std::fs::read_to_string(&claude).unwrap_or_default();
    if !text.lines().any(|l| l.trim() == CLAUDE_LINE) {
        let mut out = text.clone();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("The team's shared memory (kept by Limoniter):\n");
        out.push_str(CLAUDE_LINE);
        out.push('\n');
        write_if_changed(&claude, &out)?;
    }
    let agents = root.join("AGENTS.md");
    let text = std::fs::read_to_string(&agents).unwrap_or_default();
    write_if_changed(&agents, &with_block(&text, &agents_block(&entries)))?;
    Ok(())
}

// ---------- What arrives ----------

/// What happened to a fact that arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrived {
    /// Written into the folder.
    Written,
    /// The file here already says exactly that.
    Same,
    /// The person has their own edits to that file, not yet committed: theirs is kept here, beside it.
    KeptApart(PathBuf),
    /// Its name wasn't one a fact's file may have, so nothing was written.
    Refused,
}

fn kept_apart_folder(root: &Path) -> PathBuf {
    folder(root).join(KEPT_APART)
}

fn digest(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The record of what was last written here from the others, file by file, so a file that holds exactly what
/// arrived isn't taken for the person's own edit.
fn received_record(root: &Path) -> PathBuf {
    kept_apart_folder(root).join("received.tsv")
}

fn last_received(root: &Path, file: &str) -> Option<String> {
    let text = std::fs::read_to_string(received_record(root)).ok()?;
    text.lines().filter_map(|l| l.split_once('\t')).filter(|(f, _)| *f == file).map(|(_, d)| d.to_string()).next_back()
}

/// Makes the folder for copies kept apart, which Git is told to ignore.
fn make_kept_apart(root: &Path) -> Result<PathBuf, String> {
    let dir = kept_apart_folder(root);
    std::fs::create_dir_all(&dir).map_err(|e| crate::i18n::tf!("Couldn't make {}: {e}", dir.display()))?;
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        let _ = std::fs::write(&ignore, "*\n");
    }
    Ok(dir)
}

fn note_received(root: &Path, file: &str, text: &str) {
    let Ok(_) = make_kept_apart(root) else { return };
    let path = received_record(root);
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| l.split_once('\t').is_none_or(|(f, _)| f != file)).map(str::to_string).collect();
    lines.push(format!("{file}\t{}", digest(text)));
    let _ = std::fs::write(&path, lines.join("\n") + "\n");
}

/// Whether Git says the file has changes not yet committed (or isn't in Git yet). Outside a repository, or without
/// Git, nothing can be said, and it's taken that it has.
pub fn uncommitted(root: &Path, file: &str) -> bool {
    let relative = format!("{FOLDER}/{file}");
    match crate::git::run(root, &["status", "--porcelain", "--", &relative]) {
        Ok(said) => !said.trim().is_empty(),
        Err(_) => true,
    }
}

/// Writes a fact that arrived from `by` (their name), unless the file here has the person's own edits that aren't
/// committed: then both are kept, theirs beside it in the folder kept apart.
pub fn receive(root: &Path, file: &str, by: &str, text: &str) -> Result<Arrived, String> {
    if !is_fact_file(file) {
        return Ok(Arrived::Refused);
    }
    let dir = folder(root);
    let path = dir.join(file);
    let here = std::fs::read_to_string(&path).ok();
    if here.as_deref() == Some(text) {
        return Ok(Arrived::Same);
    }
    if let Some(here) = &here {
        let ours = last_received(root, file).is_none_or(|d| d != digest(here));
        if ours && uncommitted(root, file) {
            let kept = make_kept_apart(root)?.join(format!("{}--{file}", slug(by)));
            std::fs::write(&kept, text).map_err(|e| crate::i18n::tf!("Couldn't write {}: {e}", kept.display()))?;
            return Ok(Arrived::KeptApart(kept));
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| crate::i18n::tf!("Couldn't make {}: {e}", dir.display()))?;
    std::fs::write(&path, text).map_err(|e| crate::i18n::tf!("Couldn't write {}: {e}", path.display()))?;
    note_received(root, file, text);
    update_index(root)?;
    Ok(Arrived::Written)
}

/// A copy kept apart: the file it's a version of, whose it is, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub file: String,
    pub by: String,
    pub path: PathBuf,
}

/// The copies kept apart, waiting for the person to choose.
pub fn kept_apart(root: &Path) -> Vec<Kept> {
    let Ok(read) = std::fs::read_dir(kept_apart_folder(root)) else { return Vec::new() };
    let mut found: Vec<Kept> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let (who, file) = name.split_once("--")?;
            let by = std::fs::read_to_string(e.path()).ok().map(|t| parse(file, &t).by).filter(|b| !b.is_empty()).unwrap_or_else(|| who.to_string());
            is_fact_file(file).then(|| Kept { file: file.to_string(), by, path: e.path() })
        })
        .collect();
    found.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.by.cmp(&b.by)));
    found
}

/// The person chose theirs: it takes the place of the file here.
pub fn use_theirs(root: &Path, kept: &Kept) -> Result<String, String> {
    let text = std::fs::read_to_string(&kept.path).map_err(|e| crate::i18n::tf!("Couldn't read {}: {e}", kept.path.display()))?;
    let path = folder(root).join(&kept.file);
    std::fs::write(&path, &text).map_err(|e| crate::i18n::tf!("Couldn't write {}: {e}", path.display()))?;
    let _ = std::fs::remove_file(&kept.path);
    note_received(root, &kept.file, &text);
    update_index(root)?;
    Ok(text)
}

/// The person chose their own: the copy kept apart goes.
pub fn keep_mine(kept: &Kept) -> Result<(), String> {
    std::fs::remove_file(&kept.path).map_err(|e| crate::i18n::tf!("Couldn't remove {}: {e}", kept.path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("limoniter-team-memory-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn fact(name: &str, description: &str, by: &str, text: &str) -> Entry {
        Entry { file: format!("{}.md", slug(name)), name: name.into(), description: description.into(), by: by.into(), date: "2026-12-09 18:40".into(), text: text.into() }
    }

    #[test]
    fn a_fact_is_written_with_frontmatter_and_read_back() {
        let entry = fact("Build needs NASM 2.16", "The Amiga build fails\nsilently with older NASM", "Pavel", "Use nasm 2.16 or later.\n\nOlder ones drop a section.");
        assert_eq!(entry.file, "build-needs-nasm-2-16.md");
        let text = render(&entry);
        assert!(text.starts_with("---\nname: Build needs NASM 2.16\ndescription: The Amiga build fails silently with older NASM\nby: Pavel\n"), "{text}");
        let back = parse(&entry.file, &text);
        assert_eq!(back.name, entry.name);
        assert_eq!(back.by, "Pavel");
        assert_eq!(back.text, "Use nasm 2.16 or later.\n\nOlder ones drop a section.");
        // A file with no frontmatter is all text.
        assert_eq!(parse("plain-note.md", "Just this.").name, "plain note");
    }

    #[test]
    fn only_plain_markdown_names_in_the_folder_are_facts() {
        assert!(is_fact_file("a.md"));
        for bad in ["../a.md", "a/b.md", "a\\b.md", "MEMORY.md", "a.txt", ".md", ".hidden.md", "", "C:a.md"] {
            assert!(!is_fact_file(bad), "{bad}");
        }
        assert_eq!(slug("  Héllo, World!! "), "h-llo-world");
        assert_eq!(slug("!!!"), "memory");
    }

    #[test]
    fn the_index_and_the_agents_block_follow_the_facts_and_are_made_once() {
        let root = dir("index");
        std::fs::write(root.join("CLAUDE.md"), "# Notes\nBe kind.").unwrap();
        std::fs::write(root.join("AGENTS.md"), "# Agents\n\nRun the tests.\n").unwrap();
        save(&root, &fact("Tabs not spaces", "In the assembler files", "Jolyon", "Always tabs.")).unwrap();
        // Before the person agrees, CLAUDE.md and AGENTS.md are left alone.
        assert_eq!(imported(&root), (false, false));
        assert!(!std::fs::read_to_string(root.join("AGENTS.md")).unwrap().contains(BLOCK_START));
        import(&root).unwrap();
        import(&root).unwrap();
        assert_eq!(imported(&root), (true, true));
        let claude = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap();
        assert!(claude.starts_with("# Notes\nBe kind.\n\n"), "{claude}");
        assert_eq!(claude.matches(CLAUDE_LINE).count(), 1, "the line is added once");
        let agents = std::fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert_eq!(agents.matches(BLOCK_START).count(), 1, "the block is added once");
        assert!(agents.starts_with("# Agents\n\nRun the tests.\n\n"));
        assert!(agents.contains("- [Tabs not spaces](.limoniter/memory/tabs-not-spaces.md): In the assembler files (Jolyon, 2026-12-09 18:40)"), "{agents}");
        let index = std::fs::read_to_string(folder(&root).join(INDEX)).unwrap();
        assert!(index.contains("- [Tabs not spaces](tabs-not-spaces.md): In the assembler files"), "{index}");
        // A second fact, and then the first taken away: both lists keep in step, the rest of AGENTS.md as it was.
        save(&root, &fact("Release on Fridays", "", "Pavel", "Never on a Monday.")).unwrap();
        remove(&root, "tabs-not-spaces.md").unwrap();
        let agents = std::fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(agents.contains("[Release on Fridays](.limoniter/memory/release-on-fridays.md) (Pavel"), "{agents}");
        assert!(!agents.contains("Tabs not spaces"));
        assert!(agents.starts_with("# Agents\n\nRun the tests.\n\n") && agents.trim_end().ends_with(BLOCK_END));
        let index = std::fs::read_to_string(folder(&root).join(INDEX)).unwrap();
        assert!(index.contains("Release on Fridays") && !index.contains("Tabs not spaces"));
        assert_eq!(list(&root).len(), 1, "the index isn't a fact");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_name_taken_by_another_fact_gets_a_number() {
        let root = dir("names");
        save(&root, &fact("Paths", "", "J", "one")).unwrap();
        assert_eq!(file_for(&root, "Paths"), "paths.md", "the same fact keeps its file");
        assert_eq!(file_for(&root, "paths!"), "paths-2.md");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn what_arrives_is_written_or_kept_apart_when_i_have_edits() {
        let root = dir("arrive");
        let git = |args: &[&str]| crate::git::run(&root, args).unwrap();
        git(&["init", "-q"]);
        git(&["config", "user.email", "j@example.com"]);
        git(&["config", "user.name", "J"]);
        // Something new arrives: written, and in the index.
        let theirs = render(&fact("Ports", "Which ports", "Pavel", "7457 for the relay."));
        assert_eq!(receive(&root, "ports.md", "Pavel", &theirs).unwrap(), Arrived::Written);
        assert_eq!(std::fs::read_to_string(folder(&root).join("ports.md")).unwrap(), theirs);
        assert!(std::fs::read_to_string(folder(&root).join(INDEX)).unwrap().contains("[Ports](ports.md)"));
        // The same again changes nothing; a newer version of what arrived (not committed yet) replaces it, as it
        // isn't the person's own edit.
        assert_eq!(receive(&root, "ports.md", "Pavel", &theirs).unwrap(), Arrived::Same);
        let newer = render(&fact("Ports", "Which ports", "Pavel", "7457, and 3478 for UDP."));
        assert_eq!(receive(&root, "ports.md", "Pavel", &newer).unwrap(), Arrived::Written);
        // Committed, then edited by me: what arrives next is kept apart, and mine stays.
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "memory"]);
        let mine = render(&fact("Ports", "Which ports", "Jolyon", "7457 only."));
        std::fs::write(folder(&root).join("ports.md"), &mine).unwrap();
        let third = render(&fact("Ports", "Which ports", "Pavel", "443 now."));
        let Arrived::KeptApart(kept) = receive(&root, "ports.md", "Pavel", &third).unwrap() else { panic!("kept apart") };
        assert_eq!(std::fs::read_to_string(folder(&root).join("ports.md")).unwrap(), mine);
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), third);
        let waiting = kept_apart(&root);
        assert_eq!(waiting.len(), 1);
        assert_eq!((waiting[0].file.as_str(), waiting[0].by.as_str()), ("ports.md", "Pavel"));
        // The copy kept apart is never committed by accident.
        assert!(!git(&["status", "--porcelain", "--untracked-files=all"]).contains("kept-apart"), "{}", git(&["status", "--porcelain"]));
        // Choosing theirs puts it in place.
        use_theirs(&root, &waiting[0]).unwrap();
        assert_eq!(std::fs::read_to_string(folder(&root).join("ports.md")).unwrap(), third);
        assert!(kept_apart(&root).is_empty());
        // A committed file with no edits of mine is simply brought up to date.
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "theirs"]);
        let fourth = render(&fact("Ports", "Which ports", "Pavel", "8080."));
        assert_eq!(receive(&root, "ports.md", "Pavel", &fourth).unwrap(), Arrived::Written);
        // A name that would reach outside the folder is refused.
        assert_eq!(receive(&root, "../../evil.md", "Pavel", "x").unwrap(), Arrived::Refused);
        assert!(!root.join("evil.md").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
