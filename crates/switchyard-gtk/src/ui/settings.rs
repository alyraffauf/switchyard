// SPDX-License-Identifier: GPL-3.0-or-later

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};

use super::{
    about, action, alert, app::Session, donate, header, lists::ListKind, open_uri, preferences,
    scrolled,
};
use crate::{
    browser::Browser,
    config::{self, Config},
    desktop, host,
};

pub(super) struct Settings {
    session: Rc<Session>,
    pub window: glib::WeakRef<adw::Window>,
    pub config: RefCell<Config>,
    pub browsers: Vec<Browser>,
    monitor: Option<gio::FileMonitor>,
}

impl Settings {
    fn new(
        session: &Rc<Session>,
        window: &adw::Window,
        browsers: Vec<Browser>,
        config: Config,
    ) -> Rc<Self> {
        let file = gio::File::for_path(config::path());
        let monitor = file
            .monitor(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
            .ok();
        let settings = Rc::new(Self {
            session: session.clone(),
            window: window.downgrade(),
            config: RefCell::new(config),
            browsers,
            monitor,
        });
        if let Some(monitor) = &settings.monitor {
            monitor.connect_changed(glib::clone!(
                #[weak]
                settings,
                move |_, _, _, event| {
                    use gio::FileMonitorEvent::{Changed, ChangesDoneHint, Created};
                    if matches!(event, Changed | Created | ChangesDoneHint)
                        && let Ok(config) = config::current()
                    {
                        // Reload without invoking update(), which would re-save the file.
                        settings.apply(config);
                    }
                }
            ));
        }
        settings
    }

    pub fn alert(&self, title: &str, message: &str) {
        if let Some(window) = self.window.upgrade() {
            alert(&window, title, message);
        }
    }

    // Monitor events can arrive after a click, and a failed load at startup
    // supplies defaults that must never be written over a broken file.
    pub fn read(&self) -> Option<Config> {
        match config::current() {
            Ok(config) => Some(config),
            Err(error) => {
                self.alert("Couldn’t read settings", &error.to_string());
                None
            }
        }
    }

    pub fn apply(&self, config: Config) {
        self.session.apply(&config);
        self.config.replace(config);
    }

    pub fn update(&self, change: impl FnOnce(&mut Config)) -> bool {
        self.edit(|config| {
            change(config);
            Ok(())
        })
    }

    pub fn edit<T>(&self, change: impl FnOnce(&mut Config) -> Result<T, String>) -> bool {
        match config::edit(change) {
            Ok((config, _)) => {
                self.apply(config);
                true
            }
            Err(error) => {
                if let Ok(latest) = config::current() {
                    self.apply(latest);
                }
                self.alert("Couldn’t save changes", &error);
                false
            }
        }
    }

    pub fn import(&self, config: Config) {
        match config::replace(&config) {
            Ok(()) => self.apply(config),
            Err(error) => self.alert("Couldn’t save settings", &error.to_string()),
        }
    }
}

pub(super) fn show_settings_window(
    session: &Rc<Session>,
    browsers: Vec<Browser>,
    config: Config,
) -> adw::Window {
    let window = adw::Window::builder()
        .title(desktop::APP_NAME)
        .default_width(900)
        .default_height(600)
        .width_request(700)
        .height_request(500)
        .resizable(true)
        .build();
    window.set_application(session.app.upgrade().as_ref());
    let actions = gio::SimpleActionGroup::new();
    actions.add_action(&action(&window, "about", about));
    actions.add_action(&action(&window, "donate", donate));
    actions.add_action(&action(&window, "help", |window| {
        open_uri(window, desktop::DOCS_URL);
    }));
    window.insert_action_group("win", Some(&actions));

    let split = adw::NavigationSplitView::builder()
        .show_content(true)
        .min_sidebar_width(200.0)
        .max_sidebar_width(200.0)
        .build();
    let check_default = config.check_default_browser;
    let settings = Settings::new(session, &window, browsers, config);
    let sidebar = sidebar(&split, settings.clone());
    split.set_sidebar(Some(&adw::NavigationPage::new(&sidebar, desktop::APP_NAME)));
    window.set_content(Some(&split));

    if check_default && !host::is_default_browser(&desktop::app_id()) {
        default_browser_prompt(&window, settings);
    }
    window.present();
    window
}

fn sidebar(split: &adw::NavigationSplitView, settings: Rc<Settings>) -> adw::ToolbarView {
    let menu = gio::Menu::new();
    menu.append(Some("Documentation"), Some("win.help"));
    menu.append(Some("Donate ❤️"), Some("win.donate"));
    menu.append(Some("About"), Some("win.about"));
    let quit = gio::Menu::new();
    quit.append(Some("Quit"), Some("app.quit"));
    menu.append_section(None, &quit);
    let button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main Menu")
        .menu_model(&menu)
        .build();
    let header = header(desktop::APP_NAME);
    header.set_show_end_title_buttons(false);
    header.pack_end(&button);

    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.add_css_class("navigation-sidebar");
    for (title, icon) in [
        ("Appearance", "applications-graphics-symbolic"),
        ("Behavior", "preferences-system-symbolic"),
        ("Link Redirections", "edit-find-replace-symbolic"),
        ("Browser Rules", "view-list-symbolic"),
        ("Advanced", "preferences-other-symbolic"),
    ] {
        let row = adw::ActionRow::builder().title(title).build();
        row.add_prefix(&gtk::Image::from_icon_name(icon));
        list.append(&row);
    }
    list.set_header_func(|row, _| {
        if matches!(row.index(), 2 | 4) {
            row.set_header(Some(&gtk::Separator::new(gtk::Orientation::Horizontal)));
        }
    });
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&scrolled(&list)));

    let navigate = glib::clone!(
        #[weak]
        split,
        move |row: &gtk::ListBoxRow| {
            let Some(row) = row.downcast_ref::<adw::ActionRow>() else {
                return;
            };
            let page = match row.index() {
                0 => preferences::appearance(&settings),
                1 => preferences::behavior(&settings),
                2 => ListKind::Redirections.page(settings.clone()),
                3 => ListKind::Rules.page(settings.clone()),
                4 => preferences::advanced(&settings),
                _ => return,
            };
            split.set_content(Some(&adw::NavigationPage::new(&page, &row.title())));
        }
    );
    list.connect_row_selected(glib::clone!(
        #[strong]
        navigate,
        move |_, row| {
            if let Some(row) = row {
                navigate(row);
            }
        }
    ));
    list.connect_row_activated(move |_, row| navigate(row));
    list.select_row(list.row_at_index(3).as_ref());
    toolbar
}

fn default_browser_prompt(window: &adw::Window, settings: Rc<Settings>) {
    let dialog = adw::AlertDialog::new(
        Some("Set as Default Browser?"),
        Some("Switchyard needs to be the default browser to route links based on your rules."),
    );
    dialog.add_responses(&[
        ("no", "Don't Ask Again"),
        ("later", "Not Now"),
        ("yes", "Set as Default"),
    ]);
    dialog.set_default_response(Some("later"));
    dialog.set_close_response("later");
    dialog.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
    dialog.connect_response(None, move |_, response| {
        if response == "yes" {
            let id = desktop::app_id();
            if let Err(error) = host::set_default_browser(&id) {
                settings.alert("Couldn’t set default browser", &error.to_string());
                return;
            }
            if !host::is_default_browser(&id) {
                settings.alert(
                    "Couldn’t confirm default browser",
                    "Check your system’s default browser settings.",
                );
                return;
            }
        }
        if matches!(response, "yes" | "no") {
            settings.update(|config| config.check_default_browser = false);
        }
    });
    dialog.present(Some(window));
}
