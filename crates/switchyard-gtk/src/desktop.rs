// SPDX-License-Identifier: GPL-3.0-or-later

//! GNOME integration used by the settings window and link picker.

use crate::browser::{self, Action, Browser};
use crate::{config::Config, host};
use adw::prelude::*;
use gtk::{gdk, gio};
use std::{env, io};

pub use switchyard_app::metadata::*;

pub fn app_id() -> String {
    env::var("FLATPAK_ID")
        .ok()
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| "io.github.alyraffauf.Switchyard".into())
}

pub fn set_style(config: &Config) {
    adw::StyleManager::default().set_color_scheme(if config.force_dark_mode {
        adw::ColorScheme::ForceDark
    } else {
        adw::ColorScheme::Default
    });
}

fn app_info(browser: &Browser) -> Option<gio::AppInfo> {
    gio::AppInfo::recommended_for_type("x-scheme-handler/http")
        .into_iter()
        .find(|app| app.id().as_deref() == Some(browser.id.as_str()))
}

pub fn icon(browser: &Browser) -> Option<gio::Icon> {
    app_info(browser)?.icon()
}

fn activation_token(browser: &Browser) -> Option<gtk::glib::GString> {
    gdk::Display::default()?
        .app_launch_context()
        .startup_notify_id(Some(&app_info(browser)?), &[])
}

pub fn launch(browser: &Browser, url: &str) -> io::Result<()> {
    launch_command(browser, &browser.exec, url)
}

pub fn launch_action(browser: &Browser, action: &Action, url: &str) -> io::Result<()> {
    launch_command(browser, &action.exec, url)
}

fn launch_command(browser: &Browser, exec: &str, url: &str) -> io::Result<()> {
    let token = activation_token(browser).unwrap_or_default();
    browser::launch(exec, url, &token, host::in_flatpak())
}
