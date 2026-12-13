// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg(target_os = "linux")]

mod desktop;
mod ui;

use switchyard_core::{config, routing};
use switchyard_platform::{browser, browserscan, host};

#[must_use = "return the GTK application's exit status from main"]
pub fn run() -> std::process::ExitCode {
    ui::run().into()
}
