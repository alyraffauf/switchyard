// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::{Value, json};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use switchyard_core::config::write_atomic;

const HOST: &str = "io.github.alyraffauf.switchyard";
const ENTRY: &str = "switchyard-native-host";
const BROWSERS: &[(&str, &str)] = &[
    ("Chrome", "Google/Chrome"),
    ("Chromium", "Chromium"),
    ("Firefox and Zen", "Mozilla"),
    ("Helium", "net.imput.helium"),
    ("Brave", "BraveSoftware/Brave-Browser"),
    ("Edge", "Microsoft Edge"),
    ("Vivaldi", "Vivaldi"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Disabled,
    Enabled,
    Managed,
}

fn support() -> io::Result<PathBuf> {
    std::env::home_dir()
        .map(|home| home.join("Library/Application Support"))
        .ok_or_else(|| io::Error::other("Missing home directory"))
}

fn bundle_host() -> io::Result<PathBuf> {
    // Keep the symlink name. It selects native messaging mode before AppKit starts.
    let host = std::env::current_exe()?.with_file_name(ENTRY);
    if !host.is_file()
        || host
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation")
    {
        return Err(io::Error::other(
            "Move Switchyard.app to Applications and open it there.",
        ));
    }
    Ok(host)
}

fn destinations(support: &Path) -> impl Iterator<Item = (&'static str, bool, PathBuf)> {
    BROWSERS.iter().map(|&(browser, directory)| {
        (
            browser,
            directory == "Mozilla",
            support
                .join(directory)
                .join(format!("NativeMessagingHosts/{HOST}.json")),
        )
    })
}

// The manifests are the preference. This includes previous installs and honors
// removal by the standalone installer without maintaining a second flag.
#[must_use]
pub fn status() -> Status {
    support().map_or(Status::Disabled, |root| status_at(&root))
}

pub(crate) fn status_at(root: &Path) -> Status {
    let mut status = Status::Disabled;
    for (_, _, path) in destinations(root) {
        if path.is_symlink() {
            return Status::Managed;
        }
        if path.is_file() {
            status = Status::Enabled;
        }
    }
    status
}

/// # Errors
/// Reports unavailable paths or browsers whose registrations could not be changed.
pub fn set_enabled(enabled: bool) -> io::Result<()> {
    let root = support()?;
    if status_at(&root) == Status::Managed {
        return Err(io::Error::other(
            "Browser integration is managed externally.",
        ));
    }
    if enabled {
        apply(&root, Change::Enable(&bundle_host()?))
    } else {
        apply(&root, Change::Disable)
    }
}

/// Update existing registrations only. Never opt a new user or browser in.
///
/// # Errors
/// Reports registrations that could not be repaired.
pub fn repair() -> io::Result<()> {
    let root = support()?;
    if status_at(&root) == Status::Enabled {
        apply(&root, Change::Repair(&bundle_host()?))?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Change<'a> {
    Enable(&'a Path),
    Repair(&'a Path),
    Disable,
}

pub(crate) fn apply(root: &Path, change: Change<'_>) -> io::Result<()> {
    let mut failures = Vec::new();
    for (browser, mozilla, path) in destinations(root) {
        if let Err(error) = update(&path, mozilla, change) {
            failures.push(format!("{browser} ({})\n{error}", path.display()));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(failures.join("\n\n")))
    }
}

fn update(path: &Path, mozilla: bool, change: Change<'_>) -> io::Result<()> {
    if path.is_symlink() {
        return Err(io::Error::other("This registration is managed externally."));
    }
    let existing = match fs::read(path) {
        Ok(bytes) => {
            let value: Value = serde_json::from_slice(&bytes)?;
            if value["name"] != HOST {
                return Err(io::Error::other(
                    "This registration belongs to another host.",
                ));
            }
            Some(value)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    match change {
        Change::Disable => {
            if existing.is_some() {
                fs::remove_file(path)?;
            }
        }
        Change::Repair(host) => {
            // Only change the path. Keep the user's extension permissions and
            // working aliases. Old Nix store paths may still exist after updates.
            if let Some(mut current) = existing
                && let Some(previous) = current["path"].as_str().map(Path::new)
                && previous != host
                && (previous.starts_with("/nix/store") || !previous.is_file())
            {
                current["path"] = json!(host);
                write_atomic(path, &serde_json::to_vec_pretty(&current)?)?;
            }
        }
        Change::Enable(host) => {
            let manifest = manifest(host, mozilla);
            if existing.as_ref() != Some(&manifest) {
                if let Some(folder) = path.parent() {
                    fs::create_dir_all(folder)?;
                }
                write_atomic(path, &serde_json::to_vec_pretty(&manifest)?)?;
            }
        }
    }
    Ok(())
}

fn manifest(host: &Path, mozilla: bool) -> Value {
    let mut manifest = json!({
        "name": HOST,
        "description": "Switchyard browser selector",
        "type": "stdio",
        "path": host,
    });
    if mozilla {
        manifest["allowed_extensions"] = json!(["switchyard@alyraffauf.github.io"]);
    } else {
        manifest["allowed_origins"] = json!([
            "chrome-extension://ncehhpikkabfdcceimdhjjjodogflokc/",
            "chrome-extension://gmdmmjfmpfbmddgphjbkbbmdolkifloi/"
        ]);
    }
    manifest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_the_app_repairs_existing_paths_and_respects_uninstall() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let old = root.join("old").join(ENTRY);
        let new = root.join("new").join(ENTRY);
        apply(root, Change::Repair(&old)).unwrap();
        assert_eq!(status_at(root), Status::Disabled);

        apply(root, Change::Enable(&old)).unwrap();
        assert_eq!(status_at(root), Status::Enabled);
        let (_, _, path) = destinations(root).next().unwrap();
        let mut customized = manifest(&old, false);
        customized["allowed_origins"] = json!(["chrome-extension://example/"]);
        fs::write(&path, customized.to_string()).unwrap();

        apply(root, Change::Repair(&new)).unwrap();
        customized["path"] = json!(new);
        let repaired: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(repaired, customized);

        apply(root, Change::Disable).unwrap();
        apply(root, Change::Repair(&new)).unwrap();
        assert_eq!(status_at(root), Status::Disabled);
    }

    #[test]
    fn managed_registrations_cannot_be_replaced_or_unlinked() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let (_, _, path) = destinations(root).next().unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let source = root.join("managed.json");
        let contents = manifest(Path::new("/nix/store/old/host"), false).to_string();
        fs::write(&source, &contents).unwrap();
        std::os::unix::fs::symlink(&source, &path).unwrap();
        assert_eq!(status_at(root), Status::Managed);

        let host = Path::new("/Applications/new/host");
        for change in [Change::Enable(host), Change::Repair(host), Change::Disable] {
            assert!(update(&path, false, change).is_err());
            assert_eq!(fs::read_link(&path).unwrap(), source);
            assert_eq!(fs::read_to_string(&source).unwrap(), contents);
        }
    }

    #[test]
    fn failed_destinations_do_not_block_the_other_browsers() {
        let temp = tempfile::tempdir().unwrap();
        let support = temp.path();
        for file in ["Chromium", "Microsoft Edge"] {
            fs::write(support.join(file), b"keep").unwrap();
        }
        let error = apply(
            support,
            Change::Enable(Path::new(
                "/Applications/Switchyard.app/Contents/MacOS/switchyard-native-host",
            )),
        )
        .unwrap_err()
        .to_string();
        for file in ["Chromium", "Microsoft Edge"] {
            assert!(error.contains(support.join(file).to_string_lossy().as_ref()));
            assert_eq!(fs::read(support.join(file)).unwrap(), b"keep");
        }
        for dir in ["Google/Chrome", "Mozilla", "Vivaldi"] {
            assert!(
                support
                    .join(dir)
                    .join(format!("NativeMessagingHosts/{HOST}.json"))
                    .is_file()
            );
        }
    }

    #[test]
    fn manifests_point_to_bundle_host_and_authorize_the_correct_extension() {
        let temp = tempfile::tempdir().unwrap();
        let target = Path::new(
            "/Users/Example User/Applications/Switchyard.app/Contents/MacOS/switchyard-native-host",
        );
        apply(temp.path(), Change::Enable(target)).unwrap();
        for (directory, allowed, absent) in [
            ("Google/Chrome", "allowed_origins", "allowed_extensions"),
            ("Mozilla", "allowed_extensions", "allowed_origins"),
        ] {
            let path = temp
                .path()
                .join(directory)
                .join(format!("NativeMessagingHosts/{HOST}.json"));
            let json: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            assert_eq!(json["path"], json!(target));
            assert!(json[allowed].is_array());
            assert!(json.get(absent).is_none());
        }
    }
}
