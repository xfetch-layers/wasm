use super::*;

fn scratch(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xfetch-wasm-inspect-{}-{}",
        tag,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch");
    dir
}

fn minimal_wasm() -> Vec<u8> {
    b"\0asm\x01\0\0\0".to_vec()
}

// JSON report exposes resolved kind, manifest source and manifest.
#[test]
fn json_report_exposes_resolved_metadata() {
    let dir = scratch("json");
    let path = dir.join("sample.wasm");
    fs::write(&path, minimal_wasm()).expect("write wasm");
    fs::write(
        dir.join("sample.json"),
        r#"{ "name": "sample", "kind": "info_provider", "limits": { "memory_mb": 32 } }"#,
    )
    .expect("write manifest");

    let text = inspect_text(&path, true).expect("inspect");
    assert!(text.ends_with('\n'));
    let report: serde_json::Value = serde_json::from_str(&text).expect("report JSON");
    assert_eq!(report["size_bytes"], 8);
    assert_eq!(report["kind"], "core-module");
    assert_eq!(report["manifest_source"], "sidecar");
    assert_eq!(report["manifest"]["name"], "sample");
    assert_eq!(report["manifest"]["limits"]["memory_mb"], 32);
    let _ = fs::remove_dir_all(&dir);
}

// Human report keeps the legacy field layout.
#[test]
fn human_report_keeps_legacy_layout() {
    let dir = scratch("human");
    let path = dir.join("sample.wasm");
    fs::write(&path, minimal_wasm()).expect("write wasm");

    let text = inspect_text(&path, false).expect("inspect");
    assert!(text.contains("Kind:            core-module\n"));
    assert!(text.contains("Manifest:        default\n"));
    assert!(text.contains("Limits:          timeout 30000 ms, memory 256 MiB"));
    assert!(text.contains("HTTP allow:      none\n"));
    assert!(text.contains("Filesystem:      none\n"));
    assert!(text.contains("Args:            denied\n"));
    let _ = fs::remove_dir_all(&dir);
}

// Non-wasm files are rejected with the legacy diagnostic.
#[test]
fn rejects_non_wasm_files() {
    let dir = scratch("bad");
    let path = dir.join("not-wasm.bin");
    fs::write(&path, b"#!/bin/sh\n").expect("write file");
    let err = inspect_text(&path, false).expect_err("not wasm");
    assert!(err.contains("not a WebAssembly binary"), "{}", err);
    let _ = fs::remove_dir_all(&dir);
}
