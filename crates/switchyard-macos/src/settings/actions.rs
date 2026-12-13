// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Controller;
use crate::navigation::Pane;
use crate::widgets::string;
use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::Message;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSSavePanel, NSWorkspace};
use objc2_foundation::{NSArray, NSURL, ns_string};
use std::path::Path;
use std::sync::Arc;
use switchyard_core::config;
use switchyard_core::config::Config;
use switchyard_platform::browsers::DefaultBrowser;
use switchyard_platform::{browsers, integration};

impl Controller {
    pub(crate) fn request_default(&self) {
        if self.ivars().requesting_default.replace(true) {
            return;
        }
        if self.ivars().pane.get() == Pane::General {
            self.refresh();
        }
        let controller = Arc::new(MainThreadBound::new(self.retain(), self.mtm()));
        browsers::request_default(move |succeeded| {
            // Leave the Launch Services callback before querying it again on the main queue.
            let controller = controller.clone();
            DispatchQueue::main().exec_async(move || {
                controller.get_on_main(|controller| controller.default_request_finished(succeeded));
            });
        });
    }

    fn default_request_finished(&self, succeeded: bool) {
        self.ivars().requesting_default.set(false);
        if succeeded && browsers::default_browser() == DefaultBrowser::Switchyard {
            self.update_settings(|config| config.check_default_browser = false);
        }
        if self.ivars().pane.get() == Pane::General {
            self.refresh();
        }
    }

    pub(crate) fn open_website(&self, url: &str) {
        if !browsers::open_external(url) {
            self.inform("Couldn’t open the website", url);
        }
    }

    pub(crate) fn open_config(&self) {
        let path = match config::ensure_file() {
            Ok(path) => path,
            Err(error) => {
                self.inform("Couldn’t create the configuration file", &error.to_string());
                return;
            }
        };
        let url = NSURL::fileURLWithPath(&string(&path.to_string_lossy()));
        let workspace = NSWorkspace::sharedWorkspace();
        if !workspace.openURL(&url) {
            workspace.activateFileViewerSelectingURLs(&NSArray::from_slice(&[&*url]));
        }
    }

    fn choose_config(&self, panel: &NSSavePanel, callback: impl Fn(&Self, &Path) + 'static) {
        let Some(window) = self.ivars().settings.get() else {
            return;
        };
        let controller = self.retain();
        let dialog = panel.retain();
        let completion = block2::RcBlock::new(move |response: isize| {
            if response == NSModalResponseOK
                && let Some(path) = dialog.URL().and_then(|u| u.path())
            {
                callback(&controller, Path::new(&path.to_string()));
            }
        });
        panel.beginSheetModalForWindow_completionHandler(window, &completion);
    }

    pub(crate) fn export_config(&self) {
        let panel = NSSavePanel::savePanel(self.mtm());
        panel.setNameFieldStringValue(ns_string!("switchyard.toml"));
        self.choose_config(&panel, |controller, path| {
            if let Err(error) = config::export_current(path) {
                controller.inform("Couldn’t export settings", &error.to_string());
            }
        });
    }

    pub(crate) fn import_config(&self) {
        self.choose_config(&NSOpenPanel::openPanel(self.mtm()), |controller, path| {
            match config::import(path) {
                Ok(config) => controller.confirm_import(config),
                Err(error) => controller.inform("Couldn’t import settings", &error.to_string()),
            }
        });
    }

    fn confirm_import(&self, config: Config) {
        self.ask(
            "Replace your settings and rules?",
            "Importing this file replaces your current Switchyard configuration.",
            &["Cancel", "Replace"],
            move |controller, response| {
                if response == 1 {
                    match config::replace(&config) {
                        Ok(()) => controller.refresh(),
                        Err(error) => {
                            controller.inform("Couldn’t save settings", &error.to_string());
                        }
                    }
                }
            },
        );
    }

    pub(crate) fn install_extension(&self) {
        self.ask(
            "Set up the browser extension?",
            "Move Switchyard to Applications first. This installs native messaging files in your Library for Chrome, Chromium, Firefox, Zen, Helium, Brave, Edge and Vivaldi.",
            &["Install", "Cancel"],
            |controller, response| {
                if response == 0 {
                    match integration::install() {
                        Ok(()) => controller.inform(
                            "Integration installed",
                            "Restart your browser to use the Switchyard extension.",
                        ),
                        Err(error) => controller.inform("Couldn’t finish installation", &error.to_string()),
                    }
                }
            },
        );
    }
}
