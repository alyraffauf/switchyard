"""Exercise the packaged Mac app, native host manifests, and disk image."""

import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
INSTALLER = ROOT / "scripts/install-desktop-integration.sh"
HOST = "io.github.alyraffauf.switchyard"


@unittest.skipUnless(sys.platform == "darwin", "requires the macOS app bundle")
class MacBrowserSetupTest(unittest.TestCase):
    def test_install_dispatch_and_uninstall_after_moving_the_app(self) -> None:
        target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp)
            app = home / "Applications/Home Manager Apps/Switchyard.app"
            app.parent.mkdir(parents=True)
            app.symlink_to((target / "release/Switchyard.app").resolve(strict=True))
            env = os.environ | {"HOME": temp, "XDG_CONFIG_HOME": str(home / ".config")}
            subprocess.run(["bash", INSTALLER, "--install"], env=env, check=True)

            support = home / "Library/Application Support"
            body = b'{"action":"listBrowsers"}'
            for directory in ("Google/Chrome", "net.imput.helium", "Mozilla"):
                manifest = support / directory / "NativeMessagingHosts" / f"{HOST}.json"
                data = json.loads(manifest.read_text(encoding="utf-8"))
                self.assertEqual(
                    data["path"], str(app / "Contents/MacOS/switchyard-native-host")
                )
                if directory == "Mozilla":
                    extension = "switchyard@alyraffauf.github.io"
                    self.assertIn(extension, data["allowed_extensions"])
                    self.assertNotIn("allowed_origins", data)
                    args = [str(manifest), extension]
                else:
                    origin = "chrome-extension://ncehhpikkabfdcceimdhjjjodogflokc/"
                    self.assertIn(origin, data["allowed_origins"])
                    self.assertNotIn("allowed_extensions", data)
                    args = [origin]

                result = subprocess.run(
                    [data["path"], *args],
                    input=struct.pack("=I", len(body)) + body,
                    capture_output=True,
                    env=env,
                    check=True,
                    timeout=10,
                )
                header, reply = result.stdout[:4], result.stdout[4:]
                self.assertEqual(header, struct.pack("=I", len(reply)))
                self.assertIsInstance(json.loads(reply)["browsers"], list)

            app.unlink()
            subprocess.run(["bash", INSTALLER, "--uninstall"], env=env, check=True)
            self.assertEqual(list(home.rglob(f"{HOST}.json")), [])

    def test_dmg_contains_signed_app_and_applications_symlink(self) -> None:
        target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
        cargo_toml = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        match = re.search(r'^version = "([^"]+)"', cargo_toml, re.MULTILINE)
        self.assertIsNotNone(match)
        assert match is not None
        dmg = (
            target
            / "release"
            / f"Switchyard-{match.group(1)}-{os.uname().machine}.dmg"
        )
        self.assertTrue(dmg.is_file(), f"missing disk image {dmg}")

        with tempfile.TemporaryDirectory() as temp:
            mountpoint = Path(temp) / "mount"
            mountpoint.mkdir()
            subprocess.run(
                [
                    "hdiutil",
                    "attach",
                    "-nobrowse",
                    "-readonly",
                    "-mountpoint",
                    str(mountpoint),
                    str(dmg),
                ],
                check=True,
                timeout=30,
            )
            try:
                app = mountpoint / "Switchyard.app"
                self.assertTrue((app / "Contents/Info.plist").is_file())
                self.assertTrue((app / "Contents/MacOS/switchyard").is_file())
                native_host = app / "Contents/MacOS/switchyard-native-host"
                self.assertTrue(native_host.is_symlink())
                self.assertEqual(os.readlink(native_host), "switchyard")

                applications = mountpoint / "Applications"
                self.assertTrue(applications.is_symlink())
                self.assertEqual(os.readlink(applications), "/Applications")

                subprocess.run(
                    ["codesign", "--verify", "--strict", str(app)],
                    check=True,
                    timeout=30,
                )
            finally:
                subprocess.run(
                    ["hdiutil", "detach", "-force", str(mountpoint)],
                    check=False,
                    timeout=30,
                )


if __name__ == "__main__":
    unittest.main()
