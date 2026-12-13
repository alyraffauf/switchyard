// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::json;
use std::{fs, io, path::Path};
use switchyard_core::config::write_atomic;

const HOST: &str = "io.github.alyraffauf.switchyard";

/// Browsers pass their own arguments, so the bundle supplies a host entry point
/// that selects native messaging mode without an extra flag or a shell script.
///
/// # Errors
/// Reports an unavailable host or home directory, or lists the browsers whose manifests failed.
pub fn install() -> io::Result<()> {
    let host = std::env::current_exe()?.with_file_name("switchyard-native-host");
    if !host.is_file() {
        return Err(io::Error::other("Open the packaged Switchyard.app first."));
    }
    let home = std::env::home_dir().ok_or_else(|| io::Error::other("Missing home directory"))?;
    write_manifests(&home.join("Library/Application Support"), &host)
}

fn write_manifests(support: &Path, host: &Path) -> io::Result<()> {
    let mut installed = Vec::new();
    let mut failures = Vec::new();
    for (browser, directory) in [
        ("Chrome", "Google/Chrome"),
        ("Chromium", "Chromium"),
        ("Firefox and Zen", "Mozilla"),
        ("Helium", "net.imput.helium"),
        ("Brave", "BraveSoftware/Brave-Browser"),
        ("Edge", "Microsoft Edge"),
        ("Vivaldi", "Vivaldi"),
    ] {
        let mut manifest = json!({
            "name": HOST,
            "description": "Switchyard browser selector",
            "type": "stdio",
            "path": host,
        });
        if directory == "Mozilla" {
            manifest["allowed_extensions"] = json!(["switchyard@alyraffauf.github.io"]);
        } else {
            manifest["allowed_origins"] = json!([
                "chrome-extension://ncehhpikkabfdcceimdhjjjodogflokc/",
                "chrome-extension://gmdmmjfmpfbmddgphjbkbbmdolkifloi/"
            ]);
        }
        let folder = support.join(directory).join("NativeMessagingHosts");
        let path = folder.join(format!("{HOST}.json"));
        let bytes = serde_json::to_vec_pretty(&manifest)?;
        match fs::create_dir_all(&folder).and_then(|()| write_atomic(&path, &bytes)) {
            Ok(()) => installed.push(browser),
            Err(error) => failures.push(format!("{browser} ({})\n{error}", path.display())),
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    if !installed.is_empty() {
        failures.push(format!(
            "Installed for {}. Restart those browsers to use the extension.",
            installed.join(", ")
        ));
    }
    Err(io::Error::other(failures.join("\n\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_destinations_do_not_block_the_other_browsers() {
        let temp = tempfile::tempdir().unwrap();
        let support = temp.path();
        for file in ["Chromium", "Microsoft Edge"] {
            fs::write(support.join(file), b"keep").unwrap();
        }
        let error = write_manifests(
            support,
            Path::new("/Applications/Switchyard.app/Contents/MacOS/switchyard-native-host"),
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
        write_manifests(temp.path(), target).unwrap();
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
