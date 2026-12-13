// SPDX-License-Identifier: GPL-3.0-or-later

//! List content for a two-line row or a row with a separate destination column.

use crate::labels::{condition_label, redirection_type_label};
use switchyard_core::{
    Browser,
    routing::{Redirection, Rule},
};

#[derive(Clone, Copy)]
pub enum Layout {
    Inline,
    Columns,
}

pub struct Summary<'a, T> {
    pub title: &'a str,
    pub subtitle: String,
    pub destination: T,
}

#[derive(Clone, Copy)]
pub enum Destination<'a> {
    Ask,
    Installed(&'a Browser),
    Missing(&'a str),
}

impl<'a> Destination<'a> {
    #[must_use]
    pub fn label(self) -> &'a str {
        match self {
            Self::Ask => "Ask Every Time",
            Self::Installed(browser) => &browser.name,
            Self::Missing(id) => id,
        }
    }
}

impl Layout {
    #[must_use]
    pub fn rule<'a>(self, rule: &'a Rule, choices: &'a [Browser]) -> Summary<'a, Destination<'a>> {
        let destination = if rule.always_ask {
            Destination::Ask
        } else if let Some(browser) = choices.iter().find(|b| b.id == rule.browser) {
            Destination::Installed(browser)
        } else {
            Destination::Missing(&rule.browser)
        };
        let named = !rule.name.is_empty();
        let title = if named {
            &rule.name
        } else if let Some(c) = rule.conditions.first() {
            &c.pattern
        } else {
            match self {
                Self::Columns => "Untitled Rule",
                Self::Inline => "",
            }
        };
        let any = rule.logic == "any";
        let description = match (self, rule.conditions.as_slice()) {
            (_, []) => "No conditions".into(),
            (_, [c]) if named => format!("{} {}", condition_label(&c.r#type, c.negate), c.pattern),
            (Self::Columns, [c]) => condition_label(&c.r#type, c.negate).to_owned(),
            (Self::Columns, items) => format!(
                "{} conditions · Match {}",
                items.len(),
                if any { "any" } else { "all" }
            ),
            (Self::Inline, items) => format!(
                "{} conditions ({} match)",
                items.len(),
                if any { "Any" } else { "All" }
            ),
        };
        let subtitle = match self {
            Self::Inline if !rule.conditions.is_empty() => match destination {
                Destination::Ask => format!("{description} · Always ask"),
                _ => format!("{description} · Opens in {}", destination.label()),
            },
            _ => description,
        };
        Summary {
            title,
            subtitle,
            destination,
        }
    }

    #[must_use]
    pub fn redirection(self, redirect: &Redirection) -> Summary<'_, &str> {
        let named = !redirect.name.is_empty();
        let title = if named {
            &redirect.name
        } else {
            &redirect.find
        };
        let kind = redirection_type_label(&redirect.r#type);
        let destination = if redirect.replace.is_empty() {
            "Remove match"
        } else {
            &redirect.replace
        };
        let subtitle = match self {
            Self::Columns if named => format!("{kind} · {}", redirect.find),
            Self::Columns => kind.to_owned(),
            Self::Inline => {
                let operation = if redirect.replace.is_empty() {
                    "Removes match".into()
                } else {
                    format!("Replaces with {}", redirect.replace)
                };
                if named {
                    format!("{} · {kind} · {operation}", redirect.find)
                } else {
                    format!("{kind} · {operation}")
                }
            }
        };
        Summary {
            title,
            subtitle,
            destination,
        }
    }
}
