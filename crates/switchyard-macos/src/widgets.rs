// SPDX-License-Identifier: GPL-3.0-or-later

//! Small `AppKit` construction helpers. Layout coordinates start at the top left.

use crate::Controller;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAlert, NSAlertFirstButtonReturn, NSBezelStyle, NSBox, NSBoxType, NSButton,
    NSCellImagePosition, NSColor, NSControl, NSEventModifierFlags, NSFont, NSImage,
    NSImageCacheMode, NSImageScaling, NSImageView, NSLineBreakMode, NSMenu, NSMenuItem,
    NSPopUpButton, NSScrollView, NSTextField, NSTitlePosition, NSView, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};
use switchyard_core::Browser;
use switchyard_platform::browsers;

// AppKit uses signed NSInteger for table rows, tags and menu indexes.
pub(super) fn cocoa_index(index: usize) -> isize {
    isize::try_from(index).unwrap_or(isize::MAX)
}

// A view cannot display more than u32::MAX rows or columns.
pub(super) fn layout_count(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

pub(super) fn string(value: &str) -> Retained<NSString> {
    NSString::from_str(value)
}

pub(super) fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

pub(super) fn view(mtm: MainThreadMarker, width: f64, height: f64) -> Retained<NSView> {
    NSView::initWithFrame(NSView::alloc(mtm), rect(0., 0., width, height))
}

pub(super) fn place(parent: &NSView, child: &NSView, x: f64, y: f64, w: f64, h: f64) {
    child.setFrame(rect(x, parent.bounds().size.height - y - h, w, h));
    parent.addSubview(child);
}

pub(super) fn label(
    parent: &NSView,
    text: &str,
    x: f64,
    y: f64,
    width: f64,
    size: f64,
) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&string(text), parent.mtm());
    label.setFont(Some(&NSFont::systemFontOfSize(size)));
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setUsesSingleLineMode(true);
    place(parent, &label, x, y, width, size + 6.);
    label
}

pub(super) fn heading(
    parent: &NSView,
    title: &str,
    x: f64,
    y: f64,
    w: f64,
    size: f64,
) -> Retained<NSTextField> {
    let title = label(parent, title, x, y, w, size);
    title.setFont(Some(&NSFont::boldSystemFontOfSize(size)));
    title
}

pub(super) fn detail(parent: &NSView, text: &str, x: f64, y: f64, w: f64) -> Retained<NSTextField> {
    let text_field = label(parent, text, x, y, w, 12.);
    text_field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    text_field.setToolTip(Some(&string(text)));
    text_field
}

pub(super) fn field(mtm: MainThreadMarker, text: &str, placeholder: &str) -> Retained<NSTextField> {
    let input = NSTextField::textFieldWithString(&string(text), mtm);
    input.setPlaceholderString(Some(&string(placeholder)));
    input.setUsesSingleLineMode(true);
    input
}

pub(super) fn symbol(name: &str, description: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &string(name),
        Some(&string(description)),
    )
}

pub(super) fn group(parent: &NSView, x: f64, y: f64, w: f64, h: f64) {
    let box_view = NSBox::new(parent.mtm());
    box_view.setTitlePosition(NSTitlePosition::NoTitle);
    place(parent, &box_view, x, y, w, h);
}

pub(super) fn scroll(parent: &NSView, content: &NSView, x: f64, y: f64, w: f64, h: f64) {
    let scroll = NSScrollView::new(parent.mtm());
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    place(parent, &scroll, x, y, w, h);
    scroll.setDocumentView(Some(content));
    content.scrollPoint(NSPoint::new(0., (content.bounds().size.height - h).max(0.)));
}

pub(super) fn choice(
    mtm: MainThreadMarker,
    names: &[&str],
    selected: usize,
) -> Retained<NSPopUpButton> {
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    // NSMenu allows identical names. NSPopUpButton::addItemWithTitle would
    // remove the earlier item and break the index-to-bundle-ID mapping.
    let menu = NSMenu::new(mtm);
    for name in names {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &string(name),
                None,
                ns_string!(""),
            )
        };
        menu.addItem(&item);
    }
    popup.setMenu(Some(&menu));
    popup.selectItemAtIndex(cocoa_index(selected));
    popup
}

pub(super) fn shortcut(button: &NSButton, key: &str, modifiers: NSEventModifierFlags) {
    button.setKeyEquivalent(&string(key));
    button.setKeyEquivalentModifierMask(modifiers);
}

pub(super) fn notice(window: &NSWindow, title: &str, message: &str) {
    let alert = NSAlert::new(window.mtm());
    alert.setMessageText(&string(title));
    alert.setInformativeText(&string(message));
    alert.beginSheetModalForWindow_completionHandler(window, None);
}

impl Controller {
    pub(super) fn logo(&self) -> Option<Retained<NSImage>> {
        use objc2::AnyThread;
        use objc2_foundation::NSData;

        // The system app icon can include a Dock background and extra insets.
        // Share the vector artwork and draw it at each view's backing scale.
        self.ivars()
            .logo
            .get_or_init(|| {
                let data = NSData::with_bytes(include_bytes!(
                    "../../../data/icons/hicolor/scalable/apps/io.github.alyraffauf.Switchyard.svg"
                ));
                let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
                    return self.app().applicationIconImage();
                };
                image.setCacheMode(NSImageCacheMode::Never);
                image.setAccessibilityDescription(Some(ns_string!("Switchyard")));
                Some(image)
            })
            .clone()
    }

    pub(super) fn inform(&self, title: &str, message: &str) {
        if let Some(window) = self.ivars().settings.get() {
            notice(window, title, message);
        }
    }

    pub(super) fn ask(
        &self,
        title: &str,
        message: &str,
        buttons: &[&str],
        callback: impl Fn(&Self, isize) + 'static,
    ) {
        use objc2::Message;
        let Some(window) = self.ivars().settings.get() else {
            return;
        };
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&string(title));
        alert.setInformativeText(&string(message));
        for name in buttons {
            let button = alert.addButtonWithTitle(&string(name));
            if *name == "Replace" {
                button.setHasDestructiveAction(true);
            }
        }
        let controller = self.retain();
        let completion = block2::RcBlock::new(move |response: isize| {
            callback(&controller, response - NSAlertFirstButtonReturn);
        });
        alert.beginSheetModalForWindow_completionHandler(window, Some(&completion));
    }

    // The controller is retained for the lifetime of the event loop. All
    // supplied selectors are single-argument methods on this class.
    pub(super) fn bind(&self, control: &NSControl, action: Sel, tag: usize) {
        control.setTag(cocoa_index(tag));
        unsafe {
            control.setTarget(Some(self));
            control.setAction(Some(action));
        }
    }

    pub(super) fn button(&self, title: &str, action: Sel, tag: usize) -> Retained<NSButton> {
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &string(title),
                Some(self),
                Some(action),
                self.mtm(),
            )
        };
        button.setTag(cocoa_index(tag));
        button
    }

    pub(super) fn icon_button(
        &self,
        name: &str,
        title: &str,
        action: Sel,
        tag: usize,
    ) -> Retained<NSButton> {
        let button = self.button(title, action, tag);
        button.setToolTip(Some(&string(title)));
        button.setAccessibilityLabel(Some(&string(title)));
        if let Some(image) = symbol(name, title) {
            button.setImage(Some(&image));
            button.setImagePosition(NSCellImagePosition::ImageOnly);
        }
        button.setBezelStyle(NSBezelStyle::FlexiblePush);
        button.setShowsBorderOnlyWhileMouseInside(true);
        button
    }
}

pub(super) fn divider(parent: &NSView, x: f64, y: f64, width: f64) {
    let line = NSBox::new(parent.mtm());
    line.setBoxType(NSBoxType::Separator);
    place(parent, &line, x, y, width, 1.);
}

pub(super) fn image(parent: &NSView, icon: Option<&NSImage>, x: f64, y: f64, size: f64) {
    let view = NSImageView::new(parent.mtm());
    view.setImage(icon);
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    place(parent, &view, x, y, size, size);
}

pub(super) fn tinted_symbol(
    parent: &NSView,
    name: &str,
    title: &str,
    x: f64,
    y: f64,
    size: f64,
    tint: &NSColor,
) {
    let view = NSImageView::new(parent.mtm());
    view.setImage(symbol(name, title).as_deref());
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    view.setContentTintColor(Some(tint));
    place(parent, &view, x, y, size, size);
}

pub(super) fn browser_menu(
    mtm: MainThreadMarker,
    browsers: &[Browser],
    choices: &switchyard_app::choices::BrowserChoices,
) -> Retained<NSPopUpButton> {
    let popup = choice(mtm, &choices.labels(), choices.selected);
    for (i, browser) in browsers.iter().enumerate() {
        if let Some(item) = popup.itemAtIndex(cocoa_index(i + 1)) {
            let icon = browsers::icon(browser);
            icon.setSize(NSSize::new(16., 16.));
            item.setImage(Some(&icon));
        }
    }
    popup
}
