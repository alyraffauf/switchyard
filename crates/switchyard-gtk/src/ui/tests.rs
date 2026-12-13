// SPDX-License-Identifier: GPL-3.0-or-later

use std::{env, fs, process::Command, sync::mpsc, thread, time::Duration};

use adw::prelude::*;
use gtk::gio;

use super::{app::Session, show_launcher_window};
use crate::{
    browser::{Action, Browser},
    config::{self, Config},
};

// GTK runs on one thread per process. Re-exec this case to isolate GTK and the
// configuration directory without mutating the test runner's environment.
fn with_gtk(test: impl FnOnce(&adw::Application)) {
    if env::var("SWITCHYARD_GTK_TEST").as_deref() != Ok("1") {
        return;
    }
    if env::var_os("SWITCHYARD_GTK_CHILD").is_none() {
        let home = tempfile::tempdir().unwrap();
        let result = Command::new(env::current_exe().unwrap())
            .arg("--exact")
            .arg(thread::current().name().unwrap())
            .env("SWITCHYARD_GTK_CHILD", "1")
            .env("XDG_CONFIG_HOME", home.path())
            .env_remove("FLATPAK_ID")
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        return;
    }
    adw::init().unwrap();
    let app = adw::Application::new(
        Some("io.github.alyraffauf.Switchyard.Test"),
        gio::ApplicationFlags::NON_UNIQUE,
    );
    app.register(gio::Cancellable::NONE).unwrap();
    test(&app);
    for window in app.windows() {
        window.destroy();
    }
}

fn find<T: IsA<gtk::Widget>>(parent: &impl IsA<gtk::Widget>, matches: impl Fn(&T) -> bool) -> T {
    let mut widgets = vec![parent.as_ref().clone()];
    while let Some(widget) = widgets.pop() {
        if let Some(target) = widget.downcast_ref::<T>()
            && matches(target)
        {
            return target.clone();
        }
        widgets.extend(std::iter::successors(widget.first_child(), |child| {
            child.next_sibling()
        }));
    }
    panic!("missing widget {}", T::static_type());
}

#[test]
fn disabling_dark_mode_restores_system_style() {
    with_gtk(|app| {
        config::replace(&Config {
            check_default_browser: false,
            ..Default::default()
        })
        .unwrap();
        Session::new(app).open(&[]);
        let window = &app.windows()[0];
        let sidebar = find(window, |list: &gtk::ListBox| {
            list.has_css_class("navigation-sidebar")
        });
        sidebar.select_row(sidebar.row_at_index(0).as_ref());
        let toggle = find(window, |row: &adw::SwitchRow| {
            row.title() == "Force dark mode"
        });
        let manager = adw::StyleManager::default();
        assert_eq!(manager.color_scheme(), adw::ColorScheme::ForceDark);
        toggle.set_active(false);
        assert!(!config::current().unwrap().force_dark_mode);
        assert_eq!(manager.color_scheme(), adw::ColorScheme::Default);
    });
}

#[test]
fn each_unresolved_url_keeps_its_own_picker() {
    with_gtk(|app| {
        let urls = ["https://example.test/first", "https://example.test/second"];
        Session::new(app).open(&urls.map(gio::File::for_uri));
        let mut opened: Vec<_> = app
            .windows()
            .iter()
            .map(|window| find(window, |_: &gtk::Entry| true).text().to_string())
            .collect();
        opened.sort();
        assert_eq!(opened, urls);
    });
}

#[test]
fn launch_failure_preserves_picker_and_edited_link() {
    with_gtk(|app| {
        let browser = Browser {
            id: "missing.desktop".into(),
            name: "Missing".into(),
            ..Default::default()
        };
        let window = show_launcher_window(
            &Session::new(app),
            "https://example.test",
            vec![browser].into(),
            &Config::default(),
        );
        let entry: gtk::Entry = find(&window, |_| true);
        entry.set_text("https://example.test/edited");
        entry.emit_activate();
        assert!(window.is_visible());
        assert_eq!(entry.text(), "https://example.test/edited");
    });
}

#[test]
fn editing_rule_name_preserves_unavailable_browser() {
    with_gtk(|app| {
        let window = adw::Window::builder().application(app).build();
        window.present();
        let rule = crate::routing::Rule {
            browser: "missing.desktop".into(),
            conditions: vec![crate::routing::Condition {
                r#type: "domain".into(),
                pattern: "work.example".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let installed = Browser {
            id: "other.desktop".into(),
            name: "Other".into(),
            ..Default::default()
        };
        let (send, receive) = mpsc::channel();
        super::editors::rule(&window, &[installed], Some(&rule), move |rule| {
            send.send(rule).is_ok()
        });
        let dialog = window.visible_dialog().unwrap();
        find(&dialog, |entry: &adw::EntryRow| entry.title() == "Name").set_text("Work");
        find(&dialog, |button: &gtk::Button| {
            button.label().as_deref() == Some("Save")
        })
        .emit_clicked();
        let saved = receive.try_recv().unwrap();
        assert_eq!(saved.name, "Work");
        assert_eq!(saved.browser, "missing.desktop");
    });
}

#[test]
fn always_ask_can_be_saved_without_installed_browsers() {
    with_gtk(|app| {
        let window = adw::Window::builder().application(app).build();
        window.present();
        let (send, receive) = mpsc::channel();
        super::editors::rule(&window, &[], None, move |rule| send.send(rule).is_ok());
        let dialog = window.visible_dialog().unwrap();
        find(&dialog, |_: &gtk::Entry| true).set_text("work.example");
        find(&dialog, |_: &adw::SwitchRow| true).set_active(true);
        let add = find(&dialog, |button: &gtk::Button| {
            button.label().as_deref() == Some("Add")
        });
        assert!(add.is_sensitive());
        add.emit_clicked();
        assert!(receive.try_recv().unwrap().always_ask);
    });
}

#[test]
fn an_unavailable_favorite_can_be_cleared() {
    with_gtk(|app| {
        let current = Config {
            favorite_browser: "missing.desktop".into(),
            check_default_browser: false,
            ..Default::default()
        };
        config::save(&config::path(), &current).unwrap();
        super::show_settings_window(&Session::new(app), vec![], current);
        let window = &app.windows()[0];
        let sidebar = find(window, |list: &gtk::ListBox| {
            list.has_css_class("navigation-sidebar")
        });
        sidebar.select_row(sidebar.row_at_index(1).as_ref());
        let favorite = find(window, |row: &adw::ComboRow| {
            row.title() == "Favorite browser"
        });
        favorite.set_selected(0);
        assert_eq!(config::current().unwrap().favorite_browser, "");
    });
}

#[test]
fn desktop_action_receives_the_edited_launcher_url() {
    with_gtk(|app| {
        let result =
            std::path::PathBuf::from(env::var_os("XDG_CONFIG_HOME").unwrap()).join("launched-url");
        assert!(
            Command::new("mkfifo")
                .arg(&result)
                .status()
                .unwrap()
                .success()
        );
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || sender.send(fs::read_to_string(result)).unwrap());
        let browser = Browser {
            id: "alpha.desktop".into(),
            name: "Alpha".into(),
            actions: vec![Action {
                id: "new-private-window".into(),
                name: "New Private Window".into(),
                exec: r#"printf '%s\n' %u > "$XDG_CONFIG_HOME/launched-url""#.into(),
            }],
            ..Default::default()
        };
        show_launcher_window(
            &Session::new(app),
            "https://example.com/original",
            vec![browser].into(),
            &Config::default(),
        );
        let window = &app.windows()[0];
        let entry: gtk::Entry = find(window, |_| true);
        let edited = "https://example.com/edited";
        entry.set_text(edited);
        // Activate the actual menu item. Invoking the action directly on the
        // window would miss a popover detached before GTK dispatches the click.
        let grid: gtk::FlowBox = find(window, |_| true);
        let button: gtk::Button = find(&grid, |_| true);
        let secondary = button
            .observe_controllers()
            .iter::<gtk::glib::Object>()
            .flatten()
            .filter_map(|controller| controller.downcast::<gtk::GestureClick>().ok())
            .find(|click| click.button() == gtk::gdk::BUTTON_SECONDARY)
            .unwrap();
        secondary.emit_by_name::<()>("pressed", &[&1_i32, &0.0_f64, &0.0_f64]);
        let item: gtk::Widget = find(&button, |widget: &gtk::Widget| {
            widget.accessible_role() == gtk::AccessibleRole::MenuItem
        });
        assert!(item.activate());
        let actual = receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(actual, format!("{edited}\n"));
    });
}

#[test]
fn launcher_settings_can_restore_a_hidden_browser() {
    with_gtk(|app| {
        let browsers = vec![Browser {
            id: "beta.desktop".into(),
            name: "Beta".into(),
            ..Default::default()
        }];
        let config = Config {
            hidden_browsers: vec!["beta.desktop".into()],
            check_default_browser: false,
            ..Default::default()
        };
        config::save(&config::path(), &config).unwrap();
        show_launcher_window(
            &Session::new(app),
            "https://example.com/",
            browsers.into(),
            &config,
        );
        let launcher = &app.windows()[0];
        let edited = "https://example.com/edited";
        find(launcher, |_: &gtk::Entry| true).set_text(edited);
        launcher.activate_action("win.settings", None).unwrap();
        assert_eq!(app.windows().len(), 2);
        let settings = app
            .windows()
            .into_iter()
            .find(|window| window != launcher)
            .unwrap()
            .downcast::<adw::Window>()
            .unwrap();
        let split = settings
            .content()
            .unwrap()
            .downcast::<adw::NavigationSplitView>()
            .unwrap();
        let sidebar: gtk::ListBox = find(&split.sidebar().unwrap(), |_| true);
        sidebar.select_row(sidebar.row_at_index(0).as_ref());
        let hidden = find(&split.content().unwrap(), |row: &adw::ActionRow| {
            row.title() == "Hidden browsers"
        });
        adw::prelude::ActionRowExt::activate(&hidden);
        let check = find(
            &settings.visible_dialog().unwrap(),
            |check: &gtk::CheckButton| check.is_active(),
        );
        check.set_active(false);
        assert_eq!(
            config::current().unwrap().hidden_browsers,
            Vec::<String>::new()
        );
        settings.visible_dialog().unwrap().force_close();
        settings.close();
        assert_eq!(app.windows().len(), 1);
        let restored = &app.windows()[0];
        assert_eq!(find(restored, |_: &gtk::Entry| true).text(), edited);
        assert!(
            find(restored, |_: &gtk::FlowBox| true)
                .child_at_index(0)
                .is_some()
        );
    });
}

#[test]
fn settings_toggle_preserves_external_edits_and_unreadable_config() {
    with_gtk(|app| {
        let current = Config {
            check_default_browser: false,
            ..Default::default()
        };
        let path = config::path();
        config::save(&path, &current).unwrap();
        super::show_settings_window(&Session::new(app), vec![], current);
        let window = &app.windows()[0];
        let sidebar = find(window, |list: &gtk::ListBox| {
            list.has_css_class("navigation-sidebar")
        });
        sidebar.select_row(sidebar.row_at_index(1).as_ref());
        let toggle = find(window, |row: &adw::SwitchRow| {
            row.title() == "Remove tracking parameters"
        });
        let broken = "favorite_browser = 'work.desktop'\n[[rules";
        fs::write(&path, broken).unwrap();
        toggle.set_active(true);
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        assert!(!toggle.is_active());

        // An external editor fixed the file before the next monitor callback.
        fs::write(
            &path,
            "favorite_browser = 'work.desktop'\nremove_tracking_parameters = false",
        )
        .unwrap();
        toggle.set_active(true);
        let saved = config::load(&path).unwrap();
        assert_eq!(saved.favorite_browser, "work.desktop");
        assert!(saved.remove_tracking_parameters);
    });
}

#[test]
fn stale_rule_editor_cannot_replace_another_rule() {
    with_gtk(|app| {
        let mut config = Config {
            check_default_browser: false,
            rules: vec![crate::routing::Rule {
                name: "Original".into(),
                browser: "work.desktop".into(),
                conditions: vec![crate::routing::Condition {
                    r#type: "domain".into(),
                    pattern: "work.example".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        config::save(&config::path(), &config).unwrap();
        let browser = Browser {
            id: "work.desktop".into(),
            name: "Work".into(),
            ..Default::default()
        };
        super::show_settings_window(&Session::new(app), vec![browser], config.clone());
        let window = app.windows()[0].clone().downcast::<adw::Window>().unwrap();
        let row = find(&window, |row: &adw::ActionRow| row.title() == "Original");
        adw::prelude::ActionRowExt::activate(&row);
        let dialog = window.visible_dialog().unwrap();
        find(&dialog, |entry: &adw::EntryRow| entry.title() == "Name").set_text("Edited");
        config.rules[0].name = "Replacement".into();
        config::save(&config::path(), &config).unwrap();
        find(&dialog, |button: &gtk::Button| {
            button.label().as_deref() == Some("Save")
        })
        .emit_clicked();
        assert_eq!(config::load(&config::path()).unwrap(), config);
        assert!(
            window
                .dialogs()
                .iter::<adw::Dialog>()
                .flatten()
                .any(|open| open == dialog)
        );
        assert_eq!(
            find(&dialog, |row: &adw::EntryRow| row.title() == "Name").text(),
            "Edited"
        );
    });
}

#[test]
fn stale_redirect_row_cannot_remove_another_redirect() {
    with_gtk(|app| {
        let mut config = Config {
            check_default_browser: false,
            redirections: vec![crate::routing::Redirection {
                find: "one.example".into(),
                replace: "two.example".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        config::save(&config::path(), &config).unwrap();
        super::show_settings_window(&Session::new(app), vec![], config.clone());
        let window = &app.windows()[0];
        let sidebar = find(window, |list: &gtk::ListBox| {
            list.has_css_class("navigation-sidebar")
        });
        sidebar.select_row(sidebar.row_at_index(2).as_ref());
        let remove = find(window, |button: &gtk::Button| {
            button.tooltip_text().as_deref() == Some("Remove")
        });
        config.redirections[0].find = "three.example".into();
        config::save(&config::path(), &config).unwrap();
        remove.emit_clicked();
        assert_eq!(config::load(&config::path()).unwrap(), config);
    });
}
