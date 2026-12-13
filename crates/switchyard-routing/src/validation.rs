// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Condition, Redirection, normalize_redirection_type, wildcard_pattern};

fn domain_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
}

fn validate_domain(pattern: &str) -> Result<(), String> {
    if pattern.contains(['*', '?']) {
        return Err("Wildcards not allowed in domain patterns (use Wildcard type instead)".into());
    }
    if pattern.contains(' ') {
        return Err("Domain cannot contain spaces".into());
    }
    if pattern.starts_with('.') || pattern.ends_with('.') {
        return Err("Domain cannot start or end with a dot".into());
    }
    if pattern.starts_with('-') || pattern.ends_with('-') {
        return Err("Domain cannot start or end with a hyphen".into());
    }
    if let Some(character) = pattern.chars().find(|&c| !domain_character(c)) {
        return Err(format!("Domain contains invalid character: {character}"));
    }
    Ok(())
}

fn validate_glob(pattern: &str) -> Result<(), String> {
    if pattern.contains(' ') {
        return Err("Wildcard pattern cannot contain spaces".into());
    }
    if let Some(character) = pattern.chars().find(|&c| c != '*' && !domain_character(c)) {
        return Err(format!(
            "Wildcard pattern contains invalid character: {character}"
        ));
    }
    if pattern.starts_with('.') && !pattern.starts_with(".*") {
        return Err("Wildcard pattern cannot start with a dot".into());
    }
    if pattern.ends_with('.') && !pattern.ends_with("*.") {
        return Err("Wildcard pattern cannot end with a dot".into());
    }
    Ok(())
}

fn validate_regex(pattern: &str) -> Result<(), String> {
    super::pattern::compile_uncached(pattern)
        .map(|_| ())
        .map_err(|error| format!("Invalid regex: {error}"))
}

/// # Errors
/// Reports an unsupported condition type or a pattern invalid for that type.
pub fn validate_condition_pattern(kind: &str, pattern: &str) -> Result<(), String> {
    if pattern.is_empty() {
        return Err("Pattern cannot be empty".into());
    }

    match kind {
        "domain" => validate_domain(pattern),
        "glob" => validate_glob(pattern),
        "regex" => validate_regex(pattern),
        "keyword" => Ok(()),
        _ => Err(format!("Invalid condition type: {kind}")),
    }
}

#[must_use]
pub fn are_all_conditions_valid(conditions: &[Condition]) -> bool {
    !conditions.is_empty()
        && conditions.iter().all(|condition| {
            validate_condition_pattern(&condition.r#type, &condition.pattern).is_ok()
        })
}

/// # Errors
/// Reports an invalid redirect type or find pattern.
pub fn validate_redirection(redirection: &Redirection) -> Result<(), String> {
    let pattern = &redirection.find;
    if pattern.is_empty() {
        return Err("Find pattern cannot be empty".into());
    }

    match normalize_redirection_type(&redirection.r#type) {
        "domain" => validate_domain(pattern),
        "wildcard" => super::pattern::compile_uncached(&wildcard_pattern(pattern))
            .map(|_| ())
            .map_err(|error| format!("Invalid pattern: {error}")),
        "regex" => validate_regex(pattern),
        kind => Err(format!("Invalid redirection type: {kind}")),
    }
}

#[must_use]
pub fn are_all_redirections_valid(redirections: &[Redirection]) -> bool {
    redirections
        .iter()
        .all(|redirect| validate_redirection(redirect).is_ok())
}
