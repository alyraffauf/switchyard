// SPDX-License-Identifier: GPL-3.0-or-later

use switchyard_core::routing::normalize_redirection_type;

// The editor and the settings list use the same ordering and labels.
const CONDITIONS: [(&str, &str, &str, &str); 4] = [
    ("domain", "Exact Domain", "Domain is", "Domain is not"),
    (
        "keyword",
        "URL Contains",
        "URL contains",
        "URL does not contain",
    ),
    ("glob", "Wildcard", "Wildcard is", "Wildcard is not"),
    ("regex", "Regex", "Regex matches", "Regex does not match"),
];

const REDIRECTIONS: [(&str, &str); 3] = [
    ("domain", "Domain"),
    ("wildcard", "Wildcard"),
    ("regex", "Regex"),
];

#[must_use]
pub fn condition_type_to_index(kind: &str) -> u32 {
    CONDITIONS
        .iter()
        .position(|item| item.0 == kind)
        .and_then(|index| u32::try_from(index).ok())
        .unwrap_or(0)
}

#[must_use]
pub fn index_to_condition_type(index: u32) -> &'static str {
    CONDITIONS.get(index as usize).unwrap_or(&CONDITIONS[0]).0
}

#[must_use]
pub fn condition_type_labels() -> Vec<&'static str> {
    CONDITIONS.iter().map(|item| item.1).collect()
}

pub(crate) fn predicate_labels() -> Vec<&'static str> {
    CONDITIONS
        .iter()
        .flat_map(|&(_, _, positive, negative)| [positive, negative])
        .collect()
}

#[must_use]
pub fn condition_label(kind: &str, negate: bool) -> &str {
    match CONDITIONS.iter().find(|item| item.0 == kind) {
        Some((_, _, positive, negative)) => {
            if negate {
                negative
            } else {
                positive
            }
        }
        None => kind,
    }
}

#[must_use]
pub fn redirection_type_to_index(kind: &str) -> u32 {
    REDIRECTIONS
        .iter()
        .position(|item| item.0 == kind)
        .and_then(|index| u32::try_from(index).ok())
        .unwrap_or(0)
}

#[must_use]
pub fn index_to_redirection_type(index: u32) -> &'static str {
    REDIRECTIONS
        .get(index as usize)
        .unwrap_or(&REDIRECTIONS[0])
        .0
}

#[must_use]
pub fn redirection_type_labels() -> Vec<&'static str> {
    REDIRECTIONS.iter().map(|item| item.1).collect()
}

#[must_use]
pub fn redirection_type_label(kind: &str) -> &str {
    let kind = normalize_redirection_type(kind);
    REDIRECTIONS
        .iter()
        .find(|item| item.0 == kind)
        .map_or(kind, |item| item.1)
}
