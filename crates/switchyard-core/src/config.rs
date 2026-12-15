// SPDX-License-Identifier: GPL-3.0-or-later

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::routing::{Redirection, Rule, validate_condition_pattern};

mod storage;
pub use storage::write_atomic;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "These are independent user preferences in the existing TOML format."
)]
pub struct Config {
    pub prompt_on_click: bool,
    pub favorite_browser: String,
    pub hidden_browsers: Vec<String>,
    pub check_default_browser: bool,
    pub show_app_names: bool,
    pub force_dark_mode: bool,
    pub stay_alive: bool,
    pub auto_close_after_copy: bool,
    pub remove_tracking_parameters: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub redirections: Vec<Redirection>,
    pub rules: Vec<Rule>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            prompt_on_click: true,
            favorite_browser: String::new(),
            hidden_browsers: Vec::new(),
            check_default_browser: true,
            show_app_names: cfg!(target_os = "macos"),
            force_dark_mode: !cfg!(target_os = "macos"),
            stay_alive: true,
            auto_close_after_copy: false,
            remove_tracking_parameters: false,
            redirections: Vec::new(),
            rules: Vec::new(),
        }
    }
}

impl Config {
    #[must_use]
    pub fn match_rule(&self, url: &str) -> Option<&Rule> {
        crate::routing::first_match(&self.rules, url)
    }
}

pub fn dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|home| !home.is_empty())
        .map_or_else(
            || env::home_dir().unwrap_or_default().join(".config"),
            PathBuf::from,
        )
        .join("switchyard")
}

#[must_use]
pub fn path() -> PathBuf {
    dir().join("config.toml")
}

pub(crate) fn parse(data: &str) -> Result<Config> {
    let mut table: toml::Table = toml::from_str(data)?;
    // Older versions used sanitize_links. A config may contain both keys,
    // in which case an explicit false in the current key must win.
    if let Some(legacy @ toml::Value::Boolean(_)) = table.remove("sanitize_links") {
        table.entry("remove_tracking_parameters").or_insert(legacy);
    }
    Ok(table.try_into()?)
}

/// Launching links must still work while a user repairs their TOML file.
/// Editors call `current` instead, so a failed read cannot replace a file.
#[must_use]
pub fn current_or_default() -> Config {
    current().unwrap_or_default()
}

/// # Errors
/// Returns the read or parse error for the active settings file.
pub fn current() -> Result<Config> {
    load(&path())
}

/// # Errors
/// Fails if the active settings cannot be locked, serialized or replaced.
pub fn replace(config: &Config) -> Result<()> {
    save(&path(), config)
}

/// Apply an editor submission to the most recent document. A validation
/// error or stale selection leaves the persisted settings untouched.
///
/// # Errors
/// Reports invalid input, a rejected change, concurrent edits or a failed save.
pub fn edit<T>(
    change: impl FnOnce(&mut Config) -> Result<T, String>,
) -> Result<(Config, T), String> {
    edit_at(&path(), change).map_err(|error| error.to_string())
}

pub(crate) fn edit_at<T>(
    path: &Path,
    change: impl FnOnce(&mut Config) -> Result<T, String>,
) -> Result<(Config, T)> {
    let original = storage::read(path)?;
    let mut config = match &original {
        Some(data) => parse(data)?,
        None => Config::default(),
    };
    let output = change(&mut config).map_err(anyhow::Error::msg)?;
    let data = toml::to_string(&config)?;
    let _lock = storage::lock(path)?;
    let pending = storage::PendingWrite::new(path, data.as_bytes())?;
    // Check the actual document immediately before replacement. External
    // editors need not honor our lock, and can change comments or unknown keys.
    if storage::read(path)? != original {
        anyhow::bail!("Settings changed on disk. Review the new settings and try again.");
    }
    pending.commit()?;
    Ok((config, output))
}

/// # Errors
/// Fails if a missing configuration cannot be created.
pub fn ensure_file() -> Result<PathBuf> {
    let file = path();
    if !file.try_exists()? {
        let _lock = storage::lock(&file)?;
        if !file.try_exists()? {
            export(&file, &Config::default())?;
        }
    }
    Ok(file)
}

/// # Errors
/// Returns an error for unreadable or malformed settings. A missing file uses defaults.
pub fn load(path: &Path) -> Result<Config> {
    match storage::read(path)? {
        Some(data) => parse(&data),
        None => Ok(Config::default()),
    }
}

/// # Errors
/// Fails if the directory, lock or new configuration cannot be written.
pub fn save(path: &Path, config: &Config) -> Result<()> {
    let _lock = storage::lock(path)?;
    export(path, config)
}

/// # Errors
/// Returns an error if the active settings cannot be read or the export fails.
pub fn export_current(destination: &Path) -> Result<()> {
    export(destination, &current()?)
}

/// # Errors
/// Fails if serialization or atomic replacement of the destination fails.
pub fn export(path: &Path, config: &Config) -> Result<()> {
    write_atomic(path, toml::to_string(config)?.as_bytes())?;
    Ok(())
}

/// # Errors
/// Rejects missing, unreadable or malformed files and invalid rule conditions.
pub fn import(path: &Path) -> Result<Config> {
    let config = parse(&fs::read_to_string(path)?)?;
    for (index, rule) in config.rules.iter().enumerate() {
        for condition in &rule.conditions {
            if let Err(message) = validate_condition_pattern(&condition.r#type, &condition.pattern)
            {
                anyhow::bail!("Invalid condition in rule {}. {message}", index + 1);
            }
        }
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::Condition;

    #[test]
    fn missing_config_has_defaults_but_missing_import_fails() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("config.toml");
        let loaded = load(&file).unwrap();
        assert!(loaded.prompt_on_click && loaded.check_default_browser);
        assert_eq!(loaded.force_dark_mode, !cfg!(target_os = "macos"));
        assert!(loaded.stay_alive);
        assert!(!loaded.auto_close_after_copy && !loaded.remove_tracking_parameters);
        assert_eq!(loaded.show_app_names, cfg!(target_os = "macos"));
        assert_eq!(loaded.rules, []);
        assert_eq!(loaded.redirections, []);
        assert_eq!(loaded.hidden_browsers, Vec::<String>::new());
        assert_eq!(loaded.favorite_browser, "");
        assert!(import(&file).is_err());
    }

    #[test]
    fn invalid_config_reports_errors_without_partial_preferences() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("config.toml");
        assert!(load(temp.path()).is_err());
        for document in [
            "prompt_on_click = [invalid\n",
            "prompt_on_click = false\nauto_close_after_copy = 'sometimes'\n",
        ] {
            fs::write(&file, document).unwrap();
            let result = load(&file);
            assert!(result.is_err());
            assert_eq!(result.unwrap_or_default(), Config::default());
            assert!(import(&file).is_err());
        }
    }

    #[test]
    fn both_readers_honor_omitted_and_legacy_preferences() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("config.toml");
        for (preferences, remove_tracking) in [
            ("", false),
            ("sanitize_links = true", true),
            (
                "remove_tracking_parameters = false\nsanitize_links = true",
                false,
            ),
            (
                "sanitize_links = false\nremove_tracking_parameters = true",
                true,
            ),
        ] {
            fs::write(
                &file,
                format!("prompt_on_click = false\nauto_close_after_copy = true\n{preferences}"),
            )
            .unwrap();
            for read in [load, import] {
                let config = read(&file).unwrap();
                assert!(!config.prompt_on_click);
                assert_eq!(config.force_dark_mode, Config::default().force_dark_mode);
                assert!(config.auto_close_after_copy);
                assert_eq!(config.rules, []);
                assert_eq!(config.remove_tracking_parameters, remove_tracking);
            }
        }
    }

    #[test]
    fn settings_and_rules_round_trip_through_export_and_nested_config_directory() {
        let config = parse(
            r"
            favorite_browser = 'firefox.desktop'
            hidden_browsers = ['test.desktop']
            sanitize_links = true

            [[redirections]]
            find = 'example.com'
            replace = 'git.example.com'

            [[rules]]
            browser = 'browser.desktop'
            name = 'Code'
            logic = 'all'
            [[rules.conditions]]
            type = 'glob'
            pattern = '*.example.com'
            [[rules.conditions]]
            type = 'keyword'
            pattern = 'private'
            negate = true
        ",
        )
        .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("switchyard/config.toml");
        let backup = temp.path().join("backup.toml");
        save(&path, &config).unwrap();
        export(&backup, &load(&path).unwrap()).unwrap();
        let restored = import(&backup).unwrap();
        assert_eq!(restored, config);
        assert_eq!(
            restored
                .match_rule("https://git.example.com")
                .unwrap()
                .browser,
            "browser.desktop"
        );
        assert!(
            restored
                .match_rule("https://git.example.com/private")
                .is_none()
        );
        let document = fs::read_to_string(&backup).unwrap();
        assert!(document.contains("remove_tracking_parameters = true"));
        assert!(!document.contains("sanitize_links"));
    }

    #[test]
    fn competing_edits_reject_the_stale_write_and_preserve_the_latest_file() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("config.toml");
        save(&file, &Config::default()).unwrap();
        let result = edit_at(&file, |stale| {
            edit_at(&file, |latest| {
                latest.remove_tracking_parameters = true;
                Ok(())
            })
            .unwrap();
            stale.favorite_browser = "old".into();
            Ok(())
        });
        assert!(result.is_err());
        let saved = load(&file).unwrap();
        assert!(saved.remove_tracking_parameters && saved.favorite_browser.is_empty());
    }

    #[test]
    fn saving_follows_a_writable_link_but_preserves_managed_settings() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("config.toml");
        let target = temp.path().join("settings");
        fs::write(&target, "prompt_on_click = false").unwrap();
        symlink("settings", &file).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        save(&file, &Config::default()).unwrap();
        assert!(file.is_symlink());
        assert!(load(&target).unwrap().prompt_on_click);
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o640
        );

        fs::set_permissions(&target, fs::Permissions::from_mode(0o444)).unwrap();
        let before = fs::read(&target).unwrap();
        let result = edit_at(&file, |config| {
            config.prompt_on_click = false;
            Ok(())
        });
        assert!(result.is_err() && file.is_symlink());
        assert_eq!(fs::read(&target).unwrap(), before);
    }

    #[test]
    fn import_rejects_invalid_negated_globs_before_replacing_preferences() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("backup.toml");
        fs::write(
            &file,
            "[[rules]]\n[[rules.conditions]]\ntype = 'glob'\npattern = '['\nnegate = true",
        )
        .unwrap();
        assert!(import(&file).is_err());
    }

    fn rule(browser: &str, conditions: &[(&str, &str)]) -> Rule {
        Rule {
            browser: browser.into(),
            conditions: conditions
                .iter()
                .map(|(kind, value)| Condition {
                    r#type: (*kind).into(),
                    pattern: (*value).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn first_match_wins_even_when_a_later_rule_is_more_specific() {
        let mut config = Config::default();
        assert!(config.match_rule("https://github.com").is_none());
        config.rules = vec![
            Rule::default(),
            rule("first.desktop", &[("keyword", "github")]),
            rule("firefox.desktop", &[("domain", "github.com")]),
            rule("chrome.desktop", &[("domain", "gitlab.com")]),
            Rule {
                always_ask: true,
                ..rule("", &[("keyword", "work")])
            },
        ];
        for (url, expected) in [
            (
                "https://github.com/user/repo",
                Some(("first.desktop", false)),
            ),
            (
                "https://gitlab.com/user/repo",
                Some(("chrome.desktop", false)),
            ),
            ("https://work.example.com", Some(("", true))),
            ("https://example.com", None),
        ] {
            assert_eq!(
                config
                    .match_rule(url)
                    .map(|rule| (rule.browser.as_str(), rule.always_ask)),
                expected
            );
        }
    }

    #[test]
    fn skips_partial_matches_and_falls_back_to_wildcards() {
        let config = Config {
            rules: vec![
                rule(
                    "specific",
                    &[("domain", "docs.github.com"), ("keyword", "api")],
                ),
                rule("general", &[("glob", "*.github.com")]),
                Rule {
                    logic: "any".into(),
                    ..rule(
                        "git",
                        &[
                            ("domain", "github.com"),
                            ("domain", "gitlab.com"),
                            ("domain", "bitbucket.org"),
                        ],
                    )
                },
            ],
            ..Default::default()
        };
        for (url, expected) in [
            ("https://docs.github.com/api/reference", "specific"),
            ("https://docs.github.com/help", "general"),
            ("https://other.github.com/", "general"),
            ("https://bitbucket.org/user/repo", "git"),
        ] {
            assert_eq!(config.match_rule(url).unwrap().browser, expected);
        }
    }
}
