---
title: Home Manager
description: Install the GTK app on Linux or the native Mac app on Apple Silicon with Nix.
order: 22
---

The Switchyard flake selects the desktop app for your platform. To try it before adding it to [Home Manager](https://nix-community.github.io/home-manager/), run `nix run github:alyraffauf/switchyard`. For the [terminal picker](/docs/tui/), use `github:alyraffauf/switchyard#sw`.

## Setup

Add `switchyard` to your flake inputs and import its module. This example uses `x86_64-linux`. On Apple Silicon, use `aarch64-darwin`.

```nix
# flake.nix
{
  inputs.switchyard.url = "github:alyraffauf/switchyard";
  # Keep your existing nixpkgs and home-manager inputs.
  outputs = { nixpkgs, home-manager, switchyard, ... }: {
    homeConfigurations.you = home-manager.lib.homeManagerConfiguration {
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      modules = [
        switchyard.homeManagerModules.switchyard
        ./home.nix
      ];
    };
  };
}
```

Enable the app in your existing Home Manager configuration and rebuild.

```nix
# home.nix
{ pkgs, ... }: {
  xdg.mimeApps.enable = pkgs.stdenv.hostPlatform.isLinux;
  programs.switchyard.enable = true;
}
```

On Linux, Home Manager registers Switchyard for HTTP, HTTPS and HTML files through `xdg.mimeApps`. Set `programs.switchyard.setAsDefaultBrowser = false;` to keep your current defaults.

On macOS, look for **Switchyard** in **Home Manager Apps** under your user Applications folder. Choose **General → Set as Default** in Switchyard and confirm the change in macOS.

## Browser extension

Install the [extension](/docs/webextension/) separately. To manage its native messaging host on either platform, turn off manual registration first, then add `programs.switchyard.browserIntegration.enable = true;` and rebuild. Home Manager updates the registrations on upgrades and removes them when you disable the option. Flatpak browsers need the [Linux installer](/docs/webextension/#linux) for sandbox permissions.

## Declarative configuration

Leave `programs.switchyard.settings` empty to edit your preferences in the app. If you supply settings, Home Manager manages `$XDG_CONFIG_HOME/switchyard/config.toml`. Make changes in your Nix configuration and rebuild to apply them.

This example uses Linux desktop file IDs. On macOS, use bundle identifiers such as `com.apple.Safari` or `com.google.Chrome`.

```nix
programs.switchyard.settings = {
  favorite_browser = "firefox.desktop";
  remove_tracking_parameters = true;
  rules = [
    {
      name = "Work";
      browser = "google-chrome.desktop";
      conditions = [ { type = "domain"; pattern = "corp.example.com"; } ];
    }
  ];
};
```

See the [configuration reference](/docs/configuration/) for more settings.
