//! `describe` provider operation: resolve an artifact's display metadata.
//!
//! Mirrors the xfetch core `AddonEntry` view of a wasm artifact: no manifest
//! (or the default manifest) hides manifest fields and reports the
//! deny-by-default capability line, while a sidecar or embedded manifest
//! exposes its fields, capability summary and limits.

use super::args::parse;
use crate::manifest::{self, FsEntry, Manifest, ManifestSource};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Deserialize)]
struct DescribeArgs {
    path: String,
}

/// Display metadata of one wasm artifact.
#[derive(Debug, Serialize)]
pub(crate) struct Info {
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    kind: Option<String>,
    runtime_hint: Option<String>,
    timeout_ms: u64,
    capability_lines: Vec<String>,
    limits_line: Option<String>,
}

/// The capability line shown when no manifest is present.
const NO_MANIFEST_LINE: &str =
    "No manifest: HTTP, exec, filesystem, environment and args are denied by default.";

pub(super) fn run(raw_args: &Value) -> Result<Value, String> {
    let args: DescribeArgs = parse("describe", raw_args)?;
    let path = Path::new(&args.path);

    if crate::detect::kind_of_file(path).is_none() {
        return Ok(json!({
            "handles": false,
            "runtime": "wasm",
            "manifest_source": Value::Null,
            "info": Value::Null,
        }));
    }

    let loaded = manifest::load(path)?;
    let manifest_source = loaded.source.as_str().to_string();
    let info = match loaded.source {
        ManifestSource::Default => Info {
            name: None,
            version: None,
            description: None,
            kind: None,
            runtime_hint: None,
            timeout_ms: loaded.manifest.limits.timeout_ms,
            capability_lines: vec![NO_MANIFEST_LINE.to_string()],
            limits_line: None,
        },
        ManifestSource::Sidecar(_) | ManifestSource::Embedded => {
            let manifest = &loaded.manifest;
            Info {
                name: manifest.name.clone(),
                version: manifest.version.clone(),
                description: manifest.description.clone(),
                kind: manifest.kind.clone(),
                runtime_hint: manifest.runtime.clone(),
                timeout_ms: manifest.limits.timeout_ms,
                capability_lines: capability_lines(manifest),
                limits_line: limits_line(manifest),
            }
        }
    };

    Ok(json!({
        "handles": true,
        "runtime": "wasm",
        "manifest_source": manifest_source,
        "info": info,
    }))
}

/// Human-readable capability summary, identical to `AddonEntry::capability_lines`.
fn capability_lines(manifest: &Manifest) -> Vec<String> {
    let capabilities = &manifest.capabilities;
    vec![
        format!("HTTP allow: {}", join_or_none(&capabilities.http.allow)),
        format!("Exec allow: {}", join_or_none(&capabilities.exec.allow)),
        format!("Filesystem: {}", filesystem_summary(&capabilities.fs)),
        format!("Environment: {}", join_or_none(&capabilities.env)),
        format!(
            "Args: {}",
            if capabilities.args {
                "allowed"
            } else {
                "denied"
            }
        ),
    ]
}

/// Runtime limits in a single line, identical to `AddonEntry::limits_line`.
fn limits_line(manifest: &Manifest) -> Option<String> {
    let limits = &manifest.limits;
    Some(format!(
        "timeout {} ms, memory {} MiB, output {} KiB, host calls {} KiB",
        limits.timeout_ms, limits.memory_mb, limits.output_kb, limits.host_call_kb
    ))
}

fn join_or_none(values: &[String]) -> String {
    if values.is_empty() {
        "none".to_string()
    } else {
        values.join(", ")
    }
}

fn filesystem_summary(entries: &[FsEntry]) -> String {
    if entries.is_empty() {
        return "none".to_string();
    }

    entries
        .iter()
        .map(|entry| match entry {
            FsEntry::Path(path) => format!("{} (read-only)", path),
            FsEntry::Mount { host, guest, mode } => {
                format!("{} -> {} ({:?})", host, guest, mode)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
