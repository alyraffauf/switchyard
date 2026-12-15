// SPDX-License-Identifier: GPL-3.0-or-later

mod picker;
#[cfg(test)]
mod proptests;
mod view;

use std::io;
use switchyard_core::{Browser, config};
#[cfg(target_os = "macos")]
use switchyard_platform::browsers;
#[cfg(target_os = "linux")]
use switchyard_platform::{browser, host};

fn launch(browser: &Browser, url: &str) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    let result = browser::launch(&browser.exec, url, "", host::in_flatpak());
    #[cfg(target_os = "macos")]
    let result = browsers::launch(browser, url)
        .then_some(())
        .ok_or_else(|| io::Error::other("macOS rejected the request"));
    result.map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("Could not launch {}: {error}", browser.name),
        )
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw = std::env::args_os()
        .nth(1)
        .unwrap_or_default()
        .into_string()
        .map_err(|_| "The URL must be valid UTF-8")?;
    let config = config::current_or_default();
    let Some(url) = switchyard_platform::open(&raw, &config, |browser, url| {
        launch(browser, url)
            .inspect_err(|error| eprintln!("{error}"))
            .is_ok()
    })?
    else {
        return Ok(());
    };
    let mut browsers = switchyard_platform::installed();
    browsers.retain(|b| !config.hidden_browsers.contains(&b.id));
    // sw has always exchanged the favorite with the first item.
    if let Some(i) = browsers
        .iter()
        .position(|b| b.id == config.favorite_browser)
    {
        browsers.swap(0, i);
    }
    let mut picker = picker::Picker::new(&browsers, url);
    view::run(&mut picker, launch)?;
    Ok(())
}
