// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg(target_os = "linux")]

use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

fn request(data: &[u8]) -> Value {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    fs::create_dir(home.join("applications")).unwrap();
    fs::create_dir(home.join("switchyard")).unwrap();
    for name in [
        "Alpha",
        "Beta",
        "Delta",
        "Gamma",
        "io.github.alyraffauf.Switchyard.Devel",
    ] {
        fs::write(
            home.join(format!("applications/{name}.desktop")),
            format!("[Desktop Entry]\nName={name}\nType=Application\nMimeType=x-scheme-handler/http;\nExec=example %u\n"),
        ).unwrap();
    }
    fs::write(
        home.join("switchyard/config.toml"),
        "hidden_browsers = ['Beta.desktop']\nfavorite_browser = 'Gamma.desktop'\n",
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_switchyard"))
        .args(["--native-host", "chrome-extension://example/"])
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("XDG_DATA_HOME", home)
        .env("XDG_DATA_DIRS", home)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input
        .write_all(&u32::try_from(data.len()).unwrap().to_ne_bytes())
        .unwrap();
    input.write_all(data).unwrap();
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let (header, body) = output.stdout.split_at(4);
    assert_eq!(header, u32::try_from(body.len()).unwrap().to_ne_bytes());
    serde_json::from_slice(body).unwrap()
}

#[test]
fn native_messaging_lists_only_visible_browsers_in_launcher_order_without_a_display() {
    let response = request(br#"{"action":"listBrowsers"}"#);
    let browsers = response["browsers"].as_array().unwrap();
    assert_eq!(browsers[0]["id"], "Gamma.desktop");
    // System Flatpak exports are also searched, even with a private XDG path.
    let fixtures: Vec<_> = browsers
        .iter()
        .filter(|browser| {
            let id = browser["id"].as_str().unwrap();
            assert!(!id.starts_with("io.github.alyraffauf.Switchyard"));
            matches!(
                id,
                "Alpha.desktop" | "Beta.desktop" | "Delta.desktop" | "Gamma.desktop"
            )
        })
        .collect();
    assert_eq!(
        json!(fixtures),
        json!([
            {"id":"Gamma.desktop","name":"Gamma"},
            {"id":"Alpha.desktop","name":"Alpha"},
            {"id":"Delta.desktop","name":"Delta"}
        ])
    );
}

#[test]
fn native_messaging_distinguishes_bad_json_from_unknown_actions() {
    assert_eq!(request(b"{"), json!({"error":"invalid request"}));
    assert_eq!(
        request(br#"["listBrowsers"]"#),
        json!({"error":"invalid request"})
    );
    assert_eq!(
        request(br#"{"action":"nope"}"#),
        json!({"error":"unknown action: nope"})
    );
}
