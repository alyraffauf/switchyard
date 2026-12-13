// SPDX-License-Identifier: GPL-3.0-or-later

use crate::Controller;
use crate::navigation::Pane;
use crate::widgets::{
    browser_menu, choice, divider, field, group, heading, label, layout_count, place, rect, scroll,
    shortcut, string, tinted_symbol, view,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSColor, NSControl, NSEventModifierFlags, NSPanel,
    NSPopUpButton, NSTextField, NSView, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, ns_string};
use switchyard_app::lists::commit;
use switchyard_app::{
    choices::{AskControl, RuleBrowsers},
    forms::{self, ConditionForm, RedirectionForm, RuleForm},
};
use switchyard_core::config;
use switchyard_core::config::Config;
use switchyard_core::routing::{Redirection, Rule};

const CANCEL: usize = 0;
const SAVE: usize = 1;
const ADD: usize = 2;
const REMOVE: usize = 3;
const WIDTH: f64 = 544.;

// A sheet belongs to Settings. Links received while it is open can still be
// routed or presented in an independent picker without a nested modal loop.
pub(super) struct Editor {
    panel: Retained<NSPanel>,
    index: Option<usize>,
    name: Retained<NSTextField>,
    error: Retained<NSTextField>,
    fields: Fields,
}

enum Fields {
    Rule {
        original: Option<Rule>,
        browsers: RuleBrowsers,
        logic: Retained<NSPopUpButton>,
        destination: Retained<NSPopUpButton>,
        container: Retained<NSView>,
        conditions: Vec<ConditionFields>,
    },
    Redirect {
        original: Option<Redirection>,
        kind: Retained<NSPopUpButton>,
        find: Retained<NSTextField>,
        replace: Retained<NSTextField>,
    },
}

struct ConditionFields {
    predicate: Retained<NSPopUpButton>,
    pattern: Retained<NSTextField>,
}

impl ConditionFields {
    fn new(mtm: MainThreadMarker, condition: &ConditionForm) -> Self {
        let predicate = choice(
            mtm,
            &ConditionForm::predicate_labels(),
            condition.predicate(),
        );
        predicate.setAccessibilityLabel(Some(ns_string!("Condition")));
        let pattern = field(mtm, condition.pattern(), "Pattern");
        Self { predicate, pattern }
    }

    fn value(&self) -> Result<ConditionForm, String> {
        Ok(ConditionForm::from_predicate(
            selected_index(&self.predicate)?,
            self.pattern.stringValue().to_string(),
        ))
    }
}

fn selected_index(menu: &NSPopUpButton) -> Result<u32, String> {
    u32::try_from(menu.indexOfSelectedItem()).map_err(|_| "Choose a match type.".to_owned())
}

fn form_field(parent: &NSView, title: &str, control: &NSView, y: f64) {
    label(parent, title, 34., y + 5., 101., 13.);
    control.setAccessibilityLabel(Some(&string(title)));
    place(parent, control, 139., y, WIDTH - 173., 28.);
}

impl Controller {
    pub(super) fn clear_editor_error(&self, control: &NSControl) {
        if let Some(sheet) = self.ivars().editor.borrow().as_ref()
            && control.window().is_some_and(|window| {
                Retained::as_ptr(&window) == Retained::as_ptr(&sheet.panel).cast()
            })
        {
            sheet.clear_error();
        }
    }

    // The app delegate outlives each sheet. A new pattern or match type
    // makes the validation message for the previous input obsolete.
    fn observe_pattern(&self, field: &NSTextField, kind: &NSPopUpButton) {
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(self))) };
        self.bind(kind, sel!(matchTypeChanged:), 0);
    }

    pub(super) fn open_editor(&self, c: &Config, index: Option<usize>) {
        let Some(parent) = self.ivars().settings.get() else {
            return;
        };
        if parent.attachedSheet().is_some() || self.ivars().editor.borrow().is_some() {
            return;
        }
        let rules = self.ivars().pane.get() == Pane::Rules;
        let mtm = self.mtm();
        let h = if rules { 398. } else { 338. };
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect(0., 0., WIDTH, h),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe { panel.setReleasedWhenClosed(false) };
        let title = match (rules, index.is_some()) {
            (true, true) => "Edit Rule",
            (false, true) => "Edit Redirect",
            (true, false) => "New Rule",
            (false, false) => "New Redirect",
        };
        panel.setTitle(&string(title));
        let root = view(mtm, WIDTH, h);
        let glyph = if rules {
            "list.bullet.rectangle.fill"
        } else {
            "arrow.triangle.swap"
        };
        tinted_symbol(
            &root,
            glyph,
            title,
            23.,
            18.,
            27.,
            &NSColor::controlAccentColor(),
        );
        heading(&root, title, 59., 19., WIDTH - 85., 19.);
        group(&root, 22., 62., WIDTH - 44., 90.);
        divider(&root, 35., 107., WIDTH - 70.);
        let name = field(mtm, "", "Optional name");
        form_field(&root, "Name", &name, 71.);
        let fields = if rules {
            let original = index.map(|i| c.rules[i].clone());
            self.rule_fields(&root, &name, original)
        } else {
            let original = index.map(|i| c.redirections[i].clone());
            let r = RedirectionForm::new(original.as_ref());
            name.setStringValue(&string(&r.name));
            let kind = choice(mtm, &forms::redirection_type_labels(), r.kind as usize);
            let find = field(mtm, &r.find, "Pattern");
            self.observe_pattern(&find, &kind);
            let replace = field(mtm, &r.replace, "Leave blank to remove the match");
            form_field(&root, "Match type", &kind, 116.);
            group(&root, 22., 172., WIDTH - 44., 90.);
            divider(&root, 35., 217., WIDTH - 70.);
            form_field(&root, "Find", &find, 181.);
            form_field(&root, "Replace with", &replace, 226.);
            Fields::Redirect {
                original,
                kind,
                find,
                replace,
            }
        };
        let error = label(&root, "", 22., h - 43., WIDTH - 240., 12.);
        error.setTextColor(Some(&NSColor::systemRedColor()));
        let cancel = self.button("Cancel", sel!(editorAction:), CANCEL);
        shortcut(&cancel, "\x1b", NSEventModifierFlags::empty());
        let save = self.button(
            if index.is_some() { "Save" } else { "Add" },
            sel!(editorAction:),
            SAVE,
        );
        shortcut(&save, "\r", NSEventModifierFlags::empty());
        place(&root, &cancel, WIDTH - 207., h - 47., 88., 30.);
        place(&root, &save, WIDTH - 110., h - 47., 88., 30.);
        panel.setContentView(Some(&root));
        panel.setInitialFirstResponder(Some(&name));
        self.ivars().editor.replace(Some(Editor {
            panel: panel.clone(),
            index,
            name,
            error,
            fields,
        }));
        parent.beginSheet_completionHandler(&panel, None);
    }

    fn rule_fields(&self, root: &NSView, name: &NSTextField, original: Option<Rule>) -> Fields {
        let mtm = self.mtm();
        let browsers = self.ivars().choices.borrow();
        let rule = RuleForm::new(original.as_ref(), &browsers, AskControl::Menu);
        name.setStringValue(&string(&rule.name));
        let logic = choice(mtm, &["all", "any"], rule.logic as usize);
        logic.setAccessibilityLabel(Some(ns_string!("Match conditions")));
        heading(root, "Match", 23., 177., 46., 13.);
        place(root, &logic, 75., 172., 76., 28.);
        label(root, "of these conditions", 158., 177., 260., 13.);
        let add = self.icon_button("plus.circle", "Add Condition", sel!(editorAction:), ADD);
        place(root, &add, WIDTH - 54., 172., 30., 28.);
        group(root, 22., 210., WIDTH - 44., 122.);
        let container = view(mtm, WIDTH - 64., 106.);
        place(root, &container, 32., 218., WIDTH - 64., 106.);
        let conditions: Vec<_> = rule
            .conditions
            .iter()
            .map(|c| ConditionFields::new(mtm, c))
            .collect();
        self.layout_conditions(&container, &conditions);
        let destination = browser_menu(mtm, &browsers, &rule.browsers.choices);
        form_field(root, "Open with", &destination, 116.);
        Fields::Rule {
            original,
            browsers: rule.browsers,
            logic,
            destination,
            container,
            conditions,
        }
    }

    fn layout_conditions(&self, parent: &NSView, conditions: &[ConditionFields]) {
        for child in &parent.subviews() {
            child.removeFromSuperview();
        }
        let w = parent.bounds().size.width;
        let document = view(
            self.mtm(),
            w - 16.,
            (layout_count(conditions.len()) * 35.).max(106.),
        );
        for (i, row) in conditions.iter().enumerate() {
            let y = layout_count(i) * 35. + 3.;
            self.observe_pattern(&row.pattern, &row.predicate);
            let remove = self.icon_button(
                "minus.circle",
                "Remove Condition",
                sel!(editorAction:),
                REMOVE + i,
            );
            remove.setEnabled(forms::can_remove_condition(conditions.len(), i));
            place(&document, &row.predicate, 0., y, 178., 28.);
            place(&document, &row.pattern, 186., y + 1., w - 238., 26.);
            place(&document, &remove, w - 46., y, 29., 28.);
        }
        scroll(parent, &document, 0., 0., w, 106.);
    }

    pub(super) fn handle_editor(&self, action: isize) {
        let Ok(action) = usize::try_from(action) else {
            return;
        };
        let Some(parent) = self.ivars().settings.get() else {
            return;
        };
        let Some(mut sheet) = self.ivars().editor.take() else {
            return;
        };
        if action == CANCEL {
            parent.endSheet(&sheet.panel);
            return;
        }
        sheet.clear_error();
        if action == SAVE {
            let result = config::edit(|current| sheet.apply(current));
            match result {
                Ok((_, index)) => {
                    parent.endSheet(&sheet.panel);
                    self.refresh();
                    self.select_row(index);
                    return;
                }
                Err(message) => {
                    sheet.error.setStringValue(&string(&message));
                    sheet.error.setToolTip(Some(&string(&message)));
                }
            }
        } else if let Fields::Rule {
            conditions,
            container,
            ..
        } = &mut sheet.fields
        {
            let focus = if action == ADD {
                conditions.push(ConditionFields::new(self.mtm(), &ConditionForm::default()));
                conditions.len() - 1
            } else {
                let i = action - REMOVE;
                if forms::can_remove_condition(conditions.len(), i) {
                    conditions.remove(i);
                }
                i.min(conditions.len() - 1)
            };
            self.layout_conditions(container, conditions);
            let field = &conditions[focus].pattern;
            sheet.panel.makeFirstResponder(Some(field));
            field.scrollRectToVisible(field.bounds());
        }
        self.ivars().editor.replace(Some(sheet));
    }
}

impl Editor {
    fn clear_error(&self) {
        self.error.setStringValue(ns_string!(""));
        self.error.setToolTip(None);
    }

    fn apply(&self, c: &mut Config) -> Result<usize, String> {
        let name = self.name.stringValue().to_string();
        match &self.fields {
            Fields::Redirect {
                original,
                kind,
                find,
                replace,
            } => {
                let form = RedirectionForm {
                    name,
                    kind: selected_index(kind)?,
                    find: find.stringValue().to_string(),
                    replace: replace.stringValue().to_string(),
                };
                let redirect = form.submit().inspect_err(|_| {
                    self.panel.makeFirstResponder(Some(find));
                })?;
                commit(&mut c.redirections, self.index, original.as_ref(), redirect)
            }
            Fields::Rule {
                original,
                browsers,
                logic,
                destination,
                conditions,
                ..
            } => {
                let rule = forms::rule(
                    name,
                    selected_index(logic)?,
                    conditions
                        .iter()
                        .map(ConditionFields::value)
                        .collect::<Result<_, _>>()?,
                    usize::try_from(destination.indexOfSelectedItem())
                        .ok()
                        .and_then(|index| browsers.menu_destination(index)),
                )
                .map_err(|error| {
                    if let Some(index) = error.condition {
                        let field = &conditions[index].pattern;
                        self.panel.makeFirstResponder(Some(field));
                        field.scrollRectToVisible(field.bounds());
                    }
                    error.message
                })?;
                commit(&mut c.rules, self.index, original.as_ref(), rule)
            }
        }
    }
}
