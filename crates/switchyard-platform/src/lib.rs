// SPDX-License-Identifier: GPL-3.0-or-later

//! OS integration shared by the desktop and terminal pickers.

#[cfg(target_os = "linux")]
pub mod browser;
#[cfg(target_os = "linux")]
pub mod browserscan;
#[cfg(target_os = "linux")]
pub mod host;
#[cfg(target_os = "linux")]
pub use browserscan::installed;

#[cfg(target_os = "macos")]
pub mod browsers;
#[cfg(target_os = "macos")]
pub mod integration;
#[cfg(target_os = "macos")]
pub use browsers::installed;

#[cfg(test)]
mod proptests;

use std::cell::LazyCell;
use switchyard_core::{Browser, Route, config::Config, route};

pub fn native_host() {
    #[cfg(target_os = "macos")]
    objc2::rc::autoreleasepool(|_| switchyard_core::native::run(installed));
    #[cfg(target_os = "linux")]
    switchyard_core::native::run(installed);
}

/// Resolve identifiers using platform conventions. Only an interactive route
/// returns an address. GTK supplies an activation token when launching.
///
/// # Errors
/// Reports invalid links or a failure to hand an external URL to the system.
pub fn open(
    raw: &str,
    config: &Config,
    mut launch: impl FnMut(&Browser, &str) -> bool,
) -> anyhow::Result<Option<String>> {
    #[cfg(target_os = "linux")]
    let resolve = LazyCell::new(|| browserscan::Scanner::default().resolver());
    #[cfg(target_os = "macos")]
    let catalog = LazyCell::new(installed);
    let result = route(raw, config, |id, url, source| {
        #[cfg(target_os = "macos")]
        let _ = source;
        #[cfg(target_os = "linux")]
        let choice = resolve(id, source);
        #[cfg(target_os = "macos")]
        let choice = catalog.iter().find(|b| b.id == id);
        choice.as_ref().is_some_and(|browser| launch(browser, url))
    })?;
    match result {
        Route::Picker(url) => return Ok(Some(url)),
        Route::External(url) => open_external(&url)?,
        Route::Launched => (),
    }
    Ok(None)
}

#[cfg(target_os = "linux")]
fn open_external(url: &str) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::os::unix::process::CommandExt;
    let mut child = host::host_command("xdg-open")
        .arg(url)
        .process_group(0)
        .spawn()
        .context("Failed to start xdg-open")?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_external(url: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        browsers::open_external(url),
        "macOS could not open the link"
    );
    Ok(())
}
