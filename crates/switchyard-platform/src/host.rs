// SPDX-License-Identifier: GPL-3.0-or-later

use std::env;
use std::io;
use std::process::Command;

#[must_use]
pub fn in_flatpak() -> bool {
    env::var_os("FLATPAK_ID").is_some_and(|id| !id.is_empty())
}

#[must_use]
pub fn host_command(name: &str) -> Command {
    command(name, in_flatpak())
}

fn command(name: &str, sandboxed: bool) -> Command {
    if !sandboxed {
        return Command::new(name);
    }
    let mut command = Command::new("flatpak-spawn");
    command.args(["--host", name]);
    command
}

#[must_use]
pub fn is_default_browser(app_id: &str) -> bool {
    host_command("xdg-settings")
        .args(["get", "default-web-browser"])
        .output()
        .is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).trim() == format!("{app_id}.desktop")
        })
}

/// # Errors
/// Returns the launch error or a failed exit status from `xdg-settings`.
pub fn set_default_browser(app_id: &str) -> io::Result<()> {
    let output = host_command("xdg-settings")
        .args(["set", "default-web-browser", &format!("{app_id}.desktop")])
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "xdg-settings failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_command_wraps_only_when_sandboxed() {
        let mut local = command("xdg-open", false);
        local.arg("https://example.com");
        assert_eq!(local.get_program(), "xdg-open");
        assert!(local.get_args().eq(["https://example.com"]));

        let mut sandbox = command("xdg-open", true);
        sandbox.arg("https://example.com");
        assert_eq!(sandbox.get_program(), "flatpak-spawn");
        assert!(
            sandbox
                .get_args()
                .eq(["--host", "xdg-open", "https://example.com"])
        );
    }
}
