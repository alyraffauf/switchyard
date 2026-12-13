#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Switchyard desktop integration installer — https://github.com/alyraffauf/Switchyard

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from dataclasses import asdict, dataclass
from pathlib import Path

SWITCHYARD_APP_ID = "io.github.alyraffauf.Switchyard"
HOST_NAME = "io.github.alyraffauf.switchyard"
CHROMIUM_ORIGINS = [
    "chrome-extension://ncehhpikkabfdcceimdhjjjodogflokc/",
    "chrome-extension://gmdmmjfmpfbmddgphjbkbbmdolkifloi/",
]
FIREFOX_EXTENSIONS = ["switchyard@alyraffauf.github.io"]

MACOS_CHROMIUM = (
    "Google/Chrome",
    "Chromium",
    "BraveSoftware/Brave-Browser",
    "Microsoft Edge",
    "Vivaldi",
    "net.imput.helium",
)
# Firefox and Zen both read the per-user Mozilla manifest.
MACOS_MOZILLA = "Mozilla"

FLATPAK_CHROMIUM: dict[str, str] = {
    "com.brave.Browser": "BraveSoftware/Brave-Browser",
    "com.google.Chrome": "google-chrome",
    "com.microsoft.Edge": "microsoft-edge",
    "com.vivaldi.Vivaldi": "vivaldi",
    "io.github.ungoogled_software.ungoogled_chromium": "chromium",
    "net.imput.helium": "net.imput.helium",
    "org.chromium.Chromium": "chromium",
}

NATIVE_CHROMIUM = [
    "net.imput.helium",
    "google-chrome",
    "chromium",
    "BraveSoftware/Brave-Browser",
    "microsoft-edge",
    "vivaldi",
]


FLATPAK_FIREFOX: dict[str, str] = {
    "app.zen_browser.zen": ".mozilla",
    "org.mozilla.firefox": ".mozilla",
    "io.gitlab.librewolf-community": ".librewolf",
}

# Zen's Flatpak persists .zen but Gecko searches .mozilla for per-user
# native-messaging manifests. Persist that directory explicitly for Zen.
FLATPAK_FIREFOX_EXTRA_PERSIST = {
    "app.zen_browser.zen": ".mozilla",
}

NATIVE_FIREFOX = [".mozilla", ".librewolf"]


@dataclass
class NativeMessagingManifest:
    path: str
    name: str = HOST_NAME
    description: str = "Switchyard browser selector"
    type: str = "stdio"
    allowed_origins: list[str] | None = None
    allowed_extensions: list[str] | None = None

    def write(self, path: Path) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        data = {key: value for key, value in asdict(self).items() if value is not None}
        path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        print(f"  Installed {path}")


def find_macos_host() -> Path:
    applications = Path.home() / "Applications"
    # Prefer stable app paths over the versioned Nix store target on PATH.
    candidates = [
        root / "Switchyard.app/Contents/MacOS/switchyard-native-host"
        for root in (
            applications / "Home Manager Apps",
            applications,
            Path("/Applications"),
            Path("/Applications/Nix Apps"),
        )
    ]
    if executable := shutil.which("switchyard"):
        candidates.append(
            Path(executable).resolve().with_name("switchyard-native-host")
        )
    for host in candidates:
        if host.is_file() and os.access(host, os.X_OK):
            # The bundle uses the symlink name to select native messaging mode.
            return host
    sys.exit(
        "Could not find the native host. Install Switchyard.app in Applications first."
    )


def configure_macos(*, uninstall: bool) -> None:
    support = Path.home() / "Library/Application Support"
    host = None if uninstall else find_macos_host()
    errors = []
    for directory in (*MACOS_CHROMIUM, MACOS_MOZILLA):
        path = support / directory / "NativeMessagingHosts" / f"{HOST_NAME}.json"
        if path.is_symlink():
            print(f"  Skipping externally managed {path}")
            continue
        try:
            if host is None:
                if path.exists():
                    path.unlink()
                    print(f"  Removed {path}")
            elif directory == MACOS_MOZILLA:
                NativeMessagingManifest(
                    str(host), allowed_extensions=FIREFOX_EXTENSIONS
                ).write(path)
            else:
                NativeMessagingManifest(
                    str(host), allowed_origins=CHROMIUM_ORIGINS
                ).write(path)
        except OSError as error:
            errors.append(f"{directory}: {error}")
    if errors:
        sys.exit("\n".join(errors))
    if host is not None:
        print(f"Using {host}. Restart your browser to use Switchyard.")


def run(cmd: list[str]) -> bool:
    return subprocess.run(cmd, capture_output=True, check=False).returncode == 0


def flatpak_installed(flatpak: str | None, id: str) -> bool:
    if flatpak:
        return run([flatpak, "info", id])
    return False


def find_switchyard(flatpak: str | None) -> str | None:
    switchyard = shutil.which("switchyard")

    if flatpak:
        if flatpak_installed(flatpak, SWITCHYARD_APP_ID):
            return f"{flatpak} run {SWITCHYARD_APP_ID}"
        devel_app_id = f"{SWITCHYARD_APP_ID}.Devel"
        if switchyard is None and flatpak_installed(flatpak, devel_app_id):
            return f"{flatpak} run {devel_app_id}"

    return switchyard


def write_wrapper(switchyard: str, path: Path) -> None:
    wrapper = f"""#!/bin/sh
if [ "${{container-}}" = flatpak ]; then
    exec /usr/bin/flatpak-spawn --host {switchyard} --native-host "$@"
else
    exec {switchyard} --native-host "$@"
fi
"""

    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(wrapper)
    path.chmod(0o755)


def install_manifests(
    switchyard: str,
    configs: list[Path],
    hosts_dir: str,
    *,
    allowed_origins: list[str] | None = None,
    allowed_extensions: list[str] | None = None,
) -> None:
    for config_dir in configs:
        folder = config_dir / hosts_dir
        manifest = folder / f"{HOST_NAME}.json"
        if manifest.is_symlink():
            print(f"  Skipping externally managed {manifest}")
            continue
        wrapper = folder / "switchyard-native-host-wrapper.sh"
        write_wrapper(switchyard, wrapper)
        NativeMessagingManifest(
            path=str(wrapper),
            allowed_origins=allowed_origins,
            allowed_extensions=allowed_extensions,
        ).write(manifest)


def install(yes: bool = False) -> None:
    print("Installing Switchyard native messaging host...")

    flatpak = shutil.which("flatpak")
    switchyard = find_switchyard(flatpak)

    if switchyard is None:
        print("Switchyard is not installed.")
        sys.exit(1)

    installed_chromium = [
        app_id for app_id in FLATPAK_CHROMIUM if flatpak_installed(flatpak, app_id)
    ]
    installed_firefox = [
        app_id for app_id in FLATPAK_FIREFOX if flatpak_installed(flatpak, app_id)
    ]
    to_override = installed_chromium + installed_firefox

    chromium = [
        Path.home() / f".var/app/{app_id}/config/{FLATPAK_CHROMIUM[app_id]}"
        for app_id in installed_chromium
    ] + [Path.home() / f".config/{config_dir}" for config_dir in NATIVE_CHROMIUM]

    firefox = [
        Path.home() / f".var/app/{app_id}/{FLATPAK_FIREFOX[app_id]}"
        for app_id in installed_firefox
    ] + [Path.home() / profile_dir for profile_dir in NATIVE_FIREFOX]

    install_manifests(
        switchyard,
        chromium,
        "NativeMessagingHosts",
        allowed_origins=CHROMIUM_ORIGINS,
    )

    install_manifests(
        switchyard,
        firefox,
        "native-messaging-hosts",
        allowed_extensions=FIREFOX_EXTENSIONS,
    )

    if to_override:
        print(
            "\nThe following browsers are installed via Flatpak and run in a "
            "sandbox. To let them talk to Switchyard, we need to grant each one "
            "permission to reach outside the sandbox. This does weaken their "
            "isolation slightly, so it's worth knowing before we proceed.\n"
        )
        for app_id in to_override:
            print(f"  {app_id}")
        print()

        if yes:
            answer = "y"
        else:
            answer = input("Grant permission to these browsers? [y/N] ").strip().lower()

        if answer != "y":
            print("Skipping permission grants.")
            to_override = []

        assert flatpak
        for app_id in to_override:
            override = [
                flatpak,
                "override",
                "--user",
                "--talk-name=org.freedesktop.Flatpak",
            ]
            if persist := FLATPAK_FIREFOX_EXTRA_PERSIST.get(app_id):
                override.append(f"--persist={persist}")
            granted = run([*override, app_id])
            if granted:
                print(f"  Granted: {app_id}")
            else:
                print(f"  Failed to grant permission for {app_id}")

    print("\nManifests installed. Please restart your browser.")


def uninstall() -> None:
    chromium = [
        Path.home() / f".var/app/{app_id}/config/{FLATPAK_CHROMIUM[app_id]}"
        for app_id in FLATPAK_CHROMIUM
    ] + [Path.home() / f".config/{config_dir}" for config_dir in NATIVE_CHROMIUM]

    firefox = [
        Path.home() / f".var/app/{app_id}/{FLATPAK_FIREFOX[app_id]}"
        for app_id in FLATPAK_FIREFOX
    ] + [Path.home() / profile_dir for profile_dir in NATIVE_FIREFOX]

    count = 0
    for config_dir in chromium:
        hosts = config_dir / "NativeMessagingHosts"
        for file in (
            hosts / f"{HOST_NAME}.json",
            hosts / "switchyard-native-host-wrapper.sh",
        ):
            if file.exists() and not file.is_symlink():
                file.unlink()
                print(f"  Removed {file}")
                count += 1
    for profile_dir in firefox:
        hosts = profile_dir / "native-messaging-hosts"
        for file in (
            hosts / f"{HOST_NAME}.json",
            hosts / "switchyard-native-host-wrapper.sh",
        ):
            if file.exists() and not file.is_symlink():
                file.unlink()
                print(f"  Removed {file}")
                count += 1
    print(f"\nRemoved {count} file(s).")


def main() -> None:
    parser = argparse.ArgumentParser(
        prog="switchyard-browser-setup",
        description="Set up desktop integration between the Switchyard app and browser extension.",
    )

    group = parser.add_mutually_exclusive_group()
    group.add_argument(
        "--install", action="store_true", help="install the native messaging manifest."
    )

    parser.add_argument(
        "--yes", "-y", action="store_true", help="skip confirmation prompts."
    )

    group.add_argument(
        "--uninstall",
        action="store_true",
        help="remove the native messaging host manifest.",
    )

    args = parser.parse_args()

    if not args.install and not args.uninstall:
        parser.print_help()
        sys.exit(0)

    if sys.platform == "darwin":
        configure_macos(uninstall=args.uninstall)
    elif args.install:
        install(yes=args.yes)
    else:
        uninstall()


if __name__ == "__main__":
    main()
