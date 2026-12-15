// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::LazyLock;

use regex::{Error, Regex, RegexBuilder};
use regex_syntax::ast::{Ast, RepetitionKind, RepetitionRange, parse::ParserBuilder};

static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"[-&~]|\[:\^?[A-Za-z0-9_]*:\]|", // Class literals and POSIX classes.
        r"\\Q(?s:.*?)(?:\\E|\z)",         // Quoted text, possibly to end of input.
        r"|\\[pP]\{\^[^}]*\}",
        r"|\\[pP](?:\{[^}]*\}|[A-Za-z])", // Braces in Unicode property escapes.
        r"|\\x\{[0-9A-Fa-f]+\}|\\x[0-9A-Fa-f]{2}|\\[0-7]{1,3}|\\(?s:.)", // Other escapes.
        r"|\(\?P?<(?:[A-Za-z0-9_]+>)?",   // Named capture or invalid name prefix.
        r"|\(\?[imsUxuR-]+|\[|\]",        // Flags and classes.
        r"|\{(?:0|[1-9][0-9]*)(?:,(?:0|[1-9][0-9]*)?)?\}\??|[+*?]\??|\{",
    ))
    .unwrap()
});

/// Existing rules use RE2 syntax with ASCII Perl classes, quoted literals and
/// a 1000-repeat limit. Keep Unicode for ordinary literals, dots, negated
/// classes and Unicode properties.
fn translate(pattern: &str) -> Result<String, Error> {
    let mut result = String::with_capacity(pattern.len());
    let mut position = 0;
    let mut repeat_end = None;
    let mut in_class = false;
    let mut class_start = 0;
    let mut class_atom = 0;
    let mut range_end = None;
    let mut has_counted_repeats = false;
    for token in TOKENS.find_iter(pattern) {
        result.push_str(&pattern[position..token.start()]);
        position = token.end();
        let text = token.as_str();
        if let Some(quoted) = text.strip_prefix(r"\Q") {
            if in_class {
                return Err(Error::Syntax("invalid escape in character class".into()));
            }
            result.push_str(&regex::escape(quoted.strip_suffix(r"\E").unwrap_or(quoted)));
            continue;
        }
        if !in_class && (text.starts_with("(?P<") || text.starts_with("(?<")) {
            let Some((_, name)) = text.strip_suffix('>').and_then(|s| s.split_once('<')) else {
                return Err(Error::Syntax("invalid capture name".into()));
            };
            // RE2 accepts repeated names and names beginning with digits. Give
            // Rust a unique valid identifier while retaining the original name.
            write!(result, "(?P<g{}_{}>", token.start(), name).unwrap();
            continue;
        }
        if in_class && is_class_atom_escape(text, range_end, token.start()) {
            class_atom = position;
        }
        if text.starts_with(r"\p{^") || text.starts_with(r"\P{^") {
            result.push_str(if text.starts_with(r"\p") {
                r"\P{"
            } else {
                r"\p{"
            });
            result.push_str(&text[4..]);
            continue;
        }
        match text {
            // In RE2 -- is never set subtraction. Quote a literal hyphen
            // at the start of a class atom or at the end of a range.
            "-" if in_class => {
                if range_end == Some(token.start()) {
                    result.push_str(r"\-");
                    class_atom = position;
                } else if token.start() == class_atom || pattern[position..].starts_with(']') {
                    result.push_str(r"\-");
                } else {
                    result.push('-');
                    range_end = Some(position);
                    if let Some(c) = pattern[position..].chars().next() {
                        class_atom = position + c.len_utf8();
                    }
                }
                continue;
            }
            // Only POSIX classes can nest in RE2. A leading ] is a literal.
            r"\w" | r"\W" | r"\d" | r"\D" | r"\s" | r"\S" if in_class => class_atom = position,
            "[" | "&" | "~" if in_class => result.push('\\'),
            "[" => {
                in_class = true;
                class_start = position + usize::from(pattern[position..].starts_with('^'));
                class_atom = class_start;
            }
            "]" if in_class && token.start() != class_start => in_class = false,
            _ if in_class && text.starts_with("[:") => {
                class_atom = position;
                validate_posix_class(text)?;
            }
            _ if !in_class && text.starts_with("(?") => {
                append_flags(&mut result, &text[2..])?;
                continue;
            }
            // RE2 treats a brace that doesn't start a decimal repeat as literal.
            "{" if !in_class => result.push('\\'),
            _ if !in_class && text.starts_with(['{', '+', '*', '?']) => {
                if repeat_end == Some(token.start()) {
                    return Err(Error::Syntax("invalid nested repetition".into()));
                }
                repeat_end = Some(position);
                if text.starts_with('{') {
                    has_counted_repeats = true;
                }
            }
            r"\u" | r"\U" | r"\1" | r"\2" | r"\3" | r"\4" | r"\5" | r"\6" | r"\7" => {
                return Err(Error::Syntax("invalid escape".into()));
            }
            _ => {}
        }
        result.push_str(translate_escape(text));
    }
    result.push_str(&pattern[position..]);
    if has_counted_repeats {
        let expression = ParserBuilder::new()
            .octal(true)
            .build()
            .parse(&result)
            .map_err(|error| Error::Syntax(error.to_string()))?;
        if !valid_repetitions(&expression, 1000) {
            return Err(Error::Syntax("invalid repeat count".into()));
        }
    }
    Ok(result)
}

fn is_class_atom_escape(text: &str, range_end: Option<usize>, start: usize) -> bool {
    text.starts_with(r"\p")
        || text.starts_with(r"\P")
        || (range_end == Some(start) && text.starts_with('\\'))
}

fn translate_escape(text: &str) -> &str {
    match text {
        r"\d" => "[0-9]",
        r"\D" => "[^0-9]",
        r"\s" => r"[ \t\n\f\r]",
        r"\S" => r"[^ \t\n\f\r]",
        r"\w" => "[A-Za-z0-9_]",
        r"\W" => "[^A-Za-z0-9_]",
        r"\b" => r"(?-u:\b)",
        r"\B" => r"(?-u:\B)",
        _ => text,
    }
}

fn validate_posix_class(text: &str) -> Result<(), Error> {
    let name = text[2..text.len() - 2].trim_start_matches('^');
    if !matches!(
        name,
        "alnum"
            | "alpha"
            | "ascii"
            | "blank"
            | "cntrl"
            | "digit"
            | "graph"
            | "lower"
            | "print"
            | "punct"
            | "space"
            | "upper"
            | "word"
            | "xdigit"
    ) {
        return Err(Error::Syntax("invalid POSIX class".into()));
    }
    Ok(())
}

fn append_flags(result: &mut String, flags: &str) -> Result<(), Error> {
    let (on, off) = flags.split_once('-').unwrap_or((flags, ""));
    if flags.contains(['x', 'u', 'R']) || flags.ends_with('-') || off.contains('-') {
        return Err(Error::Syntax("invalid regex flag".into()));
    }
    // RE2 accepts repeated flags and the final occurrence wins.
    result.push_str("(?");
    result.extend(
        "imsU"
            .chars()
            .filter(|&c| on.contains(c) && !off.contains(c)),
    );
    if !off.is_empty() {
        result.push('-');
        result.extend("imsU".chars().filter(|&c| off.contains(c)));
    }
    Ok(())
}

// RE2 limits the product along each nested path, independently for sibling
// expressions. Divide the remaining budget so even deep products cannot overflow.
fn valid_repetitions(expression: &Ast, budget: u32) -> bool {
    match expression {
        Ast::Repetition(repeat) => {
            let count = match repeat.op.kind {
                RepetitionKind::Range(
                    RepetitionRange::Exactly(count)
                    | RepetitionRange::AtLeast(count)
                    | RepetitionRange::Bounded(_, count),
                ) => count,
                _ => 1,
            };
            count <= budget && valid_repetitions(&repeat.ast, budget / count.max(1))
        }
        Ast::Group(group) => valid_repetitions(&group.ast, budget),
        Ast::Alternation(branches) => branches
            .asts
            .iter()
            .all(|branch| valid_repetitions(branch, budget)),
        Ast::Concat(sequence) => sequence
            .asts
            .iter()
            .all(|item| valid_repetitions(item, budget)),
        _ => true,
    }
}

/// A reference uses the longest sequence of letters, decimal digits and underscores.
/// Malformed references stay literal, and leading zeroes identify names.
pub(super) fn replace_all(regex: &Regex, url: &str, template: &str) -> String {
    static REFERENCES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\$\$|\$\{([\pL\p{Nd}_]+)\}|\$([\pL\p{Nd}_]+)").unwrap());
    if !template.contains('$') {
        return regex.replace_all(url, template).into_owned();
    }
    regex
        .replace_all(url, |captures: &regex::Captures<'_>| {
            REFERENCES
                .replace_all(template, |reference: &regex::Captures<'_>| {
                    let Some(name) = reference.get(1).or_else(|| reference.get(2)) else {
                        return "$";
                    };
                    let name = name.as_str();
                    let value = if let Ok(index) = name.parse::<usize>()
                        && !(name.starts_with('0') && name.len() > 1)
                    {
                        captures.get(index)
                    } else {
                        // With duplicate names use the first participating group.
                        regex.capture_names().enumerate().find_map(|(i, encoded)| {
                            let (_, original) = encoded?.split_once('_')?;
                            if original == name {
                                captures.get(i)
                            } else {
                                None
                            }
                        })
                    };
                    value.map_or("", |m| m.as_str())
                })
                .into_owned()
        })
        .into_owned()
}

pub(super) fn compile_uncached(pattern: &str) -> Result<Regex, Error> {
    RegexBuilder::new(&translate(pattern)?).octal(true).build()
}

/// Sweep unused patterns when the working set grows. A short-circuit match
/// on an unchanged ruleset must not evict the rest of its compiled rules.
#[derive(Default)]
pub(super) struct Cache {
    entries: HashMap<String, (Rc<Regex>, bool)>,
    grew: bool,
}

impl Cache {
    pub(super) fn compile(&mut self, pattern: &str) -> Result<Rc<Regex>, Error> {
        if let Some((regex, used)) = self.entries.get_mut(pattern) {
            *used = true;
            return Ok(Rc::clone(regex));
        }
        let regex = Rc::new(compile_uncached(pattern)?);
        self.grew = true;
        self.entries
            .insert(pattern.to_owned(), (Rc::clone(&regex), true));
        Ok(regex)
    }

    pub(super) fn finish_scan(&mut self) {
        if std::mem::take(&mut self.grew) {
            self.entries.retain(|_, (_, used)| std::mem::take(used));
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}
