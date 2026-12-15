// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use proptest::prelude::*;

use super::pattern::{Cache, compile_uncached, replace_all};
use super::tracking::{Filter, filter as filter_tracking, parse_rules};
use super::urls::{UrlParts, classify};
use super::*;

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9]([a-zA-Z0-9_-]{0,8}[a-zA-Z0-9])?"
}

fn domain_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(label_strategy(), 1..=4).prop_map(|labels| labels.join("."))
}

fn host_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => domain_strategy(),
        1 => (any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>())
            .prop_map(|(a, b, c, d)| format!("{a}.{b}.{c}.{d}")),
        1 => prop_oneof![
            Just("[::1]".to_owned()),
            Just("[2001:db8::1]".to_owned()),
            Just("[fe80::1%25eth0]".to_owned()),
            Just("[fe80::1%25en%200]".to_owned()),
        ],
    ]
}

fn scheme_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => Just("https".to_owned()),
        2 => Just("http".to_owned()),
        1 => Just("HTTPS".to_owned()),
        1 => Just("HTTP".to_owned()),
        1 => Just("ftp".to_owned()),
        1 => Just("file".to_owned()),
        1 => Just("mailto".to_owned()),
        1 => Just("switchyard".to_owned()),
        1 => Just("SwItChYaRd".to_owned()),
        1 => Just("custom+app-1.0".to_owned()),
        2 => Just(String::new()),
    ]
}

fn path_segment_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "[a-zA-Z0-9._~-]{1,10}",
        1 => "[a-zA-Z0-9 ]{1,8}",
        1 => Just("a%2Fb".to_owned()),
        1 => Just("café".to_owned()),
        1 => Just("[tag]".to_owned()),
    ]
}

fn query_field_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => ("[a-zA-Z0-9_]{1,8}", "[a-zA-Z0-9._~+-]{0,12}")
            .prop_map(|(k, v)| format!("{k}={v}")),
        1 => "[a-zA-Z0-9_]{1,8}",
        1 => domain_strategy().prop_map(|d| format!("next=https://{d}/a")),
        1 => Just("colours=red;blue".to_owned()),
        1 => Just("bad=%ZZ".to_owned()),
        1 => Just("encoded=hello%20world".to_owned()),
    ]
}

fn structured_url_strategy() -> impl Strategy<Value = String> {
    (
        scheme_strategy(),
        prop::option::of((
            "[a-zA-Z0-9._-]{1,6}",
            prop::option::of("[a-zA-Z0-9:@._-]{1,6}"),
        )),
        host_strategy(),
        prop::option::of(1_u16..=65535),
        prop::collection::vec(path_segment_strategy(), 0..=3),
        prop::option::of(prop::collection::vec(query_field_strategy(), 0..=4)),
        prop::option::of("[a-zA-Z0-9 ?/_~.-]{0,10}"),
        prop::bool::ANY,
    )
        .prop_map(
            |(scheme, userinfo, host, port, segments, query, fragment, pad)| {
                let mut url = String::new();
                if pad {
                    url.push_str("  ");
                }
                if !scheme.is_empty() {
                    url.push_str(&scheme);
                    url.push_str("://");
                }
                if let Some((user, pass)) = userinfo
                    && !scheme.is_empty()
                {
                    url.push_str(&user);
                    if let Some(pass) = pass {
                        url.push(':');
                        url.push_str(&pass);
                    }
                    url.push('@');
                }
                url.push_str(&host);
                if let Some(port) = port
                    && !scheme.is_empty()
                {
                    url.push(':');
                    url.push_str(&port.to_string());
                }
                for seg in segments {
                    url.push('/');
                    url.push_str(&seg);
                }
                if let Some(fields) = query {
                    url.push('?');
                    url.push_str(&fields.join("&"));
                }
                if let Some(frag) = fragment {
                    url.push('#');
                    url.push_str(&frag);
                }
                if pad {
                    url.push_str("\r\n ");
                }
                url
            },
        )
}

fn adversarial_str_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => any::<String>(),
        3 => prop::collection::vec(
            prop::sample::select(vec![
                'a', 'Z', '0', '/', ':', '?', '#', '&', '=', '%', '@', '[', ']',
                '.', '-', '_', '+', ';', ' ', '\t', '\r', '\n', '\0', '(', ')',
                '{', '}', '*', '?', '\\', '$', '^', '~', 'é', '１', '🦀', 'İ', 'Σ',
            ]),
            0..=48,
        )
        .prop_map(|chars| chars.into_iter().collect::<String>()),
    ]
}

fn clean_http_url_strategy() -> impl Strategy<Value = (String, String, String)> {
    (
        prop_oneof![Just("http".to_owned()), Just("https".to_owned())],
        domain_strategy(),
        prop::option::of(1_u16..=65535),
        prop::collection::vec("[a-zA-Z0-9._~-]{1,8}", 0..=3),
        prop::collection::vec(
            prop_oneof![
                ("[a-z]{1,6}", "[a-zA-Z0-9._~-]{0,8}")
                    .prop_filter("avoid known tracking keys", |(k, _)| {
                        !k.starts_with("utm")
                            && !matches!(
                                k.as_str(),
                                "fbclid"
                                    | "gclid"
                                    | "ref"
                                    | "taid"
                                    | "ftag"
                                    | "janet"
                                    | "eurl"
                                    | "tgclid"
                                    | "loclid"
                                    | "srclt"
                                    | "mc"
                            )
                            && remove_tracking_parameters(&format!("https://example.com/?{k}=1"))
                                == format!("https://example.com/?{k}=1")
                    })
                    .prop_map(|(k, v)| format!("{k}={v}")),
                Just("flag".to_owned()),
                Just("keep=a%20b".to_owned()),
                Just("semi=red;blue".to_owned()),
                Just("bad=%ZZ".to_owned()),
            ],
            0..=4,
        ),
        prop::option::of("[a-zA-Z0-9._~-]{1,8}"),
    )
        .prop_map(|(scheme, host, port, segments, query, frag)| {
            let mut prefix = format!("{scheme}://{host}");
            if let Some(port) = port {
                prefix.push(':');
                prefix.push_str(&port.to_string());
            }
            for seg in segments {
                prefix.push('/');
                prefix.push_str(&seg);
            }
            let suffix = frag.map_or_else(String::new, |f| format!("#{f}"));
            let q = query.join("&");
            (prefix, q, suffix)
        })
}

fn re2_atom_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "[a-zA-Z0-9._/-]{1,4}",
        1 => prop::sample::select(vec![
            r"\d", r"\D", r"\s", r"\S", r"\w", r"\W", r"\b", r"\B",
            r"\p{L}", r"\p{^L}", r"\P{^L}", r"\pL",
            r"\x{61}", r"\123", r"\\", r"\[", r"\]", r"\+",
            "[a-z]", "[^0-9]", "[a&&b]", "[a~~b]", "[[]tag[]]", "[]a[]",
            r"[\d-_]", r"[\p{L}-_]", "[[:digit:]]", "[[:alpha:]-]", "[--a]",
            "[a-z--b]", "{id}", "{01}", "{ 2 }",
        ])
        .prop_map(str::to_owned),
        1 => "[a-zA-Z0-9.+*?()\\[\\]{}^$]{0,6}".prop_map(|s| format!(r"\Q{s}\E")),
        1 => "[a-zA-Z0-9.+*?]{0,4}".prop_map(|s| format!(r"\Q{s}")),
        1 => prop::sample::select(vec![
            "(?i)", "(?m)", "(?s)", "(?U)", "(?ii)", "(?i-i)", "(?is-s)", "(?-i)",
            "(?i:abc)", "(?s-i:a.b)",
        ])
        .prop_map(str::to_owned),
        1 => prop::sample::select(vec![
            "(a)", "(?:ab)", "(?P<id>a)", "(?<id>b)", "(?P<01>a)", "(?<2nd>b)",
            "(?P<a_b>c)",
        ])
        .prop_map(str::to_owned),
        // Intentionally include invalid RE2 constructs to stress parser rejection paths.
        1 => prop::sample::select(vec![
            r"\u0061", r"\U00000061", r"\1", r"\7", "(?x)", "(?-u:a)", "(?R)",
            "(?i-)", "(?i-i-i)", "(?<a.b>a)", "(?P<>a)", "[[:bad:]]", "[a--b]",
            r"[\Qa\E]", "a++", "a+??", "a{2}+", "a{1001}", "(a{32}){32}", "[",
        ])
        .prop_map(str::to_owned),
    ]
}

fn re2_pattern_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        (
            re2_atom_strategy(),
            prop::sample::select(vec!["", "?", "+", "*", "*?", "{0,3}", "{2}", "{1,2}?"]),
        ),
        1..=5,
    )
    .prop_map(|parts| {
        parts
            .into_iter()
            .fold(String::new(), |mut acc, (atom, quant)| {
                acc.push_str(&atom);
                acc.push_str(quant);
                acc
            })
    })
}

fn condition_strategy() -> impl Strategy<Value = Condition> {
    prop_oneof![
        3 => (domain_strategy(), any::<bool>()).prop_map(|(pattern, negate)| Condition {
            r#type: "domain".into(),
            pattern,
            negate,
        }),
        3 => ("[a-zA-Z0-9._/éİΣ-]{1,10}", any::<bool>()).prop_map(|(pattern, negate)| Condition {
            r#type: "keyword".into(),
            pattern,
            negate,
        }),
        3 => (
            prop::collection::vec(prop_oneof![Just("*".to_owned()), label_strategy()], 1..=4)
                .prop_map(|parts| parts.join(".")),
            any::<bool>(),
        )
            .prop_map(|(pattern, negate)| Condition {
                r#type: "glob".into(),
                pattern,
                negate,
            }),
        3 => (re2_pattern_strategy(), any::<bool>()).prop_map(|(pattern, negate)| Condition {
            r#type: "regex".into(),
            pattern,
            negate,
        }),
        1 => (
            prop::sample::select(vec!["domain", "keyword", "glob", "regex", "invalid", ""]),
            adversarial_str_strategy(),
            any::<bool>(),
        )
            .prop_map(|(kind, pattern, negate)| Condition {
                r#type: kind.into(),
                pattern,
                negate,
            }),
    ]
}

fn rule_strategy() -> impl Strategy<Value = Rule> {
    (
        "[a-zA-Z0-9 ]{0,10}",
        prop::collection::vec(condition_strategy(), 0..=4),
        prop::sample::select(vec!["", "all", "any", "other"]),
        "[a-z.]{0,12}",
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
    prop_oneof![
        3 => (domain_strategy(), domain_strategy(), prop::bool::ANY).prop_map(
            |(find, replace, omit_type)| Redirection {
                name: String::new(),
                r#type: if omit_type { String::new() } else { "domain".into() },
                find,
                replace,
            },
        ),
        3 => (
            "[a-zA-Z0-9.*=?&_/-]{1,12}",
            "[a-zA-Z0-9.$_/-]{0,12}",
        )
            .prop_map(|(find, replace)| Redirection {
                name: String::new(),
                r#type: "wildcard".into(),
                find,
                replace,
            }),
        3 => (
            re2_pattern_strategy(),
            prop_oneof![
                "[a-zA-Z0-9/_-]{0,10}",
                Just("$1-$2-$$".to_owned()),
                Just("${1}x-$0-$01".to_owned()),
                Just("[$id]".to_owned()),
            ],
        )
            .prop_map(|(find, replace)| Redirection {
                name: String::new(),
                r#type: "regex".into(),
                find,
                replace,
            }),
    ]
}

#[derive(Clone, Debug)]
enum CacheOp {
    Compile(String),
    FinishScan,
}

fn cache_op_strategy() -> impl Strategy<Value = CacheOp> {
    let pool = vec![
        r"github\.com".to_owned(),
        r"gitlab\.com/\d+".to_owned(),
        r"\Qexample.com?a=1\E".to_owned(),
        r"(?i)docs\.\w+\.org".to_owned(),
        r"^https://[^/]+/api".to_owned(),
        r"[invalid".to_owned(),
        r"(a{32}){32}".to_owned(),
    ];
    prop_oneof![
        4 => prop::sample::select(pool).prop_map(CacheOp::Compile),
        2 => Just(CacheOp::FinishScan),
    ]
}

proptest! {
    #[test]
    fn sanitize_url_is_idempotent_on_structured_urls(raw in structured_url_strategy()) {
        let sanitized = sanitize_url(&raw);
        if !sanitized.is_empty() {
            prop_assert_eq!(sanitize_url(&sanitized), sanitized.clone());
            prop_assert!(
                sanitized.starts_with("http:")
                    || sanitized.starts_with("https:")
                    || sanitized.starts_with("file:")
                    || sanitized.starts_with("ftp:"),
                "unexpected sanitized scheme: {sanitized}"
            );
            prop_assert_eq!(
                prepare_url_for_routing(&sanitized, false, &[]),
                Ok(PreparedUrl::Browser(sanitized.clone()))
            );
        }
    }

    #[test]
    fn sanitize_url_is_idempotent_and_safe_on_arbitrary_strings(raw in adversarial_str_strategy()) {
        let sanitized = sanitize_url(&raw);
        let classified = classify(&raw);
        match classified {
            Ok(PreparedUrl::Browser(ref url)) => {
                prop_assert_eq!(&sanitized, url);
                prop_assert_eq!(sanitize_url(url), url.clone());
            }
            Ok(PreparedUrl::External(_)) | Err(_) => {
                prop_assert!(sanitized.is_empty());
            }
        }
        // Switchyard links must never sanitize to a browser link.
        let trimmed = raw.replace(['\r', '\n'], "");
        if trimmed.trim().split_once(':').is_some_and(|(s, _)| s.eq_ignore_ascii_case("switchyard")) {
            prop_assert!(classify(&raw).is_err());
        }
    }

    #[test]
    fn extract_domain_agrees_with_sanitized_http_url(
        host in domain_strategy(),
        segments in prop::collection::vec("[a-zA-Z0-9._~-]{1,8}", 0..=3),
        query in prop::option::of(prop::collection::vec(query_field_strategy(), 1..=3)),
        frag in prop::option::of("[a-zA-Z0-9._~-]{1,8}"),
        include_scheme in any::<bool>(),
    ) {
        let mut raw = if include_scheme {
            format!("https://{host}")
        } else {
            host.clone()
        };
        for seg in segments {
            raw.push('/');
            raw.push_str(&seg);
        }
        if let Some(fields) = query {
            raw.push('?');
            raw.push_str(&fields.join("&"));
        }
        if let Some(frag) = frag {
            raw.push('#');
            raw.push_str(&frag);
        }
        let sanitized = sanitize_url(&raw);
        prop_assert!(!sanitized.is_empty());
        prop_assert_eq!(extract_domain(&sanitized), host.clone());
        prop_assert_eq!(extract_domain(&raw), extract_domain(&sanitized));
    }

    #[test]
    fn extract_domain_ignores_credentials_port_path_query_and_fragment(
        scheme in prop_oneof![Just("http"), Just("https"), Just("ftp")],
        user in prop::option::of("[a-zA-Z0-9._-]{1,6}"),
        pass in prop::option::of("[a-zA-Z0-9._-]{1,6}"),
        host in domain_strategy(),
        port in prop::option::of(1_u16..=65535),
        path in prop::collection::vec("[a-zA-Z0-9._~-]{1,6}", 0..=2),
        query in prop::option::of("[a-zA-Z0-9=&._-]{0,16}"),
        frag in prop::option::of("[a-zA-Z0-9._-]{0,10}"),
    ) {
        let mut url = format!("{scheme}://");
        if let Some(u) = user {
            url.push_str(&u);
            if let Some(p) = pass {
                url.push(':');
                url.push_str(&p);
            }
            url.push('@');
        }
        url.push_str(&host);
        if let Some(p) = port {
            url.push(':');
            url.push_str(&p.to_string());
        }
        for seg in path {
            url.push('/');
            url.push_str(&seg);
        }
        if let Some(q) = query {
            url.push('?');
            url.push_str(&q);
        }
        if let Some(f) = frag {
            url.push('#');
            url.push_str(&f);
        }
        prop_assert_eq!(extract_domain(&url), host);
    }

    #[test]
    fn switchyard_url_roundtrips_encoded_target_and_browser_order(
        scheme in prop_oneof![Just("switchyard"), Just("SWITCHYARD"), Just("SwitchYard")],
        target in "[a-zA-Z0-9:/?&#=%+ ._~-]{1,40}",
        browsers in prop::collection::vec("[a-zA-Z0-9._-]{1,16}", 0..=4),
        extra_target in prop::option::of("[a-z]{1,10}"),
        extra_browser in prop::option::of("[a-z]{1,10}"),
    ) {
        let encoded_target = utf8_percent_encode(&target, NON_ALPHANUMERIC).to_string();
        let mut params = vec![format!("url={encoded_target}")];
        if !browsers.is_empty() {
            let joined = browsers.join(",");
            let encoded_browsers = utf8_percent_encode(&joined, NON_ALPHANUMERIC).to_string();
            params.push(format!("browser={encoded_browsers}"));
        }
        if let Some(dup) = extra_target {
            params.push(format!("url={dup}"));
        }
        if let Some(dup) = extra_browser {
            params.push(format!("browser={dup}"));
        }
        let raw = format!("{scheme}://open?{}", params.join("&"));
        let (parsed_target, parsed_browsers) = parse_switchyard_url(&raw).unwrap();
        prop_assert_eq!(parsed_target, target);
        if browsers.is_empty() {
            // If no initial browser param was provided, extra_browser becomes the first.
            if let Some(dup) = params.iter().find_map(|p| p.strip_prefix("browser=")) {
                prop_assert_eq!(parsed_browsers, vec![dup.to_owned()]);
            } else {
                prop_assert!(parsed_browsers.is_empty());
            }
        } else {
            prop_assert_eq!(parsed_browsers, browsers);
        }
    }

    #[test]
    fn parse_switchyard_url_never_panics_on_arbitrary_input(raw in adversarial_str_strategy()) {
        if let Ok((target, _)) = parse_switchyard_url(&raw) {
            prop_assert!(!target.is_empty());
        }
    }

    #[test]
    fn remove_tracking_parameters_is_idempotent(url in prop_oneof![structured_url_strategy(), adversarial_str_strategy()]) {
        let once = remove_tracking_parameters(&url);
        let twice = remove_tracking_parameters(&once);
        prop_assert_eq!(twice, once);
    }

    #[test]
    fn remove_tracking_restores_clean_url_after_inserting_trackers(
        (prefix, clean_query, suffix) in clean_http_url_strategy(),
        trackers in prop::collection::vec(
            prop::sample::select(vec![
                "utm_source=newsletter",
                "utm_medium=social",
                "utm_campaign=launch",
                "utm%5Fsource=encoded",
                "fbclid=IwAR123",
                "gclid=Cj0KCQ",
                "weekend-reading-link-012345=a",
            ]),
            1..=4,
        ),
        positions in prop::collection::vec(0_usize..10, 1..=4),
    ) {
        let mut fields: Vec<&str> = if clean_query.is_empty() {
            Vec::new()
        } else {
            clean_query.split('&').collect()
        };
        let expected = if clean_query.is_empty() {
            format!("{prefix}{suffix}")
        } else {
            format!("{prefix}?{clean_query}{suffix}")
        };
        for (tracker, pos) in trackers.into_iter().zip(positions) {
            let idx = pos % (fields.len() + 1);
            fields.insert(idx, tracker);
        }
        let dirty = format!("{prefix}?{}{suffix}", fields.join("&"));
        prop_assert_eq!(remove_tracking_parameters(&dirty), expected);
    }

    #[test]
    fn tracking_rule_parser_and_filter_match_reference_model(
        domain in domain_strategy(),
        keys in prop::collection::vec("[a-z0-9_]{1,8}", 1..=5),
        remove_name in "[a-z0-9_]{1,8}",
        except_name in "[a-z0-9_]{1,8}",
        domain_scoped in any::<bool>(),
    ) {
        let rule_text = if domain_scoped {
            format!("||{domain}^$removeparam={remove_name}\n@@||{domain}^$removeparam={except_name}")
        } else {
            format!("$removeparam={remove_name}\n@@$removeparam={except_name}")
        };
        let rules: Vec<Filter> = parse_rules(&rule_text);
        let query = keys
            .iter()
            .enumerate()
            .map(|(i, k)| format!("{k}={i}"))
            .collect::<Vec<_>>()
            .join("&");
        let url = format!("https://{domain}/p?{query}");
        let actual = filter_tracking(&url, &rules);

        let expected_fields: Vec<String> = keys
            .iter()
            .enumerate()
            .filter(|(_, k)| !(*k == &remove_name && *k != &except_name))
            .map(|(i, k)| format!("{k}={i}"))
            .collect();
        let expected = if expected_fields.is_empty() {
            format!("https://{domain}/p")
        } else {
            format!("https://{domain}/p?{}", expected_fields.join("&"))
        };
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn re2_translator_never_panics_on_arbitrary_or_structured_patterns(
        pattern in prop_oneof![re2_pattern_strategy(), adversarial_str_strategy()],
        haystack in adversarial_str_strategy(),
    ) {
        if let Ok(regex) = compile_uncached(&pattern) {
            let _ = regex.is_match(&haystack);
            let _ = replace_all(&regex, &haystack, "$0-$1-${1}-$$-$id");
        }
    }

    #[test]
    fn re2_quoted_literals_match_exact_text(
        literal in "[^\\\\]{0,30}",
        other in "[^\\\\]{0,30}",
    ) {
        let pattern = format!(r"^\Q{literal}\E$");
        let regex = compile_uncached(&pattern).unwrap();
        prop_assert!(regex.is_match(&literal));
        prop_assert_eq!(regex.is_match(&other), other == literal);
    }

    #[test]
    fn re2_repetition_budget_enforces_1000_product_bound(
        outer in 1_u32..=50,
        inner in 1_u32..=50,
        sibling in 1_u32..=50,
    ) {
        let nested = format!("(a{{{inner}}}){{{outer}}}");
        prop_assert_eq!(
            compile_uncached(&nested).is_ok(),
            outer.saturating_mul(inner) <= 1000
        );
        // Sibling branches use independent budgets.
        let branched = format!("(a{{{inner}}}|b{{{sibling}}}){{{outer}}}");
        prop_assert_eq!(
            compile_uncached(&branched).is_ok(),
            outer.saturating_mul(inner) <= 1000 && outer.saturating_mul(sibling) <= 1000
        );
    }

    #[test]
    fn re2_ascii_shorthands_reject_non_ascii_equivalents(
        non_ascii_digit in prop::sample::select(vec!['０', '１', '٩', '२']),
        non_ascii_word in prop::sample::select(vec!['é', 'λ', 'Ж', '中']),
        non_ascii_space in prop::sample::select(vec!['\u{00a0}', '\u{2003}', '\u{3000}']),
    ) {
        prop_assert!(!compile_uncached(r"^\d$").unwrap().is_match(&non_ascii_digit.to_string()));
        prop_assert!(compile_uncached(r"^\D$").unwrap().is_match(&non_ascii_digit.to_string()));
        prop_assert!(!compile_uncached(r"^\w$").unwrap().is_match(&non_ascii_word.to_string()));
        prop_assert!(compile_uncached(r"^\W$").unwrap().is_match(&non_ascii_word.to_string()));
        prop_assert!(!compile_uncached(r"^\s$").unwrap().is_match(&non_ascii_space.to_string()));
        prop_assert!(compile_uncached(r"^\S$").unwrap().is_match(&non_ascii_space.to_string()));
    }

    #[test]
    fn pattern_cache_matches_uncached_across_operation_histories(
        ops in prop::collection::vec(cache_op_strategy(), 1..=40),
        haystack in "[a-z0-9./:?=-]{0,30}",
    ) {
        let mut cache = Cache::default();
        let mut live_patterns: HashSet<String> = HashSet::new();
        let mut used_since_sweep: HashSet<String> = HashSet::new();
        let mut grew = false;
        for op in ops {
            match op {
                CacheOp::Compile(pattern) => {
                    let cached = cache.compile(&pattern);
                    let fresh = compile_uncached(&pattern);
                    prop_assert_eq!(cached.is_ok(), fresh.is_ok());
                    if let (Ok(c_re), Ok(f_re)) = (cached, fresh) {
                        prop_assert_eq!(c_re.is_match(&haystack), f_re.is_match(&haystack));
                        if !live_patterns.contains(&pattern) {
                            live_patterns.insert(pattern.clone());
                            grew = true;
                        }
                        used_since_sweep.insert(pattern);
                    }
                }
                CacheOp::FinishScan => {
                    cache.finish_scan();
                    if grew {
                        live_patterns.retain(|p| used_since_sweep.contains(p));
                        used_since_sweep.clear();
                        grew = false;
                    }
                    prop_assert_eq!(cache.len(), live_patterns.len());
                }
            }
            prop_assert_eq!(cache.len(), live_patterns.len());
        }
    }

    #[test]
    fn re2_replace_all_handles_numbered_named_and_duplicate_capture_groups(
        left in "[a-z]{1,6}",
        right in "[0-9]{1,6}",
        choose_first in any::<bool>(),
    ) {
        let re = compile_uncached("(?P<01>[a-z]+)-(?<2nd>[0-9]+)").unwrap();
        let input = format!("{left}-{right}");
        prop_assert_eq!(
            replace_all(&re, &input, "$0|$1|$2|$01|$2nd|${1}x|$9|$$|${bad-name}|$"),
            format!("{input}|{left}|{right}|{left}|{right}|{left}x||$|${{bad-name}}|$")
        );

        let dup_alt = compile_uncached("(?P<id>[a-z]+)|(?P<id>[0-9]+)").unwrap();
        let branch_input = if choose_first { &left } else { &right };
        prop_assert_eq!(
            replace_all(&dup_alt, branch_input, "[$id]"),
            format!("[{branch_input}]")
        );

        // When both duplicate-named groups participate, the first participating group wins.
        let dup_both = compile_uncached("(?P<id>[a-z]+)-(?P<id>[0-9]+)").unwrap();
        prop_assert_eq!(
            replace_all(&dup_both, &input, "[$id]"),
            format!("[{left}]")
        );
    }

    #[test]
    fn condition_negation_and_rule_logic_match_reference_model(
        rules in prop::collection::vec(rule_strategy(), 0..=6),
        url in prop_oneof![structured_url_strategy(), adversarial_str_strategy()],
    ) {
        for rule in &rules {
            for cond in &rule.conditions {
                let mut flipped = cond.clone();
                flipped.negate = !cond.negate;
                let valid = validate_condition_pattern(&cond.r#type, &cond.pattern).is_ok();
                if valid {
                    prop_assert_ne!(cond.matches(&url), flipped.matches(&url));
                } else {
                    let is_malformed_or_unknown = match cond.r#type.as_str() {
                        "regex" => compile_uncached(&cond.pattern).is_err(),
                        "domain" | "keyword" => false,
                        _ => true,
                    };
                    if is_malformed_or_unknown {
                        // Malformed regex/glob and unknown types must never match, even when negated.
                        prop_assert!(!cond.matches(&url));
                        prop_assert!(!flipped.matches(&url));
                    }
                }
            }

            let expected = if rule.conditions.is_empty() {
                false
            } else if matches!(rule.logic.as_str(), "" | "all") {
                rule.conditions.iter().all(|c| c.matches(&url))
            } else {
                rule.conditions.iter().any(|c| c.matches(&url))
            };
            prop_assert_eq!(rule.matches_conditions(&url), expected);
        }

        let expected_first = rules.iter().find(|r| r.matches_conditions(&url));
        prop_assert_eq!(first_match(&rules, &url), expected_first);
    }

    #[test]
    fn redirections_compose_associatively_and_preserve_domain_components(
        url in structured_url_strategy(),
        r1 in redirection_strategy(),
        r2 in redirection_strategy(),
    ) {
        let combined = apply_redirections(&url, &[r1.clone(), r2.clone()]);
        let sequential = apply_redirections(&apply_redirections(&url, &[r1]), &[r2]);
        prop_assert_eq!(combined, sequential);
    }

    #[test]
    fn domain_redirection_only_replaces_exact_host(
        scheme in prop_oneof![Just("http"), Just("https")],
        host in domain_strategy(),
        replacement in domain_strategy(),
        port in prop::option::of(1_u16..=65535),
        path in prop::collection::vec("[a-zA-Z0-9._~-]{1,6}", 0..=2),
        query in prop::option::of("[a-zA-Z0-9=&._-]{1,12}"),
        frag in prop::option::of("[a-zA-Z0-9._-]{1,8}"),
    ) {
        let mut suffix = String::new();
        if let Some(p) = port {
            suffix.push(':');
            suffix.push_str(&p.to_string());
        }
        for seg in path {
            suffix.push('/');
            suffix.push_str(&seg);
        }
        if let Some(q) = query {
            suffix.push('?');
            suffix.push_str(&q);
        }
        if let Some(f) = frag {
            suffix.push('#');
            suffix.push_str(&f);
        }
        let input = format!("{scheme}://{host}{suffix}");
        let redirect = Redirection {
            r#type: "domain".into(),
            find: host.to_ascii_uppercase(),
            replace: replacement.clone(),
            ..Default::default()
        };
        prop_assert_eq!(
            apply_redirections(&input, &[redirect]),
            format!("{scheme}://{replacement}{suffix}")
        );
    }

    #[test]
    fn wildcard_redirection_treats_replacement_literally(
        prefix in "p[a-z]{1,5}",
        needle in "n[a-z]{1,5}",
        suffix in "s[a-z]{1,5}",
        replacement in prop_oneof![Just("$1"), Just("$0"), Just("$$"), Just("${1}"), Just("plain")],
    ) {
        let url = format!("https://example.com/{prefix}/{needle}/{suffix}");
        let redirect = Redirection {
            r#type: "wildcard".into(),
            find: format!("/{needle}/"),
            replace: replacement.into(),
            ..Default::default()
        };
        prop_assert_eq!(
            apply_redirections(&url, &[redirect]),
            format!("https://example.com/{prefix}{replacement}{suffix}")
        );
    }

    #[test]
    fn validation_helpers_agree_with_individual_validators(
        conditions in prop::collection::vec(condition_strategy(), 0..=4),
        redirections in prop::collection::vec(redirection_strategy(), 0..=4),
    ) {
        let all_conds = !conditions.is_empty()
            && conditions
                .iter()
                .all(|c| validate_condition_pattern(&c.r#type, &c.pattern).is_ok());
        prop_assert_eq!(are_all_conditions_valid(&conditions), all_conds);

        let all_redirs = redirections
            .iter()
            .all(|r| validate_redirection(r).is_ok());
        prop_assert_eq!(are_all_redirections_valid(&redirections), all_redirs);

        // Every validated glob or regex condition must compile cleanly.
        for c in &conditions {
            if validate_condition_pattern(&c.r#type, &c.pattern).is_ok() {
                match c.r#type.as_str() {
                    "regex" => prop_assert!(compile_uncached(&c.pattern).is_ok()),
                    "glob" => {
                        let translated = c.pattern.replace('.', r"\.").replace('*', ".*");
                        let glob_regex = format!("^{translated}$");
                        prop_assert!(compile_uncached(&glob_regex).is_ok());
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn re2_class_ranges_with_escaped_endpoints_match_literal_equivalents(
        suffix in prop::sample::select(vec!["--b", "-b", "--", "-", "-0"]),
        sample in prop::collection::vec(prop::sample::select(vec!['a', 'm', 'z', '-', '0', 'b', 'A']), 1..=6),
    ) {
        let input: String = sample.into_iter().collect();
        let literal_pat = format!("^[a-z{suffix}]+$");
        let hex_end_pat = format!(r"^[a-\x{{7a}}{suffix}]+$");
        let hex2_end_pat = format!(r"^[a-\x7a{suffix}]+$");
        let hex_both_pat = format!(r"^[\x{{61}}-\x{{7a}}{suffix}]+$");
        let oct_end_pat = format!(r"^[a-\172{suffix}]+$");

        let lit = compile_uncached(&literal_pat);
        for (label, pat) in [
            ("hex_end", hex_end_pat),
            ("hex2_end", hex2_end_pat),
            ("hex_both", hex_both_pat),
            ("oct_end", oct_end_pat),
        ] {
            let other = compile_uncached(&pat);
            prop_assert_eq!(
                lit.is_ok(),
                other.is_ok(),
                "{} compile mismatch: {} ({:?}) vs {} ({:?})",
                label,
                literal_pat,
                lit,
                pat,
                other
            );
            if let (Ok(l), Ok(o)) = (&lit, &other) {
                prop_assert_eq!(
                    l.is_match(&input),
                    o.is_match(&input),
                    "{} match mismatch on {:?}: {} vs {}",
                    label,
                    input,
                    literal_pat,
                    pat
                );
            }
        }
    }

    #[test]
    fn re2_replace_all_never_reexpands_dollars_in_captured_text(
        captured in prop::collection::vec(
            prop::sample::select(vec!['a', '$', '1', '0', '{', '}', 'x']),
            1..=8,
        ).prop_map(|v| v.into_iter().collect::<String>()),
    ) {
        let re = compile_uncached("(.+)").unwrap();
        let result = replace_all(&re, &captured, "[$1]-[$$]");
        prop_assert_eq!(result, format!("[{captured}]-[$]"));
    }

    #[test]
    fn url_parts_parse_render_is_idempotent(raw in prop_oneof![structured_url_strategy(), adversarial_str_strategy()]) {
        if let Some(parts) = UrlParts::parse(&raw) {
            let rendered = parts.render();
            if let Some(reparsed) = UrlParts::parse(&rendered) {
                prop_assert_eq!(reparsed.render(), rendered);
            }
        }
    }
}
