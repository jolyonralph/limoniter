//! What F9 does when the machine it runs a program on could be a saved one: a fresh system, one of the saved
//! machines, or a question. The window's side is in `machine_host`.

use crate::machine_store::Saved;

/// What to do for one run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// A system with no hard disk that keeps nothing.
    Fresh,
    /// This saved machine.
    Saved(String),
    /// Ask first.
    Ask,
}

/// The choice for a kind of machine, from the machines saved for it (the one last used first) and what the project
/// was told to always use: `Some(None)` is always a fresh system. With nothing saved there's nothing to ask, so it's
/// a fresh system, as F9 always was; a machine that was always used and has gone is asked about again.
pub fn decide(saved: &[Saved], always: Option<Option<String>>) -> Choice {
    if saved.is_empty() {
        return Choice::Fresh;
    }
    match always {
        Some(None) => Choice::Fresh,
        Some(Some(name)) if saved.iter().any(|m| m.name == name) => Choice::Saved(name),
        _ => Choice::Ask,
    }
}

/// The rows of the box that asks: a fresh system first, then the saved machines, last used first. The one to have
/// ticked to begin with is the machine last used, or the fresh system if none has been.
pub fn rows(saved: &[Saved]) -> (Vec<Choice>, usize) {
    let mut rows = vec![Choice::Fresh];
    rows.extend(saved.iter().map(|m| Choice::Saved(m.name.clone())));
    let last = saved.iter().position(|m| m.last_used > 0).map_or(0, |i| i + 1);
    (rows, last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(name: &str, last_used: u64) -> Saved {
        Saved { name: name.into(), kind: "pc".into(), last_used, ..Saved::default() }
    }

    #[test]
    fn with_nothing_saved_f9_runs_a_fresh_system_without_asking() {
        assert_eq!(decide(&[], None), Choice::Fresh);
        assert_eq!(decide(&[], Some(Some("Gone".into()))), Choice::Fresh);
    }

    #[test]
    fn with_machines_saved_f9_asks_unless_the_project_always_uses_one() {
        let saved = [machine("Newer", 9), machine("Older", 3)];
        assert_eq!(decide(&saved, None), Choice::Ask);
        assert_eq!(decide(&saved, Some(None)), Choice::Fresh);
        assert_eq!(decide(&saved, Some(Some("Older".into()))), Choice::Saved("Older".into()));
        assert_eq!(decide(&saved, Some(Some("Deleted".into()))), Choice::Ask, "a machine that's gone is asked about again");
    }

    #[test]
    fn the_box_lists_a_fresh_system_first_and_ticks_the_last_used() {
        let saved = [machine("Newer", 9), machine("Older", 3)];
        let (rows, ticked) = rows(&saved);
        assert_eq!(rows, [Choice::Fresh, Choice::Saved("Newer".into()), Choice::Saved("Older".into())]);
        assert_eq!(ticked, 1);
        let (_, none_used) = super::rows(&[machine("Never", 0)]);
        assert_eq!(none_used, 0, "nothing used yet: the fresh system");
    }
}
