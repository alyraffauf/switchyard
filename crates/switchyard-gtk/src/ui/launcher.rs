// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;
use switchyard_app::picker::Picker;

use adw::prelude::*;
use gtk::{gdk, gio, glib, pango};

use super::{
    about, action, alert, app::Session, browser_icon, donate, icon_button, show_settings_window,
};
use crate::{
    browser::Browser,
    config::{self, Config},
    desktop,
};

const ICON_SIZE: i32 = 128;

pub(super) fn show_launcher_window(
    session: &Rc<Session>,
    initial_url: &str,
    browsers: Rc<[Browser]>,
    config: &Config,
) -> adw::Window {
    let window = adw::Window::builder()
        .title(desktop::APP_NAME)
        .resizable(false)
        .build();
    window.set_application(session.app.upgrade().as_ref());
    let entry = gtk::Entry::builder()
        .text(initial_url)
        .editable(true)
        .can_focus(true)
        .xalign(0.5)
        .max_width_chars(50)
        .width_chars(40)
        .build();
    entry.select_region(0, -1);

    let picker = Rc::new(Picker::new(&browsers, config));
    let close_after_copy = picker.close_after_copy;
    let launch = glib::clone!(
        #[weak]
        window,
        #[weak]
        entry,
        #[strong]
        picker,
        #[upgrade_or]
        false,
        move |index: usize| {
            let Some(browser) = picker.browsers.get(index) else {
                return false;
            };
            finish_launch(&window, desktop::launch(browser, &entry.text()));
            true
        }
    );

    let flow = browser_grid(&window, picker.browsers.len());
    for (index, browser) in picker.browsers.iter().enumerate() {
        let button = browser_button(browser, picker.show_names);
        let launch = launch.clone();
        button.connect_clicked(move |_| {
            launch(index);
        });
        flow.append(&button);
    }
    if let Some(first) = flow.child_at_index(0) {
        flow.select_child(&first);
    }
    flow.connect_child_activated(glib::clone!(
        #[strong]
        launch,
        move |_, child| {
            if let Ok(index) = usize::try_from(child.index()) {
                launch(index);
            }
        }
    ));
    entry.connect_activate(glib::clone!(
        #[weak]
        flow,
        #[strong]
        launch,
        move |_| {
            let selected = flow.selected_children();
            launch(
                selected
                    .first()
                    .and_then(|child| usize::try_from(child.index()).ok())
                    .unwrap_or(0),
            );
        }
    ));

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_start(16)
        .margin_end(16)
        .margin_top(16)
        .margin_bottom(8)
        .build();
    content.append(&flow);
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    layout.append(&content);
    layout.append(&bottom_bar(&entry));
    window.set_content(Some(&layout));

    connect_shortcuts(&window, &entry, close_after_copy, launch);
    setup_actions(&window, session, browsers, &entry, picker);
    window.present();
    window
}

fn connect_shortcuts(
    window: &adw::Window,
    entry: &gtk::Entry,
    close_after_copy: bool,
    launch: impl Fn(usize) -> bool + 'static,
) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        window,
        #[weak]
        entry,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, modifiers| {
            if key == gdk::Key::Escape {
                window.close();
                return glib::Propagation::Stop;
            }
            if !modifiers.contains(gdk::ModifierType::CONTROL_MASK) {
                return glib::Propagation::Proceed;
            }
            if key == gdk::Key::c
                && let Some((start, end)) = entry.selection_bounds()
            {
                entry.clipboard().set_text(&entry.chars(start, end));
                if close_after_copy {
                    window.close();
                }
                return glib::Propagation::Stop;
            }
            if let Some(digit @ '1'..='9') = key.to_unicode()
                && launch(digit as usize - '1' as usize)
            {
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    ));
    window.add_controller(keys);
}

fn finish_launch(window: &adw::Window, result: std::io::Result<()>) {
    match result {
        Ok(()) => window.close(),
        Err(error) => alert(window, "Couldn’t launch browser", &error.to_string()),
    }
}

fn browser_grid(window: &adw::Window, count: usize) -> gtk::FlowBox {
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .activate_on_single_click(false)
        .column_spacing(16)
        .row_spacing(16)
        .min_children_per_line(2)
        .max_children_per_line(u32::try_from(count).unwrap_or(6).clamp(1, 6))
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Start)
        .build();

    for (width, columns) in [(400.0, 2u32), (600.0, 3u32)] {
        let condition = adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            width,
            adw::LengthUnit::Px,
        );
        let breakpoint = adw::Breakpoint::new(condition);
        breakpoint.add_setter(&flow, "max-children-per-line", Some(&columns.to_value()));
        window.add_breakpoint(breakpoint);
    }
    flow
}

fn browser_button(browser: &Browser, names: bool) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("flat");
    button.set_size_request(ICON_SIZE + 6, ICON_SIZE + 6);
    button.update_property(&[gtk::accessible::Property::Label(&browser.name)]);

    let layout = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let icon_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    icon_box.set_size_request(ICON_SIZE, ICON_SIZE);
    let icon = browser_icon(browser, ICON_SIZE);
    for widget in [
        layout.upcast_ref::<gtk::Widget>(),
        icon_box.upcast_ref(),
        icon.upcast_ref(),
    ] {
        widget.set_halign(gtk::Align::Center);
        widget.set_valign(gtk::Align::Center);
    }
    icon_box.append(&icon);
    layout.append(&icon_box);
    if names {
        let label = gtk::Label::builder()
            .label(&browser.name)
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(18)
            .justify(gtk::Justification::Center)
            .lines(1)
            .margin_top(6)
            .build();
        layout.append(&label);
    } else {
        button.set_tooltip_text(Some(&browser.name));
    }
    button.set_child(Some(&layout));
    if !browser.actions.is_empty() {
        add_context_menu(&button, browser);
    }
    button
}

fn add_context_menu(button: &gtk::Button, browser: &Browser) {
    let menu = gio::Menu::new();
    for action in &browser.actions {
        let target = format!("{}:{}", browser.id, action.id).to_variant();
        let item = gio::MenuItem::new(Some(&action.name), None);
        item.set_action_and_target_value(Some("win.launch-action"), Some(&target));
        menu.append_item(&item);
    }
    let secondary = gtk::GestureClick::new();
    secondary.set_button(gdk::BUTTON_SECONDARY);
    secondary.connect_pressed(move |gesture, _, _, _| {
        if let Some(button) = gesture.widget() {
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            popover.set_parent(&button);
            popover.connect_closed(|popover| {
                // GTK closes the menu before resolving the item's window action.
                // Keep the widget hierarchy intact until activation finishes.
                let parent = popover.parent();
                let popover = popover.clone();
                glib::idle_add_local_once(move || {
                    popover.unparent();
                    drop(parent);
                });
            });
            popover.popup();
        }
    });
    button.add_controller(secondary);
}

fn bottom_bar(entry: &gtk::Entry) -> gtk::Box {
    let bar = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .margin_start(8)
        .margin_end(8)
        .margin_top(8)
        .margin_bottom(8)
        .build();

    let menu = gio::Menu::new();
    menu.append(Some("Settings"), Some("win.settings"));
    let about = gio::Menu::new();
    about.append(Some("Donate ❤️"), Some("win.donate"));
    about.append(Some("About"), Some("win.about"));
    about.append(Some("Keyboard Shortcuts"), Some("win.shortcuts"));
    menu.append_section(None, &about);
    let quit = gio::Menu::new();
    quit.append(Some("Quit"), Some("app.quit"));
    menu.append_section(None, &quit);
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main menu")
        .menu_model(&menu)
        .build();
    menu_button.add_css_class("flat");
    bar.append(&menu_button);
    let spacer = || gtk::Box::builder().hexpand(true).build();
    bar.append(&spacer());
    bar.append(entry);
    bar.append(&spacer());
    let close = icon_button("window-close-symbolic", "Close", &["circular"]);
    close.set_action_name(Some("win.close"));
    bar.append(&close);
    bar
}

fn shortcuts(window: &adw::Window) {
    let dialog = adw::AlertDialog::new(
        Some("Keyboard Shortcuts"),
        Some("Ctrl+1 through Ctrl+9: Select browser 1-9\nCtrl+C: Copy link\nEsc: Close launcher"),
    );
    dialog.add_response("ok", "OK");
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("ok");
    dialog.present(Some(window));
}

fn setup_actions(
    window: &adw::Window,
    session: &Rc<Session>,
    browsers: Rc<[Browser]>,
    entry: &gtk::Entry,
    picker: Rc<Picker>,
) {
    let actions = gio::SimpleActionGroup::new();
    actions.add_action(&action(window, "about", about));
    actions.add_action(&action(window, "donate", donate));
    actions.add_action(&action(window, "close", adw::Window::close));
    actions.add_action(&action(window, "shortcuts", shortcuts));
    let empty = picker.browsers.is_empty();
    actions.add_action(&action(
        window,
        "settings",
        glib::clone!(
            #[strong]
            session,
            #[weak]
            entry,
            move |window| {
                let config = config::current_or_default();
                let settings = show_settings_window(&session, browsers.to_vec(), config);
                if empty {
                    refresh_empty_picker(&settings, window, &entry, &session, &browsers);
                }
            }
        ),
    ));
    let launch = gio::SimpleAction::new("launch-action", Some(glib::VariantTy::STRING));
    launch.connect_activate(glib::clone!(
        #[weak]
        window,
        #[weak]
        entry,
        move |_, target| {
            let Some((browser_id, action_id)) = target.and_then(|arg| arg.str()?.split_once(':'))
            else {
                return;
            };
            if let Some((browser, action)) = picker.action(browser_id, action_id) {
                finish_launch(
                    &window,
                    desktop::launch_action(browser, action, &entry.text()),
                );
            }
        }
    ));
    actions.add_action(&launch);
    window.insert_action_group("win", Some(&actions));
}

// Refresh only empty pickers. Reordering choices in a populated window
// could cause a keyboard shortcut to target a different browser.
fn refresh_empty_picker(
    settings: &adw::Window,
    window: &adw::Window,
    entry: &gtk::Entry,
    session: &Rc<Session>,
    browsers: &Rc<[Browser]>,
) {
    settings.connect_close_request(glib::clone!(
        #[weak]
        window,
        #[weak]
        entry,
        #[strong]
        session,
        #[strong]
        browsers,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_| {
            if window.is_visible()
                && let Ok(config) = config::current()
                && browsers
                    .iter()
                    .any(|b| !switchyard_app::choices::is_hidden(&config, &b.id))
            {
                show_launcher_window(&session, &entry.text(), browsers.clone(), &config);
                window.close();
            }
            glib::Propagation::Proceed
        }
    ));
}
