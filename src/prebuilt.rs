//! Wasm prebuilt artifact resolution.
//!
//! Remote name installs prefer published artifacts so a fresh machine does not
//! need a wasm toolchain: wasm addons advertise `artifact_url` + `sha256` in
//! their `xfetch-<label>.json` manifest, read from the repository's raw URL
//! derived from the catalog entry. When no manifest or artifact is published
//! the caller can fall back to a source build.

use crate::hash::normalize_sha256;
use crate::manifest::{MANIFEST_VERSION, Manifest};
use crate::net::{fetch_bytes_optional, require_secure_url};
use serde::Serialize;
use std::time::Duration;

const MANIFEST_LIMIT: u64 = 256 * 1024;
const MANIFEST_TIMEOUT_SECS: u64 = 15;

/// Addon family used to pick the manifest file and validate its `kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrebuiltKind {
    Plugin,
    Effect,
    Extension,
    Command,
    Layer,
}

impl PrebuiltKind {
    /// Parses an addon family label (`plugin`, `effect`, `extension`,
    /// `command` or `layer`).
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "plugin" => Some(Self::Plugin),
            "effect" => Some(Self::Effect),
            "extension" => Some(Self::Extension),
            "command" => Some(Self::Command),
            "layer" => Some(Self::Layer),
            _ => None,
        }
    }

    /// Singular label used in messages and manifest file names.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::Effect => "effect",
            Self::Extension => "extension",
            Self::Command => "command",
            Self::Layer => "layer",
        }
    }
}

/// A resolved prebuilt wasm artifact ready to download.
#[derive(Debug, Clone, Serialize)]
pub struct ResolvedWasm {
    pub url: String,
    pub sha256: String,
    pub manifest: Manifest,
}

/// Resolves the prebuilt wasm artifact advertised for a repository path.
///
/// Returns `Ok(None)` when the repository does not publish an artifact for
/// this path, or when the repository URL/reference is not a supported GitHub
/// raw source. Invalid or unsafe metadata is an error.
pub fn resolve(
    kind: PrebuiltKind,
    repo: &str,
    reference: &str,
    path: &str,
) -> Result<Option<ResolvedWasm>, String> {
    if path.trim().is_empty() {
        return Ok(None);
    }
    let Some(base) = raw_base(repo, reference) else {
        return Ok(None);
    };
    let path = safe_repo_path(path)?;
    let label = kind.label();
    let url = repo_file_url(&base, &path, &format!("xfetch-{}.json", label));
    let Some(manifest) = fetch_manifest(&url)? else {
        return Ok(None);
    };
    if !manifest_matches(kind, &manifest) {
        return Err(format!(
            "Manifest '{}' is not a {} manifest",
            url,
            kind.label()
        ));
    }
    let Some(artifact_url) = manifest.artifact_url.as_deref() else {
        return Ok(None);
    };
    let Some(sha256) = manifest.sha256.as_deref() else {
        return Err(format!(
            "Manifest '{}' advertises an artifact without a SHA-256 checksum",
            url
        ));
    };
    let sha256 = normalize_sha256(sha256)?;
    require_secure_url(artifact_url)?;
    Ok(Some(ResolvedWasm {
        url: artifact_url.to_string(),
        sha256,
        manifest,
    }))
}

/// Checks that a manifest's `kind` is compatible with the addon family.
pub fn manifest_matches(kind: PrebuiltKind, manifest: &Manifest) -> bool {
    let Some(kind_name) = manifest.kind.as_deref() else {
        return true;
    };
    match kind {
        PrebuiltKind::Plugin => matches!(kind_name, "info_provider" | "logo_animation"),
        PrebuiltKind::Effect => kind_name == "effect",
        PrebuiltKind::Extension => kind_name == "config_provider",
        PrebuiltKind::Command => kind_name == "command",
        PrebuiltKind::Layer => kind_name == "layer",
    }
}

fn fetch_manifest(url: &str) -> Result<Option<Manifest>, String> {
    let Some(body) = fetch_bytes_optional(
        url,
        MANIFEST_LIMIT,
        Duration::from_secs(MANIFEST_TIMEOUT_SECS),
    )?
    else {
        return Ok(None);
    };
    let mut manifest: Manifest = serde_json::from_slice(&body)
        .map_err(|err| format!("Invalid manifest '{}': {}", url, err))?;
    if manifest.manifest_version == 0 {
        manifest.manifest_version = MANIFEST_VERSION;
    }
    Ok(Some(manifest))
}

/// Builds the raw GitHub base URL for a repository and reference.
fn raw_base(repo: &str, reference: &str) -> Option<String> {
    let repo = repo.trim_end_matches('/').trim_end_matches(".git");
    let rest = repo.strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if parts.next().is_some() || owner.is_empty() || name.is_empty() {
        return None;
    }
    if !safe_reference(reference) {
        return None;
    }
    Some(format!(
        "https://raw.githubusercontent.com/{}/{}/{}",
        owner, name, reference
    ))
}

fn safe_reference(reference: &str) -> bool {
    !reference.is_empty()
        && !reference.contains("..")
        && !reference.contains('?')
        && !reference.contains('#')
        && !reference.contains('\\')
        && !reference
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn repo_file_url(base: &str, path: &str, file: &str) -> String {
    if path.is_empty() {
        format!("{base}/{file}")
    } else {
        format!("{base}/{path}/{file}")
    }
}

fn safe_repo_path(path: &str) -> Result<String, String> {
    let path = path.trim_matches('/');
    if path.is_empty() {
        return Err("Catalog entry has an empty path".to_string());
    }
    if path == "." {
        return Ok(String::new());
    }
    let mut parts = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') {
            return Err(format!("Invalid catalog path '{}'", path));
        }
        parts.push(part);
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests;
