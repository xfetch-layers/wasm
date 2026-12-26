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

use crate::platform;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Monotonic suffix so consecutive calls in one process cannot collide.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Copies `source` over `dest` atomically, preserving its permission bits.
pub fn copy_atomic(source: &Path, dest: &Path) -> io::Result<()> {
    let temp = temp_path(dest);
    let source_readonly = platform::fs::source_readonly(source);
    let result = (|| {
        fs::copy(source, &temp)?;
        platform::fs::clear_staged_readonly(&temp, source_readonly);
        // fs::copy does not flush; sync before renaming so a power loss never
        // exposes a partially written file at the final path.
        platform::fs::sync_temp(&temp)?;
        platform::fs::replace_file(&temp, dest)?;
        platform::fs::restore_readonly(dest, source_readonly);
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Writes `contents` to `dest` atomically.
pub fn write_atomic(dest: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = temp_path(dest);
    let result = (|| {
        let mut file = fs::File::create(&temp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        platform::fs::replace_file(&temp, dest)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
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
