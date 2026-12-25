use super::*;
use crate::hash::sha256_hex;
use base64::Engine as _;
use serde_json::json;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;

const MINIMAL_WASM: &[u8] = b"\0asm\x01\0\0\0";
const COMPONENT_HEADER: &[u8] = b"\0asm\x0d\x00\x01\x00";
const NO_MANIFEST_LINE: &str =
    "No manifest: HTTP, exec, filesystem, environment and args are denied by default.";

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xfetch-wasm-provider-test-{}-{}",
        tag,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_wasm(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("{}.wasm", name));
    fs::write(&path, MINIMAL_WASM).expect("write wasm");
    path
}

fn envelope(operation: &str, args: Value) -> Value {
    let request = json!({
        "protocol": PROTOCOL,
        "operation": operation,
        "args": args,
    });
    let raw = handle(&request.to_string());
    let value: Value = serde_json::from_str(&raw).expect("provider response JSON");
    assert_eq!(value["protocol"], PROTOCOL);
    value
}

fn ok_result(operation: &str, args: Value) -> Value {
    let value = envelope(operation, args);
    assert_eq!(value["ok"], true, "provider error: {}", value);
    assert!(value.get("result").is_some(), "missing result: {}", value);
    assert!(value.get("error").is_none());
    value["result"].clone()
}

fn error_message(operation: &str, args: Value) -> String {
    let value = envelope(operation, args);
    assert_eq!(value["ok"], false, "expected error: {}", value);
    assert!(value.get("result").is_none());
    assert!(value.get("error").is_some());
    value["error"].as_str().expect("error string").to_string()
}

fn push_leb_u32(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn wasm_with_embedded_manifest(payload: &str) -> Vec<u8> {
    let name = "xfetch:manifest";
    let mut section = Vec::new();
    push_leb_u32(&mut section, name.len() as u32);
    section.extend_from_slice(name.as_bytes());
    section.extend_from_slice(payload.as_bytes());

    let mut wasm = MINIMAL_WASM.to_vec();
    wasm.push(0);
    push_leb_u32(&mut wasm, section.len() as u32);
    wasm.extend_from_slice(&section);
    wasm
}

fn serve_once(body: Vec<u8>) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let addr = listener.local_addr().expect("test server address");
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept request");
        let mut request = [0u8; 2048];
        let _ = stream.read(&mut request);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/wasm\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .expect("write headers");
        stream.write_all(&body).expect("write body");
        stream.flush().expect("flush response");
    });
    (format!("http://{}/artifact.wasm", addr), handle)
}

// Successful and failed envelopes have the documented shape.
#[test]
fn envelope_shapes_match_the_contract() {
    let success = envelope("name_from_path", json!({ "path": "/tmp/foo.wasm" }));
    assert_eq!(success["ok"], true);
    assert_eq!(success["result"]["name"], "foo");
    assert!(success.get("error").is_none());

    let failure = envelope("does_not_exist", json!({}));
    assert_eq!(failure["protocol"], PROTOCOL);
    assert_eq!(failure["ok"], false);
    assert!(failure.get("result").is_none());
    assert!(
        failure["error"]
            .as_str()
            .expect("error")
            .contains("unknown runtime operation 'does_not_exist'")
    );
}

// Provider request detection works for known and unknown versions.
#[test]
fn provider_detection_accepts_runtime_envelopes_only() {
    assert!(is_provider_request(
        r#"{"protocol":"xfetch-runtime/1","operation":"detect","args":{}}"#
    ));
    assert!(is_provider_request(r#"{"protocol":"xfetch-runtime/2"}"#));
    assert!(!is_provider_request(
        r#"{"version":1,"kind":"layer","layer":"wasm","operation":"command"}"#
    ));
    assert!(!is_provider_request("not json"));

    let raw = handle(r#"{"protocol":"xfetch-runtime/2","operation":"detect"}"#);
    let value: Value = serde_json::from_str(&raw).expect("response");
    assert_eq!(value["ok"], false);
    assert!(
        value["error"]
            .as_str()
            .expect("error")
            .contains("unsupported runtime protocol")
    );
}

// Detect classifies core modules, components, missing and non-wasm files.
#[test]
fn detect_classifies_artifacts() {
    let dir = temp_dir("detect");
    let core = write_wasm(&dir, "core");
    let component = dir.join("component.wasm");
    fs::write(&component, COMPONENT_HEADER).expect("write component");
    let text = dir.join("plain.txt");
    fs::write(&text, b"not wasm").expect("write text");

    let result = ok_result("detect", json!({ "path": core.display().to_string() }));
    assert_eq!(result, json!({ "handles": true, "kind": "core-module" }));

    let result = ok_result("detect", json!({ "path": component.display().to_string() }));
    assert_eq!(result, json!({ "handles": true, "kind": "component" }));

    let result = ok_result("detect", json!({ "path": text.display().to_string() }));
    assert_eq!(result, json!({ "handles": false, "kind": Value::Null }));

    let result = ok_result(
        "detect",
        json!({ "path": dir.join("missing.wasm").display().to_string() }),
    );
    assert_eq!(result, json!({ "handles": false, "kind": Value::Null }));

    let error = error_message("detect", json!({}));
    assert!(
        error.contains("invalid arguments for 'detect'"),
        "{}",
        error
    );
    let _ = fs::remove_dir_all(&dir);
}

// Non-wasm artifacts are reported as not handled.
#[test]
fn describe_non_wasm_reports_no_handles() {
    let dir = temp_dir("describe-non-wasm");
    let text = dir.join("plain.txt");
    fs::write(&text, b"not wasm").expect("write text");
    let result = ok_result("describe", json!({ "path": text.display().to_string() }));
    assert_eq!(
        result,
        json!({
            "handles": false,
            "runtime": "wasm",
            "manifest_source": Value::Null,
            "info": Value::Null,
        })
    );
    let _ = fs::remove_dir_all(&dir);
}

// A wasm file without a manifest reports the deny-by-default summary.
#[test]
fn describe_default_manifest_matches_addon_entry() {
    let dir = temp_dir("describe-default");
    let wasm = write_wasm(&dir, "plain");
    let result = ok_result("describe", json!({ "path": wasm.display().to_string() }));
    assert_eq!(result["handles"], true);
    assert_eq!(result["runtime"], "wasm");
    assert_eq!(result["manifest_source"], "default");
    let info = &result["info"];
    assert_eq!(info["name"], Value::Null);
    assert_eq!(info["version"], Value::Null);
    assert_eq!(info["description"], Value::Null);
    assert_eq!(info["kind"], Value::Null);
    assert_eq!(info["runtime_hint"], Value::Null);
    assert_eq!(info["timeout_ms"], 30_000);
    assert_eq!(info["capability_lines"], json!([NO_MANIFEST_LINE]));
    assert_eq!(info["limits_line"], Value::Null);
    let _ = fs::remove_dir_all(&dir);
}

// Sidecar manifests expose fields, capability lines and the limits line.
#[test]
fn describe_sidecar_manifest_matches_addon_entry() {
    let dir = temp_dir("describe-sidecar");
    let wasm = write_wasm(&dir, "weather");
    fs::write(
        dir.join("weather.json"),
        r#"{
            "manifest_version": 1,
            "name": "weather",
            "version": "1.2.3",
            "description": "Weather lines",
            "kind": "info_provider",
            "runtime": "core",
            "capabilities": {
                "http": { "allow": ["https://wttr.in/*", "https://example.com/*"] },
                "exec": { "allow": ["curl"] },
                "fs": [
                    "~/.config/xfetch",
                    { "host": "~/.cache/xfetch", "guest": "/data", "mode": "rw" }
                ],
                "env": ["HOME"],
                "args": true
            },
            "limits": {
                "timeout_ms": 5000,
                "memory_mb": 64,
                "output_kb": 128,
                "host_call_kb": 64
            }
        }"#,
    )
    .expect("write manifest");

    let result = ok_result("describe", json!({ "path": wasm.display().to_string() }));
    assert_eq!(result["handles"], true);
    assert_eq!(result["runtime"], "wasm");
    assert_eq!(result["manifest_source"], "sidecar");
    let info = &result["info"];
    assert_eq!(info["name"], "weather");
    assert_eq!(info["version"], "1.2.3");
    assert_eq!(info["description"], "Weather lines");
    assert_eq!(info["kind"], "info_provider");
    assert_eq!(info["runtime_hint"], "core");
    assert_eq!(info["timeout_ms"], 5000);
    assert_eq!(
        info["capability_lines"],
        json!([
            "HTTP allow: https://wttr.in/*, https://example.com/*",
            "Exec allow: curl",
            "Filesystem: ~/.config/xfetch (read-only), ~/.cache/xfetch -> /data (Rw)",
            "Environment: HOME",
            "Args: allowed"
        ])
    );
    assert_eq!(
        info["limits_line"],
        "timeout 5000 ms, memory 64 MiB, output 128 KiB, host calls 64 KiB"
    );
    let _ = fs::remove_dir_all(&dir);
}

// Empty capabilities render as none/denied and normalized default limits.
#[test]
fn describe_manifest_without_capabilities_uses_none_and_defaults() {
    let dir = temp_dir("describe-empty");
    let wasm = write_wasm(&dir, "empty");
    fs::write(dir.join("empty.json"), "{}").expect("write manifest");
    let result = ok_result("describe", json!({ "path": wasm.display().to_string() }));
    assert_eq!(result["manifest_source"], "sidecar");
    let info = &result["info"];
    assert_eq!(info["timeout_ms"], 30_000);
    assert_eq!(
        info["capability_lines"],
        json!([
            "HTTP allow: none",
            "Exec allow: none",
            "Filesystem: none",
            "Environment: none",
            "Args: denied"
        ])
    );
    assert_eq!(
        info["limits_line"],
        "timeout 30000 ms, memory 256 MiB, output 4096 KiB, host calls 4096 KiB"
    );
    let _ = fs::remove_dir_all(&dir);
}

// Embedded manifests are discovered without a sidecar.
#[test]
fn describe_embedded_manifest_is_recognized() {
    let dir = temp_dir("describe-embedded");
    let wasm = dir.join("embedded.wasm");
    fs::write(&wasm, wasm_with_embedded_manifest(r#"{"name":"embedded"}"#)).expect("write wasm");
    let result = ok_result("describe", json!({ "path": wasm.display().to_string() }));
    assert_eq!(result["handles"], true);
    assert_eq!(result["manifest_source"], "embedded");
    assert_eq!(result["info"]["name"], "embedded");
    let _ = fs::remove_dir_all(&dir);
}

// A malformed sidecar is a hard error.
#[test]
fn describe_malformed_sidecar_is_an_error() {
    let dir = temp_dir("describe-bad");
    let wasm = write_wasm(&dir, "broken");
    fs::write(dir.join("broken.json"), "{ not json").expect("write manifest");
    let error = error_message("describe", json!({ "path": wasm.display().to_string() }));
    assert!(error.contains("Invalid manifest"), "{}", error);
    let _ = fs::remove_dir_all(&dir);
}

// Execute validates base64, kind and the artifact header before running.
#[test]
fn execute_rejects_invalid_arguments_and_non_wasm_files() {
    let dir = temp_dir("execute-bad");
    let wasm = write_wasm(&dir, "plain");
    let request = base64::engine::general_purpose::STANDARD.encode(b"{}");

    let error = error_message(
        "execute",
        json!({
            "path": wasm.display().to_string(),
            "kind": "plugin",
            "request_base64": "not base64!",
            "timeout_ms": Value::Null,
        }),
    );
    assert!(error.contains("invalid request_base64"), "{}", error);

    let error = error_message(
        "execute",
        json!({
            "path": wasm.display().to_string(),
            "kind": "nonsense",
            "request_base64": request,
            "timeout_ms": Value::Null,
        }),
    );
    assert!(error.contains("invalid guest kind 'nonsense'"), "{}", error);

    let text = dir.join("plain.txt");
    fs::write(&text, b"not wasm").expect("write text");
    let error = error_message(
        "execute",
        json!({
            "path": text.display().to_string(),
            "kind": "plugin",
            "request_base64": request,
            "timeout_ms": Value::Null,
        }),
    );
    assert!(
        error.contains("does not look like a WebAssembly binary"),
        "{}",
        error
    );
    let _ = fs::remove_dir_all(&dir);
}

// Name derivation strips wasm extensions, queries and fragments.
#[test]
fn name_from_path_derives_names() {
    let result = ok_result(
        "name_from_path",
        json!({ "path": "https://example.com/releases/foo.wasm?download=1" }),
    );
    assert_eq!(result, json!({ "name": "foo" }));

    let result = ok_result("name_from_path", json!({ "path": "/tmp/.wasm" }));
    assert_eq!(result, json!({ "name": Value::Null }));
}

// Local installs verify the digest and reject path-like names.
#[test]
fn install_file_installs_and_validates() {
    let dir = temp_dir("install-file");
    let artifact = write_wasm(&dir, "xfetch-plugin-sample");
    let dest = dir.join("plugins");
    let hash = sha256_hex(MINIMAL_WASM);

    let result = ok_result(
        "install_file",
        json!({
            "artifact": artifact.display().to_string(),
            "sha256": hash,
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
            "name": "sample",
            "label": "plugin",
        }),
    );
    assert_eq!(result, json!({ "installed": true }));
    assert_eq!(
        fs::read(dest.join("xfetch-plugin-sample.wasm")).expect("read installed"),
        MINIMAL_WASM
    );

    let wrong = "0".repeat(64);
    let error = error_message(
        "install_file",
        json!({
            "artifact": artifact.display().to_string(),
            "sha256": wrong,
            "dest_dir": dir.join("bad").display().to_string(),
            "prefix": "xfetch-plugin-",
            "name": "sample",
            "label": "plugin",
        }),
    );
    assert!(error.contains("SHA-256 mismatch"), "{}", error);
    assert!(!dir.join("bad").join("xfetch-plugin-sample.wasm").exists());

    let error = error_message(
        "install_file",
        json!({
            "artifact": artifact.display().to_string(),
            "sha256": Value::Null,
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
            "name": "../evil",
            "label": "plugin",
        }),
    );
    assert!(error.contains("path separators"), "{}", error);
    let _ = fs::remove_dir_all(&dir);
}

// Downloads require a checksum before any network request.
#[test]
fn download_install_requires_a_checksum() {
    let dir = temp_dir("download-unverified");
    let dest = dir.join("plugins");
    let error = error_message(
        "download_install",
        json!({
            "url": "http://127.0.0.1:9/artifact.wasm",
            "manifest": Value::Null,
            "sha256": Value::Null,
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
            "name": "remote",
            "label": "plugin",
        }),
    );
    assert!(error.contains("no SHA-256 checksum"), "{}", error);
    assert!(!dest.exists());
    let _ = fs::remove_dir_all(&dir);
}

// Downloads install the artifact and persist the manifest sidecar.
#[test]
fn download_install_installs_verified_artifact() {
    let body = MINIMAL_WASM.to_vec();
    let (url, server) = serve_once(body.clone());
    let hash = sha256_hex(&body);
    let dir = temp_dir("download-ok");
    let dest = dir.join("plugins");

    let result = ok_result(
        "download_install",
        json!({
            "url": url,
            "manifest": { "manifest_version": 1, "name": "remote" },
            "sha256": hash,
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
            "name": "remote",
            "label": "plugin",
        }),
    );
    server.join().expect("server");
    assert_eq!(result, json!({ "installed": true }));
    assert_eq!(
        fs::read(dest.join("xfetch-plugin-remote.wasm")).expect("read installed"),
        body
    );
    let sidecar: Value = serde_json::from_slice(
        &fs::read(dest.join("xfetch-plugin-remote.json")).expect("read sidecar"),
    )
    .expect("sidecar JSON");
    assert_eq!(sidecar["name"], "remote");
    assert_eq!(sidecar["sha256"], hash);
    let _ = fs::remove_dir_all(&dir);
}

// Source installs handle wasm directories and ignore native crates.
#[test]
fn install_source_handles_wasm_and_skips_native_sources() {
    let dir = temp_dir("install-source");
    let source = dir.join("source");
    fs::create_dir_all(&source).expect("create source");
    fs::write(source.join("chosen.wasm"), MINIMAL_WASM).expect("write wasm");
    fs::write(
        source.join("xfetch-plugin.json"),
        r#"{ "artifact": "chosen.wasm" }"#,
    )
    .expect("write manifest");
    let dest = dir.join("plugins");

    let result = ok_result(
        "install_source",
        json!({
            "dir": source.display().to_string(),
            "label": "plugin",
            "name": "sample",
            "sha256": Value::Null,
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
        }),
    );
    assert_eq!(result, json!({ "handled": true }));
    assert_eq!(
        fs::read(dest.join("xfetch-plugin-sample.wasm")).expect("read installed"),
        MINIMAL_WASM
    );

    let native = dir.join("native");
    fs::create_dir_all(&native).expect("create native dir");
    fs::write(native.join("Cargo.toml"), "[package]\nname = \"foo\"").expect("write cargo");
    let result = ok_result(
        "install_source",
        json!({
            "dir": native.display().to_string(),
            "label": "plugin",
            "name": "foo",
            "sha256": Value::Null,
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
        }),
    );
    assert_eq!(result, json!({ "handled": false }));
    let _ = fs::remove_dir_all(&dir);
}

// Prebuilt resolution returns found false offline for unsupported inputs.
#[test]
fn prebuilt_resolve_reports_not_found_for_unsupported_repos() {
    let result = ok_result(
        "prebuilt_resolve",
        json!({
            "kind": "layer",
            "repo": "https://gitlab.com/owner/repo",
            "reference": "main",
            "path": ".",
        }),
    );
    assert_eq!(result, json!({ "found": false }));

    let result = ok_result(
        "prebuilt_resolve",
        json!({
            "kind": "layer",
            "repo": "https://github.com/owner/repo",
            "reference": "main",
            "path": "  ",
        }),
    );
    assert_eq!(result, json!({ "found": false }));

    let error = error_message(
        "prebuilt_resolve",
        json!({
            "kind": "layer",
            "repo": "https://github.com/owner/repo",
            "reference": "main",
            "path": "../escape",
        }),
    );
    assert!(error.contains("Invalid catalog path"), "{}", error);

    let error = error_message(
        "prebuilt_resolve",
        json!({
            "kind": "other",
            "repo": "https://github.com/owner/repo",
            "reference": "main",
            "path": ".",
        }),
    );
    assert!(error.contains("invalid addon kind 'other'"), "{}", error);
}

// Prebuilt installs download, verify and apply the SHA-256 override.
#[test]
fn prebuilt_install_downloads_and_verifies() {
    let body = MINIMAL_WASM.to_vec();
    let (url, server) = serve_once(body.clone());
    let hash = sha256_hex(&body);
    let dir = temp_dir("prebuilt-install");
    let dest = dir.join("plugins");

    let result = ok_result(
        "prebuilt_install",
        json!({
            "artifact": {
                "url": url,
                "sha256": hash,
                "manifest": { "manifest_version": 1, "name": "prebuilt" },
            },
            "name": "prebuilt",
            "label": "plugin",
            "sha256_override": Value::Null,
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
        }),
    );
    server.join().expect("server");
    assert_eq!(result, json!({ "installed": true }));
    assert_eq!(
        fs::read(dest.join("xfetch-plugin-prebuilt.wasm")).expect("read installed"),
        body
    );

    let error = error_message(
        "prebuilt_install",
        json!({
            "artifact": {
                "url": "http://127.0.0.1:9/artifact.wasm",
                "sha256": hash,
                "manifest": { "name": "prebuilt" },
            },
            "name": "prebuilt",
            "label": "plugin",
            "sha256_override": "not-hex",
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
        }),
    );
    assert!(error.contains("64-character SHA-256"), "{}", error);
    let _ = fs::remove_dir_all(&dir);
}

// A valid override that does not match the bytes is refused.
#[test]
fn prebuilt_install_honors_sha256_override() {
    let body = MINIMAL_WASM.to_vec();
    let (url, server) = serve_once(body);
    let hash = sha256_hex(MINIMAL_WASM);
    let wrong = "0".repeat(64);
    let dir = temp_dir("prebuilt-override");
    let dest = dir.join("plugins");

    let error = error_message(
        "prebuilt_install",
        json!({
            "artifact": {
                "url": url,
                "sha256": hash,
                "manifest": { "name": "prebuilt" },
            },
            "name": "prebuilt",
            "label": "plugin",
            "sha256_override": wrong,
            "dest_dir": dest.display().to_string(),
            "prefix": "xfetch-plugin-",
        }),
    );
    server.join().expect("server");
    assert!(error.contains("SHA-256 mismatch"), "{}", error);
    assert!(!dest.join("xfetch-plugin-prebuilt.wasm").exists());
    let _ = fs::remove_dir_all(&dir);
}
