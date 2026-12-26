//! Atomic file replacement helpers for the wasm installers.
//!
//! Installing a wasm artifact or a manifest must never leave a half-written
//! file behind: a killed process, a full disk or a permission error mid-write
//! would corrupt the previous installation. Every destination is therefore
//! written through a hidden temporary file in the same directory and moved
//! over the target with a single rename:
//!
//! - The temporary lives next to the destination, so the rename stays inside
//!   one filesystem and is atomic even when the destination sits on a
//!   different mount than `/tmp`.
//! - On error the temporary is removed and the previous file stays intact.
//! - On Windows, renaming over an in-use binary fails cleanly instead of
//!   truncating it (which is what a direct copy would do).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Monotonic suffix so consecutive calls in one process cannot collide.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Copies `source` over `dest` atomically, preserving its permission bits.
pub fn copy_atomic(source: &Path, dest: &Path) -> io::Result<()> {
    let temp = temp_path(dest);
    #[cfg(windows)]
    let source_readonly = fs::metadata(source)
        .map(|meta| meta.permissions().readonly())
        .unwrap_or(false);
    let result = (|| {
        fs::copy(source, &temp)?;
        // On Windows `fs::copy` copies the read-only attribute; clear it on
        // the staged copy so FlushFileBuffers (which needs write access) and
        // the rename work for read-only sources too.
        #[cfg(windows)]
        if source_readonly {
            set_readonly(&temp, false);
        }
        // fs::copy does not flush; sync before renaming so a power loss never
        // exposes a partially written file at the final path.
        sync_temp(&temp)?;
        replace_file(&temp, dest)?;
        #[cfg(windows)]
        if source_readonly {
            set_readonly(dest, true);
        }
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Flushes the staged temporary to disk. On Windows `FlushFileBuffers`
/// requires a handle with write access, so the read-only attribute is cleared
/// before opening it; Unix keeps its read-only handle.
fn sync_temp(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        fs::OpenOptions::new().write(true).open(path)?.sync_all()
    }
    #[cfg(not(windows))]
    {
        fs::File::open(path)?.sync_all()
    }
}

/// Writes `contents` to `dest` atomically.
pub fn write_atomic(dest: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = temp_path(dest);
    let result = (|| {
        let mut file = fs::File::create(&temp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        replace_file(&temp, dest)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Moves `temp` over `dest`. On Windows a read-only destination is cleared
/// first (MoveFileEx fails with access denied otherwise) and transient
/// sharing violations (antivirus scanners, indexing) are retried briefly.
fn replace_file(temp: &Path, dest: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        if dest.exists() {
            set_readonly(dest, false);
        }
        let mut last_error = None;
        for attempt in 0..5u64 {
            match fs::rename(temp, dest) {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == io::ErrorKind::PermissionDenied && attempt < 4 => {
                    last_error = Some(err);
                    std::thread::sleep(std::time::Duration::from_millis(20 * (attempt + 1)));
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_error.unwrap_or_else(|| io::Error::other("failed to replace file")))
    }
    #[cfg(not(windows))]
    {
        fs::rename(temp, dest)
    }
}

#[cfg(windows)]
fn set_readonly(path: &Path, readonly: bool) {
    if let Ok(meta) = fs::metadata(path) {
        let mut permissions = meta.permissions();
        if permissions.readonly() != readonly {
            permissions.set_readonly(readonly);
            let _ = fs::set_permissions(path, permissions);
        }
    }
}

/// Builds the hidden temporary path used for `dest`.
fn temp_path(dest: &Path) -> PathBuf {
    let name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("xfetch");
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    dest.with_file_name(format!(
        ".{}.xfetch-tmp-{}-{}",
        name,
        std::process::id(),
        counter
    ))
}

#[cfg(test)]
mod tests;
