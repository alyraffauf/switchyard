// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;

use regex::Regex;

use super::urls::{UrlParts, decode_query, query_field};

static RULES: LazyLock<Vec<Filter>> =
    LazyLock::new(|| parse_rules(include_str!("../data/adguard_filter.txt")));

pub(super) struct Filter {
    exception: bool,
    url: Option<Regex>,
    parameter: Parameter,
}

enum Parameter {
    Any,
    Name(String),
    Pattern(Regex),
}

impl Filter {
    fn parse(line: &str) -> Option<Self> {
        let line = line.trim();
        if line.starts_with('!') {
            return None;
        }
        let exception = line.starts_with("@@");
        let (pattern, options) = line.strip_prefix("@@").unwrap_or(line).split_once('$')?;
        let url = if pattern.is_empty() {
            None
        } else {
            let pattern = regex::escape(pattern)
                .replace(r"\|\|", r"(^|://|\.)")
                .replace(r"\^", r"([^a-zA-Z0-9.\-%]|$)")
                .replace(r"\*", ".*");
            Some(Regex::new(&format!("(?i){pattern}")).ok()?)
        };

        let parameter = options.split(',').find_map(|option| {
            if option == "removeparam" {
                return Some(Parameter::Any);
            }
            let value = option.strip_prefix("removeparam=")?;
            if let Some(pattern) = value.strip_prefix('/').and_then(|s| s.strip_suffix('/')) {
                super::pattern::compile_uncached(&format!("(?i){pattern}"))
                    .ok()
                    .map(Parameter::Pattern)
            } else if value == "*" {
                Some(Parameter::Any)
            } else {
                Some(Parameter::Name(value.to_owned()))
            }
        })?;
        Some(Self {
            exception,
            url,
            parameter,
        })
    }

    fn matches(&self, url: &str, key: &str) -> bool {
        let matches_key = match &self.parameter {
            Parameter::Any => true,
            Parameter::Name(name) => name == key,
            Parameter::Pattern(regex) => regex.is_match(key),
        };
        matches_key && self.url.as_ref().is_none_or(|regex| regex.is_match(url))
    }
}

pub(super) fn parse_rules(text: &str) -> Vec<Filter> {
    text.lines().filter_map(Filter::parse).collect()
}

fn remove_field(field: &str, raw_url: &str, rules: &[Filter]) -> bool {
    let Some((key, _)) = query_field(field) else {
        return false;
    };
    let key = decode_query(key);
    let mut remove = false;
    for rule in rules {
        if rule.matches(raw_url, &key) {
            if rule.exception {
                return false;
            }
            remove = true;
        }
    }
    remove
}

pub(super) fn filter(raw_url: &str, rules: &[Filter]) -> String {
    let Some(mut url) = UrlParts::parse(raw_url) else {
        return raw_url.into();
    };
    let Some(query) = url.query else {
        return raw_url.into();
    };

    // Filter the raw fields in order. A key/value map would lose bare keys,
    // duplicate parameters, query ordering and the original percent escapes.
    let fields = query
        .split('&')
        .filter(|field| !remove_field(field, raw_url, rules))
        .collect::<Vec<_>>()
        .join("&");
    if fields == query {
        return raw_url.into();
    }
    url.query = (!fields.is_empty()).then_some(&fields);
    url.render()
}

#[must_use]
pub fn remove_tracking_parameters(raw_url: &str) -> String {
    if !raw_url.contains('?') {
        return raw_url.to_owned();
    }
    filter(raw_url, &RULES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_and_anchored_tracking_rules_honor_exceptions() {
        let rules = parse_rules(
            "$removeparam=utm_source\n$removeparam=/^utm_/\n$removeparam=/^sample_[12]$/\n@@example.com^$removeparam=utm_keep",
        );
        for (input, expected) in [
            ("id=1&utm_source=newsletter", "id=1"),
            ("id=1&utm_campaign=spring", "id=1"),
            ("id=1&ref=homepage", "id=1&ref=homepage"),
            ("sample_2=yes&sample_12=no", "sample_12=no"),
            ("utm_foo=1&utm_keep=2", "utm_keep=2"),
        ] {
            assert_eq!(
                filter(&format!("https://example.com/?{input}"), &rules),
                format!("https://example.com/?{expected}")
            );
        }
    }

    #[test]
    fn domain_anchored_tracking_rules_match_apex_and_subdomains_only() {
        let rules =
            parse_rules("||example.com^$removeparam=ref\n@@||example.com^$removeparam=keep");
        for (input, expected) in [
            (
                "https://example.com/?ref=1&keep=2",
                "https://example.com/?keep=2",
            ),
            (
                "https://sub.example.com/path?ref=1&id=3",
                "https://sub.example.com/path?id=3",
            ),
            (
                "https://notexample.com/?ref=1",
                "https://notexample.com/?ref=1",
            ),
            (
                "https://other.org/example.com?ref=1",
                "https://other.org/example.com?ref=1",
            ),
        ] {
            assert_eq!(filter(input, &rules), expected, "{input}");
        }
    }

    #[test]
    fn bundled_rules_preserve_unrelated_query_fields() {
        for (input, expected) in [
            (
                "https://example.com/?weekend-reading-link-000008=a&weekend-reading-link-00000%EF%BC%98=b",
                "https://example.com/?weekend-reading-link-00000%EF%BC%98=b",
            ),
            (
                "https://example.com/article?id=1&utm_source=newsletter",
                "https://example.com/article?id=1",
            ),
            (
                "https://example.com/?colours=red;blue&utm_source=demo",
                "https://example.com/?colours=red;blue",
            ),
            (
                "https://example.com/a%2Fb?z=one%20two&utm_source=first&flag&a=1&z=three&utm%5Fsource=last#part%2f2",
                "https://example.com/a%2Fb?z=one%20two&flag&a=1&z=three#part%2f2",
            ),
            (
                "https://example.com/?utm_source=%ZZ&utm_source=remove#part",
                "https://example.com/?utm_source=%ZZ#part",
            ),
            (
                "https://example.com/?utm_source=remove#part",
                "https://example.com/#part",
            ),
        ] {
            assert_eq!(remove_tracking_parameters(input), expected);
        }
    }
}
