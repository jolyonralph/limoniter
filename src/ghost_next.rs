//! AI completion's next edit: after an edit, where else in the file the same change (or a close relation of it: a
//! renamed thing's other uses, a parameter added at its calls) probably belongs. The source is asked as a chat with
//! the change as a diff, and answers in a line of JSON, which is checked hard: a made-up line number or a line it
//! would not change is no suggestion at all.

use serde_json::Value;

/// A change suggested for another line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// The line, counted from 0.
    pub line: usize,
    pub old: String,
    pub new: String,
}

/// The most changed lines the diff may hold: a bigger change is a rewrite, and no pattern to follow.
const MOST_CHANGED: usize = 24;
/// Lines of the file shown either side of the edit.
const WINDOW: usize = 250;

/// The edit just made as a diff, and the lines of the new text it touched. None if nothing changed or too much did.
pub fn diff_of(old: &[String], new: &[String]) -> Option<(String, Vec<usize>)> {
    let mut text = String::new();
    let mut touched = Vec::new();
    let mut changed = 0;
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, old, new) {
        if op.tag() == similar::DiffTag::Equal {
            continue;
        }
        for line in &old[op.old_range()] {
            text.push_str(&format!("- {line}\n"));
            changed += 1;
        }
        for at in op.new_range() {
            text.push_str(&format!("+ {}\n", new[at]));
            touched.push(at);
            changed += 1;
        }
    }
    (changed > 0 && changed <= MOST_CHANGED).then_some((text, touched))
}

pub const SYSTEM: &str = "You predict the next edit a person will make in a text editor. You are given a file with line numbers, and the edit they just made as a diff. If the same change, or a closely related one (a renamed thing's other uses, a parameter added at its calls), probably belongs on another line, reply with only a JSON object: {\"line\": <the line number>, \"new\": \"<the full new text of that line, without its number>\"}. Choose one line the person has not just edited. If no such change is likely, reply with {}. Reply with nothing but the JSON.";

/// The message for the model: the diff, and the file around the cursor with numbered lines.
pub fn message(name: &str, diff: &str, lines: &[String], caret: usize) -> String {
    let from = caret.saturating_sub(WINDOW);
    let to = (caret + WINDOW).min(lines.len());
    let mut out = format!("File: {name}\n\nThe edit just made:\n{diff}\nThe file now:\n");
    for (at, line) in lines.iter().enumerate().take(to).skip(from) {
        out.push_str(&format!("{}: {line}\n", at + 1));
    }
    out
}

/// What the model answered, if it is a change worth showing: a real line, one the person didn't just edit, and
/// different from what it holds now.
pub fn parse(answer: &str, lines: &[String], touched: &[usize]) -> Option<Edit> {
    let start = answer.find('{')?;
    let end = answer.rfind('}')?;
    let value: Value = serde_json::from_str(answer.get(start..=end)?).ok()?;
    let number = value["line"].as_u64().or_else(|| value["line"].as_str().and_then(|s| s.trim().parse().ok()))? as usize;
    let new = value["new"].as_str()?.trim_end_matches(['\r', '\n']).to_string();
    let line = number.checked_sub(1).filter(|l| *l < lines.len())?;
    (!touched.contains(&line) && lines[line] != new && !new.contains('\n')).then(|| Edit { line, old: lines[line].clone(), new })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    #[test]
    fn the_edit_is_a_diff_of_just_what_changed() {
        let old = lines("a\nfoo(1)\nb\nfoo(2)");
        let new = lines("a\nfoo(1, true)\nb\nfoo(2)");
        let (diff, touched) = diff_of(&old, &new).unwrap();
        assert_eq!(diff, "- foo(1)\n+ foo(1, true)\n");
        assert_eq!(touched, [1]);
        assert!(diff_of(&old, &old).is_none(), "nothing changed");
        let rewrite: Vec<String> = (0..60).map(|i| format!("l{i}")).collect();
        assert!(diff_of(&[], &rewrite).is_none(), "a rewrite is no pattern");
    }

    #[test]
    fn the_message_numbers_the_lines_from_one() {
        let text = lines("x\ny\nz");
        let message = message("m.rs", "- a\n+ b\n", &text, 1);
        assert!(message.contains("The edit just made:\n- a\n+ b\n") && message.contains("\n2: y\n") && message.contains("m.rs"));
    }

    #[test]
    fn only_a_sensible_answer_becomes_a_suggestion() {
        let text = lines("a\nfoo(1)\nb\nfoo(2)");
        let touched = [1];
        let edit = parse("Sure: {\"line\": 4, \"new\": \"foo(2, true)\"} done", &text, &touched).unwrap();
        assert_eq!(edit, Edit { line: 3, old: "foo(2)".into(), new: "foo(2, true)".into() });
        assert!(parse("{\"line\": \"4\", \"new\": \"foo(2, true)\"}", &text, &touched).is_some(), "a number in quotes is read");
        assert!(parse("{}", &text, &touched).is_none());
        assert!(parse("no json at all", &text, &touched).is_none());
        assert!(parse("{\"line\": 2, \"new\": \"x\"}", &text, &touched).is_none(), "not the line just edited");
        assert!(parse("{\"line\": 99, \"new\": \"x\"}", &text, &touched).is_none(), "no such line");
        assert!(parse("{\"line\": 0, \"new\": \"x\"}", &text, &touched).is_none());
        assert!(parse("{\"line\": 4, \"new\": \"foo(2)\"}", &text, &touched).is_none(), "no change");
        assert!(parse("{\"line\": 4, \"new\": \"a\\nb\"}", &text, &touched).is_none(), "one line only");
    }
}
