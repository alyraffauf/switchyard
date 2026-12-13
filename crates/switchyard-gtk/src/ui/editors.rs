// SPDX-License-Identifier: GPL-3.0-or-later

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use switchyard_app::{
    choices::AskControl,
    forms::{self, ConditionForm, RedirectionForm, RuleForm},
};

use super::{boxed_list, content_box, icon_button, scrolled};
use crate::{
    browser::Browser,
    routing::{Redirection, Rule},
};

fn editor(
    noun: &str,
    editing: bool,
    width: i32,
    height: i32,
) -> (adw::Dialog, gtk::Box, gtk::Button) {
    let (verb, action) = if editing {
        ("Edit", "Save")
    } else {
        ("Add", "Add")
    };
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel = gtk::Button::with_label("Cancel");
    header.pack_start(&cancel);
    let save = gtk::Button::with_label(action);
    save.add_css_class("suggested-action");
    header.pack_end(&save);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    let content = content_box(18);
    toolbar.set_content(Some(&scrolled(&content)));
    let dialog = adw::Dialog::builder()
        .title(format!("{verb} {noun}"))
        .content_width(width)
        .content_height(height)
        .can_close(true)
        .child(&toolbar)
        .build();
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
        }
    ));
    (dialog, content, save)
}

fn group(content: &gtk::Box, title: &str, description: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(title)
        .description(description)
        .build();
    content.append(&group);
    group
}

fn entry(group: &adw::PreferencesGroup, title: &str, value: &str) -> adw::EntryRow {
    let entry = adw::EntryRow::builder().title(title).text(value).build();
    group.add(&entry);
    entry
}

fn mark_error(input: &impl IsA<gtk::Widget>, invalid: bool) {
    if invalid {
        input.add_css_class("error");
    } else {
        input.remove_css_class("error");
    }
}

pub(super) fn redirection(
    window: &adw::Window,
    initial: Option<&Redirection>,
    on_save: impl Fn(Redirection) -> bool + 'static,
) {
    let (dialog, content, save) = editor("Redirection", initial.is_some(), 450, 450);
    let initial = RedirectionForm::new(initial);
    let names = group(
        &content,
        "Name",
        "Give this redirection a descriptive name (optional)",
    );
    let name = entry(&names, "Name", &initial.name);

    let fields = group(&content, "Redirection", "Define how links are modified");
    let kind = adw::ComboRow::builder()
        .title("Type")
        .model(&gtk::StringList::new(&forms::redirection_type_labels()))
        .selected(initial.kind)
        .build();
    fields.add(&kind);
    let find = entry(&fields, "Match", &initial.find);
    let replace = entry(&fields, "Replace With", &initial.replace);

    let read = Rc::new(glib::clone!(
        #[strong]
        kind,
        #[strong]
        find,
        #[strong]
        replace,
        #[strong]
        name,
        move || RedirectionForm {
            kind: kind.selected(),
            find: find.text().into(),
            replace: replace.text().into(),
            name: name.text().into(),
        }
    ));
    let validate = glib::clone!(
        #[weak]
        read,
        #[weak]
        save,
        #[weak]
        find,
        move || {
            let value = read();
            let empty = value.find.is_empty();
            let valid = value.submit().is_ok();
            mark_error(&find, !empty && !valid);
            save.set_sensitive(valid);
        }
    );
    validate();
    for field in [name, find, replace] {
        let validate = validate.clone();
        field.connect_changed(move |_| validate());
    }
    kind.connect_selected_notify(move |_| validate());
    save.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            if let Ok(redirect) = read().submit()
                && on_save(redirect)
            {
                dialog.close();
            }
        }
    ));
    dialog.present(Some(window));
}

pub(super) fn rule(
    window: &adw::Window,
    browsers: &[Browser],
    initial: Option<&Rule>,
    on_save: impl Fn(Rule) -> bool + 'static,
) {
    let (dialog, content, save) = editor("Rule", initial.is_some(), 600, 650);
    let initial = RuleForm::new(initial, browsers, AskControl::Switch);
    let names = group(
        &content,
        "Rule Name",
        "Give this rule a descriptive name (optional)",
    );
    let name = entry(&names, "Name", &initial.name);

    let conditions = group(&content, "Conditions", "Define conditions to match URLs");
    let logic = adw::ComboRow::builder()
        .title("Match Logic")
        .model(&gtk::StringList::new(&["All conditions", "Any condition"]))
        .selected(initial.logic)
        .build();
    let rows = Conditions::new(&save, &logic, initial.conditions);
    conditions.add(&rows.list);

    let action = group(
        &content,
        "Browser Action",
        "Select which browser opens matching URLs",
    );
    let browsers = initial.browsers;
    let ask = adw::SwitchRow::builder()
        .title("Always show launcher")
        .subtitle("Ask which browser to use each time")
        .active(browsers.always_ask)
        .sensitive(!browsers.choices.is_empty())
        .build();
    action.add(&ask);
    let browser = adw::ComboRow::builder()
        .title("Browser")
        .model(&gtk::StringList::new(&browsers.choices.labels()))
        .selected(u32::try_from(browsers.choices.selected).unwrap_or(gtk::INVALID_LIST_POSITION))
        .sensitive(!ask.is_active())
        .build();
    action.add(&browser);
    ask.connect_active_notify(glib::clone!(
        #[weak]
        browser,
        move |ask| {
            browser.set_sensitive(!ask.is_active());
        }
    ));

    save.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            let destination = browsers.destination(browser.selected() as usize, ask.is_active());
            if let Ok(rule) = forms::rule(
                name.text().into(),
                logic.selected(),
                rows.values.borrow().clone(),
                destination,
            ) && on_save(rule)
            {
                dialog.close();
            }
        }
    ));
    dialog.present(Some(window));
}

struct Conditions {
    list: gtk::ListBox,
    values: RefCell<Vec<ConditionForm>>,
    save: glib::WeakRef<gtk::Button>,
}

impl Conditions {
    fn new(save: &gtk::Button, logic: &adw::ComboRow, values: Vec<ConditionForm>) -> Rc<Self> {
        let list = boxed_list();
        list.append(logic);
        let conditions = Rc::new(Self {
            list,
            values: RefCell::new(values),
            save: save.downgrade(),
        });
        conditions.rebuild();
        conditions
    }

    fn rebuild(self: &Rc<Self>) {
        // Keep the match-logic selector at position zero.
        while let Some(row) = self.list.row_at_index(1) {
            self.list.remove(&row);
        }
        let values = self.values.borrow();
        for (index, condition) in values.iter().enumerate() {
            self.list.append(&self.row(
                index,
                condition,
                forms::can_remove_condition(values.len(), index),
            ));
        }
        let add = adw::ActionRow::builder()
            .title("Add Condition")
            .activatable(true)
            .build();
        add.add_prefix(&gtk::Image::from_icon_name("list-add-symbolic"));
        add.connect_activated(glib::clone!(
            #[weak(rename_to = rows)]
            self,
            move |_| {
                rows.values.borrow_mut().push(ConditionForm::default());
                rows.rebuild();
            }
        ));
        self.list.append(&add);
        self.validate();
    }

    fn validate(&self) {
        if let Some(save) = self.save.upgrade() {
            save.set_sensitive(forms::validate_conditions(&self.values.borrow()).is_ok());
        }
    }

    fn row(
        self: &Rc<Self>,
        index: usize,
        condition: &ConditionForm,
        removable: bool,
    ) -> gtk::ListBoxRow {
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .build();
        let kind = gtk::DropDown::from_strings(&forms::condition_type_labels());
        kind.set_selected(condition.kind());
        kind.set_valign(gtk::Align::Center);
        kind.set_size_request(150, -1);
        content.append(&kind);

        let negate = gtk::DropDown::from_strings(&["is", "is not"]);
        negate.set_selected(condition.negate());
        negate.set_valign(gtk::Align::Center);
        negate.connect_selected_notify(glib::clone!(
            #[weak(rename_to = rows)]
            self,
            move |negate| {
                rows.values.borrow_mut()[index].set_negate(negate.selected());
            }
        ));
        content.append(&negate);

        let pattern = gtk::Entry::builder()
            .text(condition.pattern())
            .hexpand(true)
            .placeholder_text("Pattern")
            .build();
        content.append(&pattern);
        let validate = glib::clone!(
            #[weak(rename_to = rows)]
            self,
            #[weak]
            pattern,
            move || {
                mark_error(&pattern, rows.values.borrow()[index].validate().is_err());
                rows.validate();
            }
        );
        kind.connect_selected_notify(glib::clone!(
            #[weak(rename_to = rows)]
            self,
            #[strong]
            validate,
            move |kind| {
                rows.values.borrow_mut()[index].set_kind(kind.selected());
                validate();
            }
        ));
        pattern.connect_changed(glib::clone!(
            #[weak(rename_to = rows)]
            self,
            move |entry| {
                rows.values.borrow_mut()[index].set_pattern(entry.text().into());
                validate();
            }
        ));

        let remove = icon_button(
            "edit-delete-symbolic",
            "Delete this condition",
            &["flat", "circular", "destructive-action"],
        );
        remove.set_valign(gtk::Align::Center);
        remove.set_sensitive(removable);
        remove.connect_clicked(glib::clone!(
            #[weak(rename_to = rows)]
            self,
            move |_| {
                if forms::can_remove_condition(rows.values.borrow().len(), index) {
                    rows.values.borrow_mut().remove(index);
                    rows.rebuild();
                }
            }
        ));
        content.append(&remove);
        gtk::ListBoxRow::builder()
            .activatable(false)
            .selectable(false)
            .child(&content)
            .build()
    }
}
