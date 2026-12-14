---
title: Terminal User Interface
description: Guide to the experimental terminal user interface for Switchyard.
---

Switchyard has an experimental terminal user interface (TUI) available on both Linux and macOS.

![The sw terminal picker with Firefox selected in GNOME Console](../../assets/screenshots/swtui.png)

The terminal picker shares the desktop apps’ browser discovery, configuration, and link routing. You can use it to launch links, including `switchyard://` URLs, from your terminal or from a scripting language of your choice.

## Usage

Clone the [repo](https://github.com/alyraffauf/switchyard), then run the picker from the repository root with Rust 1.92 or later.

```bash
cargo run --locked -p sw
```

You can also use Nix.

```bash
nix run github:alyraffauf/switchyard#sw -- https://wikipedia.org
```

To install `sw` and open a URL, run the following commands.

```bash
cargo install --locked --path crates/sw
sw https://switchyard.aly.codes
```

## Keyboard controls

Use **↑** and **↓** or **k** and **j** to move between browsers. Press **Enter** to launch, **→** to see available browser actions, **/** to edit the address, or **q** to quit.
