// SPDX-License-Identifier: GPL-3.0-or-later

use switchyard_core::{Action, Browser, config::Config, visible_browsers};

/// A window keeps the browser order and preferences it was opened with.
/// A later settings change must not retarget an existing button or shortcut.
pub struct Picker {
    pub browsers: Vec<Browser>,
    pub show_names: bool,
    pub close_after_copy: bool,
}

impl Picker {
    #[must_use]
    pub fn new(installed: &[Browser], config: &Config) -> Self {
        Self {
            browsers: visible_browsers(installed, config),
            show_names: config.show_app_names,
            close_after_copy: config.auto_close_after_copy,
        }
    }

    #[must_use]
    pub fn action(&self, browser_id: &str, action_id: &str) -> Option<(&Browser, &Action)> {
        let browser = self
            .browsers
            .iter()
            .find(|browser| browser.id == browser_id)?;
        let action = browser
            .actions
            .iter()
            .find(|action| action.id == action_id)?;
        Some((browser, action))
    }
}
