// SPDX-License-Identifier: GPL-3.0-or-later

use std::{ffi::OsStr, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let mut args = std::env::args_os();
    let exe = args.next().unwrap_or_default();
    // Packaged browsers may pass an origin and other browser-specific flags.
    if Path::new(&exe).file_name() == Some(OsStr::new("switchyard-native-host"))
        || args.next().as_deref() == Some(OsStr::new("--native-host"))
    {
        switchyard_platform::native_host();
        return ExitCode::SUCCESS;
    }

    #[cfg(target_os = "linux")]
    return switchyard_gtk::run();

    #[cfg(target_os = "macos")]
    {
        switchyard_macos::run();
        ExitCode::SUCCESS
    }
}
