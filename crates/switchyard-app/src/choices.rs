// SPDX-License-Identifier: GPL-3.0-or-later

use switchyard_core::{Browser, config::Config, routing::Rule};

#[must_use]
pub fn is_hidden(config: &Config, id: &str) -> bool {
    config.hidden_browsers.iter().any(|hidden| hidden == id)
}

pub fn set_hidden(config: &mut Config, id: &str, hidden: bool) {
    if !hidden {
        config.hidden_browsers.retain(|item| item != id);
    } else if !is_hidden(config, id) {
        config.hidden_browsers.push(id.to_owned());
    }
}

pub fn set_favorite(config: &mut Config, id: &str) {
    id.clone_into(&mut config.favorite_browser);
}

/// Keep IDs paired with the displayed rows, even for identical browser names.
pub struct BrowserChoices {
    rows: Vec<(String, String)>,
    pub selected: usize,
}

impl BrowserChoices {
    fn new(browsers: &[Browser], current: &str, first: Option<&str>) -> Self {
        let mut rows = Vec::new();
        if let Some(label) = first {
            rows.push((String::new(), label.to_owned()));
        }
        rows.extend(browsers.iter().map(|b| (b.id.clone(), b.name.clone())));
        // Keep a temporarily unavailable destination selectable by ID.
        let selected = match rows.iter().position(|(id, _)| id == current) {
            Some(index) => index,
            None if current.is_empty() => 0,
            None => {
                rows.push((current.to_owned(), current.to_owned()));
                rows.len() - 1
            }
        };
        Self { rows, selected }
    }

    #[must_use]
    pub fn favorite(browsers: &[Browser], config: &Config) -> Self {
        Self::new(browsers, &config.favorite_browser, Some("None"))
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.rows.iter().map(|(id, _)| id.as_str())
    }

    #[must_use]
    pub fn id(&self, index: usize) -> Option<&str> {
        self.rows.get(index).map(|(id, _)| id.as_str())
    }

    #[must_use]
    pub fn labels(&self) -> Vec<&str> {
        self.rows.iter().map(|(_, name)| name.as_str()).collect()
    }

    #[must_use]
    pub fn selected_id(&self) -> &str {
        self.id(self.selected).unwrap_or_default()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AskControl {
    Switch,
    Menu,
}

pub struct RuleBrowsers {
    pub choices: BrowserChoices,
    pub always_ask: bool,
    previous: String,
}

impl RuleBrowsers {
    #[must_use]
    pub fn new(browsers: &[Browser], rule: Option<&Rule>, control: AskControl) -> Self {
        let previous = rule.map_or("", |rule| rule.browser.as_str());
        let always_ask = rule.is_some_and(|rule| rule.always_ask);
        let choices = match control {
            AskControl::Switch => BrowserChoices::new(browsers, previous, None),
            AskControl::Menu => {
                let current = if always_ask {
                    ""
                } else if rule.is_none() {
                    browsers.first().map_or("", |browser| &browser.id)
                } else {
                    previous
                };
                BrowserChoices::new(browsers, current, Some("Ask Every Time"))
            }
        };
        Self {
            always_ask: always_ask || choices.selected_id().is_empty(),
            choices,
            previous: previous.to_owned(),
        }
    }

    #[must_use]
    pub fn destination(&self, index: usize, always_ask: bool) -> Option<Destination> {
        let browser = match self.choices.id(index) {
            Some(id) => id.to_owned(),
            None if always_ask => String::new(),
            None => return None,
        };
        Some(Destination {
            browser,
            always_ask,
        })
    }

    /// The menu's ask row has no browser of its own. Keep the saved ID.
    #[must_use]
    pub fn menu_destination(&self, index: usize) -> Option<Destination> {
        if index == 0 {
            return Some(Destination {
                browser: self.previous.clone(),
                always_ask: true,
            });
        }
        self.destination(index, false)
    }
}

pub struct Destination {
    pub browser: String,
    pub always_ask: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorite_distinguishes_duplicate_names_and_a_missing_id_from_none() {
        let browsers = ["a", "b"].map(|id| Browser {
            id: id.into(),
            name: "Browser".into(),
            ..Default::default()
        });
        let mut config = Config {
            favorite_browser: "missing".into(),
            ..Default::default()
        };
        let choices = BrowserChoices::favorite(&browsers, &config);
        assert_eq!(choices.labels()[choices.selected], "missing");
        set_favorite(&mut config, choices.id(2).unwrap());
        assert_eq!(config.favorite_browser, "b");
        set_favorite(&mut config, choices.id(choices.selected).unwrap());
        assert_eq!(config.favorite_browser, "missing");
        set_favorite(&mut config, choices.id(0).unwrap());
        assert_eq!(config.favorite_browser, "");
    }

    #[test]
    fn toggling_a_browser_keeps_unavailable_hidden_ids() {
        let mut config = Config {
            hidden_browsers: vec!["missing".into(), "a".into(), "a".into()],
            ..Default::default()
        };
        set_hidden(&mut config, "a", false);
        assert!(!is_hidden(&config, "a"));
        set_hidden(&mut config, "a", true);
        set_hidden(&mut config, "a", true);
        assert_eq!(config.hidden_browsers, ["missing", "a"]);
    }

    #[test]
    fn a_new_rule_uses_the_first_browser_or_asks_when_none_are_available() {
        let installed = [Browser {
            id: "first".into(),
            ..Default::default()
        }];
        for control in [AskControl::Switch, AskControl::Menu] {
            let available = RuleBrowsers::new(&installed, None, control);
            assert_eq!(available.choices.selected_id(), "first");
            assert!(!available.always_ask);
            assert!(RuleBrowsers::new(&[], None, control).always_ask);
        }
    }

    #[test]
    fn asking_retains_the_saved_menu_target_or_current_switch_selection() {
        let installed = [Browser {
            id: "installed".into(),
            ..Default::default()
        }];
        let rule = Rule {
            browser: "missing".into(),
            ..Default::default()
        };
        let menu = RuleBrowsers::new(&installed, Some(&rule), AskControl::Menu);
        let saved = menu.menu_destination(menu.choices.selected).unwrap();
        assert_eq!(saved.browser, "missing");
        assert!(!saved.always_ask);
        let ask = menu.menu_destination(0).unwrap();
        assert_eq!(ask.browser, "missing");
        assert!(ask.always_ask);
        let switch = RuleBrowsers::new(&installed, Some(&rule), AskControl::Switch);
        let ask = switch.destination(0, true).unwrap();
        assert_eq!(ask.browser, "installed");
        assert!(ask.always_ask);
    }
}
