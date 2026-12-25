//! Install-related provider operations.
//!
//! These wrap the wasm installer helpers so the core can install artifacts,
//! downloads and source directories without linking wasmtime or wasm logic.

use super::args::parse;
use crate::install::validate_guest_name;
use crate::manifest::{self, Manifest};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Deserialize)]
struct InstallFileArgs {
    artifact: String,
    #[serde(default)]
    sha256: Option<String>,
    dest_dir: String,
    prefix: String,
    name: String,
    label: String,
}

#[derive(Debug, Deserialize)]
struct DownloadInstallArgs {
    url: String,
    #[serde(default)]
    manifest: Option<Value>,
    #[serde(default)]
    sha256: Option<String>,
    dest_dir: String,
    prefix: String,
    name: String,
    label: String,
}

#[derive(Debug, Deserialize)]
struct InstallSourceArgs {
    dir: String,
    label: String,
    name: String,
    #[serde(default)]
    sha256: Option<String>,
    dest_dir: String,
    prefix: String,
}

#[derive(Debug, Deserialize)]
struct NameFromPathArgs {
    path: String,
}

/// Installs one local `.wasm` file and its sidecar manifest, if present.
pub(super) fn install_file(raw_args: &Value) -> Result<Value, String> {
    let args: InstallFileArgs = parse("install_file", raw_args)?;
    validate_guest_name(&args.name)?;
    crate::install::install_file(
        Path::new(&args.artifact),
        args.sha256.as_deref(),
        Path::new(&args.dest_dir),
        &args.prefix,
        &args.name,
        &args.label,
    )?;
    Ok(json!({ "installed": true }))
}

/// Downloads, verifies and installs a prebuilt `.wasm` artifact.
pub(super) fn download_install(raw_args: &Value) -> Result<Value, String> {
    let args: DownloadInstallArgs = parse("download_install", raw_args)?;
    validate_guest_name(&args.name)?;
    let manifest = args.manifest.map(parse_manifest).transpose()?;
    crate::install::download_and_install(
        &args.url,
        manifest,
        args.sha256.as_deref(),
        Path::new(&args.dest_dir),
        &args.prefix,
        &args.name,
        &args.label,
    )?;
    Ok(json!({ "installed": true }))
}

/// Installs a source directory when it declares a wasm artifact, URL or build.
pub(super) fn install_source(raw_args: &Value) -> Result<Value, String> {
    let args: InstallSourceArgs = parse("install_source", raw_args)?;
    validate_guest_name(&args.name)?;
    let handled = crate::install::install_source(
        Path::new(&args.dir),
        &args.label,
        &args.name,
        args.sha256.as_deref(),
        Path::new(&args.dest_dir),
        &args.prefix,
    )?;
    Ok(json!({ "handled": handled }))
}

/// Derives a guest name from a URL or file path.
pub(super) fn name_from_path(raw_args: &Value) -> Result<Value, String> {
    let args: NameFromPathArgs = parse("name_from_path", raw_args)?;
    Ok(json!({ "name": crate::install::name_from_path(&args.path) }))
}

fn parse_manifest(value: Value) -> Result<Manifest, String> {
    let mut manifest: Manifest =
        serde_json::from_value(value).map_err(|err| format!("Invalid manifest: {}", err))?;
    if manifest.manifest_version == 0 {
        manifest.manifest_version = manifest::MANIFEST_VERSION;
    }
    Ok(manifest)
}
