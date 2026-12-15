// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

mod proptests;
mod redirections;

#[test]
fn accepts_browser_schemes_and_adds_https_to_bare_hosts() {
    for (raw, expected) in [
        ("example.com", "https://example.com"),
        ("example.com/page", "https://example.com/page"),
        ("  example.com  ", "https://example.com"),
        ("https://example.com", "https://example.com"),
        ("http://example.com", "http://example.com"),
        (
            "https://example.com/path?q=1",
            "https://example.com/path?q=1",
        ),
        ("file:///home/user/doc.html", "file:///home/user/doc.html"),
        (
            "ftp://ftp.example.com/file.zip",
            "ftp://ftp.example.com/file.zip",
        ),
        (
            "HTTPS://GitHub.com:443/Some\r\nPath",
            "https://GitHub.com:443/SomePath",
        ),
        (
            "https://example.com/a b/é#1 2",
            "https://example.com/a%20b/%C3%A9#1%202",
        ),
        (
            "file:///home/user/My Document.html",
            "file:///home/user/My%20Document.html",
        ),
        ("https://[::1]:1234/", "https://[::1]:1234/"),
    ] {
        assert_eq!(sanitize_url(raw), expected, "{raw}");
    }
}

#[test]
fn rejects_non_browser_schemes_local_paths_and_malformed_urls() {
    for raw in [
        "mailto:user@example.com",
        "tel:+1234567890",
        "javascript:void(0)",
        "data:text/html,<h1>Hi</h1>",
        "",
        "   ",
        "/home/user/file.html",
        "./file.html",
        "myapp://action",
        "http://host:wrong",
        "http://[broken",
        "http://[fe80::1%25]/",
        "http://[fe80::1%25eth%00x]/",
        "http://[fe80::1%25eth%2fx]/",
        "http://example.com/bad%2",
        "https://word word",
        "https://host/%zzz",
        "https://%40example.com",
        "https://example.com:\t9",
    ] {
        assert_eq!(sanitize_url(raw), "", "{raw}");
    }
}

#[test]
fn extracts_domain_without_credentials_port_path_or_query() {
    for (raw, domain) in [
        ("https://example.com", "example.com"),
        ("https://example.com/path/page", "example.com"),
        ("https://example.com:8080/path", "example.com"),
        ("https://example.com?q=test", "example.com"),
        ("http://example.com", "example.com"),
        ("https://www.example.com", "www.example.com"),
        ("https://api.v2.example.com", "api.v2.example.com"),
        ("example.com", "example.com"),
        ("example.com/path", "example.com"),
        (
            "example.com/redirect?next=https://other.example/page",
            "example.com",
        ),
        ("example.com?next=https://other.example", "example.com"),
        ("https://user:pass@example.com", "example.com"),
        ("https://192.168.1.1", "192.168.1.1"),
        ("https://192.168.1.1:8080", "192.168.1.1"),
        ("http://localhost:3000", "localhost"),
        ("http://[::1]:8080", "::1"),
        ("https://[fe80::1%25eth0]/", "fe80::1%eth0"),
    ] {
        assert_eq!(extract_domain(raw), domain, "{raw}");
    }
}

#[test]
fn switchyard_links_decode_the_target_once_and_keep_browser_preference_order() {
    for (query, target, browsers) in [
        (
            "url=https://example.com&browser=org.mozilla.firefox",
            "https://example.com",
            vec!["org.mozilla.firefox"],
        ),
        (
            "url=https://example.com&browser=org.mozilla.firefox,com.google.Chrome",
            "https://example.com",
            vec!["org.mozilla.firefox", "com.google.Chrome"],
        ),
        ("url=https://example.com", "https://example.com", vec![]),
        (
            "url=https%3A%2F%2Fexample.com%3Ffoo%3Dbar&browser=org.mozilla.firefox",
            "https://example.com?foo=bar",
            vec!["org.mozilla.firefox"],
        ),
        (
            "url=https%3A%2F%2Fexample.com%2Fa%252Fb&url=ignored&browser=a%2Cb",
            "https://example.com/a%2Fb",
            vec!["a", "b"],
        ),
    ] {
        let (actual, preferences) =
            parse_switchyard_url(&format!("switchyard://open?{query}")).unwrap();
        assert_eq!(actual, target);
        assert_eq!(preferences, browsers);
    }
}

#[test]
fn rejects_invalid_switchyard_links() {
    for raw in [
        "http://open?url=https://example.com",
        "switchyard://launch?url=https://example.com",
        "switchyard://open:42?url=https://example.com",
        "switchyard://open?browser=org.mozilla.firefox",
        "switchyard://open?url=%zz",
        "switchyard://open?url=",
    ] {
        assert!(parse_switchyard_url(raw).is_err(), "{raw}");
    }
}

fn condition(kind: &str, pattern: &str) -> Condition {
    Condition {
        r#type: kind.into(),
        pattern: pattern.into(),
        negate: false,
    }
}

#[test]
fn keywords_lowercase_each_character_independently() {
    assert!(condition("keyword", "id").matches("https://example.org/İD"));
    assert!(condition("keyword", "οσ").matches("https://example.org/ΟΣ"));
}

#[test]
fn negation_inverts_valid_conditions_only() {
    for (kind, pattern, url, matches) in [
        ("domain", "github.com", "https://github.com/user/repo", true),
        ("domain", "github.com", "https://GitHub.COM/user", true),
        ("domain", "github.com", "https://gitlab.com", false),
        ("domain", "github.com", "https://api.github.com", false),
        ("keyword", "github", "https://github.com", true),
        ("keyword", "github", "https://example.com/github/repo", true),
        ("keyword", "github", "https://example.com?repo=github", true),
        ("keyword", "github", "https://GITHUB.com", true),
        ("keyword", "github", "https://gitlab.com", false),
        ("glob", "*.github.com", "https://api.github.com", true),
        ("glob", "*.github.com", "https://deep.sub.github.com", true),
        ("glob", "github.com", "https://github.com", true),
        ("glob", "*.gitlab.com", "https://github.com", false),
        (
            "glob",
            "*.*.example.com",
            "https://api.v2.example.com",
            true,
        ),
        ("glob", "*.io", "https://example.io", true),
        (
            "regex",
            r"github\.com",
            "https://github.com/user/repo",
            true,
        ),
        (
            "regex",
            r"github\.com/user\d+",
            "https://github.com/user123/repo",
            true,
        ),
        ("regex", r"gitlab\.com", "https://github.com", false),
    ] {
        let mut item = condition(kind, pattern);
        assert_eq!(item.matches(url), matches, "{item:?} {url}");
        item.negate = true;
        assert_ne!(item.matches(url), matches, "{item:?} {url}");
    }
    for mut invalid in [
        condition("regex", "[invalid"),
        condition("glob", "["),
        condition("glob", "example|.*"),
        condition("invalid", "example.com"),
    ] {
        assert!(!invalid.matches("https://example.com"));
        invalid.negate = true;
        assert!(!invalid.matches("https://example.com"));
    }
}

#[test]
fn unicode_property_caret_reverses_the_match() {
    assert!(condition("regex", r"\p{^L}").matches("4"));
    assert!(!condition("regex", r"\p{^L}").matches("λ"));
    assert!(condition("regex", r"[\P{^L}]").matches("λ"));
}

#[test]
fn all_is_the_default_and_empty_rules_never_match() {
    let url = "https://github.com/user/repo";
    let matches = condition("domain", "github.com");
    let misses = condition("domain", "gitlab.com");
    for (conditions, all, any) in [
        (vec![], false, false),
        (vec![matches.clone()], true, true),
        (vec![misses.clone()], false, false),
        (
            vec![matches.clone(), condition("keyword", "user")],
            true,
            true,
        ),
        (vec![matches.clone(), misses.clone()], false, true),
        (vec![misses.clone(), matches], false, true),
        (
            vec![misses.clone(), condition("keyword", "bitbucket")],
            false,
            false,
        ),
        (
            vec![
                misses.clone(),
                condition("domain", "bitbucket.com"),
                condition("domain", "github.com"),
            ],
            false,
            true,
        ),
        (
            vec![
                misses,
                condition("regex", r"github\.com/[a-z]+/"),
                condition("glob", "*.bitbucket.com"),
            ],
            false,
            true,
        ),
    ] {
        for (logic, expected) in [("", all), ("all", all), ("any", any)] {
            let rule = Rule {
                logic: logic.into(),
                conditions: conditions.clone(),
                ..Default::default()
            };
            assert_eq!(rule.matches_conditions(url), expected, "{rule:?}");
        }
    }
}

#[test]
fn rust_only_unicode_escapes_never_match_even_when_negated() {
    for pattern in [r"\u0061", r"\U00000061", r"[\u0061]"] {
        assert!(validate_condition_pattern("regex", pattern).is_err());
        assert!(
            !Condition {
                negate: true,
                ..condition("regex", pattern)
            }
            .matches("z")
        );
    }
    assert!(condition("regex", r"\Q\u0061\E").matches(r"\u0061"));
}

#[test]
fn negated_conditions_combine_with_all_and_any() {
    let excluded = Condition {
        negate: true,
        ..condition("domain", "gist.github.com")
    };
    let mut rule = Rule {
        conditions: vec![condition("glob", "*.github.com"), excluded],
        ..Default::default()
    };
    assert!(!rule.matches_conditions("https://gist.github.com"));
    assert!(rule.matches_conditions("https://api.github.com"));
    rule.conditions[0] = Condition {
        negate: true,
        ..condition("keyword", "admin")
    };
    assert!(rule.matches_conditions("https://other.com/user"));
    rule.logic = "any".into();
    assert!(rule.matches_conditions("https://gist.github.com"));
    assert!(!rule.matches_conditions("https://gist.github.com/admin"));
}

#[test]
fn repeated_flags_apply_the_last_value() {
    assert!(condition("regex", "(?ii)a").matches("A"));
    assert!(condition("regex", "(?i-i)a").matches("a"));
    assert!(!condition("regex", "(?i-i)a").matches("A"));
    assert!(validate_condition_pattern("regex", "(?i-i-i)a").is_err());
}

#[test]
fn domain_and_wildcard_validation_uses_the_editor_messages() {
    for pattern in [
        "example.com",
        "api.example.com",
        "deep.api.example.com",
        "my-site.example.com",
        "site123.example.com",
        "my_site.example.com",
    ] {
        assert!(validate_condition_pattern("domain", pattern).is_ok());
    }
    for pattern in [
        "*.example.com",
        "example.*",
        "api.*.example.com",
        "*.*.example.com",
        "my-*.example.com",
        "site*.example.com",
    ] {
        assert!(validate_condition_pattern("glob", pattern).is_ok());
    }
    for (kind, pattern, message) in [
        (
            "domain",
            "*.example.com",
            "Wildcards not allowed in domain patterns (use Wildcard type instead)",
        ),
        (
            "domain",
            "example?.com",
            "Wildcards not allowed in domain patterns (use Wildcard type instead)",
        ),
        ("domain", "example .com", "Domain cannot contain spaces"),
        (
            "domain",
            ".example.com",
            "Domain cannot start or end with a dot",
        ),
        (
            "domain",
            "example.com.",
            "Domain cannot start or end with a dot",
        ),
        (
            "domain",
            "-example.com",
            "Domain cannot start or end with a hyphen",
        ),
        (
            "domain",
            "example.com-",
            "Domain cannot start or end with a hyphen",
        ),
        (
            "domain",
            "example.com/path",
            "Domain contains invalid character: /",
        ),
        (
            "domain",
            "example@test.com",
            "Domain contains invalid character: @",
        ),
        (
            "glob",
            "* .example.com",
            "Wildcard pattern cannot contain spaces",
        ),
        (
            "glob",
            ".example.com",
            "Wildcard pattern cannot start with a dot",
        ),
        (
            "glob",
            "example.com.",
            "Wildcard pattern cannot end with a dot",
        ),
        (
            "glob",
            "example@*.com",
            "Wildcard pattern contains invalid character: @",
        ),
        (
            "glob",
            "example.com/*",
            "Wildcard pattern contains invalid character: /",
        ),
    ] {
        assert_eq!(
            validate_condition_pattern(kind, pattern).unwrap_err(),
            message
        );
    }
}

#[test]
fn re2_classes_match_literal_brackets_and_set_operators() {
    for (pattern, input) in [
        (r"[[]tag[]]", "[tag]"),
        (r"^[^[]+$", "name"),
        (r"^[\p{L}-_]+$", "ana-maría_"),
        (r"^[\P{^L}-_]+$", "ana-maría_"),
        (r"^[\pL-_]+$", "ana-maría_"),
        (r"^[a&&b]+$", "a&b"),
        (r"^[a~~b]+$", "a~b"),
        (r"^[--a]+$", "09A"),
        (r"^[a-z--b]+$", "0az"),
        (r"^[a-\x{7a}--b]+$", "0az"),
        (r"^[a-\x7a--b]+$", "0az"),
        (r"^[a-\172--b]+$", "0az"),
        (r"^[[:digit:][&]+$", "[123&"),
        (r"^[]a[]+$", "[]a"),
    ] {
        assert!(condition("regex", pattern).matches(input), "{pattern}");
    }
    assert!(validate_condition_pattern("regex", "[a--b]").is_err());
    assert!(validate_condition_pattern("regex", "[[:bad:]]").is_err());
}

#[test]
fn editor_requires_at_least_one_condition_and_every_pattern_must_be_valid() {
    assert!(!are_all_conditions_valid(&[]));
    let valid = condition("domain", "example.com");
    assert!(are_all_conditions_valid(std::slice::from_ref(&valid)));
    for (kind, pattern, expected) in [
        ("domain", "example.com", true),
        ("domain", "*.example.com", false),
        ("keyword", "github", true),
        ("keyword", "/api/v2/", true),
        ("glob", "*.example.com", true),
        ("glob", "* .example.com", false),
        ("regex", r"^https://.*\.example\.com", true),
        ("regex", "[invalid", false),
        ("invalid_type", "example.com", false),
        ("keyword", "", false),
        ("domain", "", false),
        ("regex", "", false),
        ("glob", "", false),
    ] {
        assert_eq!(validate_condition_pattern(kind, pattern).is_ok(), expected);
        assert_eq!(
            are_all_conditions_valid(&[valid.clone(), condition(kind, pattern)]),
            expected
        );
    }
}

#[test]
fn re2_distinguishes_literal_braces_from_repetitions() {
    for literal in ["{id}", "a{01}", "a{1,02}", "a{ 2 }", "a{"] {
        assert!(condition("regex", literal).matches(literal), "{literal}");
    }
    for pattern in [r"\p{L}+", r"\x{61}{1,2}?", r"[?+*]+", r"(?i)a+?", r"\++"] {
        assert!(
            validate_condition_pattern("regex", pattern).is_ok(),
            "{pattern}"
        );
    }
    for invalid in ["a++", "a**", "a?+", "a{2}+", "a{2}{3}", "a+??"] {
        assert!(
            validate_condition_pattern("regex", invalid).is_err(),
            "{invalid}"
        );
        assert!(
            !Condition {
                negate: true,
                ..condition("regex", invalid)
            }
            .matches("z")
        );
    }
}

#[test]
fn persisted_regexes_use_re2_quoting_ascii_classes_and_limits() {
    for (pattern, input, expected) in [
        (
            r"\Qhttps://example.com?q=(a)\E",
            "https://example.com?q=(a)",
            true,
        ),
        (r"\Q.com", "https://example-com", false),
        (r"\\Q", r"\Q", true),
        (r"foo\d+", "foo１２", false),
        (r"\bfoo\b", "éfoo１２", true),
        (r"^[\w.-]+$", "éfoo", false),
        (r"\s", "\u{a0}", false),
        (r"\123", "S", true),
        (r"(a{10}|b{5}){100}", "b", false),
        (r"a{32}b{32}", "ab", false),
    ] {
        assert!(
            validate_condition_pattern("regex", pattern).is_ok(),
            "{pattern}"
        );
        assert_eq!(
            condition("regex", pattern).matches(input),
            expected,
            "{pattern}"
        );
    }
    for invalid in [
        r"\1",
        "a{1,1001}",
        "(a{32}){32}",
        "(?:a{2,31}|b{50,}){21}",
        "(?x) foo ",
        "(?-u:a)",
    ] {
        assert!(
            validate_condition_pattern("regex", invalid).is_err(),
            "{invalid}"
        );
    }
    let redirect = Redirection {
        r#type: "regex".into(),
        find: r"\Q?q=\E(\w+)".into(),
        replace: "/$1".into(),
        ..Default::default()
    };
    assert_eq!(
        apply_redirections("https://a.test?q=fooé", &[redirect]),
        "https://a.test/fooé"
    );
}
