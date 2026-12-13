// SPDX-License-Identifier: GPL-3.0-or-later

use crate::widgets::{
    cocoa_index, detail, heading, image, label, place, rect, string, symbol, view,
};
use crate::{Controller, settings};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSColor, NSImageScaling, NSImageView, NSLayoutConstraint,
    NSScrollView, NSSplitViewController, NSSplitViewItem, NSSplitViewItemAccessoryViewController,
    NSTableCellView, NSTableColumn, NSTableView, NSTableViewColumnAutoresizingStyle,
    NSTableViewStyle, NSTitlebarSeparatorStyle, NSToolbar, NSToolbarDisplayMode,
    NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem,
    NSToolbarSidebarTrackingSeparatorItemIdentifier, NSToolbarToggleSidebarItemIdentifier, NSView,
    NSViewController, NSWindow, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSSize, NSString, ns_string};
use objc2_foundation::{NSIndexSet, NSUserDefaults};
use settings::WIDTH;

const SIDEBAR: f64 = 202.;
const MIN_SIDEBAR: f64 = 172.;
const HEIGHT: f64 = 502.;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Pane {
    #[default]
    General,
    Browsers,
    Rules,
    Redirects,
    Advanced,
}

impl Pane {
    pub(super) const ALL: [Self; 5] = [
        Self::General,
        Self::Browsers,
        Self::Rules,
        Self::Redirects,
        Self::Advanced,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Browsers => "Browsers",
            Self::Rules => "Rules",
            Self::Redirects => "Redirects",
            Self::Advanced => "Advanced",
        }
    }

    pub(super) fn cell(self, mtm: MainThreadMarker) -> Retained<NSView> {
        let icon = match self {
            Self::General => "gearshape.fill",
            Self::Browsers => "safari.fill",
            Self::Rules => "list.bullet.rectangle.fill",
            Self::Redirects => "arrow.triangle.swap",
            Self::Advanced => "slider.horizontal.3",
        };
        let cell =
            NSTableCellView::initWithFrame(NSTableCellView::alloc(mtm), rect(0., 0., 160., 34.));
        let image = NSImageView::new(mtm);
        image.setImage(symbol(icon, self.label()).as_deref());
        image.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        image.setContentTintColor(Some(&NSColor::controlAccentColor()));
        place(&cell, &image, 7., 7., 20., 20.);
        let title = label(&cell, self.label(), 35., 7., 120., 14.);
        // Source-list cells let AppKit adapt the label and icon to selection.
        unsafe {
            cell.setTextField(Some(&title));
            cell.setImageView(Some(&image));
        }
        Retained::into_super(cell)
    }
}

pub(super) struct Navigation {
    pub sidebar: Retained<NSTableView>,
    detail: Retained<NSView>,
}

impl Navigation {
    pub(super) fn content(&self) -> Retained<NSView> {
        for old in &self.detail.subviews() {
            old.removeFromSuperview();
        }
        let root = view(self.detail.mtm(), WIDTH, HEIGHT);
        root.setTranslatesAutoresizingMaskIntoConstraints(false);
        self.detail.addSubview(&root);
        let safe = self.detail.safeAreaLayoutGuide();
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            root.centerXAnchor()
                .constraintEqualToAnchor(&safe.centerXAnchor()),
            root.topAnchor().constraintEqualToAnchor(&safe.topAnchor()),
            root.widthAnchor().constraintEqualToConstant(WIDTH),
            root.heightAnchor().constraintEqualToConstant(HEIGHT),
        ]));
        root
    }

    pub(super) fn show_actions(window: &NSWindow, pane: Pane) {
        let Some(toolbar) = window.toolbar() else {
            return;
        };
        let add = ns_string!("AddEntry");
        let items = toolbar.items();
        let present = items.iter().position(|i| &*i.itemIdentifier() == add);
        match (matches!(pane, Pane::Rules | Pane::Redirects), present) {
            (true, None) => {
                toolbar.insertItemWithItemIdentifier_atIndex(add, cocoa_index(items.len()));
            }
            (false, Some(index)) => toolbar.removeItemAtIndex(cocoa_index(index)),
            _ => (),
        }
    }
}

pub(super) fn toolbar_ids(allowed: bool) -> Retained<NSArray<NSString>> {
    // AppKit positions the title and traffic lights around the split divider.
    unsafe {
        let mut ids = vec![
            NSToolbarToggleSidebarItemIdentifier,
            NSToolbarSidebarTrackingSeparatorItemIdentifier,
            NSToolbarFlexibleSpaceItemIdentifier,
            ns_string!("OpenPicker"),
        ];
        if allowed {
            ids.push(ns_string!("AddEntry"));
        }
        NSArray::from_slice(&ids)
    }
}

impl Controller {
    pub(super) fn toolbar_action(&self, id: &NSString) -> Option<Retained<NSToolbarItem>> {
        let (name, icon, action) = match id.to_string().as_str() {
            "OpenPicker" => ("Open Picker (⌘O)", "square.grid.2x2", sel!(openPicker:)),
            "AddEntry" => ("New (⌘N)", "plus", sel!(addEntry:)),
            _ => return None,
        };
        let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(self.mtm()), id);
        item.setLabel(&string(name));
        item.setToolTip(Some(&string(name)));
        item.setImage(symbol(icon, name).as_deref());
        item.setBordered(true);
        // The application delegate outlives the toolbar.
        unsafe {
            item.setTarget(Some(self));
            item.setAction(Some(action));
        }
        Some(item)
    }

    pub(super) fn is_sidebar(&self, table: &NSTableView) -> bool {
        self.ivars()
            .navigation
            .get()
            .is_some_and(|nav| std::ptr::eq(Retained::as_ptr(&nav.sidebar), table))
    }

    pub(super) fn navigate_to(&self, row: isize) {
        if let Ok(row) = usize::try_from(row)
            && let Some(&pane) = Pane::ALL.get(row)
            && self.ivars().pane.replace(pane) != pane
        {
            // Pane selection is local to this Mac, separate from shared routing preferences.
            unsafe {
                NSUserDefaults::standardUserDefaults()
                    .setObject_forKey(Some(&string(pane.label())), ns_string!("SettingsPane"));
            };
            self.refresh();
        }
    }

    fn settings_sidebar(&self) -> (Retained<NSTableView>, Retained<NSSplitViewItem>) {
        let mtm = self.mtm();
        let sidebar =
            NSTableView::initWithFrame(NSTableView::alloc(mtm), rect(0., 0., SIDEBAR, HEIGHT));
        sidebar.setHeaderView(None);
        sidebar.setStyle(NSTableViewStyle::SourceList);
        sidebar.setRowHeight(34.);
        sidebar.setAllowsMultipleSelection(false);
        sidebar.setAllowsEmptySelection(false);
        sidebar.setAccessibilityLabel(Some(ns_string!("Settings")));
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("Section"));
        column.setWidth(SIDEBAR - 24.);
        sidebar.addTableColumn(&column);
        sidebar.setColumnAutoresizingStyle(
            NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle,
        );
        let scroll =
            NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0., 0., SIDEBAR, HEIGHT));
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&sidebar));
        let side = NSViewController::new(mtm);
        side.setView(&scroll);
        let side_item = NSSplitViewItem::sidebarWithViewController(&side);
        side_item.setMinimumThickness(MIN_SIDEBAR);
        side_item.setMaximumThickness(280.);
        side_item.setCanCollapse(true);
        if objc2::available!(macos = 26.0) {
            let header = NSSplitViewItemAccessoryViewController::new(mtm);
            let identity = view(mtm, SIDEBAR, 64.);
            identity
                .heightAnchor()
                .constraintEqualToConstant(64.)
                .setActive(true);
            image(&identity, self.logo().as_deref(), 13., 10., 42.);
            heading(&identity, "Switchyard", 63., 13., 105., 14.);
            detail(
                &identity,
                concat!("Version ", env!("CARGO_PKG_VERSION")),
                63.,
                32.,
                105.,
            );
            header.setAutomaticallyAppliesContentInsets(false);
            header.setView(&identity);
            side_item.setTopAlignedAccessoryViewControllers(&NSArray::from_slice(&[&*header]));
        }
        (sidebar, side_item)
    }

    pub(super) fn settings_window(&self) -> Retained<NSWindow> {
        let mtm = self.mtm();
        let last = NSUserDefaults::standardUserDefaults()
            .stringForKey(ns_string!("SettingsPane"))
            .map(|name| name.to_string());
        let index = Pane::ALL
            .iter()
            .position(|p| last.as_deref() == Some(p.label()))
            .unwrap_or_default();
        self.ivars().pane.set(Pane::ALL[index]);
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0., 0., WIDTH + SIDEBAR, HEIGHT),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::FullSizeContentView,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        let split = NSSplitViewController::new(mtm);
        split.splitView().setVertical(true);
        let (sidebar, side_item) = self.settings_sidebar();
        split.addSplitViewItem(&side_item);

        let detail = view(mtm, WIDTH, HEIGHT);
        let main = NSViewController::new(mtm);
        main.setView(&detail);
        let main_item = NSSplitViewItem::splitViewItemWithViewController(&main);
        main_item.setMinimumThickness(WIDTH);
        split.addSplitViewItem(&main_item);
        window.setContentViewController(Some(&split));
        window.setContentMinSize(NSSize::new(WIDTH + MIN_SIDEBAR, 492.));
        window.setContentSize(NSSize::new(WIDTH + SIDEBAR, HEIGHT));
        let toolbar =
            NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), ns_string!("Switchyard"));
        toolbar.setDelegate(Some(ProtocolObject::from_ref(self)));
        toolbar.setAllowsUserCustomization(false);
        if objc2::available!(macos = 15.0) {
            toolbar.setAllowsDisplayModeCustomization(false);
        }
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
        window.setToolbar(Some(&toolbar));
        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        window.center();
        window.setFrameAutosaveName(ns_string!("SwitchyardSettings"));
        self.ivars()
            .navigation
            .set(Navigation {
                sidebar: sidebar.clone(),
                detail,
            })
            .ok()
            .expect("one settings window");
        // Data source and delegate are weak. Keep navigation alive for the duration of the window.
        unsafe {
            sidebar.setDelegate(Some(ProtocolObject::from_ref(self)));
            sidebar.setDataSource(Some(ProtocolObject::from_ref(self)));
        }
        sidebar.reloadData();
        sidebar.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(index), false);
        split.view().layoutSubtreeIfNeeded();
        window
    }
}
