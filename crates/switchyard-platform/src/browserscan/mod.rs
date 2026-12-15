// SPDX-License-Identifier: GPL-3.0-or-later

//! Discover HTTP(S) handlers in the XDG application search path.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use switchyard_core::BrowserSource;
use walkdir::WalkDir;

use crate::browser::{Action, Browser, has_command};

pub(crate) mod locale;

fn is_self(id: &str) -> bool {
    id.is_empty() || id.starts_with("io.github.alyraffauf.Switchyard")
}

#[must_use]
pub fn installed() -> Vec<Browser> {
    Scanner::default().installed()
}

#[must_use]
pub fn find(id: &str) -> Option<Browser> {
    Scanner::default().find(id)
}

/// Custom profiles often use `NoDisplay` to stay out of the app grid. Switchyard
/// includes these by default, but callers can opt into launcher-style filtering.
pub struct Scanner {
    pub include_no_display: bool,
    directories: Vec<PathBuf>,
    locales: Vec<String>,
}

impl Default for Scanner {
    fn default() -> Self {
        Self {
            include_no_display: true,
            directories: applications_dirs(),
            locales: locale::preferences(),
        }
    }
}

impl Scanner {
    #[cfg(test)]
    pub(crate) fn for_test(
        directories: Vec<PathBuf>,
        locales: Vec<String>,
        include_no_display: bool,
    ) -> Self {
        Self {
            include_no_display,
            directories,
            locales,
        }
    }

    // A nested path and a flat filename can map to the same ID. Pick the
    // first path before parsing so even hidden or invalid entries shadow later ones.
    fn entries(&self) -> impl Iterator<Item = (String, PathBuf)> + '_ {
        let mut seen = HashSet::new();
        self.directories
            .iter()
            .flat_map(|directory| desktop_files(directory))
            .filter(move |(id, _)| !is_self(id) && seen.insert(id.clone()))
    }

    #[must_use]
    pub fn installed(&self) -> Vec<Browser> {
        let mut browsers: Vec<_> = self
            .entries()
            .filter_map(|(id, path)| self.read(&id, &path))
            .collect();
        browsers.sort_by(|a, b| a.name.cmp(&b.name));
        browsers
    }

    // Index paths once per request, then parse only the requested desktop files.
    pub(super) fn resolver(self) -> impl Fn(&str, BrowserSource) -> Option<Browser> {
        let paths: HashMap<_, _> = self.entries().collect();
        move |id, source| {
            let id = if source == BrowserSource::Link && !id.ends_with(".desktop") {
                &format!("{id}.desktop")
            } else {
                id
            };
            self.read(id, paths.get(id)?)
        }
    }

    #[must_use]
    pub fn find(&self, id: &str) -> Option<Browser> {
        if is_self(id) || !id.ends_with(".desktop") || id.contains('/') {
            return None;
        }
        let (_, path) = self.entries().find(|(candidate, _)| candidate == id)?;
        self.read(id, &path)
    }

    fn read(&self, id: &str, path: &Path) -> Option<Browser> {
        let contents = fs::read_to_string(path).ok()?;
        let sections = parse_sections(&contents);
        let entry = sections.iter().find(|s| s.name == "Desktop Entry")?;
        if entry.get("Type") != "Application"
            || entry.get("Hidden").eq_ignore_ascii_case("true")
            || (!self.include_no_display && entry.get("NoDisplay").eq_ignore_ascii_case("true"))
            || !entry.get("MimeType").split(';').any(|mime| {
                matches!(
                    mime.trim(),
                    "x-scheme-handler/http" | "x-scheme-handler/https"
                )
            })
        {
            return None;
        }

        let exec = entry.command()?;
        Some(Browser {
            id: id.into(),
            name: entry.localized("Name", &self.locales),
            icon: entry.localized("Icon", &self.locales),
            exec,
            actions: sections
                .iter()
                .filter_map(|s| s.action(&self.locales))
                .collect(),
        })
    }
}

fn applications_dirs() -> Vec<PathBuf> {
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let data_home = env::var_os("XDG_DATA_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".local/share")));
    let data_dirs = env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut roots = Vec::new();
    roots.extend(data_home);
    roots.extend(env::split_paths(&data_dirs).filter(|path| !path.as_os_str().is_empty()));
    roots.push("/var/lib/flatpak/exports/share".into());
    if let Some(home) = home {
        roots.push(home.join(".local/share/flatpak/exports/share"));
    }
    let mut seen = HashSet::new();
    roots
        .into_iter()
        .filter(|root| seen.insert(root.clone()))
        .map(|root| root.join("applications"))
        .collect()
}

fn desktop_files(directory: &Path) -> impl Iterator<Item = (String, PathBuf)> + '_ {
    WalkDir::new(directory)
        .sort_by_file_name()
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| {
            !entry.file_type().is_dir()
                && entry.file_name().as_encoded_bytes().ends_with(b".desktop")
        })
        .filter_map(move |entry| {
            let relative = entry.path().strip_prefix(directory).ok()?;
            let id = relative.to_string_lossy().replace('/', "-");
            Some((id, entry.into_path()))
        })
}

pub(crate) struct Section<'a> {
    name: &'a str,
    keys: Vec<(&'a str, &'a str)>,
}

// Keep section order for action menus. Some desktop files provide actions
// without listing them in the Desktop Entry's Actions key.
pub(crate) fn parse_sections(contents: &str) -> Vec<Section<'_>> {
    let mut sections = Vec::new();
    for line in contents.lines().map(str::trim) {
        if line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            sections.push(Section {
                name: name.trim(),
                keys: Vec::new(),
            });
        } else if let Some(section) = sections.last_mut()
            && let Some((key, value)) = line.split_once('=')
        {
            section.keys.push((key.trim(), value.trim()));
        }
    }
    sections
}

impl Section<'_> {
    fn get(&self, key: &str) -> &str {
        self.keys
            .iter()
            .find(|(name, _)| *name == key)
            .map_or("", |(_, value)| *value)
    }

    fn localized(&self, key: &str, locales: &[String]) -> String {
        for locale in locales {
            let value = self.get(&format!("{key}[{locale}]"));
            if !value.is_empty() {
                return locale::unescape(value);
            }
        }
        locale::unescape(self.get(key))
    }

    fn command(&self) -> Option<String> {
        let exec = locale::unescape(self.get("Exec"));
        has_command(&exec).then_some(exec)
    }

    fn action(&self, locales: &[String]) -> Option<Action> {
        let id = self.name.strip_prefix("Desktop Action ")?;
        if id.is_empty() || self.get("Name").is_empty() {
            return None;
        }
        Some(Action {
            id: id.into(),
            name: self.localized("Name", locales),
            exec: self.command()?,
        })
    }
}

#[cfg(test)]
mod tests;
