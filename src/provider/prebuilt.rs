//! Prebuilt resolution and installation provider operations.

use super::args::parse;
use crate::hash::normalize_sha256;
use crate::install::validate_guest_name;
use crate::manifest::{self, Manifest};
use crate::prebuilt::{PrebuiltKind, resolve as resolve_prebuilt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Deserialize)]
struct ResolveArgs {
    kind: String,
    repo: String,
    #[serde(default)]
    reference: Option<String>,
    path: String,
}

#[derive(Debug, Deserialize)]
struct ArtifactArg {
    url: String,
    sha256: String,
    manifest: Value,
}

#[derive(Debug, Deserialize)]
struct InstallArgs {
    artifact: ArtifactArg,
    name: String,
    label: String,
    #[serde(default)]
    sha256_override: Option<String>,
    dest_dir: String,
    prefix: String,
}

/// Resolves the prebuilt wasm manifest advertised by a repository path.
pub(super) fn resolve(raw_args: &Value) -> Result<Value, String> {
    let args: ResolveArgs = parse("prebuilt_resolve", raw_args)?;
    let kind = PrebuiltKind::parse(&args.kind)
        .ok_or_else(|| format!("invalid addon kind '{}'", args.kind))?;
    let reference = args.reference.as_deref().unwrap_or("main");
    match resolve_prebuilt(kind, &args.repo, reference, &args.path)? {
        Some(artifact) => Ok(json!({
            "found": true,
            "artifact": artifact,
        })),
        None => Ok(json!({ "found": false })),
    }
}

/// Downloads and installs a resolved prebuilt wasm artifact.
pub(super) fn install(raw_args: &Value) -> Result<Value, String> {
    let args: InstallArgs = parse("prebuilt_install", raw_args)?;
    validate_guest_name(&args.name)?;
    let raw_expected = args
        .sha256_override
        .as_deref()
        .unwrap_or(&args.artifact.sha256);
    let expected = normalize_sha256(raw_expected)?;
    let mut manifest: Manifest = serde_json::from_value(args.artifact.manifest)
        .map_err(|err| format!("Invalid manifest: {}", err))?;
    if manifest.manifest_version == 0 {
        manifest.manifest_version = manifest::MANIFEST_VERSION;
    }
    crate::install::download_and_install(
        &args.artifact.url,
        Some(manifest),
        Some(&expected),
        Path::new(&args.dest_dir),
        &args.prefix,
        &args.name,
        &args.label,
    )?;
    Ok(json!({ "installed": true }))
}
