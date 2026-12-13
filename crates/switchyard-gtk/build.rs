// SPDX-License-Identifier: GPL-3.0-or-later

use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    println!("cargo::rerun-if-changed=../../data/switchyard.gresource.xml");
    println!("cargo::rerun-if-changed=../../data/icons");
    let target = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("switchyard.gresource");
    let status = Command::new("glib-compile-resources")
        .args([
            "--sourcedir=../../data",
            "../../data/switchyard.gresource.xml",
            "--target",
        ])
        .arg(target)
        .status()
        .expect("glib-compile-resources is required to bundle the Switchyard icon");
    assert!(status.success(), "Failed to compile Switchyard resources");
}
