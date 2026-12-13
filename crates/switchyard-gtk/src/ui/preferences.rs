// SPDX-License-Identifier: GPL-3.0-or-later

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};
use switchyard_app::choices;

use super::{
    boxed_list, browser_icon, content_box, header, open_uri, scrolled, settings::Settings,
};
use crate::{
    config::{self, Config},
    desktop, host,
};

fn page(title: &str) -> (adw::ToolbarView, gtk::Box) {
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header(title));
    let content = content_box(24);
    let clamp = adw::Clamp::builder()
        .maximum_size(600)
        .child(&content)
        .build();
    toolbar.set_content(Some(&scrolled(&clamp)));
    (toolbar, content)
}

// Restoring a rejected value can emit another notify signal. Compare with the
// last committed value before writing so that signal cannot cause another save.
fn save_or_restore<T: Copy + Eq>(
    committed: &Cell<T>,
    value: T,
    save: impl FnOnce() -> bool,
    restore: impl FnOnce(T),
) {
    if value == committed.get() {
        return;
    }
    if save() {
        committed.set(value);
    } else {
        restore(committed.get());
    }
}

fn switch(
    settings: &Rc<Settings>,
    title: &str,
    subtitle: &str,
    property: fn(&mut Config) -> &mut bool,
) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(title)
        .subtitle(subtitle)
        .active(*property(&mut settings.config.borrow_mut()))
        .build();
    let settings = settings.clone();
    let committed = Cell::new(row.is_active());
    row.connect_active_notify(move |row| {
        let active = row.is_active();
        save_or_restore(
            &committed,
            active,
            || settings.update(|config| *property(config) = active),
            |previous| row.set_active(previous),
        );
    });
    row
}

fn action_row(
    settings: &Rc<Settings>,
    title: &str,
    subtitle: &str,
    icon: &str,
    activate: impl Fn(&Rc<Settings>, &adw::Window) + 'static,
) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .activatable(true)
        .use_markup(false)
        .build();
    row.add_suffix(&gtk::Image::from_icon_name(icon));
    let settings = settings.clone();
    row.connect_activated(move |_| {
        if let Some(window) = settings.window.upgrade() {
            activate(&settings, &window);
        }
    });
    row
}

pub(super) fn appearance(settings: &Rc<Settings>) -> adw::ToolbarView {
    let (toolbar, content) = page("Appearance");
    let general = adw::PreferencesGroup::builder().title("General").build();
    general.add(&switch(
        settings,
        "Force dark mode",
        "Override system color scheme",
        |cfg| &mut cfg.force_dark_mode,
    ));
    content.append(&general);
    let launcher = adw::PreferencesGroup::builder().title("Launcher").build();
    launcher.add(&switch(
        settings,
        "Show browser names",
        "Display names under browser icons",
        |cfg| &mut cfg.show_app_names,
    ));
    launcher.add(&action_row(
        settings,
        "Hidden browsers",
        "Hide browsers you don't use",
        "go-next-symbolic",
        hidden_browsers,
    ));
    content.append(&launcher);
    toolbar
}

fn hidden_browsers(settings: &Rc<Settings>, window: &adw::Window) {
    let dialog = adw::AlertDialog::new(
        Some("Hidden Browsers"),
        Some("You can still use hidden browsers in rules."),
    );
    let list = boxed_list();
    for browser in &settings.browsers {
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .margin_start(12)
            .margin_end(12)
            .margin_top(8)
            .margin_bottom(8)
            .build();
        content.append(&browser_icon(browser, 24));
        let label = gtk::Label::builder()
            .label(&browser.name)
            .xalign(0.0)
            .hexpand(true)
            .build();
        content.append(&label);
        let id = browser.id.clone();
        let check = gtk::CheckButton::builder()
            .active(choices::is_hidden(&settings.config.borrow(), &id))
            .valign(gtk::Align::Center)
            .build();
        let committed = Cell::new(check.is_active());
        check.connect_toggled(glib::clone!(
            #[strong]
            settings,
            move |check| {
                let active = check.is_active();
                save_or_restore(
                    &committed,
                    active,
                    || settings.update(|config| choices::set_hidden(config, &id, active)),
                    |previous| check.set_active(previous),
                );
            }
        ));
        content.append(&check);
        list.append(
            &gtk::ListBoxRow::builder()
                .activatable(false)
                .child(&content)
                .build(),
        );
    }
    let scroll = scrolled(&list);
    scroll.set_size_request(400, 300);
    dialog.set_extra_child(Some(&scroll));
    dialog.add_response("close", "Close");
    dialog.set_default_response(Some("close"));
    dialog.set_close_response("close");
    dialog.present(Some(window));
}

pub(super) fn behavior(settings: &Rc<Settings>) -> adw::ToolbarView {
    let (toolbar, content) = page("Behavior");
    let group = adw::PreferencesGroup::builder().title("General").build();
    group.add(&switch(
        settings,
        "Prompt to set as default browser",
        "Show prompt on startup if Switchyard is not the default browser",
        |cfg| &mut cfg.check_default_browser,
    ));
    group.add(&switch(
        settings,
        "Show launcher when no rule matches",
        "Choose a browser for URLs without a matching rule",
        |cfg| &mut cfg.prompt_on_click,
    ));
    group.add(&switch(
        settings,
        "Remove tracking parameters",
        "Strip known tracking query parameters using bundled AdGuard rules",
        |cfg| &mut cfg.remove_tracking_parameters,
    ));

    let browsers = choices::BrowserChoices::favorite(&settings.browsers, &settings.config.borrow());
    let favorite = adw::ComboRow::builder()
        .title("Favorite browser")
        .subtitle("Shown first in launcher; used for all links when launcher is disabled")
        .model(&gtk::StringList::new(&browsers.labels()))
        .selected(u32::try_from(browsers.selected).unwrap_or(gtk::INVALID_LIST_POSITION))
        .build();
    let committed = Cell::new(favorite.selected());
    favorite.connect_selected_notify(glib::clone!(
        #[strong]
        settings,
        move |row| {
            if let Some(id) = browsers.id(row.selected() as usize) {
                save_or_restore(
                    &committed,
                    row.selected(),
                    || settings.update(|config| choices::set_favorite(config, id)),
                    |previous| row.set_selected(previous),
                );
            }
        }
    ));
    group.add(&favorite);
    group.add(&switch(
        settings,
        "Keep running in background",
        "Faster startup when opening links",
        |cfg| &mut cfg.stay_alive,
    ));
    group.add(&switch(
        settings,
        "Auto-close after copying link",
        "Close the launcher after copying the URL with Ctrl+C",
        |cfg| &mut cfg.auto_close_after_copy,
    ));
    content.append(&group);
    toolbar
}

pub(super) fn advanced(settings: &Rc<Settings>) -> adw::ToolbarView {
    let (toolbar, content) = page("Advanced");
    let config = adw::PreferencesGroup::builder()
        .title("Configuration")
        .build();
    config.add(&action_row(
        settings,
        "Configuration File",
        &config::path().to_string_lossy(),
        "document-edit-symbolic",
        |settings, _| {
            let path = match config::ensure_file() {
                Ok(path) => path,
                Err(error) => {
                    settings.alert("Couldn’t create settings", &error.to_string());
                    return;
                }
            };
            match host::host_command("xdg-open").arg(path).spawn() {
                Ok(mut child) => {
                    std::thread::spawn(move || {
                        let _ = child.wait();
                    });
                }
                Err(error) => settings.alert("Couldn’t open settings", &error.to_string()),
            }
        },
    ));
    config.add(&action_row(
        settings,
        "Export Configuration",
        "Save configuration to a file",
        "document-save-symbolic",
        export_config,
    ));
    config.add(&action_row(
        settings,
        "Import Configuration",
        "Load configuration from a file",
        "document-open-symbolic",
        import_config,
    ));
    content.append(&config);
    let extensions = adw::PreferencesGroup::builder()
        .title("Browser Extension")
        .build();
    for (browser, url) in [
        ("Firefox", desktop::FIREFOX_EXTENSION_URL),
        ("Chrome", desktop::CHROME_EXTENSION_URL),
    ] {
        extensions.add(&action_row(
            settings,
            &format!("{browser} Extension"),
            &format!("Open links in Switchyard directly from {browser}"),
            "adw-external-link-symbolic",
            move |_, window| open_uri(window, url),
        ));
    }
    content.append(&extensions);
    toolbar
}

fn file_dialog(title: &str) -> gtk::FileDialog {
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    for (name, pattern) in [("TOML files", "*.toml"), ("All files", "*")] {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(name));
        filter.add_pattern(pattern);
        filters.append(&filter);
    }
    gtk::FileDialog::builder()
        .title(title)
        .filters(&filters)
        .build()
}

fn export_config(settings: &Rc<Settings>, window: &adw::Window) {
    let dialog = file_dialog("Export Configuration");
    dialog.set_initial_name(Some("switchyard.toml"));
    let settings = settings.clone();
    dialog.save(Some(window), gio::Cancellable::NONE, move |file| {
        if let Some(path) = file.ok().and_then(|file| file.path())
            && let Err(error) = config::export_current(&path)
        {
            settings.alert("Couldn’t export settings", &error.to_string());
        }
    });
}

fn import_config(settings: &Rc<Settings>, window: &adw::Window) {
    let dialog = file_dialog("Import Configuration");
    let settings = settings.clone();
    dialog.open(Some(window), gio::Cancellable::NONE, move |file| {
        let Some(path) = file.ok().and_then(|file| file.path()) else {
            return;
        };
        let Some(window) = settings.window.upgrade() else {
            return;
        };
        let confirmation = adw::AlertDialog::new(
            Some("Import Configuration?"),
            Some("This will replace your current settings and rules."),
        );
        confirmation.add_responses(&[("cancel", "Cancel"), ("import", "Import")]);
        confirmation.set_response_appearance("import", adw::ResponseAppearance::Destructive);
        confirmation.set_default_response(Some("cancel"));
        confirmation.set_close_response("cancel");
        confirmation.connect_response(Some("import"), move |_, _| match config::import(&path) {
            Ok(imported) => settings.import(imported),
            Err(error) => settings.alert("Couldn’t import settings", &error.to_string()),
        });
        confirmation.present(Some(&window));
    });
}
