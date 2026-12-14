---
title: URI Scheme
description: Use switchyard:// links to open URLs with browser preferences.
order: 30
---

Switchyard registers a custom URI scheme that allows links to specify browser preferences directly. This is useful for situations where you want to create links that always open in a specific browser, but don't want a permanent rule. Example use cases include note-taking, to-do apps, etc.

## Format

```
switchyard://open?url=<encoded-url>&browser=<browser-id>[,<browser-id>,...]
```

## Parameters

- **url** (required): The URL to open, percent-encoded.
- **browser** (optional): A comma-separated list of browser IDs in order of preference. Switchyard opens the URL in the first listed browser that is installed. If omitted, standard routing rules apply.

On macOS use bundle identifiers such as `com.apple.Safari`. On Linux use [desktop file IDs](https://specifications.freedesktop.org/desktop-entry/latest/) such as `org.mozilla.firefox.desktop`. The `.desktop` suffix is optional in links.

## Behavior

1. Switchyard looks for each browser in the preference list in order.
2. The URL opens in the first browser found on the system.
3. If no listed browser is installed, Switchyard falls back to the usual browser rules and picker settings.

## Examples

Open in Firefox:

```
switchyard://open?url=https://example.com&browser=org.mozilla.firefox
```

Open in Firefox if installed, otherwise Chrome:

```
switchyard://open?url=https://example.com&browser=org.mozilla.firefox,com.google.Chrome
```

Percent-encoded special characters:

```
switchyard://open?url=https%3A%2F%2Fexample.com%3Ffoo%3Dbar&browser=org.mozilla.firefox
```

## Open Settings on macOS

`switchyard://settings/advanced` opens Advanced settings in the Mac app. The [browser extension](/docs/webextension/#macos) uses this link to help you turn on browser list sharing.
