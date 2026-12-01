//! How a project's tabs were when it was closed, so they can be opened again as they were: each file's cursor and
//! how far down it was scrolled, and which was in front. These are the person's own and kept in the project's
//! personal file (beside Limoniter's settings), never in the folder's `.limoniter/project.json`, which goes into Git.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// One open file as it was left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabKept {
    pub path: PathBuf,
    /// The cursor's line and column, counting from 0.
    pub line: usize,
    pub column: usize,
    /// The first line showing.
    pub top: usize,
}

pub fn list_to_json(list: &[TabKept], base: &Path) -> Value {
    Value::Array(list.iter().map(|t| json!({ "path": crate::project::stored(base, &t.path), "line": t.line, "column": t.column, "top": t.top })).collect())
}

pub fn list_from_json(value: Option<&Value>, base: &Path) -> Vec<TabKept> {
    let Some(items) = value.and_then(Value::as_array) else { return Vec::new() };
    let number = |item: &Value, key: &str| item.get(key).and_then(Value::as_u64).map_or(0, |n| n as usize);
    items.iter().filter_map(|item| Some(TabKept { path: crate::project::resolved(base, item.get("path")?.as_str()?), line: number(item, "line"), column: number(item, "column"), top: number(item, "top") })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_are_kept_relative_to_the_project_and_read_back() {
        let base = Path::new("/work/p");
        let list = vec![TabKept { path: base.join("src").join("a.rs"), line: 12, column: 3, top: 5 }, TabKept { path: PathBuf::from("/elsewhere/b.txt"), ..TabKept::default() }];
        let json = list_to_json(&list, base);
        assert_eq!(json[0]["path"], "src/a.rs");
        assert_eq!(list_from_json(Some(&json), base), list);
        assert!(list_from_json(None, base).is_empty());
        assert!(list_from_json(Some(&json!([{ "line": 1 }])), base).is_empty());
    }
}
