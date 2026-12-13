// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn redirect(kind: &str, find: &str, replace: &str) -> Redirection {
    Redirection {
        r#type: kind.into(),
        find: find.into(),
        replace: replace.into(),
        ..Default::default()
    }
}

fn check_redirections(kind: &str, cases: &[(&str, &str, &str, &str)]) {
    for &(input, find, replace, expected) in cases {
        let rule = redirect(kind, find, replace);
        assert_eq!(
            apply_redirections(input, &[rule]),
            expected,
            "{input} {find}"
        );
    }
}

const DOMAIN_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://reddit.com/r/test",
        "reddit.com",
        "old.reddit.com",
        "https://old.reddit.com/r/test",
    ),
    (
        "https://old.reddit.com/r/test",
        "reddit.com",
        "old.reddit.com",
        "https://old.reddit.com/r/test",
    ),
    (
        "https://Reddit.COM/r/test",
        "reddit.com",
        "old.reddit.com",
        "https://old.reddit.com/r/test",
    ),
    (
        "https://reddit.com:8080/r/test",
        "reddit.com",
        "old.reddit.com",
        "https://old.reddit.com:8080/r/test",
    ),
    (
        "https://twitter.com/user?tab=posts",
        "twitter.com",
        "nitter.net",
        "https://nitter.net/user?tab=posts",
    ),
    (
        "https://github.com/user",
        "twitter.com",
        "nitter.net",
        "https://github.com/user",
    ),
    (
        "https://x.com/user",
        "x.com",
        "twitter.com",
        "https://twitter.com/user",
    ),
    (
        "https://example.com/page#section",
        "example.com",
        "new.example.com",
        "https://new.example.com/page#section",
    ),
    (
        "https://user:pass@example.com/path",
        "example.com",
        "new.example.com",
        "https://user:pass@new.example.com/path",
    ),
    (
        "http://example.com/path",
        "example.com",
        "new.example.com",
        "http://new.example.com/path",
    ),
    (
        "https://notexample.com/path",
        "example.com",
        "new.example.com",
        "https://notexample.com/path",
    ),
    (
        "https://other.com/example.com/path",
        "example.com",
        "new.example.com",
        "https://other.com/example.com/path",
    ),
    (
        "https://www.example.com/path",
        "www.example.com",
        "example.com",
        "https://example.com/path",
    ),
    ("not a url", "example.com", "new.example.com", "not a url"),
    (
        "https://example.com/search?q=test&page=1&sort=date",
        "example.com",
        "new.example.com",
        "https://new.example.com/search?q=test&page=1&sort=date",
    ),
    (
        "https://example.com/path%20with%20spaces",
        "example.com",
        "new.example.com",
        "https://new.example.com/path%20with%20spaces",
    ),
    (
        "https://example.com:443",
        "example.com",
        "new.example",
        "https://new.example:443",
    ),
];

#[test]
fn domain_matches_only_the_complete_host_and_preserves_other_components() {
    check_redirections("domain", DOMAIN_CASES);
}

const WILDCARD_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://example.com?utm_source=twitter&id=1",
        "utm_source=*&",
        "",
        "https://example.com?id=1",
    ),
    (
        "https://example.com?id=1&fbclid=abc123",
        "&fbclid=*",
        "",
        "https://example.com?id=1",
    ),
    (
        "https://example.com?fbclid=abc123",
        "fbclid=*",
        "",
        "https://example.com?",
    ),
    (
        "https://foo.com/foo/foo",
        "foo",
        "bar",
        "https://bar.com/bar/bar",
    ),
    (
        "https://example.com/tracking/page",
        "/tracking",
        "",
        "https://example.com/page",
    ),
    (
        "https://cdn.example.com/image.png",
        "cdn.*",
        "static.newsite.com",
        "https://static.newsite.com",
    ),
    (
        "https://example.com?UTM_SOURCE=twitter",
        "utm_source=*",
        "",
        "https://example.com?",
    ),
    (
        "https://www.example.com/path",
        "*www.",
        "",
        "example.com/path",
    ),
    (
        "https://example.com/a/b/c/d",
        "/a/*/c/*",
        "/x",
        "https://example.com/x",
    ),
    (
        "https://example.com/path?query=value",
        "?query=*",
        "",
        "https://example.com/path",
    ),
    (
        "https://example.com/path",
        "nomatch*",
        "replaced",
        "https://example.com/path",
    ),
    (
        "https://example.com/path",
        "path*",
        "newpath",
        "https://example.com/newpath",
    ),
    (
        "https://old.example.com/path",
        "old.",
        "new.",
        "https://new.example.com/path",
    ),
    (
        "https://example.com/path?utm_source=test#section",
        "?utm_source=*#",
        "#",
        "https://example.com/path#section",
    ),
    (
        "https://example.com/a/b/a/c",
        "/a/*",
        "/x",
        "https://example.com/x",
    ),
    (
        "https://example.com/old",
        "/old",
        "/$1",
        "https://example.com/$1",
    ),
];

#[test]
fn wildcards_match_greedily_and_substitute_literal_text() {
    check_redirections("wildcard", WILDCARD_CASES);
}

const REGEX_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://youtube.com/shorts/abc123xyz",
        r"youtube\.com/shorts/([^?]+)",
        "youtube.com/watch?v=$1",
        "https://youtube.com/watch?v=abc123xyz",
    ),
    (
        "https://foo.example.com/123",
        r"([a-z]+)\.example\.com/([0-9]+)",
        "new-$1.example.org/id/$2",
        "https://new-foo.example.org/id/123",
    ),
    (
        "https://example.com?utm_source=twitter&utm_medium=social&id=1",
        "[?&]utm_[a-z_]+=[^&]*",
        "",
        "https://example.com&id=1",
    ),
    (
        "https://amazon.com/dp/B001234/ref=sr_1_1?keywords=test",
        r"(amazon\.[^/]+/dp/[^/]+).*",
        "$1",
        "https://amazon.com/dp/B001234",
    ),
    (
        "https://example.com/page",
        "nomatch",
        "replaced",
        "https://example.com/page",
    ),
    (
        "https://example.com/tracking/page",
        "/tracking",
        "",
        "https://example.com/page",
    ),
    (
        "https://example.com/user/123/post/456",
        "/user/([0-9]+)/post/([0-9]+)",
        "/u/$1/p/$2",
        "https://example.com/u/123/p/456",
    ),
    (
        "https://example.com/2024/01/15/article",
        "/([0-9]{4})/([0-9]{2})/([0-9]{2})/",
        "/archive/$1-$2-$3/",
        "https://example.com/archive/2024-01-15/article",
    ),
    (
        "https://Example.COM/PATH",
        r"example\.com/path",
        "new.example.com/newpath",
        "https://Example.COM/PATH",
    ),
    (
        "https://Example.COM/PATH",
        r"(?i)example\.com/path",
        "new.example.com/newpath",
        "https://new.example.com/newpath",
    ),
    (
        "https://example.com/page",
        "[invalid",
        "replaced",
        "https://example.com/page",
    ),
    (
        "https://example.com/test",
        "test",
        "$1",
        "https://example.com/",
    ),
    (
        "https://example.com/price",
        "price",
        "cost$$100",
        "https://example.com/cost$100",
    ),
    (
        "https://www.google.com/search?q=test+query&sourceid=chrome",
        r"google\.com/search\?(.*)q=([^&]+)(.*)",
        "kagi.com/search?q=$2",
        "https://www.kagi.com/search?q=test+query",
    ),
    (
        "https://example.com/path?a=1&b=2",
        r"\?a=1&b=2",
        "?x=y",
        "https://example.com/path?x=y",
    ),
    (
        "https://example.com/prefix/match/suffix",
        "/match/",
        "/replaced/",
        "https://example.com/prefix/replaced/suffix",
    ),
    (
        "https://example.com/test",
        "/(test)(.*)",
        "/$1-end$2",
        "https://example.com/test-end",
    ),
];

#[test]
fn regex_replacements_expand_captures_and_leave_unmatched_text() {
    check_redirections("regex", REGEX_CASES);
}

#[test]
fn regex_replacements_preserve_capture_names_and_dollar_syntax() {
    for (pattern, replacement, expected) in [
        ("(a)", "$01-$1é-${1}é-${a-b}-$$", "--aé-${a-b}-$b"),
        ("(?P<id>a)|(?P<id>b)", "[$id]", "[a][b]"),
        ("(?P<01>a)(?<2nd>b)", "$01-$2nd-$2", "a-b-b"),
    ] {
        let rule = redirect("regex", pattern, replacement);
        assert_eq!(apply_redirections("ab", &[rule]), expected, "{pattern}");
    }
    assert!(validate_condition_pattern("regex", "(?<a.b>a)").is_err());
}

#[test]
fn redirections_run_in_declaration_order() {
    for (input, rules, expected) in [
        (
            "https://twitter.com/user?utm_source=share",
            vec![
                redirect("domain", "twitter.com", "nitter.net"),
                redirect("wildcard", "?utm_source=*", ""),
            ],
            "https://nitter.net/user",
        ),
        ("https://example.com", vec![], "https://example.com"),
        (
            "https://x.com/user",
            vec![
                redirect("domain", "x.com", "twitter.com"),
                redirect("domain", "twitter.com", "nitter.net"),
            ],
            "https://nitter.net/user",
        ),
        (
            "https://x.com/user/status/123456",
            vec![redirect("domain", "x.com", "nitter.net")],
            "https://nitter.net/user/status/123456",
        ),
        (
            "https://reddit.com/r/programming/comments/abc123",
            vec![redirect("domain", "reddit.com", "old.reddit.com")],
            "https://old.reddit.com/r/programming/comments/abc123",
        ),
        (
            "https://example.com/article?fbclid=ABC123&utm_source=facebook",
            vec![
                redirect("regex", "[?&]fbclid=[^&]*", ""),
                redirect("regex", "[?&]utm_source=[^&]*", ""),
            ],
            "https://example.com/article",
        ),
        (
            "https://www.amazon.com/dp/B0DZD91W4F/?tag=affiliate-20&linkCode=xyz&ref=abc",
            vec![redirect("regex", r"(amazon\.[a-z.]+/dp/[A-Z0-9]+).*", "$1")],
            "https://www.amazon.com/dp/B0DZD91W4F",
        ),
        (
            "https://www.google.com/search?q=test+search&sourceid=chrome&ie=UTF-8",
            vec![redirect(
                "regex",
                r"google\.com/search\?(.*)q=([^&]+)(.*)",
                "kagi.com/search?q=$2",
            )],
            "https://www.kagi.com/search?q=test+search",
        ),
        (
            "https://m.youtube.com/watch?v=abc123",
            vec![redirect("domain", "m.youtube.com", "youtube.com")],
            "https://youtube.com/watch?v=abc123",
        ),
        (
            "https://www.instagram.com/p/ABC123/",
            vec![
                redirect("domain", "www.instagram.com", "bibliogram.art"),
                redirect("domain", "instagram.com", "bibliogram.art"),
            ],
            "https://bibliogram.art/p/ABC123/",
        ),
        (
            "https://medium.com/@user/article-title-123abc",
            vec![redirect("domain", "medium.com", "scribe.rip")],
            "https://scribe.rip/@user/article-title-123abc",
        ),
        (
            "https://example.com/page?id=1&utm_source=twitter&utm_medium=social&utm_campaign=test&ref=abc",
            vec![
                redirect("regex", "[?&]utm_[a-z_]+=[^&]*", ""),
                redirect("regex", "[?&]ref=[^&]*", ""),
            ],
            "https://example.com/page?id=1",
        ),
        (
            "https://twitter.com/user?utm_source=share&s=20",
            vec![
                redirect("domain", "twitter.com", "nitter.net"),
                redirect("wildcard", "?utm_source=*", ""),
                redirect("wildcard", "&s=*", ""),
            ],
            "https://nitter.net/user",
        ),
        (
            "https://www.tiktok.com/@user/video/123456?is_from_webapp=1&sender_device=pc",
            vec![redirect("regex", r"\?.*", "")],
            "https://www.tiktok.com/@user/video/123456",
        ),
        (
            "https://www.google.com/amp/s/example.com/article",
            vec![redirect("regex", r"google\.com/amp/s/", "")],
            "https://www.example.com/article",
        ),
    ] {
        assert_eq!(apply_redirections(input, &rules), expected, "{input}");
    }
}

#[test]
fn omitted_type_defaults_to_exact_domain() {
    let rules = [redirect("", "reddit.com", "old.reddit.com")];
    for input in ["https://reddit.com/r/test", "https://old.reddit.com/r/test"] {
        assert_eq!(
            apply_redirections(input, &rules),
            "https://old.reddit.com/r/test"
        );
    }
}

#[test]
fn editor_validation_rejects_invalid_find_patterns_by_type() {
    for (kind, find, replace, valid) in [
        ("domain", "reddit.com", "old.reddit.com", true),
        ("", "twitter.com", "nitter.net", true),
        ("wildcard", "utm_*", "", true),
        ("domain", "*.reddit.com", "old.reddit.com", false),
        ("domain", "", "something", false),
        ("wildcard", "tracking", "", true),
        ("invalid", "test", "", false),
        ("regex", "test.*pattern", "replaced", true),
        ("regex", "[invalid", "replaced", false),
        ("regex", "([a-z]+)/([0-9]+)", "$2/$1", true),
        ("wildcard", "exactmatch", "replaced", true),
        ("domain", "example.com:8080", "example.com", false),
        ("domain", "example.com/path", "new.com", false),
        ("domain", "https://example.com", "new.com", false),
        ("domain", "   ", "example.com", false),
        ("domain", "example.com", "new.com", true),
    ] {
        let rule = redirect(kind, find, replace);
        assert_eq!(validate_redirection(&rule).is_ok(), valid, "{rule:?}");
        assert_eq!(are_all_redirections_valid(&[rule]), valid);
    }
}
