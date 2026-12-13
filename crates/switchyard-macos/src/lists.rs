// SPDX-License-Identifier: GPL-3.0-or-later

use crate::widgets::{
    cocoa_index, detail, divider, group, heading, image, label, layout_count, place, rect,
    shortcut, string, symbol, tinted_symbol,
};
use crate::{Controller, settings};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSButton, NSColor, NSDragOperation, NSDraggingInfo,
    NSEventModifierFlags, NSImage, NSImageSymbolConfiguration, NSLineBreakMode, NSPasteboardItem,
    NSPasteboardWriting, NSScrollView, NSTableCellView, NSTableColumn, NSTableView,
    NSTableViewColumnAutoresizingStyle, NSTableViewStyle, NSTextAlignment, NSView,
};
use objc2_foundation::NSIndexSet;
use objc2_foundation::{MainThreadMarker, NSArray, NSString, ns_string};
use settings::{CONTENT, MARGIN, WIDTH};
use std::cell::Ref;
use switchyard_app::lists::{Action, Snapshot};
use switchyard_app::summary::{Destination, Layout};
use switchyard_core::config::Config;
use switchyard_core::{Browser, config};
use switchyard_platform::browsers;

fn drag_type() -> &'static NSString {
    ns_string!("io.github.alyraffauf.Switchyard.row")
}

pub(super) fn drag_item(row: isize) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
    let item = NSPasteboardItem::new();
    item.setString_forType(&string(&row.to_string()), drag_type())
        .then(|| ProtocolObject::from_retained(item))
}

pub(super) fn drop_position(
    table: &NSTableView,
    info: &ProtocolObject<dyn NSDraggingInfo>,
    row: isize,
) -> Option<(usize, usize)> {
    let source = info.draggingSource()?;
    if Retained::as_ptr(&source) != std::ptr::from_ref(table).cast() {
        return None;
    }
    let from = info
        .draggingPasteboard()
        .stringForType(drag_type())?
        .to_string()
        .parse::<usize>()
        .ok()?;
    let gap = usize::try_from(row).ok()?;
    // AppKit reports an insertion point before removing the source row.
    let to = gap - usize::from(gap > from);
    Action::MoveTo(to)
        .enabled(from, usize::try_from(table.numberOfRows()).ok()?)
        .then_some((from, to))
}

pub(super) const ADD: usize = 0;
pub(super) const EDIT: usize = 1;
const REMOVE: usize = 2;
const UP: usize = 3;
const DOWN: usize = 4;

pub(super) struct Row {
    title: String,
    subtitle: String,
    destination: String,
    icon: Option<Retained<NSImage>>,
}

impl Row {
    pub(super) fn view(&self, mtm: MainThreadMarker) -> Retained<NSView> {
        let cell =
            NSTableCellView::initWithFrame(NSTableCellView::alloc(mtm), rect(0., 0., 500., 60.));
        image(&cell, self.icon.as_deref(), 4., 8., 44.);
        let title = heading(&cell, &self.title, 59., 9., 244., 14.);
        detail(&cell, &self.subtitle, 59., 32., 244.);
        title.setToolTip(Some(&string(&self.title)));
        let destination = label(&cell, &self.destination, 316., 21., 178., 13.);
        destination.setAlignment(NSTextAlignment::Right);
        destination.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        destination.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        destination.setToolTip(Some(&string(&self.destination)));
        // NSTableCellView adjusts its subviews' foreground colors when selected.
        unsafe { cell.setTextField(Some(&title)) };
        Retained::into_super(cell)
    }
}

pub(super) struct List {
    pub table: Retained<NSTableView>,
    pub rows: Vec<Row>,
    displayed: Snapshot,
    edit: Retained<NSButton>,
    remove: Retained<NSButton>,
    up: Retained<NSButton>,
    down: Retained<NSButton>,
}

impl List {
    fn selected(&self) -> Option<usize> {
        usize::try_from(self.table.selectedRow()).ok()
    }

    pub(super) fn update_controls(&self) {
        let selected = self.selected();
        for (button, action) in [
            (&self.edit, Action::Edit),
            (&self.remove, Action::Remove),
            (&self.up, Action::Up),
            (&self.down, Action::Down),
        ] {
            button.setEnabled(selected.is_some_and(|i| action.enabled(i, self.rows.len())));
        }
    }
}

impl Controller {
    pub(super) fn active_list(&self, table: &NSTableView) -> Option<Ref<'_, List>> {
        Ref::filter_map(self.ivars().list.borrow(), |list| {
            list.as_ref()
                .filter(|l| std::ptr::eq(Retained::as_ptr(&l.table), table))
        })
        .ok()
    }

    fn list_rows(&self, c: &Config, choices: &[Browser], rules: bool) -> Vec<Row> {
        if rules {
            c.rules
                .iter()
                .map(|rule| {
                    let summary = Layout::Columns.rule(rule, choices);
                    let icon = match summary.destination {
                        Destination::Ask => self.logo(),
                        Destination::Installed(browser) => Some(browsers::icon(browser)),
                        Destination::Missing(_) => {
                            symbol("questionmark.app", "Unavailable browser")
                        }
                    };
                    Row {
                        title: summary.title.into(),
                        subtitle: summary.subtitle,
                        destination: summary.destination.label().into(),
                        icon,
                    }
                })
                .collect()
        } else {
            c.redirections
                .iter()
                .map(|r| {
                    let summary = Layout::Columns.redirection(r);
                    Row {
                        title: summary.title.into(),
                        subtitle: summary.subtitle,
                        destination: summary.destination.into(),
                        icon: symbol("arrow.triangle.swap", "Redirect").and_then(|icon| {
                            icon.imageWithSymbolConfiguration(
                                &NSImageSymbolConfiguration::configurationWithHierarchicalColor(
                                    &NSColor::controlAccentColor(),
                                ),
                            )
                        }),
                    }
                })
                .collect()
        }
    }

    fn entry_table(&self, root: &NSView, table_height: f64, rules: bool) -> Retained<NSTableView> {
        let mtm = self.mtm();
        let table = NSTableView::initWithFrame(
            NSTableView::alloc(mtm),
            rect(0., 0., CONTENT - 2., table_height),
        );
        table.setHeaderView(None);
        table.registerForDraggedTypes(&NSArray::from_slice(&[drag_type()]));
        table.setDraggingSourceOperationMask_forLocal(NSDragOperation::Move, true);
        table.setStyle(NSTableViewStyle::Inset);
        table.setRowHeight(60.);
        table.setBackgroundColor(&NSColor::clearColor());
        table.setAllowsMultipleSelection(false);
        table.setAccessibilityLabel(Some(&string(if rules {
            "Browser rules"
        } else {
            "Link redirects"
        })));
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("Entry"));
        column.setWidth(CONTENT - 32.);
        table.addTableColumn(&column);
        table.setColumnAutoresizingStyle(
            NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle,
        );
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        place(root, &scroll, MARGIN + 2., 54., CONTENT - 4., table_height);
        scroll.setDocumentView(Some(&table));
        table
    }

    pub(super) fn list(&self, root: &NSView, c: &Config, choices: &[Browser], rules: bool) {
        let rows = self.list_rows(c, choices, rules);
        let (noun, hint) = if rules {
            (
                "Rule",
                "The first matching rule decides which browser opens the link.",
            )
        } else {
            (
                "Redirect",
                "Redirects run from top to bottom before browser rules.",
            )
        };
        detail(root, hint, MARGIN + 2., 16., CONTENT - 4.);
        let table_height = 60. * layout_count(rows.len().clamp(1, 5)) + 8.;
        if !rows.is_empty() {
            group(root, MARGIN, 48., CONTENT, table_height + 58.);
        }
        let table = self.entry_table(root, table_height, rules);
        let bottom = table_height + 56.;
        if !rows.is_empty() {
            divider(root, MARGIN + 1., bottom, CONTENT - 2.);
        }

        let control = |icon: &str, name: &str, tag: usize, x: f64| {
            let button = self.icon_button(icon, name, sel!(listAction:), tag);
            button.setHidden(rows.is_empty());
            place(root, &button, x, bottom + 10., 32., 30.);
            button
        };
        let remove = control("trash", &format!("Remove {noun}"), REMOVE, MARGIN + 8.);
        shortcut(&remove, "\u{8}", NSEventModifierFlags::Command);
        let up = control("chevron.up", "Move Up", UP, MARGIN + 48.);
        let down = control("chevron.down", "Move Down", DOWN, MARGIN + 82.);
        let edit = self.button("Edit…", sel!(listAction:), EDIT);
        shortcut(&edit, "\r", NSEventModifierFlags::empty());
        edit.setHidden(rows.is_empty());
        place(root, &edit, WIDTH - MARGIN - 90., bottom + 10., 79., 30.);
        if rows.is_empty() {
            let icon = if rules {
                "list.bullet.rectangle"
            } else {
                "arrow.triangle.swap"
            };
            tinted_symbol(
                root,
                icon,
                noun,
                WIDTH / 2. - 30.,
                131.,
                60.,
                &NSColor::controlAccentColor(),
            );
            let label = heading(root, &format!("No {noun}s"), MARGIN, 205., CONTENT, 21.);
            label.setAlignment(NSTextAlignment::Center);
            let new = self.button(&format!("Add {noun}…"), sel!(listAction:), ADD);
            place(root, &new, WIDTH / 2. - 70., 248., 140., 32.);
        }
        let list = List {
            displayed: if rules {
                Snapshot::Rules(c.rules.clone())
            } else {
                Snapshot::Redirections(c.redirections.clone())
            },
            rows,
            table: table.clone(),
            edit,
            remove,
            up,
            down,
        };
        list.update_controls();
        self.ivars().list.replace(Some(list));
        // The table has weak references to its data source and action target.
        unsafe {
            table.setTarget(Some(self));
            table.setDoubleAction(Some(sel!(editSelection:)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
        }
        table.reloadData();
    }

    pub(super) fn select_row(&self, index: usize) {
        if let Some(list) = self.ivars().list.borrow().as_ref()
            && let Some(index) = list.displayed.nearest_row(index)
        {
            list.table.selectRowIndexes_byExtendingSelection(
                &NSIndexSet::indexSetWithIndex(index),
                false,
            );
            list.table.scrollRowToVisible(cocoa_index(index));
        }
    }

    pub(super) fn edit_list(&self, tag: usize) {
        let action = match tag {
            ADD => {
                if let Some(config) = self.read_settings() {
                    self.open_editor(&config, None);
                }
                return;
            }
            EDIT => Action::Edit,
            REMOVE => Action::Remove,
            UP => Action::Up,
            DOWN => Action::Down,
            _ => return,
        };
        let selected = self.ivars().list.borrow().as_ref().and_then(List::selected);
        if let Some(index) = selected {
            self.apply_list_action(index, action);
        } else {
            self.refresh();
        }
    }

    pub(super) fn move_entry(&self, from: usize, to: usize) -> bool {
        self.apply_list_action(from, Action::MoveTo(to))
    }

    fn apply_list_action(&self, index: usize, action: Action) -> bool {
        let apply = |config: &mut Config, action| {
            self.ivars()
                .list
                .borrow()
                .as_ref()
                .and_then(|list| list.displayed.apply(config, index, action))
        };
        if action == Action::Edit {
            let Some(mut config) = self.read_settings() else {
                return false;
            };
            if let Some(target) = apply(&mut config, action) {
                self.open_editor(&config, Some(target));
                return true;
            }
            self.refresh();
            return false;
        }
        match config::edit(|config| {
            apply(config, action)
                .ok_or_else(|| "This list changed on disk. Select an item again.".into())
        }) {
            Ok((_, target)) => {
                self.refresh();
                self.select_row(target);
                true
            }
            Err(error) => {
                // A rejected move keeps its source selected unless another
                // writer has replaced the displayed list.
                let unchanged = config::current()
                    .is_ok_and(|mut current| apply(&mut current, Action::Edit).is_some());
                if unchanged {
                    self.select_row(index);
                } else {
                    self.refresh();
                }
                self.inform("Couldn’t save settings", &error);
                false
            }
        }
    }
}
