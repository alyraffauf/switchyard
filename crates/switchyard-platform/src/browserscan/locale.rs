// SPDX-License-Identifier: GPL-3.0-or-later

use std::env;

pub(super) fn preferences() -> Vec<String> {
    let language = env::var("LANGUAGE").unwrap_or_default();
    if language.split(':').any(|entry| !entry.trim().is_empty()) {
        return candidates(&language);
    }
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|key| env::var(key).ok())
        .find(|value| !value.is_empty())
        .map_or_else(Vec::new, |value| candidates(&value))
}

pub(super) fn candidates(preferred: &str) -> Vec<String> {
    let mut locales = Vec::new();
    for value in preferred.split(':').map(str::trim) {
        let (base, modifier) = value.split_once('@').unwrap_or((value, ""));
        let base = base.split_once('.').map_or(base, |(prefix, _)| prefix);
        let (language, country) = base.split_once('_').unwrap_or((base, ""));
        if matches!(language, "" | "C" | "POSIX") {
            continue;
        }
        // Desktop Entry spec: country takes precedence over modifier.
        if !country.is_empty() {
            if !modifier.is_empty() {
                locales.push(format!("{base}@{modifier}"));
            }
            locales.push(base.into());
        }
        if !modifier.is_empty() {
            locales.push(format!("{language}@{modifier}"));
        }
        locales.push(language.into());
    }
    locales
}

pub(super) fn unescape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            text.push(ch);
            continue;
        }
        let decoded = match chars.next() {
            Some('s') => ' ',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('n') => '\n',
            Some('\\') | None => '\\',
            Some(other) => {
                text.push('\\');
                other
            }
        };
        text.push(decoded);
    }
    text
}
