---
title: Browser Extension
description: Send a tab to Switchyard or open it directly in another browser.
order: 40
---

Install the extension from [Firefox Add-ons](https://addons.mozilla.org/firefox/addon/switchyard/) or the [Chrome Web Store](https://chromewebstore.google.com/detail/switchyard/ncehhpikkabfdcceimdhjjjodogflokc). Open a web page, click the extension icon and choose **Switchyard**. The extension passes the address to the desktop app using a [Switchyard link](/docs/uri-scheme/). Your usual rules apply.

## Keyboard Shortcut

In Firefox, press **Ctrl+Shift+U** (**⌘⇧U** on macOS) to send the current page to Switchyard. Change the shortcut under **about:addons → Extensions → gear menu → Manage Extension Shortcuts**. The shortcut works on HTTP and HTTPS pages. Firefox restricts extensions on protected pages such as the Add-ons Manager.

## Desktop Integration

To choose a browser directly in the popup, let the extension ask Switchyard for your browser list. This step is optional. If you use Home Manager, follow the [Home Manager instructions](#home-manager) below.

### macOS

Open Switchyard from Applications. In **Advanced → Browser Extension**, turn on **Share browser list with the extension**. Restart your browser if the list doesn’t appear. The **Switchyard Settings** link in the popup takes you back to Advanced.

The native messaging host ships inside Switchyard.app. If you move or update the app, open it once to repair existing registrations. Turn sharing off to remove them.

### Linux

Install Switchyard first. The [installer](https://github.com/alyraffauf/switchyard/blob/master/browser-setup/main.py) requires Python 3 and registers the native messaging host for your browsers.

```bash
curl -fsSL https://raw.githubusercontent.com/alyraffauf/switchyard/master/scripts/install-desktop-integration.sh | bash -s -- --install
```

For Flatpak browsers, the installer asks before granting access to the host through `org.freedesktop.Flatpak`. Review the listed browsers before accepting. Restart your browser after installation.

To remove the registrations and wrappers, run the uninstall command. It leaves any Flatpak permissions you granted in place.

```bash
curl -fsSL https://raw.githubusercontent.com/alyraffauf/switchyard/master/scripts/install-desktop-integration.sh | bash -s -- --uninstall
```

### Home Manager

Turn off manual sharing on macOS or run the Linux uninstall command first. Enable `programs.switchyard.browserIntegration.enable` in your [Home Manager configuration](/docs/home-manager/) and rebuild. Home Manager keeps the registrations up to date. On macOS the sharing switch becomes read-only. For Flatpak browsers use the Linux installer to handle sandbox permissions.

## Privacy Policy

The extension reads the active tab’s address to send it to the local Switchyard app when you choose a destination. It caches browser names and identifiers locally so the popup can display them immediately. Switchyard sends neither your URLs nor your browser list to a Switchyard server.
