// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use proptest::prelude::*;
use switchyard_core::{
    Browser,
    config::Config,
    routing::{Condition, Redirection, Rule},
};

use crate::choices::{
    AskControl, BrowserChoices, RuleBrowsers, is_hidden, set_favorite, set_hidden,
};
use crate::forms::{
    ConditionForm, RedirectionForm, RuleForm, can_remove_condition, rule, validate_conditions,
};
use crate::labels::{
    condition_label, condition_type_labels, condition_type_to_index, index_to_condition_type,
    index_to_redirection_type, redirection_type_label, redirection_type_labels,
    redirection_type_to_index,
};
use crate::lists::{Action, Snapshot, commit};
use crate::summary::{Destination as SummaryDestination, Layout};

fn browser_id_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => prop::sample::select(vec![
            "firefox.desktop".to_owned(),
            "chrome.desktop".to_owned(),
            "brave.desktop".to_owned(),
            "zen.desktop".to_owned(),
            "missing.desktop".to_owned(),
        ]),
        2 => "[a-z]{1,8}\\.desktop",
    ]
}

fn browser_list_strategy() -> impl Strategy<Value = Vec<Browser>> {
    prop::collection::vec(
        (
            browser_id_strategy(),
            prop::sample::select(vec!["Firefox", "Chrome", "Browser", "Web"]),
        ),
        0..=6,
    )
    .prop_map(|pairs| {
        let mut seen = HashSet::new();
        pairs
            .into_iter()
            .filter(|(id, _)| seen.insert(id.clone()))
            .map(|(id, name)| Browser {
                id,
                name: name.into(),
                ..Default::default()
            })
            .collect()
    })
}

fn simple_rule_strategy() -> impl Strategy<Value = Rule> {
    (
        "[a-zA-Z0-9 ]{0,8}",
        prop::sample::select(vec!["", "all", "any"]),
        prop::collection::vec(
            (
                prop::sample::select(vec!["domain", "keyword", "glob", "regex"]),
                "[a-z]{1,6}\\.example",
                any::<bool>(),
            )
                .prop_map(|(kind, pattern, negate)| Condition {
                    r#type: kind.into(),
                    pattern,
                    negate,
                }),
            0..=3,
        ),
        prop_oneof![Just(String::new()), browser_id_strategy()],
        any::<bool>(),
    )
        .prop_map(|(name, logic, conditions, browser, always_ask)| Rule {
            name,
            conditions,
            logic: logic.into(),
            browser,
            always_ask,
        })
}

#[derive(Clone, Debug)]
enum ListOp {
    Apply {
        index: usize,
        action: ListAction,
    },
    RefreshSnapshot,
    MutateUnrelated,
    ExternalReplace {
        index: usize,
        name: String,
    },
    ExternalPush {
        name: String,
    },
    CommitNew {
        name: String,
    },
    CommitEdit {
        index: usize,
        use_current: bool,
        name: String,
    },
}

#[derive(Clone, Copy, Debug)]
enum ListAction {
    Edit,
    Remove,
    Up,
    Down,
    MoveTo(usize),
}

impl From<ListAction> for Action {
    fn from(value: ListAction) -> Self {
        match value {
            ListAction::Edit => Self::Edit,
            ListAction::Remove => Self::Remove,
            ListAction::Up => Self::Up,
            ListAction::Down => Self::Down,
            ListAction::MoveTo(to) => Self::MoveTo(to),
        }
    }
}

fn list_op_strategy() -> impl Strategy<Value = ListOp> {
    prop_oneof![
        5 => (
            0_usize..6,
            prop_oneof![
                Just(ListAction::Edit),
                Just(ListAction::Remove),
                Just(ListAction::Up),
                Just(ListAction::Down),
                (0_usize..6).prop_map(ListAction::MoveTo),
            ],
        )
            .prop_map(|(index, action)| ListOp::Apply { index, action }),
        3 => Just(ListOp::RefreshSnapshot),
        2 => Just(ListOp::MutateUnrelated),
        2 => (0_usize..6, "[a-z]{1,6}").prop_map(|(index, name)| ListOp::ExternalReplace { index, name }),
        2 => "[a-z]{1,6}".prop_map(|name| ListOp::ExternalPush { name }),
        2 => "[a-z]{1,6}".prop_map(|name| ListOp::CommitNew { name }),
        3 => (0_usize..6, any::<bool>(), "[a-z]{1,6}").prop_map(|(index, use_current, name)| {
            ListOp::CommitEdit {
                index,
                use_current,
                name,
            }
        }),
    ]
}

fn named_rule(name: String) -> Rule {
    Rule {
        name,
        ..Default::default()
    }
}

proptest! {
    #[test]
    fn list_snapshot_and_commit_state_machine_matches_reference_model(
        initial_names in prop::collection::vec("[a-z]{1,6}", 0..=5),
        ops in prop::collection::vec(list_op_strategy(), 1..=50),
    ) {
        let mut config = Config {
            rules: initial_names.into_iter().map(named_rule).collect(),
            ..Default::default()
        };
        let mut snapshot = Snapshot::Rules(config.rules.clone());
        let mut snapshot_model = config.rules.clone();

        for op in ops {
            match op {
                ListOp::RefreshSnapshot => {
                    snapshot = Snapshot::Rules(config.rules.clone());
                    snapshot_model = config.rules.clone();
                    prop_assert_eq!(snapshot.row_count(), config.rules.len());
                }
                ListOp::MutateUnrelated => {
                    config.prompt_on_click = !config.prompt_on_click;
                    config.redirections.push(Redirection::default());
                }
                ListOp::ExternalReplace { index, name } => {
                    if let Some(slot) = config.rules.get_mut(index) {
                        slot.name = name;
                    }
                }
                ListOp::ExternalPush { name } => {
                    config.rules.push(named_rule(name));
                }
                ListOp::Apply { index, action } => {
                    let act: Action = action.into();
                    let before = config.rules.clone();
                    let stale = snapshot_model != before;
                    let enabled = act.enabled(index, before.len());

                    let result = snapshot.apply(&mut config, index, act);

                    if stale || !enabled {
                        prop_assert_eq!(result, None);
                        prop_assert_eq!(&config.rules, &before);
                    } else {
                        let target = result.expect("fresh enabled action must succeed");
                        let mut expected = before.clone();
                        match action {
                            ListAction::Edit => prop_assert_eq!(target, index),
                            ListAction::Remove => {
                                expected.remove(index);
                                prop_assert_eq!(target, index);
                                let after_snap = Snapshot::Rules(config.rules.clone());
                                let nearest = after_snap.nearest_row(target);
                                if expected.is_empty() {
                                    prop_assert_eq!(nearest, None);
                                } else {
                                    prop_assert_eq!(nearest, Some(index.min(expected.len() - 1)));
                                }
                            }
                            ListAction::Up => {
                                prop_assert_eq!(target, index - 1);
                                expected.swap(index, target);
                            }
                            ListAction::Down => {
                                prop_assert_eq!(target, index + 1);
                                expected.swap(index, target);
                            }
                            ListAction::MoveTo(to) => {
                                prop_assert_eq!(target, to);
                                let item = expected.remove(index);
                                expected.insert(to, item);
                            }
                        }
                        prop_assert_eq!(&config.rules, &expected);
                    }
                }
                ListOp::CommitNew { name } => {
                    let before_len = config.rules.len();
                    let idx = commit(&mut config.rules, None, None, named_rule(name.clone())).unwrap();
                    prop_assert_eq!(idx, before_len);
                    prop_assert_eq!(config.rules[idx].name.as_str(), name.as_str());
                }
                ListOp::CommitEdit { index, use_current, name } => {
                    let before = config.rules.clone();
                    let original = if use_current {
                        config.rules.get(index).cloned()
                    } else {
                        snapshot_model.get(index).cloned()
                    };
                    let res = commit(
                        &mut config.rules,
                        Some(index),
                        original.as_ref(),
                        named_rule(name.clone()),
                    );
                    let should_succeed = original.is_some() && before.get(index) == original.as_ref();
                    prop_assert_eq!(res.is_ok(), should_succeed);
                    if should_succeed {
                        prop_assert_eq!(res.unwrap(), index);
                        prop_assert_eq!(config.rules[index].name.as_str(), name.as_str());
                    } else {
                        prop_assert_eq!(&config.rules, &before);
                    }
                }
            }
        }
    }

    #[test]
    fn hidden_browser_toggles_match_set_model_and_preserve_unavailable_ids(
        initial in prop::collection::vec(browser_id_strategy(), 0..=8),
        ops in prop::collection::vec((browser_id_strategy(), any::<bool>()), 1..=30),
    ) {
        let mut config = Config {
            hidden_browsers: initial.clone(),
            ..Default::default()
        };
        let mut model: HashSet<String> = initial.into_iter().collect();

        for (id, hide) in ops {
            set_hidden(&mut config, &id, hide);
            if hide {
                model.insert(id.clone());
            } else {
                model.remove(&id);
            }
            prop_assert_eq!(is_hidden(&config, &id), hide);
            let actual_set: HashSet<String> = config.hidden_browsers.iter().cloned().collect();
            prop_assert_eq!(&actual_set, &model);
            if !hide {
                prop_assert!(!config.hidden_browsers.iter().any(|item| item == &id));
            }
        }
    }

    #[test]
    fn browser_choices_and_rule_browsers_preserve_selection_invariants(
        browsers in browser_list_strategy(),
        favorite in prop_oneof![Just(String::new()), browser_id_strategy()],
        existing_rule in prop::option::of(simple_rule_strategy()),
        control_menu in any::<bool>(),
    ) {
        let mut config = Config {
            favorite_browser: favorite.clone(),
            ..Default::default()
        };
        let fav_choices = BrowserChoices::favorite(&browsers, &config);
        prop_assert!(!fav_choices.is_empty());
        prop_assert!(fav_choices.selected < fav_choices.labels().len());
        prop_assert_eq!(fav_choices.id(0), Some(""));
        prop_assert_eq!(fav_choices.selected_id(), favorite.as_str());
        for (i, id) in fav_choices.ids().enumerate() {
            prop_assert_eq!(fav_choices.id(i), Some(id));
        }
        set_favorite(&mut config, fav_choices.selected_id());
        prop_assert_eq!(&config.favorite_browser, &favorite);

        let control = if control_menu {
            AskControl::Menu
        } else {
            AskControl::Switch
        };
        let rb = RuleBrowsers::new(&browsers, existing_rule.as_ref(), control);
        if !rb.choices.is_empty() {
            prop_assert!(rb.choices.selected < rb.choices.labels().len());
        }
        if control == AskControl::Menu {
            let ask = rb.menu_destination(0).unwrap();
            prop_assert!(ask.always_ask);
            prop_assert_eq!(
                ask.browser,
                existing_rule.as_ref().map_or("", |r| r.browser.as_str())
            );
        }
        if existing_rule.is_none() && browsers.is_empty() {
            prop_assert!(rb.always_ask);
        }
    }

    #[test]
    fn condition_form_and_label_mappings_roundtrip_and_never_panic(
        kind_idx in any::<u32>(),
        negate_idx in any::<u32>(),
        pred_idx in any::<u32>(),
        raw_kind in "[a-zA-Z0-9_-]{0,12}",
        pattern in "[a-zA-Z0-9.*_/-]{0,16}",
        count in 0_usize..10,
        remove_idx in 0_usize..10,
    ) {
        let _ = index_to_condition_type(kind_idx);
        let _ = condition_type_to_index(&raw_kind);
        let _ = condition_label(&raw_kind, negate_idx % 2 == 1);
        let _ = index_to_redirection_type(kind_idx);
        let _ = redirection_type_to_index(&raw_kind);
        let _ = redirection_type_label(&raw_kind);
        let _ = ConditionForm::from_predicate(pred_idx, pattern.clone());

        prop_assert_eq!(
            can_remove_condition(count, remove_idx),
            count > 1 && remove_idx < count
        );

        // Exact bijection across all 4 condition types and both negation states.
        for kind in 0..u32::try_from(condition_type_labels().len()).unwrap() {
            let canonical = index_to_condition_type(kind);
            prop_assert_eq!(condition_type_to_index(canonical), kind);
            for neg in 0..=1_u32 {
                let mut form = ConditionForm::default();
                form.set_kind(kind);
                form.set_negate(neg);
                form.set_pattern(pattern.clone());
                let pred = u32::try_from(form.predicate()).unwrap();
                let roundtrip = ConditionForm::from_predicate(pred, pattern.clone());
                prop_assert_eq!(roundtrip.kind(), kind);
                prop_assert_eq!(roundtrip.negate(), neg);
                prop_assert_eq!(roundtrip.pattern(), pattern.as_str());
            }
        }

        for kind in 0..u32::try_from(redirection_type_labels().len()).unwrap() {
            let canonical = index_to_redirection_type(kind);
            prop_assert_eq!(redirection_type_to_index(canonical), kind);
        }
    }

    #[test]
    fn rule_form_and_redirection_form_roundtrip_valid_inputs(
        browsers in browser_list_strategy(),
        initial_rule in simple_rule_strategy(),
        control_menu in any::<bool>(),
        redir_kind in 0_u32..3,
        redir_find in "[a-z]{1,6}\\.example",
        redir_replace in "[a-z.]{0,12}",
    ) {
        let control = if control_menu {
            AskControl::Menu
        } else {
            AskControl::Switch
        };
        let form = RuleForm::new(Some(&initial_rule), &browsers, control);
        prop_assert!(!form.conditions.is_empty());

        if !initial_rule.conditions.is_empty()
            && (initial_rule.always_ask || !initial_rule.browser.is_empty())
        {
            prop_assert!(validate_conditions(&form.conditions).is_ok());
            let destination = match control {
                AskControl::Menu => form.browsers.menu_destination(form.browsers.choices.selected),
                AskControl::Switch => form.browsers.destination(
                    form.browsers.choices.selected,
                    form.browsers.always_ask,
                ),
            };
            let rebuilt = rule(form.name, form.logic, form.conditions, destination).unwrap();
            prop_assert_eq!(rebuilt.name, initial_rule.name);
            prop_assert_eq!(rebuilt.conditions, initial_rule.conditions);
            prop_assert_eq!(rebuilt.always_ask, initial_rule.always_ask);
            if !rebuilt.always_ask {
                prop_assert_eq!(rebuilt.browser, initial_rule.browser);
            }
        }

        let redir_form = RedirectionForm {
            name: "r".into(),
            kind: redir_kind,
            find: redir_find.clone(),
            replace: redir_replace.clone(),
        };
        let submitted = redir_form.submit().unwrap();
        let reopened = RedirectionForm::new(Some(&submitted));
        prop_assert_eq!(reopened.kind, redir_kind);
        prop_assert_eq!(reopened.find, redir_find);
        prop_assert_eq!(reopened.replace, redir_replace);
    }

    #[test]
    fn summary_layouts_classify_destinations_and_never_panic(
        r in simple_rule_strategy(),
        browsers in browser_list_strategy(),
        redir_name in "[a-z ]{0,8}",
        redir_type in prop::sample::select(vec!["", "domain", "wildcard", "regex", "unknown"]),
        redir_find in "[a-z.*]{0,10}",
        redir_replace in "[a-z.]{0,10}",
    ) {
        for layout in [Layout::Inline, Layout::Columns] {
            let summary = layout.rule(&r, &browsers);
            if r.always_ask {
                prop_assert!(matches!(summary.destination, SummaryDestination::Ask));
                prop_assert_eq!(summary.destination.label(), "Ask Every Time");
            } else if let Some(b) = browsers.iter().find(|b| b.id == r.browser) {
                prop_assert!(matches!(summary.destination, SummaryDestination::Installed(_)));
                prop_assert_eq!(summary.destination.label(), b.name.as_str());
            } else {
                prop_assert!(matches!(summary.destination, SummaryDestination::Missing(_)));
                prop_assert_eq!(summary.destination.label(), r.browser.as_str());
            }

            let redirect = Redirection {
                name: redir_name.clone(),
                r#type: redir_type.into(),
                find: redir_find.clone(),
                replace: redir_replace.clone(),
            };
            let redir_summary = layout.redirection(&redirect);
            if redir_replace.is_empty() {
                prop_assert_eq!(redir_summary.destination, "Remove match");
            } else {
                prop_assert_eq!(redir_summary.destination, redir_replace.as_str());
            }
        }
    }
}
