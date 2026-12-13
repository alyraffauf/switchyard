// SPDX-License-Identifier: GPL-3.0-or-later

mod pattern;
mod tracking;
mod urls;
mod validation;

pub use tracking::remove_tracking_parameters;
pub use urls::{PreparedUrl, extract_domain, parse_switchyard_url, sanitize_url};
pub use validation::*;

use std::cell::RefCell;

use regex::NoExpand;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Redirection {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub r#type: String,
    pub find: String,
    pub replace: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Condition {
    pub r#type: String,
    pub pattern: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub negate: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    pub conditions: Vec<Condition>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub logic: String,
    pub browser: String,
    pub always_ask: bool,
}

#[must_use]
pub fn first_match<'a>(rules: &'a [Rule], url: &str) -> Option<&'a Rule> {
    thread_local! {
        static PATTERNS: RefCell<pattern::Cache> = RefCell::default();
    }
    PATTERNS.with_borrow_mut(|cache| {
        let matched = rules.iter().find(|rule| rule.matches_with(url, cache));
        cache.finish_scan();
        matched
    })
}

impl Rule {
    #[must_use]
    pub fn matches_conditions(&self, url: &str) -> bool {
        first_match(std::slice::from_ref(self), url).is_some()
    }

    fn matches_with(&self, url: &str, cache: &mut pattern::Cache) -> bool {
        if self.conditions.is_empty() {
            return false;
        }
        let mut conditions = self.conditions.iter();
        match self.logic.as_str() {
            "" | "all" => conditions.all(|condition| condition.matches_with(url, cache)),
            _ => conditions.any(|condition| condition.matches_with(url, cache)),
        }
    }
}

// Existing keyword rules use simple Unicode lowercase mappings, without
// contextual final sigma or a combining dot after a capital dotted I.
fn lowercase_keyword(text: &str) -> String {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap())
        .collect()
}

impl Condition {
    #[cfg(test)]
    fn matches(&self, url: &str) -> bool {
        self.matches_with(url, &mut pattern::Cache::default())
    }

    fn matches_with(&self, url: &str, cache: &mut pattern::Cache) -> bool {
        let pattern = &self.pattern;
        let matched = match self.r#type.as_str() {
            "domain" => extract_domain(url).eq_ignore_ascii_case(pattern),
            "keyword" => lowercase_keyword(url).contains(&lowercase_keyword(pattern)),
            "regex" => {
                // A malformed regex must never match, even when negated.
                let Ok(regex) = cache.compile(pattern) else {
                    return false;
                };
                regex.is_match(url)
            }
            "glob" => {
                if validate_condition_pattern("glob", pattern).is_err() {
                    return false;
                }
                let pattern = pattern.replace('.', r"\.").replace('*', ".*");
                let Ok(regex) = cache.compile(&format!("^{pattern}$")) else {
                    return false;
                };
                regex.is_match(&extract_domain(url)) || regex.is_match(url)
            }
            _ => return false,
        };
        matched != self.negate
    }
}

fn wildcard_pattern(pattern: &str) -> String {
    let escaped = regex::escape(pattern).replace(r"\*", ".*");
    format!("(?i){escaped}")
}

#[must_use]
pub fn normalize_redirection_type(kind: &str) -> &str {
    if kind.is_empty() { "domain" } else { kind }
}

impl Redirection {
    fn apply(&self, url: String, cache: &mut pattern::Cache) -> String {
        let replacement = self.replace.as_str();
        match normalize_redirection_type(&self.r#type) {
            "domain" => urls::replace_domain(url, &self.find, replacement),
            "wildcard" => match cache.compile(&wildcard_pattern(&self.find)) {
                Ok(regex) => regex.replace_all(&url, NoExpand(replacement)).into_owned(),
                Err(_) => url,
            },
            "regex" => match cache.compile(&self.find) {
                Ok(regex) => pattern::replace_all(&regex, &url, replacement),
                Err(_) => url,
            },
            _ => url,
        }
    }
}

#[must_use]
pub fn apply_redirections(url: &str, redirections: &[Redirection]) -> String {
    thread_local! {
        static PATTERNS: RefCell<pattern::Cache> = RefCell::default();
    }
    PATTERNS.with_borrow_mut(|cache| {
        let result = redirections
            .iter()
            .fold(url.to_owned(), |url, redirect| redirect.apply(url, cache));
        cache.finish_scan();
        result
    })
}

/// Only a valid, unhandled scheme can go back to the operating system.
/// Returning a rejected web link would dispatch it straight back to us.
///
/// # Errors
/// Rejects an invalid URL or a redirect that removes the entire link.
pub fn prepare_url_for_routing(
    raw_url: &str,
    remove_tracking: bool,
    redirections: &[Redirection],
) -> Result<PreparedUrl, &'static str> {
    let prepared = urls::classify(raw_url)?;
    let PreparedUrl::Browser(mut url) = prepared else {
        return Ok(prepared);
    };
    if remove_tracking {
        url = remove_tracking_parameters(&url);
    }
    if !redirections.is_empty() {
        url = apply_redirections(&url, redirections);
    }
    if url.trim().is_empty() {
        return Err("A redirection removed the entire URL.");
    }
    Ok(PreparedUrl::Browser(url))
}

#[cfg(test)]
mod tests;
