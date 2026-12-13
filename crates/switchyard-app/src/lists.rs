// SPDX-License-Identifier: GPL-3.0-or-later

use switchyard_core::{
    config::Config,
    routing::{Redirection, Rule},
};

/// Only the displayed list determines whether its row indices are still valid.
pub enum Snapshot {
    Rules(Vec<Rule>),
    Redirections(Vec<Redirection>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Edit,
    Remove,
    Up,
    Down,
    MoveTo(usize),
}

impl Action {
    fn target(self, index: usize, count: usize) -> Option<usize> {
        if index >= count {
            return None;
        }
        match self {
            Self::Edit | Self::Remove => Some(index),
            Self::Up => index.checked_sub(1),
            Self::Down => (index + 1 < count).then_some(index + 1),
            Self::MoveTo(to) => (to < count && to != index).then_some(to),
        }
    }

    #[must_use]
    pub fn enabled(self, index: usize, count: usize) -> bool {
        self.target(index, count).is_some()
    }
}

impl Snapshot {
    #[must_use]
    pub fn row_count(&self) -> usize {
        match self {
            Self::Rules(rows) => rows.len(),
            Self::Redirections(rows) => rows.len(),
        }
    }

    /// Keep the selection on the next item after removal, or the previous one at the end.
    #[must_use]
    pub fn nearest_row(&self, index: usize) -> Option<usize> {
        self.row_count().checked_sub(1).map(|last| index.min(last))
    }

    /// Return the index to edit or reselect. A stale or invalid action changes nothing.
    pub fn apply(&self, current: &mut Config, index: usize, action: Action) -> Option<usize> {
        fn apply_to<T: PartialEq>(
            displayed: &[T],
            items: &mut Vec<T>,
            index: usize,
            action: Action,
        ) -> Option<usize> {
            let target = action.target(index, items.len())?;
            if displayed != items {
                return None;
            }
            match action {
                Action::Edit => (),
                Action::Remove => {
                    items.remove(index);
                }
                Action::Up | Action::Down => items.swap(index, target),
                Action::MoveTo(_) => {
                    let item = items.remove(index);
                    items.insert(target, item);
                }
            }
            Some(target)
        }

        match self {
            Self::Rules(rows) => apply_to(rows, &mut current.rules, index, action),
            Self::Redirections(rows) => apply_to(rows, &mut current.redirections, index, action),
        }
    }
}

/// Compare with the value captured when the editor opened, even if the list has
/// since been redrawn. New items append to the latest version of the list.
///
/// # Errors
/// Rejects an edit if the item changed or disappeared while the editor was open.
pub fn commit<T: PartialEq>(
    items: &mut Vec<T>,
    index: Option<usize>,
    original: Option<&T>,
    value: T,
) -> Result<usize, String> {
    match (index, original) {
        (None, None) => {
            items.push(value);
            Ok(items.len() - 1)
        }
        (Some(i), Some(old)) if items.get(i) == Some(old) => {
            items[i] = value;
            Ok(i)
        }
        _ => Err("This item changed on disk. Cancel and reopen the editor.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_actions_detect_replacements_even_when_length_is_unchanged() {
        let mut current = Config {
            rules: vec![Rule::default()],
            redirections: vec![Redirection::default()],
            ..Default::default()
        };
        let rules = Snapshot::Rules(current.rules.clone());
        let redirects = Snapshot::Redirections(current.redirections.clone());
        current.favorite_browser = "other".into();
        assert_eq!(rules.apply(&mut current, 0, Action::Edit), Some(0));
        current.rules[0].browser = "replacement".into();
        assert_eq!(rules.apply(&mut current, 0, Action::Remove), None);
        assert_eq!(current.rules[0].browser, "replacement");
        assert_eq!(redirects.apply(&mut current, 0, Action::Edit), Some(0));
        current.redirections[0].find = "replacement.example".into();
        assert_eq!(redirects.apply(&mut current, 0, Action::Edit), None);
    }

    #[test]
    fn moving_a_row_preserves_intervening_order_and_rejects_invalid_indices() {
        let mut current = Config {
            rules: ["a", "b", "c"]
                .map(|name| Rule {
                    name: name.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let rows = Snapshot::Rules(current.rules.clone());
        assert_eq!(rows.apply(&mut current, 0, Action::Up), None);
        assert_eq!(rows.apply(&mut current, 2, Action::Down), None);
        assert_eq!(rows.apply(&mut current, 3, Action::Remove), None);
        assert_eq!(rows.apply(&mut current, 0, Action::MoveTo(3)), None);
        assert_eq!(rows.apply(&mut current, 0, Action::MoveTo(2)), Some(2));
        let names: Vec<_> = current.rules.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["b", "c", "a"]);

        let reordered = Snapshot::Rules(current.rules.clone());
        let index = reordered.apply(&mut current, 2, Action::Remove).unwrap();
        assert_eq!(Snapshot::Rules(current.rules).nearest_row(index), Some(1));
    }

    #[test]
    fn editor_keeps_its_original_value_across_replacements_and_deletions() {
        let mut items = vec!["original"];
        let old = items[0];
        items[0] = "replacement";
        assert!(commit(&mut items, Some(0), Some(&old), "edited").is_err());
        assert_eq!(items, ["replacement"]);
        items.clear();
        assert!(commit(&mut items, Some(0), Some(&old), "edited").is_err());
        assert_eq!(commit(&mut items, None, None, "new"), Ok(0));
        assert_eq!(commit(&mut items, Some(0), Some(&"new"), "edited"), Ok(0));
        assert_eq!(items, ["edited"]);
    }
}
