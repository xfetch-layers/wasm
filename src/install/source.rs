//! Source-directory installation flow shared with the xfetch core.
//!
//! Decides whether a directory is a wasm source (checked-in artifact, remote
//! prebuilt URL or manifest build command), installs it, and reports `false`
//! for plain native crates so callers can fall back to their native flow.

use super::plan::SourceAction;
use super::{download_and_install, install, plan, run_build};
use std::path::Path;

/// Installs a wasm source directory when it declares an artifact, URL or
/// build. Returns `false` for native crates so the caller can fall back to the
/// cargo flow.
pub fn install_source(
    dir: &Path,
    label: &str,
    name: &str,
    sha256: Option<&str>,
    dest_dir: &Path,
    prefix: &str,
) -> Result<bool, String> {
    match plan(dir, label, name)? {
        SourceAction::Install(plan) => {
            install(plan, sha256, dest_dir, prefix, name, label)?;
        }
        SourceAction::Download { url, manifest } => {
            download_and_install(&url, manifest, sha256, dest_dir, prefix, name, label)?;
        }
        SourceAction::BuildThenInstall { command } => {
            run_build(dir, &command)?;
            match plan(dir, label, name)? {
                SourceAction::Install(plan) => {
                    install(plan, sha256, dest_dir, prefix, name, label)?;
                }
                _ => {
                    return Err(format!(
                        "Build command in '{}' did not produce a wasm artifact",
                        dir.display()
                    ));
                }
            }
        }
        SourceAction::NotWasm => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
