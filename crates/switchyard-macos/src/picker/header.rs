// SPDX-License-Identifier: GPL-3.0-or-later

use super::LinkPanel;
use crate::Controller;
use crate::widgets::{field, image, layout_count, place, shortcut, string};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControlSize, NSEventModifierFlags, NSFont, NSLineBreakMode,
    NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString, NSTextAlignment, NSTextField,
    NSTextFieldBezelStyle, NSView, NSWindow,
};
use objc2_foundation::{NSURL, ns_string};

/// The title and editor share a single row. Only the field holds the full
/// address, even when the short destination is showing.
pub(super) struct Header {
    pub(super) address: Retained<NSTextField>,
    pub(super) title: Retained<NSButton>,
    pub(super) done: Retained<NSButton>,
}

impl Header {
    pub(super) fn show_title(&self) {
        let url = self.address.stringValue();
        if url.is_empty() {
            self.title.setTitle(ns_string!("Open Browser"));
            self.title.setToolTip(Some(ns_string!("Add Link (⌘L)")));
        } else {
            let host = NSURL::URLWithString(&url)
                .and_then(|link| link.host())
                .filter(|host| !host.is_empty());
            self.title.setTitle(host.as_deref().unwrap_or(&url));
            self.title.setToolTip(Some(&url));
        }
        self.done.setHidden(true);
        self.address.setHidden(true);
        self.title.setHidden(false);
    }

    pub(super) fn edit(&self) {
        self.title.setHidden(true);
        self.address.setHidden(false);
        self.done.setHidden(false);
        // Selecting the field also installs its native field editor.
        unsafe { self.address.selectText(None) };
    }

    pub(super) fn copy_link(&self, panel: &NSWindow, close: bool) {
        let address = self.address.stringValue();
        if !address.is_empty() {
            let pasteboard = NSPasteboard::generalPasteboard();
            pasteboard.clearContents();
            if pasteboard.setString_forType(&address, unsafe { NSPasteboardTypeString }) && close {
                panel.close();
            }
        }
    }
}

impl LinkPanel {
    // Build the menu on demand so edits and separate picker windows always
    // use the address shown in the window that opened the menu.
    pub(crate) fn actions(&self, controller: &Controller) -> Retained<NSMenu> {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let address = &self.ivars().header.address;
        let empty = address.stringValue().is_empty();
        let add = |title: &str, key: &str, action: Sel, target: &AnyObject| {
            // The panel and application delegate outlive this popup.
            unsafe {
                let item = menu.addItemWithTitle_action_keyEquivalent(
                    &string(title),
                    Some(action),
                    &string(key),
                );
                item.setTarget(Some(target));
            }
        };
        if !empty {
            // During editing ⌘C copies only the selected text.
            let key = if address.isHidden() { "c" } else { "" };
            add("Copy Link", key, sel!(copyAddress:), self);
        }
        let edit = if empty { "Add Link…" } else { "Edit Link…" };
        add(edit, "l", sel!(editLink:), self);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        add("Settings…", ",", sel!(settings:), controller);
        menu
    }
}

impl Controller {
    pub(super) fn link_header(&self, root: &NSView, url: &str) -> Header {
        let width = root.bounds().size.width;
        image(root, self.logo().as_deref(), 17., 12., 24.);
        let title = self.button("", sel!(editLink:), 0);
        title.setBordered(false);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(14.)));
        title.setAlignment(NSTextAlignment::Left);
        title.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        let address = field(self.mtm(), url, "Paste or type a link");
        address.setControlSize(NSControlSize::Large);
        address.setBezelStyle(NSTextFieldBezelStyle::RoundedBezel);
        address.setFont(Some(&NSFont::systemFontOfSize(14.)));
        address.setAccessibilityLabel(Some(ns_string!("Link address")));
        address.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        if let Some(cell) = address.cell() {
            cell.setSendsActionOnEndEditing(false);
        }
        self.bind(&address, sel!(pick:), 0);
        let editor_height = address.intrinsicContentSize().height;
        place(root, &title, 49., 9., width - 131., 30.);
        place(
            root,
            &address,
            49.,
            (24. - editor_height / 2.).round(),
            width - 165.,
            editor_height,
        );
        let done = self.icon_button("checkmark", "Done Editing", sel!(finishEditing:), 0);
        let more = self.icon_button("ellipsis", "More Actions", sel!(pickerActions:), 0);
        let close = self.icon_button("xmark", "Close", sel!(dismiss:), 0);
        shortcut(&close, "\x1b", NSEventModifierFlags::empty());
        for (i, button) in [&done, &more, &close].iter().enumerate() {
            place(
                root,
                button,
                width - 109. + layout_count(i) * 33.,
                9.,
                30.,
                30.,
            );
        }
        let header = Header {
            address,
            title,
            done,
        };
        header.show_title();
        header
    }
}
