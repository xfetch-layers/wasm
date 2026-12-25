//! `xfetch wasm inspect` and `xfetch wasm wit`.
//!
//! Inspection is intentionally runtime-free: it reads the binary header, the
//! resolved manifest and reports capabilities and limits without ever
//! executing the guest. This is the tool authors use to debug a manifest
//! before wiring a guest into their config.

use crate::{WIT, detect, manifest};
use serde::Serialize;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;

/// Serializable inspection report (`--json`).
#[derive(Serialize)]
struct Report {
    path: String,
    size_bytes: u64,
    kind: String,
    manifest_source: String,
    manifest: manifest::Manifest,
}

/// Builds the human-readable or JSON report for one artifact.
///
/// The returned string always ends with a newline, matching the historical
/// line-oriented output of `xfetch wasm inspect`.
pub fn inspect_text(path: &Path, json: bool) -> Result<String, String> {
    let bytes =
        fs::read(path).map_err(|err| format!("Failed to read '{}': {}", path.display(), err))?;
    let kind = detect::kind_from_header(bytes.get(..8).unwrap_or_default()).ok_or_else(|| {
        format!(
            "'{}' is not a WebAssembly binary (bad header)",
            path.display()
        )
    })?;
    let loaded = manifest::load(path)?;

    let report = Report {
        path: path.display().to_string(),
        size_bytes: bytes.len() as u64,
        kind: kind.as_str().to_string(),
        manifest_source: loaded.source.as_str().to_string(),
        manifest: loaded.manifest,
    };

    if json {
        let encoded = serde_json::to_string_pretty(&report)
            .map_err(|err| format!("Failed to serialize report: {}", err))?;
        return Ok(format!("{}\n", encoded));
    }

    Ok(render_human(&report))
}

/// Writes a human-readable or JSON report for one artifact to stdout.
pub fn inspect(path: &Path, json: bool) -> Result<(), String> {
    let text = inspect_text(path, json)?;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(text.as_bytes())
        .map_err(|err| format!("Failed to write report: {}", err))?;
    stdout
        .flush()
        .map_err(|err| format!("Failed to flush report: {}", err))
}

/// Prints the embedded WIT contract.
pub fn print_wit() {
    print!("{}", WIT);
}

/// Human-readable rendering of the report.
fn render_human(report: &Report) -> String {
    let manifest = &report.manifest;
    let mut out = String::new();
    let _ = writeln!(out, "Artifact:        {}", report.path);
    let _ = writeln!(out, "Size:            {} bytes", report.size_bytes);
    let _ = writeln!(out, "Kind:            {}", report.kind);
    let _ = writeln!(out, "Manifest:        {}", report.manifest_source);

    if let Some(name) = &manifest.name {
        let _ = writeln!(out, "Name:            {}", name);
    }
    if let Some(version) = &manifest.version {
        let _ = writeln!(out, "Version:         {}", version);
    }
    if let Some(kind) = &manifest.kind {
        let _ = writeln!(out, "Contract:        {}", kind);
    }
    if let Some(runtime) = &manifest.runtime {
        let _ = writeln!(out, "Runtime hint:    {}", runtime);
    }

    let _ = writeln!(
        out,
        "Limits:          timeout {} ms, memory {} MiB, output {} KiB, host calls {} KiB",
        manifest.limits.timeout_ms,
        manifest.limits.memory_mb,
        manifest.limits.output_kb,
        manifest.limits.host_call_kb
    );

    push_list(&mut out, "HTTP allow", &manifest.capabilities.http.allow);
    push_list(&mut out, "Exec allow", &manifest.capabilities.exec.allow);
    push_list(&mut out, "Exec env", &manifest.capabilities.exec.env);
    push_list(&mut out, "Env", &manifest.capabilities.env);
    let _ = writeln!(
        out,
        "Args:            {}",
        if manifest.capabilities.args {
            "allowed"
        } else {
            "denied"
        }
    );

    if manifest.capabilities.fs.is_empty() {
        let _ = writeln!(out, "Filesystem:      none");
    } else {
        let _ = writeln!(out, "Filesystem:");
        for entry in &manifest.capabilities.fs {
            match entry {
                manifest::FsEntry::Path(path) => {
                    let _ = writeln!(out, "  {} -> same path (read-only)", path);
                }
                manifest::FsEntry::Mount { host, guest, mode } => {
                    let _ = writeln!(out, "  {} -> {} ({:?})", host, guest, mode);
                }
            }
        }
    }

    if let Some(artifact) = &manifest.artifact {
        let _ = writeln!(out, "Artifact field:  {}", artifact);
    }
    if let Some(url) = &manifest.artifact_url {
        let _ = writeln!(out, "Artifact URL:    {}", url);
    }
    if let Some(build) = &manifest.build {
        let _ = writeln!(out, "Build command:   {}", build);
    }

    out
}

/// Appends a labeled comma-separated list, or `none`.
fn push_list(out: &mut String, label: &str, items: &[String]) {
    if items.is_empty() {
        let _ = writeln!(out, "{:<16} none", format!("{}:", label));
    } else {
        let _ = writeln!(out, "{:<16} {}", format!("{}:", label), items.join(", "));
    }
}

#[cfg(test)]
mod tests;
