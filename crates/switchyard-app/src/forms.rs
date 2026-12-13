// SPDX-License-Identifier: GPL-3.0-or-later

use crate::labels;

use switchyard_core::{
    Browser,
    routing::{self, Condition, Redirection, Rule},
};

use crate::choices::{AskControl, Destination, RuleBrowsers};

pub use crate::labels::{condition_type_labels, redirection_type_labels};

pub struct RedirectionForm {
    pub name: String,
    pub kind: u32,
    pub find: String,
    pub replace: String,
}

impl RedirectionForm {
    #[must_use]
    pub fn new(initial: Option<&Redirection>) -> Self {
        let value = initial.cloned().unwrap_or_default();
        Self {
            name: value.name,
            kind: labels::redirection_type_to_index(&value.r#type),
            find: value.find,
            replace: value.replace,
        }
    }

    /// # Errors
    /// Returns the validation message for an invalid redirect pattern.
    pub fn submit(self) -> Result<Redirection, String> {
        let redirect = Redirection {
            name: self.name,
            r#type: labels::index_to_redirection_type(self.kind).into(),
            find: self.find,
            replace: self.replace,
        };
        routing::validate_redirection(&redirect)?;
        Ok(redirect)
    }
}

#[derive(Clone)]
pub struct ConditionForm(Condition);

impl Default for ConditionForm {
    fn default() -> Self {
        Self::from_predicate(0, String::new())
    }
}

impl ConditionForm {
    #[must_use]
    pub fn kind(&self) -> u32 {
        labels::condition_type_to_index(&self.0.r#type)
    }

    pub fn set_kind(&mut self, index: u32) {
        self.0.r#type = labels::index_to_condition_type(index).into();
    }

    #[must_use]
    pub fn negate(&self) -> u32 {
        self.0.negate.into()
    }

    pub fn set_negate(&mut self, index: u32) {
        self.0.negate = index == 1;
    }

    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.0.pattern
    }

    pub fn set_pattern(&mut self, pattern: String) {
        self.0.pattern = pattern;
    }

    // A single predicate menu pairs each match type with its negation.
    #[must_use]
    pub fn predicate_labels() -> Vec<&'static str> {
        labels::predicate_labels()
    }

    #[must_use]
    pub fn predicate(&self) -> usize {
        (2 * self.kind() + self.negate()) as usize
    }

    #[must_use]
    pub fn from_predicate(index: u32, pattern: String) -> Self {
        Self(Condition {
            r#type: labels::index_to_condition_type(index / 2).into(),
            negate: index % 2 == 1,
            pattern,
        })
    }

    /// # Errors
    /// Returns the validation message for this condition’s type and pattern.
    pub fn validate(&self) -> Result<(), String> {
        routing::validate_condition_pattern(&self.0.r#type, &self.0.pattern)
    }
}

#[must_use]
pub fn can_remove_condition(count: usize, index: usize) -> bool {
    count > 1 && index < count
}

pub struct RuleForm {
    pub name: String,
    pub logic: u32,
    pub conditions: Vec<ConditionForm>,
    pub browsers: RuleBrowsers,
}

impl RuleForm {
    pub fn new(initial: Option<&Rule>, browsers: &[Browser], control: AskControl) -> Self {
        let rule = initial.cloned().unwrap_or_default();
        let mut conditions: Vec<_> = rule.conditions.into_iter().map(ConditionForm).collect();
        // For an existing empty rule the switch editor starts over with All,
        // while the menu editor retains the stored match logic.
        let logic = u32::from(
            rule.logic == "any" && (control == AskControl::Menu || !conditions.is_empty()),
        );
        if conditions.is_empty() {
            conditions.push(ConditionForm::default());
        }
        Self {
            name: rule.name,
            logic,
            conditions,
            browsers: RuleBrowsers::new(browsers, initial, control),
        }
    }
}

#[derive(Debug)]
pub struct RuleError {
    pub condition: Option<usize>,
    pub message: String,
}

/// # Errors
/// Identifies the first invalid condition, or reports an empty condition list.
pub fn validate_conditions(conditions: &[ConditionForm]) -> Result<(), RuleError> {
    if conditions.is_empty() {
        return Err(RuleError {
            condition: None,
            message: "Add a condition".into(),
        });
    }
    for (index, condition) in conditions.iter().enumerate() {
        condition.validate().map_err(|message| RuleError {
            condition: Some(index),
            message,
        })?;
    }
    Ok(())
}

/// # Errors
/// Returns the first invalid condition or a missing browser selection.
pub fn rule(
    name: String,
    logic: u32,
    conditions: Vec<ConditionForm>,
    destination: Option<Destination>,
) -> Result<Rule, RuleError> {
    validate_conditions(&conditions)?;
    let destination = destination.ok_or_else(|| RuleError {
        condition: None,
        message: "Choose a browser".into(),
    })?;
    Ok(Rule {
        name,
        logic: if logic == 1 { "any" } else { "all" }.into(),
        conditions: conditions
            .into_iter()
            .map(|condition| condition.0)
            .collect(),
        browser: destination.browser,
        always_ask: destination.always_ask,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_reports_the_first_invalid_row_and_preserves_negated_predicates() {
        let mut form = RuleForm::new(None, &[], AskControl::Menu);
        form.conditions[0].set_pattern("example.org".into());
        form.conditions
            .push(ConditionForm::from_predicate(7, "[".into()));
        let error = validate_conditions(&form.conditions).unwrap_err();
        assert_eq!(error.condition, Some(1));
        form.conditions[1].set_pattern("example$".into());
        let saved = rule(
            form.name,
            1,
            form.conditions,
            form.browsers.menu_destination(0),
        )
        .unwrap();
        assert!(saved.always_ask);
        assert_eq!(saved.logic, "any");
        assert_eq!(saved.conditions[0].r#type, "domain");
        assert_eq!(saved.conditions[1].r#type, "regex");
        assert!(saved.conditions[1].negate);
    }

    #[test]
    fn changing_redirection_type_revalidates_the_pattern_and_allows_removal() {
        let mut form = RedirectionForm::new(None);
        form.find = "*.example.org".into();
        assert!(form.submit().is_err());
        let saved = RedirectionForm {
            kind: 1,
            find: "*.example.org".into(),
            ..RedirectionForm::new(None)
        }
        .submit()
        .unwrap();
        assert_eq!(saved.r#type, "wildcard");
        assert_eq!(saved.replace, "");
    }
}
