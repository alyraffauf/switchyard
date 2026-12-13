// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg(target_os = "macos")]

mod editors;
mod lists;
mod navigation;
mod picker;
mod settings;
mod widgets;

use crate::navigation::Pane;
use crate::widgets::{cocoa_index, string};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSButton, NSControl, NSControlTextEditingDelegate, NSDragOperation,
    NSDraggingInfo, NSEventModifierFlags, NSImage, NSMenu, NSMenuItem, NSMenuItemValidation,
    NSPasteboardWriting, NSPopUpButton, NSSwitch, NSTableColumn, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTableViewDropOperation, NSTextField,
    NSTextFieldDelegate, NSToolbar, NSToolbarDelegate, NSToolbarItem, NSView, NSWindow,
    NSWindowDelegate,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSString, NSURL,
};
use std::cell::{Cell, OnceCell, RefCell};
use switchyard_app::metadata;
use switchyard_core::config::Config;
use switchyard_core::{Browser, config};
use switchyard_platform::{browsers, integration};

#[derive(Default)]
struct State {
    logo: OnceCell<Option<Retained<NSImage>>>,
    settings: OnceCell<Retained<NSWindow>>,
    navigation: OnceCell<navigation::Navigation>,
    pane: Cell<Pane>,
    list: RefCell<Option<lists::List>>,
    editor: RefCell<Option<editors::Editor>>,
    choices: RefCell<Vec<Browser>>,
    pickers: RefCell<Vec<Retained<picker::LinkPanel>>>,
    requesting_default: Cell<bool>,
    handled: Cell<bool>,
    ready: Cell<bool>,
}

// The main thread owns all windows. A separate panel per request keeps a second
// incoming link from replacing the address the user is already editing.
define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSApplicationDelegate for Controller {
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls {
                if let Some(raw) = url.absoluteString() {
                    self.handle(&raw.to_string());
                }
            }
            self.quit_if_idle();
        }

        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_launch(&self, _: &NSNotification) {
            if !self.ivars().handled.get() {
                self.open_arguments();
            }
            self.ivars().ready.set(true);
            self.quit_if_idle();
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _: &NSApplication, _: bool) -> bool {
            self.show_settings();
            false
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn exit_on_close(&self, _: &NSApplication) -> bool {
            !load().stay_alive
        }
    }

    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, event: &NSNotification) {
            if let Some(window) = event.object() {
                let closing = Retained::as_ptr(&window);
                if self.ivars().settings.get().is_some_and(|settings| Retained::as_ptr(settings).cast() == closing) {
                    // A background router and its short-lived pickers have no Dock presence.
                    self.app().setActivationPolicy(NSApplicationActivationPolicy::Accessory);
                    self.restore_pickers();
                } else {
                    self.ivars().pickers.borrow_mut().retain(|p| Retained::as_ptr(p).cast() != closing);
                }
            }
        }
    }

    unsafe impl NSToolbarDelegate for Controller {
        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default_items(&self, _: &NSToolbar) -> Retained<NSArray<NSString>> {
            navigation::toolbar_ids(false)
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed_items(&self, _: &NSToolbar) -> Retained<NSArray<NSString>> {
            navigation::toolbar_ids(true)
        }

        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn toolbar_item(&self, _: &NSToolbar, id: &NSString, _: bool) -> Option<Retained<NSToolbarItem>> {
            self.toolbar_action(id)
        }
    }

    unsafe impl NSMenuItemValidation for Controller {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            if item.action() == Some(sel!(addEntry:)) {
                item.setTitle(&string(match self.ivars().pane.get() {
                    Pane::Rules => "New Rule…",
                    Pane::Redirects => "New Redirect…",
                    _ => "New…",
                }));
                self.ivars().list.borrow().is_some()
                    && self.ivars().settings.get().is_some_and(|window| {
                        window.isVisible() && window.attachedSheet().is_none()
                            && self.app().keyWindow().is_none_or(|key| key == *window)
                    })
            } else {
                true
            }
        }
    }

    unsafe impl NSTextFieldDelegate for Controller {}

    unsafe impl NSControlTextEditingDelegate for Controller {
        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, event: &NSNotification) {
            if let Some(field) = event.object().and_then(|o| o.downcast::<NSTextField>().ok()) {
                self.clear_editor_error(&field);
            }
        }
    }

    unsafe impl NSTableViewDataSource for Controller {
        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn drag_row(&self, _: &NSTableView, row: isize) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
            lists::drag_item(row)
        }

        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn validate_drop(&self, table: &NSTableView, info: &ProtocolObject<dyn NSDraggingInfo>, row: isize, _: NSTableViewDropOperation) -> NSDragOperation {
            if lists::drop_position(table, info, row).is_some() {
                table.setDropRow_dropOperation(row, NSTableViewDropOperation::Above);
                NSDragOperation::Move
            } else { NSDragOperation::None }
        }

        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn accept_drop(&self, table: &NSTableView, info: &ProtocolObject<dyn NSDraggingInfo>, row: isize, _: NSTableViewDropOperation) -> bool {
            lists::drop_position(table, info, row).is_some_and(|(from, to)| self.move_entry(from, to))
        }

        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, table: &NSTableView) -> isize {
            if self.is_sidebar(table) { return cocoa_index(Pane::ALL.len()); }
            self.active_list(table).map_or(0, |list| cocoa_index(list.rows.len()))
        }
    }

    unsafe impl NSTableViewDelegate for Controller {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn cell(&self, table: &NSTableView, _: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            usize::try_from(row).ok().and_then(|index| {
                if self.is_sidebar(table) {
                    Pane::ALL.get(index).map(|pane| pane.cell(self.mtm()))
                } else {
                    self.active_list(table)?.rows.get(index).map(|row| row.view(self.mtm()))
                }
            })
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, event: &NSNotification) {
            if let Some(table) = event.object().and_then(|o| o.downcast::<NSTableView>().ok()) && self.is_sidebar(&table) {
                self.navigate_to(table.selectedRow());
            } else if let Some(list) = self.ivars().list.borrow().as_ref() {
                list.update_controls();
            }
        }
    }

    impl Controller {
        #[unsafe(method(settings:))]
        fn settings(&self, _: &AnyObject) { self.show_settings(); }

        #[unsafe(method(pick:))]
        fn pick(&self, sender: &NSControl) {
            if let Some(panel) = picker::LinkPanel::for_control(sender)
                && let Ok(index) = usize::try_from(sender.tag())
            {
                panel.launch(index);
            }
        }

        #[unsafe(method(dismiss:))]
        fn dismiss(&self, sender: &NSControl) {
            if let Some(window) = sender.window() { window.close(); }
        }

        #[unsafe(method(copyLink:))]
        fn copy_link(&self, _: &AnyObject) { self.copy_selection(); }

        #[unsafe(method(openPicker:))]
        fn open_picker(&self, _: &AnyObject) { self.show_picker("", &load(), None); }

        #[unsafe(method(addEntry:))]
        fn add_entry(&self, _: &AnyObject) { self.edit_list(lists::ADD); }

        #[unsafe(method(toggle:))]
        fn toggle(&self, sender: &NSSwitch) { self.change_option(sender); }

        #[unsafe(method(favorite:))]
        fn favorite(&self, sender: &NSPopUpButton) { self.change_favorite(sender); }

        #[unsafe(method(setDefaultBrowser:))]
        fn set_default_browser(&self, _: &NSButton) { self.request_default(); }

        #[unsafe(method(openConfiguration:))]
        fn open_configuration(&self, _: &NSButton) { self.open_config(); }

        #[unsafe(method(exportConfiguration:))]
        fn export_configuration(&self, _: &NSButton) { self.export_config(); }

        #[unsafe(method(importConfiguration:))]
        fn import_configuration(&self, _: &NSButton) { self.import_config(); }

        #[unsafe(method(firefoxExtension:))]
        fn firefox_extension(&self, _: &NSButton) { self.open_website(metadata::FIREFOX_EXTENSION_URL); }

        #[unsafe(method(chromeExtension:))]
        fn chrome_extension(&self, _: &NSButton) { self.open_website(metadata::CHROME_EXTENSION_URL); }

        #[unsafe(method(donate:))]
        fn donate(&self, _: &NSButton) { self.open_website(metadata::DONATE_URL); }

        #[unsafe(method(listAction:))]
        fn list_action(&self, sender: &NSButton) {
            if let Ok(action) = usize::try_from(sender.tag()) {
                self.edit_list(action);
            }
        }

        #[unsafe(method(editSelection:))]
        fn edit_selection(&self, sender: &NSTableView) {
            if sender.clickedRow() >= 0 { self.edit_list(lists::EDIT); }
        }

        #[unsafe(method(matchTypeChanged:))]
        fn change_match_type(&self, sender: &NSPopUpButton) { self.clear_editor_error(sender); }

        #[unsafe(method(editorAction:))]
        fn editor_action(&self, sender: &NSButton) {
            self.handle_editor(sender.tag());
        }

        #[unsafe(method(pickerActions:))]
        fn picker_actions(&self, sender: &NSButton) {
            if let Some(panel) = picker::LinkPanel::for_control(sender) {
                let menu = panel.actions(self);
                let size = sender.bounds().size;
                let origin = NSPoint::new(size.width - menu.size().width, size.height + 3.);
                menu.popUpMenuPositioningItem_atLocation_inView(None, origin, Some(sender));
            }
        }

        #[unsafe(method(help:))]
        fn help(&self, _: &AnyObject) { self.open_website(metadata::DOCS_URL); }
    }
);

fn load() -> Config {
    config::current_or_default()
}

impl Controller {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State::default());
        // NSObject's designated initializer takes no arguments.
        unsafe { msg_send![super(this), init] }
    }

    fn app(&self) -> Retained<NSApplication> {
        NSApplication::sharedApplication(self.mtm())
    }

    fn quit_if_idle(&self) {
        if self.ivars().ready.get()
            && self.ivars().pickers.borrow().is_empty()
            && !self.ivars().settings.get().is_some_and(|w| w.isVisible())
            && !load().stay_alive
        {
            self.app().terminate(None);
        }
    }

    fn open_arguments(&self) {
        let mut args = std::env::args_os()
            .skip(1)
            .filter(|arg| !arg.as_encoded_bytes().starts_with(b"-psn_"));
        let Some(first) = args.next() else {
            self.show_settings();
            return;
        };
        let picker = first == "--picker";
        let input = if picker {
            args.next().unwrap_or_default()
        } else {
            first
        };
        match input.to_str() {
            Some(url) if picker => self.show_picker(url, &load(), None),
            Some(url) if !url.starts_with('-') => self.handle(url),
            Some(_) => self.show_settings(),
            None => self.show_picker("", &load(), Some("The link is not valid UTF-8.")),
        }
    }

    fn handle(&self, raw: &str) {
        self.ivars().handled.set(true);
        if raw.eq_ignore_ascii_case("switchyard://settings/advanced") {
            self.show_extension_settings();
            return;
        }
        let config = load();
        match switchyard_platform::open(raw, &config, browsers::launch) {
            Ok(Some(url)) => self.show_picker(&url, &config, None),
            Ok(None) => (),
            Err(err) => self.show_picker(raw, &config, Some(&err.to_string())),
        }
    }

    fn style(&self, config: &Config) {
        let appearance = if config.force_dark_mode {
            NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua })
        } else {
            None
        };
        self.app().setAppearance(appearance.as_deref());
    }

    fn present(&self, window: &NSWindow) {
        window.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        self.app().activateIgnoringOtherApps(true);
    }

    fn install_menu(&self) {
        let mtm = self.mtm();
        let bar = NSMenu::new(mtm);
        let submenu = |name: &str| {
            let root = NSMenuItem::new(mtm);
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &string(name));
            bar.addItem(&root);
            root.setSubmenu(Some(&menu));
            menu
        };
        let add = |menu: &NSMenu, title: &str, key: &str, action: Sel, direct: bool| {
            // Standard AppKit selectors use the responder chain. Custom actions
            // target the long-lived application delegate explicitly.
            unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &string(title),
                    Some(action),
                    &string(key),
                );
                if direct {
                    item.setTarget(Some(self));
                }
                menu.addItem(&item);
                item
            }
        };
        let main = submenu("Switchyard");
        add(
            &main,
            "About Switchyard",
            "",
            sel!(orderFrontStandardAboutPanel:),
            false,
        );
        main.addItem(&NSMenuItem::separatorItem(mtm));
        add(&main, "Settings…", ",", sel!(settings:), true);
        main.addItem(&NSMenuItem::separatorItem(mtm));
        add(&main, "Hide Switchyard", "h", sel!(hide:), false);
        add(
            &main,
            "Hide Others",
            "h",
            sel!(hideOtherApplications:),
            false,
        )
        .setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Option);
        add(&main, "Show All", "", sel!(unhideAllApplications:), false);
        main.addItem(&NSMenuItem::separatorItem(mtm));
        add(&main, "Quit Switchyard", "q", sel!(terminate:), false);
        let file = submenu("File");
        add(&file, "New…", "n", sel!(addEntry:), true);
        add(&file, "Open Picker", "o", sel!(openPicker:), true);
        file.addItem(&NSMenuItem::separatorItem(mtm));
        add(&file, "Close", "w", sel!(performClose:), false);
        let edit = submenu("Edit");
        add(&edit, "Undo", "z", sel!(undo:), false);
        add(&edit, "Redo", "Z", sel!(redo:), false);
        edit.addItem(&NSMenuItem::separatorItem(mtm));
        add(&edit, "Cut", "x", sel!(cut:), false);
        add(&edit, "Copy", "c", sel!(copyLink:), true);
        add(&edit, "Paste", "v", sel!(paste:), false);
        add(&edit, "Select All", "a", sel!(selectAll:), false);
        edit.addItem(&NSMenuItem::separatorItem(mtm));
        add(&edit, "Edit Link", "l", sel!(editLink:), false);
        let view = submenu("View");
        add(&view, "Toggle Sidebar", "s", sel!(toggleSidebar:), false)
            .setKeyEquivalentModifierMask(
                NSEventModifierFlags::Command | NSEventModifierFlags::Control,
            );
        let window = submenu("Window");
        add(&window, "Minimize", "m", sel!(performMiniaturize:), false);
        add(&window, "Zoom", "", sel!(performZoom:), false);
        window.addItem(&NSMenuItem::separatorItem(mtm));
        add(
            &window,
            "Bring All to Front",
            "",
            sel!(arrangeInFront:),
            false,
        );
        self.app().setWindowsMenu(Some(&window));
        let help = submenu("Help");
        add(&help, "Switchyard Help", "?", sel!(help:), true);
        self.app().setHelpMenu(Some(&help));
        self.app().setMainMenu(Some(&bar));
    }
}

/// # Panics
/// `AppKit` must be started on the main thread.
pub fn run() {
    autoreleasepool(|_| {
        let mtm = MainThreadMarker::new().expect("AppKit requires the main thread");
        if let Err(error) = integration::repair() {
            eprintln!("Could not repair browser registration: {error}");
        }
        let controller = Controller::new(mtm);
        let app = controller.app();
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
        controller.install_menu();
        app.run();
    });
}
