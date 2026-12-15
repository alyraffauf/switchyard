// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::fs;

    use proptest::prelude::*;
    use switchyard_core::BrowserSource;

    use crate::browser::{build_command, expand_exec, has_command};
    use crate::browserscan::{Scanner, locale, parse_sections};

    /// Independent POSIX shell single/double-quoted word unescaper for verifying
    /// that `expand_exec`'s quoted URL decodes back to the exact original URL.
    fn posix_unquote(word: &str) -> Result<String, &'static str> {
        let mut out = String::new();
        let mut chars = word.chars();
        let mut mode = 0_u8; // 0 = unquoted, 1 = single-quoted, 2 = double-quoted
        while let Some(ch) = chars.next() {
            match (mode, ch) {
                (0, '\'') => mode = 1,
                (0, '"') => mode = 2,
                (0, '\\') => out.push(chars.next().ok_or("dangling escape")?),
                (1, '\'') | (2, '"') => mode = 0,
                (2, '\\') => {
                    let next = chars.next().ok_or("dangling escape in double quotes")?;
                    if matches!(next, '$' | '`' | '"' | '\\' | '\n') {
                        out.push(next);
                    } else {
                        out.push('\\');
                        out.push(next);
                    }
                }
                (2, '$' | '`') => return Err("unquoted expansion inside double quotes"),
                (0..=2, c) => out.push(c),
                _ => unreachable!(),
            }
        }
        if mode != 0 {
            return Err("unterminated quote");
        }
        Ok(out)
    }

    fn escape_desktop_string(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            match ch {
                '\\' => out.push_str(r"\\"),
                ' ' => out.push_str(r"\s"),
                '\t' => out.push_str(r"\t"),
                '\r' => out.push_str(r"\r"),
                '\n' => out.push_str(r"\n"),
                other => out.push(other),
            }
        }
        out
    }

    fn url_with_shell_metachars() -> impl Strategy<Value = String> {
        prop_oneof![
            3 => prop::collection::vec(
                prop::sample::select(vec![
                    'a', 'Z', '0', '/', ':', '?', '&', '=', '\'', '"', '$', '`',
                    ';', '|', '(', ')', '\\', ' ', '%', 'u', 'U', 'f', 'F', 'i',
                    'c', 'k', '\n', 'é', '🦀',
                ]),
                1..=40,
            )
            .prop_map(|chars| chars.into_iter().collect::<String>()),
            1 => ".{1,32}",
        ]
    }

    #[derive(Clone, Copy, Debug)]
    enum EntryVisibility {
        Visible,
        NoDisplay,
        Hidden,
    }

    #[derive(Clone, Debug)]
    struct EntrySpec {
        id_stem: String,
        nested: bool,
        name: String,
        exec: String,
        visibility: EntryVisibility,
        http_handler: bool,
    }

    fn entry_spec_strategy() -> impl Strategy<Value = EntrySpec> {
        (
            prop::sample::select(vec!["alpha", "beta", "gamma", "delta", "sub-app"]),
            any::<bool>(),
            prop::sample::select(vec!["Alpha", "Beta", "Gamma", "Delta", "Browser"]),
            prop::sample::select(vec!["browser %u", "browser", "%u", ""]),
            prop::sample::select(vec![
                EntryVisibility::Visible,
                EntryVisibility::NoDisplay,
                EntryVisibility::Hidden,
            ]),
            any::<bool>(),
        )
            .prop_map(|(id_stem, nested, name, exec, visibility, http_handler)| {
                EntrySpec {
                    id_stem: id_stem.into(),
                    nested,
                    name: name.into(),
                    exec: exec.into(),
                    visibility,
                    http_handler,
                }
            })
    }

    fn write_entry(dir: &std::path::Path, spec: &EntrySpec) {
        let path = if spec.nested {
            if let Some((prefix, rest)) = spec.id_stem.split_once('-') {
                let sub = dir.join(prefix);
                fs::create_dir_all(&sub).unwrap();
                sub.join(format!("{rest}.desktop"))
            } else {
                dir.join(format!("{}.desktop", spec.id_stem))
            }
        } else {
            dir.join(format!("{}.desktop", spec.id_stem))
        };
        let mime = if spec.http_handler {
            "x-scheme-handler/https;text/html;"
        } else {
            "text/plain;"
        };
        let hidden = matches!(spec.visibility, EntryVisibility::Hidden);
        let no_display = matches!(spec.visibility, EntryVisibility::NoDisplay);
        let contents = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec={}\nMimeType={}\nHidden={hidden}\nNoDisplay={no_display}\n",
            spec.name, spec.exec, mime
        );
        fs::write(path, contents).unwrap();
    }

    proptest! {
        #[test]
        fn expand_exec_shell_quotes_arbitrary_urls_losslessly(
            url in url_with_shell_metachars(),
            field in prop::sample::select(vec!["%u", "%U", "%f", "%F", ""]),
        ) {
            let template = if field.is_empty() {
                "firefox".to_owned()
            } else {
                format!("firefox {field}")
            };
            let expanded = expand_exec(&template, &url);
            let quoted = expanded.strip_prefix("firefox ").expect("prefix must remain intact");
            let decoded = posix_unquote(quoted).expect("quoted URL must be valid POSIX shell word");
            prop_assert_eq!(decoded, url);
        }

        #[test]
        fn expand_exec_matches_reference_field_code_scanner(
            exec_tokens in prop::collection::vec(
                prop::sample::select(vec![
                    "app", " ", "--flag", "%%", "%u", "%U", "%f", "%F", "%i", "%c", "%k", "%z", "%",
                ]),
                1..=12,
            ),
            url in prop_oneof![Just(String::new()), "[a-zA-Z0-9:/'\"$%]{1,20}"],
        ) {
            let exec = exec_tokens.join("");
            let actual = expand_exec(&exec, &url);

            // Independent reference expansion.
            let quoted = if url.is_empty() {
                String::new()
            } else {
                format!("'{}'", url.replace('\'', "'\"'\"'"))
            };
            let mut expected = String::new();
            let chars: Vec<char> = exec.chars().collect();
            let mut idx = 0;
            let mut inserted = false;
            while idx < chars.len() {
                if chars[idx] == '%' && idx + 1 < chars.len() {
                    match chars[idx + 1] {
                        '%' => {
                            expected.push('%');
                            idx += 2;
                        }
                        'u' | 'U' | 'f' | 'F' => {
                            expected.push_str(&quoted);
                            inserted = true;
                            idx += 2;
                        }
                        'i' | 'c' | 'k' => {
                            idx += 2;
                        }
                        _ => {
                            expected.push('%');
                            idx += 1;
                        }
                    }
                } else {
                    expected.push(chars[idx]);
                    idx += 1;
                }
            }
            if !inserted && !quoted.is_empty() && !expected.trim().is_empty() {
                expected.push(' ');
                expected.push_str(&quoted);
            }
            prop_assert_eq!(actual, expected);
        }

        #[test]
        fn build_command_respects_has_command_and_flatpak_wrapping(
            exec in prop::sample::select(vec![
                "", "   ", "%u", "%i %k %u", "firefox %u", "flatpak-spawn --host firefox %u",
            ]),
            url in prop_oneof![Just(String::new()), "https://[a-z]{1,8}\\.example/['a-z]{0,8}"],
            token in "[a-zA-Z0-9_-]{0,16}",
            in_flatpak in any::<bool>(),
        ) {
            let built = build_command(exec, &url, &token, in_flatpak);
            prop_assert_eq!(built.is_ok(), has_command(exec));
            if let Ok(cmd) = built {
                let already_spawned = expand_exec(exec, &url).starts_with("flatpak-spawn");
                if in_flatpak && !already_spawned {
                    prop_assert_eq!(cmd.get_program(), "flatpak-spawn");
                } else {
                    prop_assert_eq!(cmd.get_program(), "sh");
                }
            }
        }

        #[test]
        fn locale_unescape_roundtrips_escaped_strings_and_never_panics(
            plain in any::<String>(),
            raw in any::<String>(),
        ) {
            let escaped = escape_desktop_string(&plain);
            prop_assert_eq!(locale::unescape(&escaped), plain);
            let _ = locale::unescape(&raw);
        }

        #[test]
        fn locale_candidates_follow_desktop_entry_precedence(
            lang in prop_oneof![Just("en"), Just("fr"), Just("pt"), Just("zh"), Just("C"), Just("POSIX")],
            country in prop::option::of(prop_oneof![Just("US"), Just("BR"), Just("CA")]),
            encoding in prop::option::of(prop_oneof![Just("UTF-8"), Just("ISO-8859-1")]),
            modifier in prop::option::of(prop_oneof![Just("euro"), Just("latin")]),
        ) {
            let mut spec = lang.to_owned();
            if let Some(c) = country {
                spec.push('_');
                spec.push_str(c);
            }
            if let Some(e) = encoding {
                spec.push('.');
                spec.push_str(e);
            }
            if let Some(m) = modifier {
                spec.push('@');
                spec.push_str(m);
            }

            let actual = locale::candidates(&spec);
            let mut expected = Vec::new();
            if !matches!(lang, "C" | "POSIX") {
                if let Some(c) = country {
                    let base = format!("{lang}_{c}");
                    if let Some(m) = modifier {
                        expected.push(format!("{base}@{m}"));
                    }
                    expected.push(base);
                }
                if let Some(m) = modifier {
                    expected.push(format!("{lang}@{m}"));
                }
                expected.push(lang.to_owned());
            }
            prop_assert_eq!(actual, expected);
        }

        #[test]
        fn parse_sections_never_panics_on_arbitrary_desktop_text(contents in any::<String>()) {
            let _ = parse_sections(&contents);
        }

        #[test]
        fn scanner_shadowing_sorting_and_lookup_match_reference_model(
            high_specs in prop::collection::vec(entry_spec_strategy(), 0..=4),
            low_specs in prop::collection::vec(entry_spec_strategy(), 0..=4),
            include_no_display in any::<bool>(),
        ) {
            let temp = tempfile::tempdir().unwrap();
            let high_dir = temp.path().join("high");
            let low_dir = temp.path().join("low");
            fs::create_dir_all(&high_dir).unwrap();
            fs::create_dir_all(&low_dir).unwrap();

            // Write distinct IDs per directory so each dir has deterministic entries.
            let mut written_high: HashMap<String, EntrySpec> = HashMap::new();
            for spec in high_specs {
                let id = format!("{}.desktop", spec.id_stem);
                if let std::collections::hash_map::Entry::Vacant(slot) = written_high.entry(id) {
                    write_entry(&high_dir, &spec);
                    slot.insert(spec);
                }
            }
            let mut written_low: HashMap<String, EntrySpec> = HashMap::new();
            for spec in low_specs {
                let id = format!("{}.desktop", spec.id_stem);
                if let std::collections::hash_map::Entry::Vacant(slot) = written_low.entry(id) {
                    write_entry(&low_dir, &spec);
                    slot.insert(spec);
                }
            }

            // Also place a Switchyard entry in high_dir to confirm it's always skipped.
            fs::write(
                high_dir.join("io.github.alyraffauf.Switchyard.desktop"),
                "[Desktop Entry]\nType=Application\nName=Switchyard\nExec=switchyard %u\nMimeType=x-scheme-handler/https;\n",
            )
            .unwrap();

            let scanner = Scanner::for_test(
                vec![high_dir, low_dir],
                vec!["en_US".into(), "en".into()],
                include_no_display,
            );
            let installed = scanner.installed();

            // Must be sorted by name and exclude Switchyard.
            for pair in installed.windows(2) {
                prop_assert!(pair[0].name <= pair[1].name);
            }
            prop_assert!(installed.iter().all(|b| !b.id.starts_with("io.github.alyraffauf.Switchyard")));

            // Compute expected visible map from high_dir shadowing low_dir.
            let mut effective = written_low;
            for (id, spec) in written_high {
                effective.insert(id, spec);
            }
            let mut expected_ids: HashMap<String, String> = HashMap::new();
            for (id, spec) in &effective {
                let visible = match spec.visibility {
                    EntryVisibility::Visible => true,
                    EntryVisibility::NoDisplay => include_no_display,
                    EntryVisibility::Hidden => false,
                };
                if visible && spec.http_handler && has_command(&spec.exec) {
                    expected_ids.insert(id.clone(), spec.name.clone());
                }
            }

            let actual_map: HashMap<String, String> = installed
                .iter()
                .map(|b| (b.id.clone(), b.name.clone()))
                .collect();
            prop_assert_eq!(&actual_map, &expected_ids);

            // `find` and `resolver` must agree with `installed` for every candidate ID.
            let resolve = scanner.resolver();
            for id in effective.keys() {
                let expected = expected_ids.get(id);
                let found = Scanner::for_test(
                    vec![temp.path().join("high"), temp.path().join("low")],
                    vec!["en_US".into(), "en".into()],
                    include_no_display,
                )
                .find(id);
                prop_assert_eq!(found.as_ref().map(|b| &b.name), expected);
                let resolved_config = resolve(id, BrowserSource::Config);
                prop_assert_eq!(resolved_config.as_ref().map(|b| &b.name), expected);
                let stem = id.strip_suffix(".desktop").unwrap();
                let resolved_link = resolve(stem, BrowserSource::Link);
                prop_assert_eq!(resolved_link.as_ref().map(|b| &b.name), expected);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use proptest::prelude::*;

    use crate::browsers::{APP_ID, DefaultBrowser};
    use crate::integration::{Change, Status, apply, status_at};

    #[derive(Clone, Copy, Debug)]
    enum IntegrationOp {
        EnableA,
        EnableB,
        RepairB,
        Disable,
    }

    proptest! {
        #[test]
        fn default_browser_classification_matches_handler_pair_contract(
            https in prop::option::of(prop_oneof![Just(APP_ID.to_owned()), "[a-z.]{3,16}"]),
            http in prop::option::of(prop_oneof![Just(APP_ID.to_owned()), "[a-z.]{3,16}"]),
        ) {
            let actual = DefaultBrowser::from_handlers(https.clone(), http.clone());
            let expected = match (https, http) {
                (Some(s), Some(p)) if s != p => DefaultBrowser::Split,
                (Some(id), Some(_)) if id == APP_ID => DefaultBrowser::Switchyard,
                (Some(id), Some(_)) => DefaultBrowser::Other(id),
                _ => DefaultBrowser::Unknown,
            };
            prop_assert_eq!(actual, expected);
        }

        #[test]
        fn browser_integration_state_machine_preserves_enabled_and_disabled_invariants(
            ops in prop::collection::vec(
                prop::sample::select(vec![
                    IntegrationOp::EnableA,
                    IntegrationOp::EnableB,
                    IntegrationOp::RepairB,
                    IntegrationOp::Disable,
                ]),
                1..=12,
            ),
        ) {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            let host_a = root.join("app-a/switchyard-native-host");
            let host_b = root.join("app-b/switchyard-native-host");
            let mut enabled = false;

            for op in ops {
                match op {
                    IntegrationOp::EnableA => {
                        apply(root, Change::Enable(&host_a)).unwrap();
                        enabled = true;
                    }
                    IntegrationOp::EnableB => {
                        apply(root, Change::Enable(&host_b)).unwrap();
                        enabled = true;
                    }
                    IntegrationOp::RepairB => {
                        apply(root, Change::Repair(&host_b)).unwrap();
                    }
                    IntegrationOp::Disable => {
                        apply(root, Change::Disable).unwrap();
                        enabled = false;
                    }
                }
                let expected = if enabled {
                    Status::Enabled
                } else {
                    Status::Disabled
                };
                prop_assert_eq!(status_at(root), expected);
            }
        }
    }
}
