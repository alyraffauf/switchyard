// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
pub use app::run;
mod editors;
mod launcher;
mod lists;
mod preferences;
mod settings;
#[cfg(test)]
mod tests;

use adw::prelude::*;
use gtk::gio;

use crate::{browser::Browser, desktop};

use launcher::show_launcher_window;
use settings::show_settings_window;

fn alert(window: &adw::Window, title: &str, message: &str) {
    let dialog = adw::AlertDialog::new(Some(title), Some(message));
    dialog.set_body_use_markup(false);
    dialog.add_response("close", "Close");
    dialog.present(Some(window));
}

fn browser_icon(browser: &Browser, size: i32) -> gtk::Image {
    let image = if let Some(icon) = desktop::icon(browser) {
        // Let the theme choose a sharp image for this size and scale factor.
        gtk::Image::from_gicon(&icon)
    } else if browser.icon.is_empty() {
        gtk::Image::from_icon_name("web-browser-symbolic")
    } else {
        gtk::Image::from_icon_name(&browser.icon)
    };
    image.set_pixel_size(size);
    image
}

fn action(
    window: &adw::Window,
    name: &str,
    activate: impl Fn(&adw::Window) + 'static,
) -> gio::SimpleAction {
    let action = gio::SimpleAction::new(name, None);
    let window = window.downgrade();
    action.connect_activate(move |_, _| {
        if let Some(window) = window.upgrade() {
            activate(&window);
        }
    });
    action
}

fn about(window: &adw::Window) {
    adw::AboutDialog::builder()
        .application_name(desktop::APP_NAME)
        .application_icon(desktop::app_id())
        .version(env!("CARGO_PKG_VERSION"))
        .developer_name(desktop::DEVELOPER_NAME)
        .copyright(desktop::COPYRIGHT)
        .license_type(gtk::License::Gpl30)
        .website(desktop::WEBSITE_URL)
        .issue_url(desktop::ISSUE_URL)
        .developers(["Aly Raffauf https://github.com/alyraffauf"])
        .build()
        .present(Some(window));
}

fn open_uri(window: &adw::Window, uri: &str) {
    gtk::UriLauncher::new(uri).launch(Some(window), gio::Cancellable::NONE, |_| {});
}

fn donate(window: &adw::Window) {
    open_uri(window, desktop::DONATE_URL);
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .child(child)
        .build()
}

fn boxed_list() -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");
    list
}

fn icon_button(icon: &str, tooltip: &str, classes: &[&str]) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_tooltip_text(Some(tooltip));
    // Setting css-classes wholesale would remove GTK's image-button class.
    for class in classes {
        button.add_css_class(class);
    }
    button
}

fn header(title: &str) -> adw::HeaderBar {
    let label = gtk::Label::new(Some(title));
    label.add_css_class("title");
    adw::HeaderBar::builder()
        .title_widget(&label)
        .show_end_title_buttons(true)
        .build()
}

fn content_box(spacing: i32) -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(spacing)
        .margin_start(spacing)
        .margin_end(spacing)
        .margin_top(spacing)
        .margin_bottom(spacing)
        .build()
}
