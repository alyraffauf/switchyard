// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

// Lock a stable sibling. Replacing the document changes its inode, so a lock
// held on the document itself would not serialize subsequent writers.
pub(super) fn lock(path: &Path) -> io::Result<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_added_extension("lock"))?;
    lock.lock()?;
    Ok(lock)
}

pub(super) fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// A failed save must leave the original readable, including when exporting
/// to an existing file or updating a native messaging manifest.
///
/// # Errors
/// Returns an I/O error if the destination is read-only or the write cannot be committed.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    PendingWrite::new(path, data)?.commit()
}

pub(super) struct PendingWrite {
    file: NamedTempFile,
    destination: PathBuf,
}

impl PendingWrite {
    pub(super) fn new(path: &Path, data: &[u8]) -> io::Result<Self> {
        // Follow a writable symlink without replacing the link itself. Refuse
        // dangling links and read-only files managed by tools like Home Manager.
        let destination = if path.is_symlink() {
            path.canonicalize()?
        } else {
            path.to_owned()
        };
        let permissions = match fs::metadata(&destination) {
            Ok(metadata) => {
                if !metadata.is_file() || metadata.permissions().readonly() {
                    return Err(io::Error::new(
                        ErrorKind::PermissionDenied,
                        format!("Cannot replace {}", destination.display()),
                    ));
                }
                File::options().write(true).open(&destination)?;
                Some(metadata.permissions())
            }
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let mut file = NamedTempFile::new_in(destination.parent().unwrap_or(Path::new(".")))?;
        file.write_all(data)?;
        file.flush()?;
        if let Some(permissions) = permissions {
            file.as_file().set_permissions(permissions)?;
        }
        file.as_file().sync_all()?;
        Ok(Self { file, destination })
    }

    pub(super) fn commit(self) -> io::Result<()> {
        self.file
            .persist(self.destination)
            .map_err(|error| error.error)?;
        Ok(())
    }
}
