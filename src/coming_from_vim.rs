//! Coming from Vim (or Neovim): the `.vimrc` is read for the few settings Limoniter has, and the keys start from
//! Limoniter's Vim set (see `vim`). Mappings, plugins and colour schemes aren't read, and are listed as left.

use crate::coming_from::{Change, Editor, Group, Item, Roots, Source};
use crate::i18n::{tf, tr};
use crate::user_keys::Preset;
use std::path::{Path, PathBuf};

/// Where a vimrc may be, under the home folder and the places for settings.
fn candidates(roots: &Roots) -> Vec<(PathBuf, &'static str)> {
    let mut out = vec![
        (roots.home.join(".vimrc"), "Vim"),
        (roots.home.join("_vimrc"), "Vim"),
        (roots.home.join(".vim").join("vimrc"), "Vim"),
        (roots.home.join("vimfiles").join("vimrc"), "Vim"),
    ];
    for base in roots.app_dirs() {
        out.push((base.join("nvim").join("init.vim"), "Neovim"));
        out.push((base.join("nvim-data").join("init.vim"), "Neovim"));
    }
    out
}

pub fn find(roots: &Roots) -> Vec<Source> {
    let mut seen = std::collections::HashSet::new();
    candidates(roots)
        .into_iter()
        .filter(|(path, _)| path.is_file())
        .filter_map(|(path, label)| {
            let text = std::fs::read(&path).map(|bytes| crate::coming_from::decode(&bytes)).ok()?;
            // The same file by two names is one.
            seen.insert(std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone())).then(|| read(&path, label, &text))
        })
        .collect()
}

/// A vimrc someone gives by name.
pub fn is_vimrc(name: &str) -> bool {
    matches!(name, ".vimrc" | "_vimrc" | "vimrc" | "init.vim" | ".gvimrc" | "_gvimrc")
}

pub fn read(path: &Path, label: &str, text: &str) -> Source {
    let mut items = vec![Item::new(Group::Keys, tr("Vim's keys"), Change::Preset(Preset::Vim)).becomes(String::new(), tr("Limoniter's Vim set: normal, insert and visual modes"))];
    let (mut tab, mut expand, mut mappings, mut plugins, mut scheme) = (None, None, 0usize, 0usize, None);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('"')) {
        let lower = line.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        match words.first().copied().unwrap_or("") {
            "set" | "se" | "setlocal" | "setl" => {
                for option in &words[1..] {
                    let (name, value) = option.split_once('=').unwrap_or((option, ""));
                    match name {
                        "tabstop" | "ts" => tab = value.parse::<usize>().ok().or(tab),
                        "shiftwidth" | "sw" => tab = tab.or(value.parse::<usize>().ok()),
                        "expandtab" | "et" => expand = Some(true),
                        "noexpandtab" | "noet" => expand = Some(false),
                        _ => {}
                    }
                }
            }
            "colorscheme" | "colo" => scheme = words.get(1).map(|name| name.to_string()),
            "plug" | "plugin" | "use" | "call" if lower.contains("plug") || lower.contains("packadd") => plugins += 1,
            first if first.contains("map") && !first.contains("unmap") => mappings += 1,
            _ => {}
        }
    }
    if let Some(size) = tab.filter(|size| (crate::text_buffer::MIN_TAB_SIZE..=crate::text_buffer::MAX_TAB_SIZE).contains(size)) {
        items.push(Item::new(Group::Settings, tr("Tab size"), Change::Setting { key: "tab_size".into(), value: size.to_string() }).becomes(String::new(), size.to_string()));
    }
    if let Some(tabs) = expand.map(|spaces| !spaces) {
        let words = if tabs { tr("Tabs") } else { tr("Spaces") };
        items.push(Item::left(Group::Settings, tf!("Indenting with {words}"), tr("Limoniter keeps this for each language in a .editorconfig file, which it reads.")));
    }
    if let Some(name) = scheme {
        items.push(Item::left(Group::Themes, tf!("Colour scheme {name}"), tr("Vim's colour schemes aren't read: choose a theme in View, Themes.")));
    }
    if mappings > 0 {
        items.push(Item::left(Group::Keys, tf!("{mappings} key mappings of your own"), tr("Mappings written for Vim aren't read: give a command a key in the Keyboard shortcuts box.")));
    }
    if plugins > 0 {
        items.push(Item::left(Group::Extensions, tf!("{plugins} plugins"), tr("Vim's plugins can't be used here.")));
    }
    Source { editor: Editor::Vim, label: label.to_string(), folder: path.parent().map(Path::to_path_buf).unwrap_or_default(), items }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vimrc_gives_the_vim_keys_a_tab_size_and_a_list_of_what_is_left() {
        let text = "\" my settings\nset number\nset tabstop=2 shiftwidth=2 expandtab\ncolorscheme gruvbox\nnnoremap <leader>w :w<CR>\ninoremap jk <Esc>\nPlug 'tpope/vim-surround'\n";
        let source = read(Path::new("/home/me/.vimrc"), "Vim", text);
        assert_eq!(source.editor, Editor::Vim);
        assert!(source.items.iter().any(|i| i.change == Some(Change::Preset(Preset::Vim))));
        assert!(source.items.iter().any(|i| i.change == Some(Change::Setting { key: "tab_size".into(), value: "2".into() })));
        assert!(source.items.iter().any(|i| i.change.is_none() && i.title.contains("gruvbox")));
        assert!(source.items.iter().any(|i| i.change.is_none() && i.title.starts_with('2')));
        assert!(source.items.iter().any(|i| i.change.is_none() && i.title.contains("plugin")));
    }

    #[test]
    fn it_is_found_by_its_place_and_name() {
        let dir = std::env::temp_dir().join(format!("limoniter-vimrc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".vimrc"), "set ts=3\n").unwrap();
        let roots = Roots { home: dir.clone(), ..Roots::default() };
        let found = find(&roots);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, "Vim");
        let nothing = find(&Roots { home: dir.join("nowhere"), ..Roots::default() });
        assert!(nothing.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(is_vimrc(".vimrc") && is_vimrc("init.vim") && !is_vimrc("notes.txt"));
    }
}
