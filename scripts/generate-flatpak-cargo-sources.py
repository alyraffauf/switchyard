#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Generate the offline Cargo directory source from the pinned crates.io archives."""

import json
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def main() -> None:
    sources: list[dict[str, str]] = []
    with (ROOT / "Cargo.lock").open("rb") as lock:
        packages = tomllib.load(lock)["package"]
    for package in packages:
        if "source" not in package:
            continue
        if package["source"] != REGISTRY:
            raise ValueError(f"Unsupported Cargo source: {package['source']}")
        name = package["name"]
        archive = f"{name}-{package['version']}"
        checksum = package["checksum"]
        destination = f"vendor/{archive}"
        sources.append({
            "type": "archive",
            "archive-type": "tar-gzip",
            "url": f"https://static.crates.io/crates/{name}/{archive}.crate",
            "sha256": checksum,
            "dest": destination,
        })
        # Flatpak verifies the complete archive. Cargo also checks the package
        # checksum in each vendored directory against Cargo.lock.
        sources.append({
            "type": "inline",
            "contents": json.dumps({"package": checksum, "files": {}}),
            "dest": destination,
            "dest-filename": ".cargo-checksum.json",
        })
    output = ROOT / "flatpak" / "cargo-sources.json"
    output.write_text(json.dumps(sources, indent=2) + "\n")


if __name__ == "__main__":
    main()
