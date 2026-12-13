// SPDX-License-Identifier: GPL-3.0-or-later

use crate::navigation::Pane;
use crate::widgets::{
    browser_menu, cocoa_index, detail, divider, group, heading, image, label, layout_count, place,
    scroll, string, symbol, tinted_symbol, view,
};
use crate::{Controller, load, navigation};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplicationActivationPolicy, NSBezelStyle, NSColor, NSControlSize,
    NSControlStateValueOn, NSLineBreakMode, NSPopUpButton, NSSwitch,
    NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSIndexSet, ns_string};
use switchyard_app::choices;
use switchyard_core::config::Config;
use switchyard_core::{Browser, config};
use switchyard_platform::browsers::DefaultBrowser;
use switchyard_platform::{browsers, integration};

mod actions;

pub(super) const WIDTH: f64 = 584.;
pub(super) const MARGIN: f64 = 22.;
pub(super) const CONTENT: f64 = WIDTH - 2. * MARGIN;

impl Controller {
    pub(super) fn show_settings(&self) {
        self.present_settings(None);
    }

    pub(super) fn show_extension_settings(&self) {
        self.present_settings(Some(Pane::Advanced));
    }

    fn present_settings(&self, requested: Option<Pane>) {
        // Give Settings the standard menu bar, Dock icon and app switching behavior.
        self.app()
            .setActivationPolicy(NSApplicationActivationPolicy::Regular);
        let window = self.ivars().settings.get_or_init(|| self.settings_window());
        for picker in self.ivars().pickers.borrow().iter() {
            picker.orderOut(None);
        }
        if window.attachedSheet().is_some() {
            self.present(window);
            return;
        }
        if let Some(pane) = requested
            && pane != self.ivars().pane.get()
            && let Some(index) = Pane::ALL.iter().position(|p| *p == pane)
            && let Some(nav) = self.ivars().navigation.get()
        {
            nav.sidebar.selectRowIndexes_byExtendingSelection(
                &NSIndexSet::indexSetWithIndex(index),
                false,
            );
        } else {
            self.refresh();
        }
        self.present(window);
        if requested.is_none()
            && !self.ivars().requesting_default.get()
            && self
                .read_settings()
                .is_some_and(|c| c.check_default_browser)
            && browsers::default_browser() != DefaultBrowser::Switchyard
        {
            self.ask(
                "Make Switchyard your default browser?",
                "Switchyard can then apply your rules when you open a link.",
                &["Set as Default", "Not Now", "Don’t Ask Again"],
                |controller, response| match response {
                    0 => controller.request_default(),
                    2 => {
                        controller.update_settings(|c| c.check_default_browser = false);
                        controller.refresh();
                    }
                    _ => (),
                },
            );
        }
    }

    // Routing can use defaults when a file is broken. Editing those defaults
    // would destroy the user's original rules, so leave the file untouched.
    pub(super) fn read_settings(&self) -> Option<Config> {
        match config::current() {
            Ok(config) => Some(config),
            Err(error) => {
                self.inform(
                    "Couldn’t read settings",
                    &format!(
                        "{error}\n\nUse Advanced to open the configuration file and correct it, or import a backup."
                    ),
                );
                self.refresh();
                None
            }
        }
    }

    fn update_settings(&self, change: impl FnOnce(&mut Config)) {
        match config::edit(|config| {
            change(config);
            Ok(())
        }) {
            Ok((config, ())) => self.style(&config),
            Err(error) => {
                self.inform("Couldn’t save settings", &error);
                self.refresh();
            }
        }
    }

    pub(super) fn refresh(&self) {
        let Some(window) = self.ivars().settings.get() else {
            return;
        };
        let pane = self.ivars().pane.get();
        let c = load();
        self.style(&c);
        let choices = browsers::installed();
        window.setTitle(&string(pane.label()));
        let nav = self.ivars().navigation.get().expect("settings navigation");
        navigation::Navigation::show_actions(window, pane);
        self.ivars().list.take();
        let root = nav.content();
        match pane {
            Pane::General => self.general(&root, &c, &choices),
            Pane::Browsers => self.browsers(&root, &c, &choices),
            Pane::Rules | Pane::Redirects => self.list(&root, &c, &choices, pane == Pane::Rules),
            Pane::Advanced => self.advanced(&root),
        }
        self.ivars().choices.replace(choices);
        // Moving through the sidebar with the arrow keys should keep focus there.
        let navigating = window.firstResponder().is_some_and(|responder| {
            Retained::as_ptr(&responder) == Retained::as_ptr(&nav.sidebar).cast()
        });
        if !navigating && let Some(list) = self.ivars().list.borrow().as_ref() {
            window.makeFirstResponder(Some(&list.table));
        }
    }

    fn toggle_row(&self, parent: &NSView, y: f64, title: &str, on: bool, tag: usize) {
        label(parent, title, MARGIN + 14., y + 10., CONTENT - 80., 13.);
        self.switch(parent, title, WIDTH - MARGIN - 52., y + 6., on, tag);
    }

    fn switch(
        &self,
        parent: &NSView,
        title: &str,
        x: f64,
        y: f64,
        on: bool,
        tag: usize,
    ) -> Retained<NSSwitch> {
        let control = NSSwitch::new(self.mtm());
        control.setControlSize(NSControlSize::Small);
        control.setState(isize::from(on));
        control.setAccessibilityLabel(Some(&string(title)));
        self.bind(&control, sel!(toggle:), tag);
        place(parent, &control, x, y, 40., 26.);
        control
    }

    fn general(&self, root: &NSView, c: &Config, choices: &[Browser]) {
        let handler = browsers::default_browser();
        let default = handler == DefaultBrowser::Switchyard;
        let current = match &handler {
            DefaultBrowser::Other(id) => choices.iter().find(|app| &app.id == id),
            _ => None,
        };
        let icon = if default {
            self.logo()
        } else {
            current
                .map(browsers::icon)
                .or_else(|| symbol("globe", "Web browser"))
        };
        group(root, MARGIN, 14., CONTENT, 80.);
        image(root, icon.as_deref(), MARGIN + 12., 27., 54.);
        heading(root, "Default Browser", MARGIN + 76., 32., 275., 16.);
        let status = if self.ivars().requesting_default.get() {
            "Waiting for confirmation from macOS…".into()
        } else if default {
            "Switchyard opens web links on this Mac.".into()
        } else if handler == DefaultBrowser::Split {
            "HTTP and HTTPS open in different apps.".into()
        } else if let Some(app) = current {
            format!("Web links currently open in {}.", app.name)
        } else {
            "Use Switchyard to open web links.".into()
        };
        detail(root, &status, MARGIN + 76., 56., 297.);
        if default {
            tinted_symbol(
                root,
                "checkmark.circle.fill",
                "Default browser",
                WIDTH - MARGIN - 40.,
                41.,
                26.,
                &NSColor::systemGreenColor(),
            );
        } else {
            let set_default = self.button("Set as Default…", sel!(setDefaultBrowser:), 0);
            set_default.setEnabled(!self.ivars().requesting_default.get());
            place(root, &set_default, WIDTH - MARGIN - 152., 39., 140., 30.);
        }
        heading(root, "Opening Links", MARGIN + 3., 111., CONTENT, 13.);
        group(root, MARGIN, 137., CONTENT, 125.);
        self.toggle_row(
            root,
            138.,
            "Ask to be the default browser",
            c.check_default_browser,
            2,
        );
        divider(root, MARGIN + 14., 178., CONTENT - 28.);
        self.toggle_row(
            root,
            179.,
            "Remove tracking parameters",
            c.remove_tracking_parameters,
            4,
        );
        divider(root, MARGIN + 14., 219., CONTENT - 28.);
        self.toggle_row(
            root,
            220.,
            "Close the picker after copying a link",
            c.auto_close_after_copy,
            6,
        );

        heading(
            root,
            "Appearance and Behavior",
            MARGIN + 3.,
            282.,
            CONTENT,
            13.,
        );
        group(root, MARGIN, 308., CONTENT, 84.);
        self.toggle_row(root, 309., "Always use Dark Mode", c.force_dark_mode, 0);
        divider(root, MARGIN + 14., 349., CONTENT - 28.);
        self.toggle_row(
            root,
            350.,
            "Keep Switchyard running in the background",
            c.stay_alive,
            5,
        );
        let help = self.button("", sel!(help:), 0);
        help.setBezelStyle(NSBezelStyle::HelpButton);
        help.setAccessibilityLabel(Some(ns_string!("Switchyard Help")));
        place(root, &help, WIDTH - MARGIN - 26., 405., 26., 26.);
        if !objc2::available!(macos = 26.0) {
            detail(
                root,
                concat!("Switchyard ", env!("CARGO_PKG_VERSION")),
                MARGIN + 4.,
                409.,
                220.,
            );
        }
    }

    fn browsers(&self, root: &NSView, c: &Config, choices: &[Browser]) {
        group(root, MARGIN, 16., CONTENT, 132.);
        label(root, "Favorite browser", MARGIN + 14., 30., 220., 13.);
        let favorite = choices::BrowserChoices::favorite(choices, c);
        let popup = browser_menu(self.mtm(), choices, &favorite);
        // Bind the displayed IDs to this menu even if the file changes while it is open.
        for (index, id) in favorite.ids().enumerate() {
            if let Some(item) = popup.itemAtIndex(cocoa_index(index)) {
                item.setIdentifier(Some(&string(id)));
            }
        }
        popup.setAccessibilityLabel(Some(ns_string!("Favorite browser")));
        self.bind(&popup, sel!(favorite:), 0);
        place(root, &popup, WIDTH - MARGIN - 214., 24., 204., 30.);
        divider(root, MARGIN + 14., 63., CONTENT - 28.);
        self.toggle_row(
            root,
            64.,
            "Show the picker when no rule matches",
            c.prompt_on_click,
            3,
        );
        divider(root, MARGIN + 14., 105., CONTENT - 28.);
        self.toggle_row(
            root,
            106.,
            "Show browser names in the picker",
            c.show_app_names,
            1,
        );

        heading(root, "Show in Picker", MARGIN + 3., 168., CONTENT, 13.);
        let height = 48. * layout_count(choices.len().clamp(1, 4));
        group(root, MARGIN, 194., CONTENT, height + 4.);
        let document = view(
            self.mtm(),
            CONTENT - 18.,
            (layout_count(choices.len()) * 48.).max(48.),
        );
        if choices.is_empty() {
            detail(&document, "No web browsers found.", 14., 15., CONTENT - 50.);
        }
        for (i, browser) in choices.iter().enumerate() {
            let y = layout_count(i) * 48.;
            if i > 0 {
                divider(&document, 58., y, CONTENT - 76.);
            }
            image(&document, Some(&browsers::icon(browser)), 10., 5. + y, 38.);
            label(&document, &browser.name, 58., y + 14., CONTENT - 120., 14.);
            self.switch(
                &document,
                &format!("Show {} in the picker", browser.name),
                CONTENT - 53.,
                y + 11.,
                !choices::is_hidden(c, &browser.id),
                10 + i,
            );
        }
        scroll(root, &document, MARGIN, 196., CONTENT, height);
        detail(
            root,
            "Hidden browsers are still available for rules.",
            MARGIN + 3.,
            205. + height,
            CONTENT - 6.,
        );
    }

    fn extension_section(&self, root: &NSView) {
        heading(root, "Browser Extension", MARGIN + 3., 14., CONTENT, 13.);
        group(root, MARGIN, 40., CONTENT, 112.);
        tinted_symbol(
            root,
            "puzzlepiece.extension.fill",
            "Browser extension",
            MARGIN + 13.,
            57.,
            30.,
            &NSColor::systemIndigoColor(),
        );
        let status = integration::status();
        let title = "Share browser list with the extension";
        label(root, title, MARGIN + 55., 51., CONTENT - 120., 13.);
        detail(
            root,
            if status == integration::Status::Managed {
                "Managed outside Switchyard."
            } else {
                "Restart your browser if the list doesn’t appear."
            },
            MARGIN + 55.,
            71.,
            CONTENT - 120.,
        );
        let toggle = self.switch(
            root,
            title,
            WIDTH - MARGIN - 52.,
            58.,
            status != integration::Status::Disabled,
            7,
        );
        toggle.setEnabled(status != integration::Status::Managed);
        divider(root, MARGIN + 14., 102., CONTENT - 28.);
        label(root, "Get the extension", MARGIN + 14., 117., 260., 13.);
        self.action(
            root,
            "Firefox ↗",
            sel!(firefoxExtension:),
            WIDTH - MARGIN - 194.,
            111.,
            88.,
        );
        self.action(
            root,
            "Chrome ↗",
            sel!(chromeExtension:),
            WIDTH - MARGIN - 99.,
            111.,
            88.,
        );
    }

    fn advanced(&self, root: &NSView) {
        self.extension_section(root);

        heading(root, "Configuration", MARGIN + 3., 171., CONTENT, 13.);
        group(root, MARGIN, 197., CONTENT, 116.);
        tinted_symbol(
            root,
            "doc.text.fill",
            "Configuration file",
            MARGIN + 14.,
            216.,
            28.,
            &NSColor::systemBlueColor(),
        );
        heading(root, "config.toml", MARGIN + 55., 209., 335., 13.);
        let path = detail(
            root,
            &config::path().to_string_lossy(),
            MARGIN + 55.,
            230.,
            CONTENT - 170.,
        );
        path.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        self.action(
            root,
            "Open…",
            sel!(openConfiguration:),
            WIDTH - MARGIN - 99.,
            215.,
            88.,
        );
        divider(root, MARGIN + 14., 263., CONTENT - 28.);
        label(root, "Settings and rules", MARGIN + 14., 278., 260., 13.);
        self.action(
            root,
            "Import…",
            sel!(importConfiguration:),
            WIDTH - MARGIN - 194.,
            272.,
            88.,
        );
        self.action(
            root,
            "Export…",
            sel!(exportConfiguration:),
            WIDTH - MARGIN - 99.,
            272.,
            88.,
        );

        group(root, MARGIN, 336., CONTENT, 54.);
        tinted_symbol(
            root,
            "heart.fill",
            "Support",
            MARGIN + 17.,
            352.,
            22.,
            &NSColor::systemPinkColor(),
        );
        label(root, "Support Switchyard", MARGIN + 55., 353., 290., 13.);
        self.action(
            root,
            "Donate ↗",
            sel!(donate:),
            WIDTH - MARGIN - 99.,
            347.,
            88.,
        );
    }

    fn action(&self, parent: &NSView, title: &str, selector: Sel, x: f64, y: f64, width: f64) {
        let button = self.button(title, selector, 0);
        place(parent, &button, x, y, width, 30.);
    }

    pub(super) fn change_option(&self, sender: &NSSwitch) {
        let active = sender.state() == NSControlStateValueOn;
        let Ok(tag) = usize::try_from(sender.tag()) else {
            return;
        };
        let property: fn(&mut Config) -> &mut bool = match tag {
            0 => |c| &mut c.force_dark_mode,
            1 => |c| &mut c.show_app_names,
            2 => |c| &mut c.check_default_browser,
            3 => |c| &mut c.prompt_on_click,
            4 => |c| &mut c.remove_tracking_parameters,
            5 => |c| &mut c.stay_alive,
            6 => |c| &mut c.auto_close_after_copy,
            7 => {
                if let Err(error) = integration::set_enabled(active) {
                    self.inform("Couldn’t update browser integration", &error.to_string());
                    self.refresh();
                }
                return;
            }
            tag if tag >= 10 => {
                let id = self
                    .ivars()
                    .choices
                    .borrow()
                    .get(tag - 10)
                    .map(|b| b.id.clone());
                if let Some(id) = id {
                    self.update_settings(|c| choices::set_hidden(c, &id, !active));
                }
                return;
            }
            _ => return,
        };
        self.update_settings(|config| *property(config) = active);
    }

    pub(super) fn change_favorite(&self, sender: &NSPopUpButton) {
        if let Some(id) = sender.selectedItem().and_then(|item| item.identifier()) {
            self.update_settings(|config| choices::set_favorite(config, &id.to_string()));
        }
    }
}
