[![CI](https://github.com/alyraffauf/switchyard/actions/workflows/ci.yml/badge.svg)](https://github.com/alyraffauf/switchyard/actions/workflows/ci.yml) [![License: GPL v3](https://img.shields.io/badge/License-GPL%20v3-blue.svg)](http://www.gnu.org/licenses/gpl-3.0) [![Ko-fi](https://img.shields.io/badge/Donate-Ko--fi-ff5e5b?logo=ko-fi&logoColor=white)](https://ko-fi.com/alyraffauf) [![Firefox](https://img.shields.io/amo/v/switchyard?logo=firefox-browser&logoColor=white&label=Firefox)](https://addons.mozilla.org/firefox/addon/switchyard/) [![Chrome](https://img.shields.io/chrome-web-store/v/ncehhpikkabfdcceimdhjjjodogflokc?logo=googlechrome&logoColor=white&label=Chrome)](https://chromewebstore.google.com/detail/switchyard/ncehhpikkabfdcceimdhjjjodogflokc)

<div align="center">
  <img width="128" height="128" src="data/icons/hicolor/scalable/apps/io.github.alyraffauf.Switchyard.svg" alt="Switchyard Icon">
  <h1>Switchyard</h1>
  <h3>A rules-based browser launcher for Linux and macOS.</h3>
</div>

<p align="center">
  <img src="data/screenshots/launcher.png" alt="Switchyard Launcher" width="600">
</p>

<p align="center">
  <a href="https://flathub.org/apps/io.github.alyraffauf.Switchyard"><img src="https://flathub.org/api/badge?locale=en&style=flat" alt="Get it on Flathub"></a>
</p>

## Features

- **Browser rules**: Automatically open links in specific browsers based on conditions you define.
- **Link redirections**: Clean up links before they open—remove tracking parameters, swap domains, and more.
- **Quick launcher**: When no rule matches, choose a browser with a click or keyboard shortcut.
- **Native desktop apps** use GTK4 and libadwaita on GNOME and AppKit on macOS. Both use the same Rust routing engine.

## Installation

### Linux (Flatpak)

Switchyard is available on [Flathub](https://flathub.org/apps/io.github.alyraffauf.Switchyard):

```bash
flatpak install flathub io.github.alyraffauf.Switchyard
```

### macOS

<p align="center">
  <img src="data/screenshots/macos-picker.png" alt="Switchyard on macOS offering four browsers for developer.apple.com" width="468">
</p>

Download the Apple Silicon `.dmg` from [GitHub Releases](https://github.com/alyraffauf/switchyard/releases/latest) on macOS 13 or newer, open it, and drag **Switchyard.app** into **Applications**.

Release builds use an ad hoc signature and skip notarization. When downloaded in a browser, macOS blocks the first launch. Open the app once and click **Open Anyway** under **System Settings → Privacy & Security**, or run:

```bash
xattr -dr com.apple.quarantine /Applications/Switchyard.app
```

To build from source on macOS 13 or newer, install the Xcode Command Line Tools and Rust 1.92 or newer. Use the macOS 26 SDK or later for Liquid Glass.

```bash
macos/build.sh  # or just macos
open target/release/Switchyard.app
```

The build produces `Switchyard.app` and `Switchyard-<version>-<arch>.dmg` in `target/release`. It signs the app ad hoc by default. Set `SWITCHYARD_SIGN_IDENTITY` to select a signing identity. The script does not notarize the app.

Move Switchyard to Applications before setting it as your default browser or installing browser integration. Launch the app to open Settings. Choose **General → Set as Default** to let macOS send web links to Switchyard. Settings has a Dock icon and a full menu bar. Close Settings to hide the Dock icon. With **Keep Switchyard running in the background** enabled, Switchyard stays available for incoming links. Open the app again to return to Settings.

- Click a browser or press **⌘1** through **⌘9** to choose one. **Return** opens the first browser and **Escape** dismisses the picker.
- The picker shows the hostname once. Click it or press **⌘L** to edit the full link. You can also paste directly with **⌘V**. **⌘C** copies the full link or the selected text while editing.
- Use **Browsers** to choose a favorite or hide entries from the picker. In **Rules** and **Redirects**, use **⌘N** to add an entry, double-click to edit, and drag entries to change their order.
- To try the picker before changing your default, click the grid in the Settings toolbar, press **⌘O**, or run `target/release/Switchyard.app/Contents/MacOS/switchyard --picker https://example.org`.
- In **Advanced → Browser Extension**, install the extension for your browser and turn on **Share browser list with the extension**. Restart your browser if the list doesn’t appear. Turning the switch off removes Switchyard’s registrations. If you move or update the app, open it once to repair existing registrations.
- Switchyard and the terminal picker share `~/.config/switchyard/config.toml` (or `$XDG_CONFIG_HOME/switchyard/config.toml`). Browser IDs are macOS bundle identifiers such as `com.apple.Safari`. When importing Linux settings, reselect browsers in rules and preferences.

If the extension can’t reach Switchyard, click **Switchyard Settings** in its popup to go straight to Advanced. Firefox and Zen share the Mozilla registration. Chrome, Chromium, Brave, Edge, Helium and Vivaldi each have their own.

For automation, run `bash scripts/install-desktop-integration.sh --install` from a checkout. Use `--uninstall` to remove manual registrations.

### Nix Flake

The default package is the GTK app on Linux and the native macOS app on Apple Silicon. Use `#sw` for the terminal picker on either platform.

```bash
nix run github:alyraffauf/switchyard
nix run github:alyraffauf/switchyard#sw
```

To build and open the app from a local checkout on macOS, run

```bash
nix build
open result/Applications/Switchyard.app
```

With Home Manager, import `switchyard.homeManagerModules.switchyard` and set `programs.switchyard.enable = true;` to install the desktop app. On Linux, enable `xdg.mimeApps` to register Switchyard as your default browser. On macOS, use **General → Set as Default** in Switchyard.

To have Home Manager register the extension host on macOS or Linux, first turn off manual integration in Settings or run the installer with `--uninstall`. Then enable both options and rebuild.

```nix
programs.switchyard = {
  enable = true;
  browserIntegration.enable = true;
};
```

Install the browser extension separately. Home Manager updates the registrations on upgrades and removes them when you disable the option. The Mac switch is read-only while Home Manager controls the files. Flatpak browsers still need the standalone installer for sandbox permissions.

### Building from source on Linux

The desktop app requires Rust 1.92+, Cargo, GLib development tools, GTK 4.12+, libadwaita 1.5+, and [just](https://github.com/casey/just). Build the [terminal picker](https://switchyard.aly.codes/docs/tui) separately with `cargo build --release --locked -p sw`. It does not require GTK.

```bash
just install-deps # For Fedora
just build
sudo just install # To /usr/local
```

Run `just lint` to check formatting and Clippy’s pedantic lints. Run `cargo test --locked` for the desktop app or `just test` for the whole workspace. Set `SWITCHYARD_GTK_TEST=1` in an isolated graphical session to exercise the GTK windows and desktop actions.

#### Building Flatpak

```bash
just flatpak # Build and install
```

## Rust workspace

The `switchyard` binary starts the native messaging host or the desktop frontend for the host OS. Each frontend owns its windows, controls, and interaction with the desktop.

| Crate                                | Responsibility                                                                        |
| ------------------------------------ | ------------------------------------------------------------------------------------- |
| `switchyard-routing`                 | URL parsing, tracking filters, redirections, rule matching and validation             |
| `switchyard-core`                    | Configuration, browser ordering, routing decisions and native messaging               |
| `switchyard-app`                     | Shared picker and editor models, browser choices, list operations and settings labels |
| `switchyard-platform`                | System browser discovery, application launches and desktop integration                |
| `switchyard-gtk`, `switchyard-macos` | Native GTK and AppKit windows, menus and event handlers                               |
| `sw`                                 | Terminal browser picker                                                               |

Run `cargo test --locked -p switchyard-routing -p switchyard-core -p switchyard-app` to exercise the shared logic without a display, GTK, or AppKit.
