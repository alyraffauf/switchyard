// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::fs;

use proptest::prelude::*;
use serde_json::{Value, json};

use crate::config::{self, Config};
use crate::native;
use crate::routing::{self, Condition, PreparedUrl, Redirection, Rule};
use crate::{Action, Browser, BrowserSource, Route, route, visible_browsers};

fn browser_id_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[a-z][a-z0-9._-]{0,12}\\.desktop",
        1 => Just("firefox.desktop".to_owned()),
        1 => Just("chrome.desktop".to_owned()),
        1 => Just("brave.desktop".to_owned()),
    ]
}

fn browser_strategy() -> impl Strategy<Value = Browser> {
    (
        browser_id_strategy(),
        "[a-zA-Z0-9 ]{1,12}",
        "[a-z-]{0,10}",
        "[a-z /%-]{1,16}",
        prop::collection::vec(
            ("[a-z-]{1,8}", "[a-zA-Z ]{1,10}", "[a-z /%-]{1,12}")
                .prop_map(|(id, name, exec)| Action { id, name, exec }),
            0..=2,
        ),
    )
        .prop_map(|(id, name, icon, exec, actions)| Browser {
            id,
            name,
            icon,
            exec,
            actions,
        })
}

fn condition_strategy() -> impl Strategy<Value = Condition> {
    prop_oneof![
        3 => ("[a-z]{1,6}\\.example", any::<bool>()).prop_map(|(pattern, negate)| Condition {
            r#type: "domain".into(),
            pattern,
            negate,
        }),
        3 => ("[a-z0-9/é\"'\\\\-]{1,10}", any::<bool>()).prop_map(|(pattern, negate)| Condition {
            r#type: "keyword".into(),
            pattern,
            negate,
        }),
        2 => ("\\*\\.[a-z]{1,6}\\.example", any::<bool>()).prop_map(|(pattern, negate)| Condition {
            r#type: "glob".into(),
            pattern,
            negate,
        }),
        2 => ("[a-z]{1,6}\\.example/[a-z]{1,4}", any::<bool>()).prop_map(|(pattern, negate)| {
            Condition {
                r#type: "regex".into(),
                pattern,
                negate,
            }
        }),
    ]
}

fn rule_strategy() -> impl Strategy<Value = Rule> {
    (
        "[a-zA-Z0-9 '\"\\\\-]{0,12}",
        prop::collection::vec(condition_strategy(), 0..=3),
        prop::sample::select(vec!["", "all", "any"]),
        prop_oneof![Just(String::new()), browser_id_strategy()],
        any::<bool>(),
    )
        .prop_map(|(name, conditions, logic, browser, always_ask)| Rule {
            name,
            conditions,
            logic: logic.into(),
            browser,
            always_ask,
        })
}

fn redirection_strategy() -> impl Strategy<Value = Redirection> {
    (
        "[a-zA-Z0-9 '\"\\\\-]{0,10}",
        prop::sample::select(vec!["", "domain", "wildcard", "regex"]),
        "[a-z]{1,6}\\.example",
        "[a-z]{1,6}\\.example",
    )
        .prop_map(|(name, kind, find, replace)| Redirection {
            name,
            r#type: kind.into(),
            find,
            replace,
        })
}

fn config_strategy() -> impl Strategy<Value = Config> {
    (
        any::<[bool; 7]>(),
        prop_oneof![Just(String::new()), browser_id_strategy()],
        prop::collection::vec(browser_id_strategy(), 0..=4),
        prop::collection::vec(redirection_strategy(), 0..=3),
        prop::collection::vec(rule_strategy(), 0..=4),
    )
        .prop_map(|(flags, favorite, hidden, redirections, rules)| Config {
            prompt_on_click: flags[0],
            favorite_browser: favorite,
            hidden_browsers: hidden,
            check_default_browser: flags[1],
            show_app_names: flags[2],
            force_dark_mode: flags[3],
            stay_alive: flags[4],
            auto_close_after_copy: flags[5],
            remove_tracking_parameters: flags[6],
            redirections,
            rules,
        })
}

fn route_input_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        1 => Just(String::new()),
        3 => ("[a-z]{1,6}", "[a-z0-9/]{0,10}", any::<bool>()).prop_map(|(sub, path, track)| {
            let query = if track { "?utm_source=test&id=1" } else { "" };
            format!("https://{sub}.example/{path}{query}")
        }),
        2 => (
            "[a-z]{1,6}",
            prop::collection::vec(browser_id_strategy(), 0..=3),
        )
            .prop_map(|(sub, prefs)| {
                let target = format!("https%3A%2F%2F{sub}.example%2Fpage");
                if prefs.is_empty() {
                    format!("switchyard://open?url={target}")
                } else {
                    format!("switchyard://open?url={target}&browser={}", prefs.join(","))
                }
            }),
        1 => Just("mailto:person@example.org".to_owned()),
        1 => Just("switchyard://open?url=switchyard%3A%2F%2Fopen".to_owned()),
        1 => Just("http://example.org:badport".to_owned()),
    ]
}

fn frame(payload: &[u8]) -> Vec<u8> {
    let mut bytes = u32::try_from(payload.len()).unwrap().to_ne_bytes().to_vec();
    bytes.extend_from_slice(payload);
    bytes
}

fn decode_frame(output: &[u8]) -> Option<Value> {
    let len = u32::from_ne_bytes(output.get(..4)?.try_into().ok()?) as usize;
    let body = output.get(4..)?;
    if body.len() != len {
        return None;
    }
    serde_json::from_slice(body).ok()
}

proptest! {
    #[test]
    fn visible_browsers_matches_reference_filter_and_favorite_promotion(
        browsers in prop::collection::vec(browser_strategy(), 0..=8),
        config in config_strategy(),
    ) {
        let actual = visible_browsers(&browsers, &config);

        let hidden: HashSet<&str> = config.hidden_browsers.iter().map(String::as_str).collect();
        let mut expected: Vec<Browser> = browsers
            .iter()
            .filter(|b| !hidden.contains(b.id.as_str()))
            .cloned()
            .collect();
        if let Some(pos) = expected.iter().position(|b| b.id == config.favorite_browser) {
            let fav = expected.remove(pos);
            expected.insert(0, fav);
        }

        prop_assert_eq!(&actual, &expected);
        for browser in &actual {
            prop_assert!(!hidden.contains(browser.id.as_str()));
        }
    }

    #[test]
    fn route_decision_tree_matches_independent_oracle(
        raw in route_input_strategy(),
        config in config_strategy(),
        available in prop::collection::hash_set(browser_id_strategy(), 0..=4),
    ) {
        let mut attempts = Vec::new();
        let actual = route(&raw, &config, |id, url, source| {
            attempts.push((id.to_owned(), url.to_owned(), source));
            available.contains(id)
        });

        // Independent reference model of the routing contract.
        if raw.is_empty() {
            prop_assert_eq!(actual.unwrap(), Route::Picker(String::new()));
            prop_assert!(attempts.is_empty());
            return Ok(());
        }

        let parsed = if raw
            .split_once(':')
            .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("switchyard"))
        {
            routing::parse_switchyard_url(&raw).ok()
        } else {
            Some((raw.clone(), Vec::new()))
        };
        let Some((target, preferences)) = parsed else {
            prop_assert!(actual.is_err());
            prop_assert!(attempts.is_empty());
            return Ok(());
        };

        let Ok(prepared) = routing::prepare_url_for_routing(
            &target,
            config.remove_tracking_parameters,
            &config.redirections,
        ) else {
            prop_assert!(actual.is_err());
            prop_assert!(attempts.is_empty());
            return Ok(());
        };

        let url = match prepared {
            PreparedUrl::External(ext) => {
                prop_assert_eq!(actual.unwrap(), Route::External(ext));
                prop_assert!(attempts.is_empty());
                return Ok(());
            }
            PreparedUrl::Browser(url) => url,
        };

        let mut expected_attempts = Vec::new();
        for id in preferences {
            expected_attempts.push((id.clone(), url.clone(), BrowserSource::Link));
            if available.contains(&id) {
                prop_assert_eq!(actual.unwrap(), Route::Launched);
                prop_assert_eq!(attempts, expected_attempts);
                return Ok(());
            }
        }

        let expected_route = if let Some(rule) = config.match_rule(&url) {
            if rule.always_ask {
                Route::Picker(url)
            } else {
                expected_attempts.push((rule.browser.clone(), url.clone(), BrowserSource::Config));
                if available.contains(&rule.browser) {
                    Route::Launched
                } else {
                    Route::Picker(url)
                }
            }
        } else if !config.prompt_on_click && !config.favorite_browser.is_empty() {
            expected_attempts.push((
                config.favorite_browser.clone(),
                url.clone(),
                BrowserSource::Config,
            ));
            if available.contains(&config.favorite_browser) {
                Route::Launched
            } else {
                Route::Picker(url)
            }
        } else {
            Route::Picker(url)
        };

        prop_assert_eq!(actual.unwrap(), expected_route);
        prop_assert_eq!(attempts, expected_attempts);
    }

    #[test]
    fn config_toml_roundtrips_through_save_export_load_and_import(config in config_strategy()) {
        let serialized = toml::to_string(&config).unwrap();
        let reparsed = config::parse(&serialized).unwrap();
        prop_assert_eq!(&reparsed, &config);

        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("nested/config.toml");
        config::save(&file, &config).unwrap();
        prop_assert_eq!(config::load(&file).unwrap(), config.clone());

        let all_conditions_valid = config.rules.iter().all(|rule| {
            rule.conditions.iter().all(|c| {
                routing::validate_condition_pattern(&c.r#type, &c.pattern).is_ok()
            })
        });
        let imported = config::import(&file);
        prop_assert_eq!(imported.is_ok(), all_conditions_valid);
        if let Ok(imported) = imported {
            prop_assert_eq!(imported, config);
        }
    }

    #[test]
    fn legacy_sanitize_links_precedence_holds_for_all_combinations(
        legacy in prop::option::of(any::<bool>()),
        current in prop::option::of(any::<bool>()),
        prompt_on_click in any::<bool>(),
    ) {
        let mut lines = vec![format!("prompt_on_click = {prompt_on_click}")];
        if let Some(value) = legacy {
            lines.push(format!("sanitize_links = {value}"));
        }
        if let Some(value) = current {
            lines.push(format!("remove_tracking_parameters = {value}"));
        }
        let doc = lines.join("\n");
        let parsed = config::parse(&doc).unwrap();
        let expected = current.or(legacy).unwrap_or(false);
        prop_assert_eq!(parsed.remove_tracking_parameters, expected);
        prop_assert_eq!(parsed.prompt_on_click, prompt_on_click);

        let rewritten = toml::to_string(&parsed).unwrap();
        prop_assert!(!rewritten.contains("sanitize_links"));
        prop_assert_eq!(config::parse(&rewritten).unwrap(), parsed);
    }

    #[test]
    fn edit_at_preserves_disk_state_on_validation_failure_and_concurrent_writes(
        initial in config_strategy(),
        favorite_a in browser_id_strategy(),
        favorite_b in browser_id_strategy(),
        fail_change in any::<bool>(),
        interleave_external in any::<bool>(),
    ) {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("config.toml");
        config::save(&file, &initial).unwrap();
        let before_bytes = fs::read(&file).unwrap();

        let result = config::edit_at(&file, |cfg| {
            if interleave_external {
                let mut external = initial.clone();
                external.favorite_browser.clone_from(&favorite_b);
                external.prompt_on_click = !initial.prompt_on_click;
                config::save(&file, &external).unwrap();
            }
            if fail_change {
                return Err("rejected".into());
            }
            cfg.favorite_browser.clone_from(&favorite_a);
            Ok(())
        });

        if fail_change {
            prop_assert!(result.is_err());
            if !interleave_external {
                prop_assert_eq!(fs::read(&file).unwrap(), before_bytes);
            }
        } else if interleave_external {
            prop_assert!(result.is_err());
            let disk = config::load(&file).unwrap();
            prop_assert_eq!(disk.favorite_browser, favorite_b);
            prop_assert_eq!(disk.prompt_on_click, !initial.prompt_on_click);
        } else {
            let (updated, ()) = result.unwrap();
            prop_assert_eq!(updated.favorite_browser.clone(), favorite_a);
            prop_assert_eq!(config::load(&file).unwrap(), updated);
        }
    }

    #[test]
    fn native_exchange_handles_unknown_actions_and_malformed_frames_safely(
        action in "[a-zA-Z0-9_ :-]{0,24}",
        leading_ws in "[ \t\r\n]{0,4}",
    ) {
        prop_assume!(action != "listBrowsers");
        let payload = format!("{leading_ws}{}", json!({"action": action}));
        let wire = frame(payload.as_bytes());
        let mut output = Vec::new();
        native::exchange(wire.as_slice(), &mut output, Vec::new).unwrap();
        let response = decode_frame(&output).unwrap();
        let expected = format!("unknown action: {action}");
        prop_assert_eq!(response["error"].as_str(), Some(expected.as_str()));
    }

    #[test]
    fn native_exchange_rejects_non_object_json_and_oversized_lengths(
        body in prop_oneof![
            Just(b"[\"listBrowsers\"]".to_vec()),
            Just(b"123".to_vec()),
            Just(b"\"listBrowsers\"".to_vec()),
            Just(b"null".to_vec()),
            Just(b"true".to_vec()),
            Just(b"{not json".to_vec()),
            prop::collection::vec(any::<u8>(), 0..=64)
                .prop_filter("not valid object json", |b| {
                    b.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{')
                        || serde_json::from_slice::<Value>(b).is_err()
                }),
        ],
        oversized in (64 * 1024 + 1_u32)..=u32::MAX,
    ) {
        // Non-object or malformed body returns "invalid request".
        let wire = frame(&body);
        let mut output = Vec::new();
        native::exchange(wire.as_slice(), &mut output, || panic!("should not list browsers"))
            .unwrap();
        let response = decode_frame(&output).unwrap();
        prop_assert_eq!(response["error"].as_str(), Some("invalid request"));

        // Oversized length header does not read body bytes and returns an error frame.
        let mut big = oversized.to_ne_bytes().to_vec();
        big.extend_from_slice(b"trailing");
        let mut slice = big.as_slice();
        let mut big_out = Vec::new();
        native::exchange(&mut slice, &mut big_out, || panic!("should not list browsers"))
            .unwrap();
        prop_assert_eq!(slice, b"trailing");
        let big_resp = decode_frame(&big_out).unwrap();
        prop_assert_eq!(big_resp["error"].as_str(), Some("request too large"));
    }

    #[test]
    fn write_atomic_preserves_contents_permissions_and_readonly_files(
        first in prop::collection::vec(any::<u8>(), 0..=128),
        second in prop::collection::vec(any::<u8>(), 0..=128),
        mode in prop::sample::select(vec![0o600_u32, 0o640, 0o644]),
    ) {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("settings.toml");

        config::write_atomic(&file, &first).unwrap();
        prop_assert_eq!(fs::read(&file).unwrap(), first);

        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        config::write_atomic(&file, &second).unwrap();
        prop_assert_eq!(fs::read(&file).unwrap(), second.clone());
        prop_assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, mode);

        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
        prop_assert!(config::write_atomic(&file, b"blocked").is_err());
        prop_assert_eq!(fs::read(&file).unwrap(), second);
    }
}
