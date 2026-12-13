// SPDX-License-Identifier: GPL-3.0-or-later

use crate::widgets::{
    detail, heading, image, label, layout_count, notice, place, rect, scroll, shortcut, string,
    view,
};
use crate::{Controller, load};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSBezelStyle, NSButton, NSColor, NSControl, NSEvent,
    NSEventModifierFlags, NSFloatingWindowLevel, NSGlassEffectView, NSMenuItem, NSPanel,
    NSResponder, NSTextAlignment, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectView, NSWindow, NSWindowButton, NSWindowCollectionBehavior, NSWindowStyleMask,
    NSWindowTitleVisibility,
};
use objc2_foundation::{NSObject, NSPoint, NSSize, ns_string};
use objc2_quartz_core::kCACornerCurveContinuous;
use std::cell::OnceCell;
use switchyard_app::picker::Picker as Choices;
use switchyard_core::Browser;
use switchyard_core::config::Config;
use switchyard_platform::browsers;

mod header;
use header::Header;

// A borderless window lets the glass define the entire silhouette. The
// default borderless NSPanel cannot take keyboard focus for the URL editor.
define_class!(
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Picker]
    pub(super) struct LinkPanel;

    impl LinkPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(editLink:))]
        fn edit_link(&self, _: Option<&AnyObject>) {
            self.ivars().header.edit();
        }

        #[unsafe(method(finishEditing:))]
        fn finish_editing(&self, _: &NSButton) {
            if self.makeFirstResponder(None) {
                self.ivars().header.show_title();
            }
        }

        #[unsafe(method(copyAddress:))]
        fn copy_address(&self, _: &NSMenuItem) {
            self.copy_link();
        }

        // A focused field editor handles Paste itself. The panel receives it
        // only when the user pastes straight into the compact picker.
        #[unsafe(method(paste:))]
        fn paste_link(&self, sender: Option<&AnyObject>) {
            self.ivars().header.edit();
            if let Some(editor) = self.ivars().header.address.currentEditor() {
                unsafe { editor.paste(sender) };
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let address = &self.ivars().header.address;
            if address.isHidden()
                && !event.modifierFlags().intersects(
                    NSEventModifierFlags::Command | NSEventModifierFlags::Control | NSEventModifierFlags::Option
                )
                && event.charactersIgnoringModifiers().is_some_and(|key| matches!(key.to_string().as_str(), "\r" | "\u{3}"))
            {
                // Return has the same action before and during editing.
                self.launch(0);
            } else {
                unsafe { msg_send![super(self), keyDown: event] }
            }
        }

        // AppKit normally validates File → Close against the title bar button.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            if matches!(item.action(), Some(a) if a == sel!(performClose:) || a == sel!(editLink:) || a == sel!(paste:)) {
                self.attachedSheet().is_none()
            } else {
                // Preserve NSPanel's validation for every other command.
                unsafe { msg_send![super(self), validateMenuItem: item] }
            }
        }

        #[unsafe(method(performClose:))]
        fn perform_close(&self, _: Option<&AnyObject>) {
            if self.attachedSheet().is_none() {
                self.close();
            }
        }
    }
);

// NSButton flips its coordinates. Lay out the contents in an ordinary view
// and let the button receive clicks anywhere on the icon, name or shortcut.
define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct TileContent;

    impl TileContent {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _: NSPoint) -> Option<Retained<NSView>> {
            None
        }
    }
);

fn glass_content(root: &NSView) -> Retained<NSView> {
    const RADIUS: f64 = 26.;
    let frame = root.frame();
    let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(root.mtm()), frame);
    glass.setCornerRadius(RADIUS);
    glass.setContentView(Some(root));

    // Active glass draws beyond its corners. Clip it before the window server
    // uses the panel's alpha to draw a second outline below the picker.
    let clip = view(root.mtm(), frame.size.width, frame.size.height);
    clip.setWantsLayer(true);
    if let Some(layer) = clip.layer() {
        layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
        layer.setCornerRadius(RADIUS);
        layer.setMasksToBounds(true);
    }
    clip.addSubview(&glass);
    clip
}

fn panel(root: &NSView, picker: Picker) -> Retained<LinkPanel> {
    let mtm = root.mtm();
    let frame = root.frame();
    let style = if objc2::available!(macos = 26.0) {
        NSWindowStyleMask::Borderless
    } else {
        NSWindowStyleMask::Titled
            | NSWindowStyleMask::FullSizeContentView
            | NSWindowStyleMask::Closable
    };
    let this = LinkPanel::alloc(mtm).set_ivars(picker);
    // Initialize the panel with NSPanel's designated initializer.
    let panel: Retained<LinkPanel> = unsafe {
        msg_send![super(this), initWithContentRect: frame, styleMask: style,
            backing: NSBackingStoreType::Buffered, defer: false]
    };
    if objc2::available!(macos = 26.0) {
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setContentView(Some(&glass_content(root)));
    } else {
        panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        panel.setTitlebarAppearsTransparent(true);
        for kind in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(button) = panel.standardWindowButton(kind) {
                button.setHidden(true);
            }
        }
        let material = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
        material.setMaterial(NSVisualEffectMaterial::Popover);
        material.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        material.addSubview(root);
        panel.setContentView(Some(&material));
    }
    // Target this specific window, even when another link arrives during editing.
    unsafe {
        panel.setReleasedWhenClosed(false);
        panel.ivars().header.title.setTarget(Some(&panel));
        panel.ivars().header.done.setTarget(Some(&panel));
    }
    panel.setFloatingPanel(true);
    panel.setLevel(NSFloatingWindowLevel);
    panel.setHidesOnDeactivate(false);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::MoveToActiveSpace
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel.setTitle(ns_string!("Open Link"));
    panel.setMovableByWindowBackground(true);
    panel
}

pub(super) struct Picker {
    header: Header,
    choices: Choices,
}

impl LinkPanel {
    pub(super) fn for_control(control: &NSControl) -> Option<Retained<Self>> {
        control.window()?.downcast().ok()
    }

    pub(super) fn launch(&self, index: usize) {
        let picker = self.ivars();
        let Some(browser) = picker.choices.browsers.get(index) else {
            return;
        };
        let url = picker.header.address.stringValue().to_string();
        if browsers::launch(browser, &url) {
            self.close();
        } else {
            notice(
                self,
                "Couldn’t open the link",
                &format!(
                    "Check the address or choose a browser other than {}.",
                    browser.name
                ),
            );
        }
    }

    fn copy_link(&self) {
        let picker = self.ivars();
        picker
            .header
            .copy_link(self, picker.choices.close_after_copy);
    }
}

impl Controller {
    pub(super) fn show_picker(&self, url: &str, config: &Config, error: Option<&str>) {
        self.style(config);
        let panel = self.picker(url, Choices::new(&browsers::installed(), config));
        self.ivars().pickers.borrow_mut().push(panel.clone());
        self.present(&panel);
        if let Some(error) = error {
            panel.ivars().header.edit();
            notice(&panel, "Couldn’t open the link", error);
        }
    }

    pub(super) fn restore_pickers(&self) {
        // Populated panels retain their original shortcut assignments. An empty
        // panel sends the user to Settings specifically to add browser choices.
        let available = OnceCell::new();
        let mut pending = self.ivars().pickers.take();
        for panel in &mut pending {
            if !panel.ivars().choices.browsers.is_empty() {
                continue;
            }
            let (installed, config) = available.get_or_init(|| (browsers::installed(), load()));
            let choices = Choices::new(installed, config);
            if !choices.browsers.is_empty() {
                let address = &panel.ivars().header.address;
                let updated = self.picker(&address.stringValue().to_string(), choices);
                if !address.isHidden() {
                    updated.ivars().header.edit();
                }
                panel.setDelegate(None);
                panel.close();
                *panel = updated;
            }
        }
        self.ivars().pickers.replace(pending);
        for panel in self.ivars().pickers.borrow().iter() {
            panel.makeKeyAndOrderFront(None);
        }
    }

    fn picker(&self, url: &str, choices: Choices) -> Retained<LinkPanel> {
        let mtm = self.mtm();
        let browsers = &choices.browsers;
        let columns = browsers.len().clamp(1, 6);
        let cell = if choices.show_names { 110. } else { 84. };
        let row = if choices.show_names { 88. } else { 68. };
        let rows = browsers.len().max(1).div_ceil(columns);
        let width = (layout_count(columns) * cell + 28.).max(320.);
        let viewport = layout_count(rows.min(3)) * row;
        let grid_top = 46.;
        let root = view(mtm, width, grid_top + viewport + 11.);
        let header = self.link_header(&root, url);
        let grid = view(mtm, width, layout_count(rows) * row);
        let tile = NSSize::new(cell - 4., row);
        for (line, items) in browsers.chunks(columns).enumerate() {
            let left = (width - layout_count(items.len()) * cell) / 2.;
            for (column, browser) in items.iter().enumerate() {
                let index = line * columns + column;
                let button = self.browser_tile(browser, index, tile, choices.show_names);
                let x = left + layout_count(column) * cell + 2.;
                place(
                    &grid,
                    &button,
                    x,
                    layout_count(line) * row,
                    tile.width,
                    tile.height,
                );
            }
        }
        if browsers.is_empty() {
            let top = (row - 43.) / 2.;
            let empty_heading = heading(&grid, "No Browsers in the Picker", 0., top, width, 15.);
            empty_heading.setAlignment(NSTextAlignment::Center);
            let message = detail(
                &grid,
                "Choose browsers in Switchyard Settings.",
                0.,
                top + 25.,
                width,
            );
            message.setAlignment(NSTextAlignment::Center);
        }
        scroll(&root, &grid, 0., grid_top, width, viewport);
        let panel = panel(&root, Picker { header, choices });
        panel.setDelegate(Some(ProtocolObject::from_ref(self)));
        panel.center();
        panel
    }

    fn browser_tile(
        &self,
        browser: &Browser,
        i: usize,
        size: NSSize,
        show_name: bool,
    ) -> Retained<NSButton> {
        let button = self.button("", sel!(pick:), i);
        button.setBezelStyle(NSBezelStyle::FlexiblePush);
        button.setShowsBorderOnlyWhileMouseInside(true);
        let tooltip = if i < 9 {
            shortcut(&button, &(i + 1).to_string(), NSEventModifierFlags::Command);
            format!("{} (⌘{})", browser.name, i + 1)
        } else {
            browser.name.clone()
        };
        button.setToolTip(Some(&string(&tooltip)));
        button.setAccessibilityLabel(Some(&string(&format!("Open in {}", browser.name))));
        let frame = rect(0., 0., size.width, size.height);
        // TileContent inherits NSView's designated initializer.
        let content: Retained<TileContent> =
            unsafe { msg_send![TileContent::alloc(self.mtm()), initWithFrame: frame] };
        button.addSubview(&content);
        let icon = browsers::icon(browser);
        image(&content, Some(&icon), (size.width - 64.) / 2., 1., 64.);
        if show_name {
            let name = label(&content, &browser.name, 1., 65., size.width - 2., 12.);
            name.setAlignment(NSTextAlignment::Center);
        }
        button
    }

    pub(super) fn copy_selection(&self) {
        let active = self
            .app()
            .keyWindow()
            .and_then(|window| window.downcast::<LinkPanel>().ok());
        if let Some(panel) = &active
            && panel.ivars().header.address.isHidden()
        {
            panel.copy_link();
            return;
        }
        // Keep standard selected-text behavior inside the URL editor and Settings.
        let close = active.filter(|panel| {
            let picker = panel.ivars();
            picker.choices.close_after_copy
                && picker
                    .header
                    .address
                    .currentEditor()
                    .is_some_and(|e| e.selectedRange().length > 0)
        });
        if unsafe { self.app().sendAction_to_from(sel!(copy:), None, Some(self)) }
            && let Some(window) = close
        {
            window.close();
        }
    }
}
