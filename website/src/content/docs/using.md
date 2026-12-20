---
title: Using Switchyard
description: Install the desktop app and choose which browser opens a link.
order: 10
---

Set Switchyard as your default browser to choose where links from other apps open. Try it with a link from a chat or email. Once you know which sites you always open in the same browser, [add rules](/docs/configuration/) to skip the picker for those sites.

## macOS

On Apple Silicon (macOS 13 or later), download the `.dmg` from [GitHub Releases](https://github.com/alyraffauf/switchyard/releases/latest), open it, and drag **Switchyard.app** into **Applications**. You can also install Switchyard with [Home Manager](/docs/home-manager/).

Release and local builds use an ad hoc signature and skip notarization. When downloaded in a browser, macOS blocks the first launch. Open the app once and click **Open Anyway** in **System Settings → Privacy & Security**, or run:

```bash
xattr -dr com.apple.quarantine /Applications/Switchyard.app
```

To build it yourself, use macOS 13 or later, the Xcode Command Line Tools, and Rust 1.92 or later. Use the macOS 26 SDK or newer for Liquid Glass.

```bash
git clone https://github.com/alyraffauf/switchyard.git
cd switchyard
macos/build.sh
open target/release
```

Drag **Switchyard.app** into **Applications** and open it.

1. Press **⌘O** in Settings to try the picker. Paste a link with **⌘V**.
2. Click a browser or press **⌘1** through **⌘9**. **Return** opens the first browser and **Escape** dismisses the picker.
3. To route links from other apps, choose **General → Set as Default** and confirm the change in macOS.

Click the hostname or press **⌘L** to edit the full address. **⌘C** copies the link, or the selected text while editing. The **•••** menu also lets you copy the link or open Settings.

Closing Settings hides the Dock icon. Reopen Switchyard from Applications to change your preferences. In **Browsers**, choose a favorite or hide apps from the picker. In **Rules** and **Redirects**, press **⌘N** to add an entry, double-click to edit, or drag to reorder.

## Linux

Install Switchyard from [Flathub](https://flathub.org/apps/io.github.alyraffauf.Switchyard) or with [Home Manager](/docs/home-manager/).

```bash
flatpak install flathub io.github.alyraffauf.Switchyard
```

Choose Switchyard as your default web browser in your desktop settings or run this command.

```bash
xdg-settings set default-web-browser io.github.alyraffauf.Switchyard.desktop
```

Click a browser in the picker or press **Ctrl+1** through **Ctrl+9**. You can edit the address before opening it, copy selected text with **Ctrl+C**, or dismiss the picker with **Escape**.
