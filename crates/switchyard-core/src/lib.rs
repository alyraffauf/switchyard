// SPDX-License-Identifier: GPL-3.0-or-later

pub mod config;
pub mod native;
pub use switchyard_routing as routing;

use config::Config;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Browser {
    /// Desktop file ID on Linux or application bundle identifier on macOS.
    pub id: String,
    pub name: String,
    pub icon: String,
    /// Desktop entry Exec line on Linux or application path on macOS.
    pub exec: String,
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub exec: String,
}

#[must_use]
pub fn visible_browsers(browsers: &[Browser], config: &Config) -> Vec<Browser> {
    let mut visible: Vec<_> = browsers
        .iter()
        .filter(|browser| !config.hidden_browsers.contains(&browser.id))
        .cloned()
        .collect();
    if let Some(index) = visible
        .iter()
        .position(|browser| browser.id == config.favorite_browser)
    {
        visible[..=index].rotate_right(1);
    }
    visible
}

#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    Picker(String),
    External(String),
    Launched,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserSource {
    Link,
    Config,
}

/// Apply incoming browser preferences, then the first matching rule, then the
/// default. The platform supplies browser lookup and launch semantics.
///
/// # Errors
/// Rejects malformed links, nested Switchyard links and empty redirect results.
pub fn route(
    raw: &str,
    config: &Config,
    mut launch: impl FnMut(&str, &str, BrowserSource) -> bool,
) -> anyhow::Result<Route> {
    if raw.is_empty() {
        return Ok(Route::Picker(String::new()));
    }
    let (target, preferences) = if raw
        .split_once(':')
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("switchyard"))
    {
        routing::parse_switchyard_url(raw).map_err(anyhow::Error::msg)?
    } else {
        (raw.to_owned(), Vec::new())
    };
    let url = match routing::prepare_url_for_routing(
        &target,
        config.remove_tracking_parameters,
        &config.redirections,
    )
    .map_err(anyhow::Error::msg)?
    {
        routing::PreparedUrl::Browser(url) => url,
        routing::PreparedUrl::External(url) => return Ok(Route::External(url)),
    };

    for id in preferences {
        if launch(&id, &url, BrowserSource::Link) {
            return Ok(Route::Launched);
        }
    }

    // A matching rule owns the decision even if its browser is missing.
    let launched = match config.match_rule(&url) {
        Some(rule) => !rule.always_ask && launch(&rule.browser, &url, BrowserSource::Config),
        None => {
            !config.prompt_on_click
                && !config.favorite_browser.is_empty()
                && launch(&config.favorite_browser, &url, BrowserSource::Config)
        }
    };
    Ok(if launched {
        Route::Launched
    } else {
        Route::Picker(url)
    })
}

#[cfg(test)]
mod proptests;

#[cfg(test)]
mod tests {
    use super::*;
    use routing::{Condition, Redirection, Rule};

    #[test]
    fn only_unhandled_schemes_can_go_back_to_the_system() {
        let mut config = Config::default();
        let without_launch = |url: &str, config: &Config| route(url, config, |_, _, _| panic!());
        let mail = "mailto:friend@example.org";
        assert_eq!(
            without_launch(mail, &config).unwrap(),
            Route::External(mail.into())
        );
        for invalid in [
            "HTTPS://example.org/100%",
            "http://example.org:bad",
            "switchyard://open?url=switchyard%3A%2F%2Fopen",
            "switchyard://open?url=https%3A%2F%2Fexample.org%2F100%25",
        ] {
            assert!(without_launch(invalid, &config).is_err(), "{invalid}");
        }
        config.redirections.push(Redirection {
            r#type: "wildcard".into(),
            find: "https://example.org/*".into(),
            replace: String::new(),
            ..Default::default()
        });
        assert!(without_launch("https://example.org/page", &config).is_err());
    }

    #[test]
    fn preference_order_precedes_rules_and_uses_the_prepared_url() {
        let config = Config {
            remove_tracking_parameters: true,
            redirections: vec![Redirection {
                find: "old.example".into(),
                replace: "new.example".into(),
                ..Default::default()
            }],
            prompt_on_click: false,
            favorite_browser: "other.desktop".into(),
            ..Default::default()
        };
        let mut attempts = Vec::new();
        let prompt = route(
            "switchyard://open?url=https%3A%2F%2Fold.example%2Fpage%3Futm_source%3Ddemo&browser=missing.desktop,firefox",
            &config,
            |id, url, source| {
                assert_eq!(source, BrowserSource::Link);
                assert_eq!(url, "https://new.example/page");
                attempts.push(id.to_owned());
                id == "firefox"
            },
        ).unwrap();
        assert_eq!(attempts, ["missing.desktop", "firefox"]);
        assert_eq!(prompt, Route::Launched);
    }

    #[test]
    fn an_unavailable_or_interactive_rule_never_falls_through_to_favorite() {
        let mut config = Config {
            prompt_on_click: false,
            favorite_browser: "favorite".into(),
            rules: vec![Rule {
                browser: "missing".into(),
                conditions: vec![Condition {
                    r#type: "domain".into(),
                    pattern: "inbox.example".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let url = "https://inbox.example";
        assert_eq!(
            route(url, &config, |id, _, _| id == "favorite").unwrap(),
            Route::Picker(url.into())
        );
        config.rules[0].always_ask = true;
        assert_eq!(
            route(url, &config, |_, _, _| panic!()).unwrap(),
            Route::Picker(url.into())
        );
        assert_eq!(
            route("https://elsewhere.example", &config, |id, _, _| id
                == "favorite")
            .unwrap(),
            Route::Launched
        );
    }
}
