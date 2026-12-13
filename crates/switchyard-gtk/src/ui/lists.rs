// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use switchyard_app::lists::{Action, Snapshot, commit};
use switchyard_app::summary::{Destination, Layout};

use super::{
    boxed_list, browser_icon, content_box, editors, header, icon_button, scrolled,
    settings::Settings,
};
use crate::{
    config::Config,
    desktop,
    routing::{Redirection, Rule},
};

#[derive(Clone, Copy)]
pub(super) enum ListKind {
    Rules,
    Redirections,
}

struct ListPage {
    kind: ListKind,
    settings: Rc<Settings>,
    info: gtk::Label,
    list: gtk::ListBox,
    empty: adw::StatusPage,
}

impl ListKind {
    pub fn page(self, settings: Rc<Settings>) -> adw::ToolbarView {
        let (title, tooltip, explanation, icon, empty_title, description) = match self {
            Self::Rules => (
                "Browser Rules",
                "Add Rule",
                "Rules route links to browsers. First match wins.",
                "view-list-symbolic",
                "No Browser Rules",
                "Add rules to automatically open links in specific browsers",
            ),
            Self::Redirections => (
                "Link Redirections",
                "Add Redirection",
                "Redirections modify links before rules are applied.",
                "edit-find-replace-symbolic",
                "No Redirections",
                "Change links before they open in a browser",
            ),
        };
        let add_button = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(tooltip)
            .has_frame(false)
            .build();
        let header = header(title);
        header.pack_end(&add_button);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);

        let info = gtk::Label::builder()
            .label(explanation)
            .wrap(true)
            .xalign(0.0)
            .margin_start(12)
            .margin_end(12)
            .margin_bottom(6)
            .build();
        info.add_css_class("dim-label");
        let empty = adw::StatusPage::builder()
            .icon_name(icon)
            .title(empty_title)
            .description(description)
            .vexpand(true)
            .build();
        let list = boxed_list();
        let content = content_box(12);
        content.append(&info);
        content.append(&list);
        content.append(&empty);
        toolbar.set_content(Some(&scrolled(&content)));

        let page = Rc::new(ListPage {
            kind: self,
            settings,
            info,
            list,
            empty,
        });
        page.rebuild();
        // The header owns the page. List rows have only weak references back to it.
        add_button.connect_clicked(move |_| {
            if let Some(config) = page.settings.read() {
                page.edit(&config, None);
            }
        });
        toolbar
    }
}

impl ListPage {
    fn rebuild(self: &Rc<Self>) {
        self.list.remove_all();
        let config = self.settings.config.borrow();
        let displayed = Rc::new(match self.kind {
            ListKind::Rules => Snapshot::Rules(config.rules.clone()),
            ListKind::Redirections => Snapshot::Redirections(config.redirections.clone()),
        });
        let count = displayed.row_count();
        self.info.set_visible(count > 0);
        self.list.set_visible(count > 0);
        self.empty.set_visible(count == 0);
        for index in 0..count {
            let row = match displayed.as_ref() {
                Snapshot::Rules(rules) => self.rule_row(&rules[index]),
                Snapshot::Redirections(redirects) => redirection_row(&redirects[index]),
            };
            self.add_controls(&row, index, &displayed);
            self.list.append(&row);
        }
    }

    fn rule_row(&self, rule: &Rule) -> adw::ActionRow {
        let summary = Layout::Inline.rule(rule, &self.settings.browsers);
        let icon = match summary.destination {
            Destination::Ask => gtk::Image::from_icon_name(&desktop::app_id()),
            Destination::Installed(browser) => browser_icon(browser, 24),
            Destination::Missing(_) => gtk::Image::from_icon_name("web-browser-symbolic"),
        };
        list_row(summary.title, summary.subtitle, &icon)
    }

    fn add_controls(self: &Rc<Self>, row: &adw::ActionRow, index: usize, displayed: &Rc<Snapshot>) {
        let (up, down, delete) = match self.kind {
            ListKind::Rules => ("Move rule up", "Move rule down", "Delete rule"),
            ListKind::Redirections => ("Move up", "Move down", "Remove"),
        };
        let activate = glib::clone!(
            #[weak(rename_to = page)]
            self,
            #[strong]
            displayed,
            move |action| {
                page.activate(&displayed, index, action);
            }
        );
        let reorder = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        reorder.set_valign(gtk::Align::Center);
        for (icon, tooltip, action) in [
            ("go-up-symbolic", up, Action::Up),
            ("go-down-symbolic", down, Action::Down),
        ] {
            let button = icon_button(icon, tooltip, &["flat"]);
            button.set_sensitive(action.enabled(index, displayed.row_count()));
            let activate = activate.clone();
            button.connect_clicked(move |_| activate(action));
            reorder.append(&button);
        }
        row.add_suffix(&reorder);

        let remove = icon_button(
            "edit-delete-symbolic",
            delete,
            &["flat", "destructive-action"],
        );
        let remove_row = activate.clone();
        remove.connect_clicked(move |_| remove_row(Action::Remove));
        row.add_suffix(&remove);
        row.connect_activated(move |_| activate(Action::Edit));
    }

    fn activate(self: &Rc<Self>, displayed: &Snapshot, index: usize, action: Action) {
        if action != Action::Edit {
            self.save(|config| {
                displayed
                    .apply(config, index, action)
                    .ok_or_else(|| "List changed on disk. Please select an item again.".into())
            });
            return;
        }
        let Some(mut config) = self.settings.read() else {
            return;
        };
        let Some(index) = displayed.apply(&mut config, index, action) else {
            self.stale(config);
            return;
        };
        self.edit(&config, Some(index));
    }

    fn stale(self: &Rc<Self>, config: Config) {
        self.settings.apply(config);
        self.rebuild();
        self.settings
            .alert("List changed on disk", "Please select an item again.");
    }

    fn save(self: &Rc<Self>, change: impl FnOnce(&mut Config) -> Result<usize, String>) -> bool {
        let saved = self.settings.edit(change);
        self.rebuild();
        saved
    }

    fn edit(self: &Rc<Self>, config: &Config, index: Option<usize>) {
        let Some(window) = self.settings.window.upgrade() else {
            return;
        };
        let page = self.clone();
        match self.kind {
            ListKind::Rules => {
                let original = index.map(|i| config.rules[i].clone());
                editors::rule(
                    &window,
                    &self.settings.browsers,
                    index.map(|i| &config.rules[i]),
                    move |rule| {
                        page.save(|config| {
                            commit(&mut config.rules, index, original.as_ref(), rule)
                        })
                    },
                );
            }
            ListKind::Redirections => {
                let original = index.map(|i| config.redirections[i].clone());
                editors::redirection(
                    &window,
                    index.map(|i| &config.redirections[i]),
                    move |redirect| {
                        page.save(|config| {
                            commit(&mut config.redirections, index, original.as_ref(), redirect)
                        })
                    },
                );
            }
        }
    }
}

fn list_row(title: &str, subtitle: String, icon: &gtk::Image) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title(title)
        .subtitle(subtitle)
        .activatable(true)
        .build();
    icon.set_pixel_size(24);
    row.add_prefix(icon);
    row
}

fn redirection_row(redirection: &Redirection) -> adw::ActionRow {
    let icon = gtk::Image::from_icon_name("edit-find-replace-symbolic");
    let summary = Layout::Inline.redirection(redirection);
    list_row(summary.title, summary.subtitle, &icon)
}
