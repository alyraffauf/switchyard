// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{browserscan, config, desktop, host, ui};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::{cell::RefCell, env, ops::ControlFlow, rc::Rc};

pub fn run() -> glib::ExitCode {
    gio::resources_register_include!("switchyard.gresource")
        .expect("invalid application resources");
    let app = adw::Application::new(
        Some(&desktop::app_id()),
        gio::ApplicationFlags::HANDLES_OPEN,
    );
    // Browsers start a separate process and pass an origin as an argument.
    // Handle that request locally, before registration or display startup.
    app.add_main_option(
        "native-host",
        glib::Char::from(0),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Run as native-messaging host (invoked by browsers)",
        None,
    );
    app.connect_handle_local_options(|_, options| {
        if options.contains("native-host") {
            switchyard_platform::native_host();
            return ControlFlow::Break(glib::ExitCode::SUCCESS);
        }
        ControlFlow::Continue(())
    });
    app.connect_startup(|_| {
        if host::in_flatpak()
            && let Some(display) = gdk::Display::default()
        {
            let theme = gtk::IconTheme::for_display(&display);
            theme.add_search_path("/var/lib/flatpak/exports/share/icons");
            if let Some(home) = env::home_dir() {
                theme.add_search_path(home.join(".local/share/flatpak/exports/share/icons"));
            }
        }
    });
    let session = Session::new(&app);
    let on_activate = session.clone();
    app.connect_activate(move |_| on_activate.open(&[]));
    app.connect_open(move |_, files, _| session.open(files));
    app.run()
}

pub(super) struct Session {
    pub app: glib::WeakRef<adw::Application>,
    background: RefCell<Option<gio::ApplicationHoldGuard>>,
}

impl Session {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(glib::clone!(
            #[weak]
            app,
            move |_, _| app.quit()
        ));
        app.add_action(&quit);
        app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
        app.set_accels_for_action("win.help", &["F1"]);
        Rc::new(Self {
            app: app.downgrade(),
            background: RefCell::default(),
        })
    }

    pub fn apply(&self, config: &config::Config) {
        desktop::set_style(config);
        if config.stay_alive
            && let Some(app) = self.app.upgrade()
        {
            self.background
                .borrow_mut()
                .get_or_insert_with(|| app.hold());
        } else {
            self.background.take();
        }
    }

    pub fn open(self: &Rc<Self>, files: &[gio::File]) {
        let config = config::current_or_default();
        self.apply(&config);
        if files.is_empty() {
            ui::show_settings_window(self, browserscan::installed(), config);
            return;
        }
        let browsers = std::cell::OnceCell::<Rc<[_]>>::new();
        for file in files {
            let raw = file.uri();
            let result = switchyard_platform::open(&raw, &config, |browser, url| {
                desktop::launch(browser, url).is_ok()
            });
            let (url, error) = match result {
                Ok(None) => continue,
                Ok(Some(url)) => (url, None),
                Err(error) => (raw.to_string(), Some(error)),
            };
            let window = ui::show_launcher_window(
                self,
                &url,
                browsers
                    .get_or_init(|| browserscan::installed().into())
                    .clone(),
                &config,
            );
            if let Some(error) = error {
                ui::alert(&window, "Couldn’t open link", &error.to_string());
            }
        }
    }
}
