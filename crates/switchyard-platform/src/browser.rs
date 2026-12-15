// SPDX-License-Identifier: GPL-3.0-or-later

//! Browser metadata and freedesktop launch commands.

use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

pub use switchyard_core::{Action, Browser};

// Desktop entries that only support D-Bus activation have no command for
// Switchyard to run. A URL placeholder on its own isn't a command either.
pub(crate) fn has_command(exec: &str) -> bool {
    !expand_exec(exec, "").trim().is_empty()
}

/// # Errors
/// Returns an error for a missing command or if the launch process cannot start.
pub fn launch(exec: &str, url: &str, token: &str, in_flatpak: bool) -> io::Result<()> {
    let mut command = build_command(exec, url, token, in_flatpak)?;
    let mut child = command
        // A terminal can send SIGHUP to the foreground group when sw exits.
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub(crate) fn build_command(
    exec: &str,
    url: &str,
    token: &str,
    in_flatpak: bool,
) -> io::Result<Command> {
    if !has_command(exec) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "No command in browser desktop entry",
        ));
    }
    let line = expand_exec(exec, url);
    let mut command = if in_flatpak && !line.starts_with("flatpak-spawn") {
        // The host process doesn't inherit the sandbox's activation token.
        let mut spawn = Command::new("flatpak-spawn");
        spawn.args([
            "--host",
            &format!("--env=XDG_ACTIVATION_TOKEN={token}"),
            "sh",
        ]);
        spawn
    } else {
        let mut shell = Command::new("sh");
        if !token.is_empty() {
            shell.env("XDG_ACTIVATION_TOKEN", token);
        }
        shell
    };
    command.args(["-c", &line]);
    Ok(command)
}

pub(crate) fn expand_exec(exec: &str, url: &str) -> String {
    // An empty argument would cause some browsers to open file:///.
    let argument = if url.is_empty() {
        String::new()
    } else {
        format!("'{}'", url.replace('\'', "'\"'\"'"))
    };
    // Expand only the template. Percent escapes in the URL are literal data.
    let mut line = String::with_capacity(exec.len() + argument.len());
    let mut inserted = false;
    let mut chars = exec.chars().peekable();
    while let Some(ch) = chars.next() {
        match (ch, chars.peek()) {
            ('%', Some('%')) => {
                chars.next();
                line.push('%');
            }
            ('%', Some('u' | 'U' | 'f' | 'F')) => {
                chars.next();
                line.push_str(&argument);
                inserted = true;
            }
            ('%', Some('i' | 'c' | 'k')) => {
                chars.next();
            }
            _ => line.push(ch),
        }
    }
    if !inserted && !argument.is_empty() && !line.trim().is_empty() {
        line.push(' ');
        line.push_str(&argument);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_command_rejects_the_launch_even_with_a_url() {
        for exec in ["", "  ", "%i %k %u"] {
            let error = launch(exec, "https://example.com", "", false).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn expand_desktop_fields_and_quote_url_once() {
        for field in ["%u", "%U", "%f", "%F"] {
            assert_eq!(
                expand_exec(&format!("firefox {field}"), "https://site/a'b?c=%ff"),
                "firefox 'https://site/a'\"'\"'b?c=%ff'"
            );
        }
        assert_eq!(expand_exec("firefox %u%i%c%k", ""), "firefox ");
        assert_eq!(
            expand_exec("firefox --private", "https://site"),
            "firefox --private 'https://site'"
        );
    }

    #[test]
    fn escaped_percent_is_literal_even_before_a_field_letter() {
        assert_eq!(
            expand_exec("browser --profile=%%u", "https://example.com"),
            "browser --profile=%u 'https://example.com'"
        );
        assert_eq!(expand_exec("browser 100%% %u", ""), "browser 100% ");
    }

    #[test]
    fn host_runs_shell_with_optional_activation_token() {
        let command = build_command("firefox %u", "https://example.com", "", false).unwrap();
        assert_eq!(command.get_program(), "sh");
        assert!(
            command
                .get_args()
                .eq(["-c", "firefox 'https://example.com'"])
        );
        assert_eq!(command.get_envs().count(), 0);
        let command = build_command("firefox", "", "tok", false).unwrap();
        assert!(command.get_envs().any(|(name, value)| {
            name == "XDG_ACTIVATION_TOKEN" && value == Some("tok".as_ref())
        }));
    }

    #[test]
    fn flatpak_passes_token_to_host_without_wrapping_twice() {
        let command = build_command("firefox %u", "https://example.com", "tok", true).unwrap();
        assert_eq!(command.get_program(), "flatpak-spawn");
        assert!(command.get_args().eq([
            "--host",
            "--env=XDG_ACTIVATION_TOKEN=tok",
            "sh",
            "-c",
            "firefox 'https://example.com'"
        ]));
        let command = build_command("flatpak-spawn --host firefox %u", "", "tok", true).unwrap();
        assert_eq!(command.get_program(), "sh");
    }
}
