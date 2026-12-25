use super::*;
use xfetch_layer_api::{AdminInfo, LayerRequest};

fn handle_request(request: &LayerRequest) -> Reply {
    let input = serde_json::to_string(request).expect("serialize request");
    handle(&input).expect("layer reply")
}

fn response(reply: Reply) -> LayerResponse {
    match reply {
        Reply::Response(response) => response,
        Reply::Description(other) => panic!("expected response, got {:?}", other),
    }
}

fn temp_file(tag: &str, bytes: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xfetch-wasm-layer-test-{}-{}",
        tag,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("artifact.wasm");
    std::fs::write(&path, bytes).expect("write fixture");
    path
}

// Describe advertises the layer identity, usage and command table.
#[test]
fn describe_advertises_identity_and_commands() {
    let request = LayerRequest::describe(
        "wasm",
        Some(AdminInfo {
            name: "wasm".to_string(),
            version: "0.1.0".to_string(),
            description: SUMMARY.to_string(),
        }),
    );
    let Reply::Description(description) = handle_request(&request) else {
        panic!("expected description");
    };
    assert_eq!(description.name, "wasm");
    assert_eq!(description.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(description.kind, "layer");
    assert_eq!(description.description, SUMMARY);
    assert_eq!(description.usage, USAGE);
    let names: Vec<&str> = description
        .commands
        .iter()
        .map(|command| command.name.as_str())
        .collect();
    assert_eq!(names, vec!["inspect", "run", "wit"]);
    assert!(description.hooks.is_empty());
    assert!(description.options.is_empty());
}

// Help is returned for empty argv as well as explicit help flags and words.
#[test]
fn help_is_returned_for_empty_and_help_argv() {
    for argv in [
        vec![],
        vec!["--help".to_string()],
        vec!["-h".to_string()],
        vec!["help".to_string()],
        vec!["inspect".to_string(), "--help".to_string()],
    ] {
        let reply = response(handle_request(&LayerRequest::command("wasm", "wasm", argv)));
        assert_eq!(reply.exit_code, 0);
        assert!(reply.stdout.contains("Usage: xfetch wasm <COMMAND>"));
        assert!(reply.stdout.contains("inspect <path> [--json]"));
        assert!(reply.stdout.contains("run <path>"));
        assert!(reply.stdout.contains("wit"));
        assert!(reply.stderr.is_empty());
    }
}

// Wit prints the embedded WIT contract verbatim.
#[test]
fn wit_command_prints_the_embedded_wit() {
    let reply = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec!["wit".to_string()],
    )));
    assert_eq!(reply.exit_code, 0);
    assert_eq!(reply.stdout, crate::WIT);
    assert!(reply.stderr.is_empty());
}

// Unknown commands and missing arguments are usage errors.
#[test]
fn unknown_command_and_missing_path_are_usage_errors() {
    let unknown = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec!["nope".to_string()],
    )));
    assert_eq!(unknown.exit_code, 2);
    assert!(unknown.stderr.contains("unknown wasm command 'nope'"));
    assert!(unknown.stdout.is_empty());

    let missing = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec!["inspect".to_string()],
    )));
    assert_eq!(missing.exit_code, 2);
    assert!(missing.stderr.contains("missing <path>"));
}

// Inspect returns the JSON report in stdout without touching the terminal.
#[test]
fn inspect_returns_json_report_in_stdout() {
    let path = temp_file("inspect", b"\0asm\x01\0\0\0");
    let reply = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec![
            "inspect".to_string(),
            path.display().to_string(),
            "--json".to_string(),
        ],
    )));
    assert_eq!(reply.exit_code, 0, "stderr: {}", reply.stderr);
    let report: serde_json::Value = serde_json::from_str(&reply.stdout).expect("report JSON");
    assert_eq!(report["kind"], "core-module");
    assert_eq!(report["manifest_source"], "default");
    let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
}

// Inspect rejects non-wasm files with the legacy diagnostic.
#[test]
fn inspect_rejects_non_wasm_files() {
    let path = temp_file("bad", b"#!/bin/sh\necho nope\n");
    let reply = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec!["inspect".to_string(), path.display().to_string()],
    )));
    assert_eq!(reply.exit_code, 1);
    assert!(reply.stderr.contains("not a WebAssembly binary"));
    let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
}

// Run rejects conflicting request flags and malformed options.
#[test]
fn run_validates_flags() {
    let both = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec![
            "run".to_string(),
            "a.wasm".to_string(),
            "--request".to_string(),
            "{}".to_string(),
            "--request-file".to_string(),
            "req.json".to_string(),
        ],
    )));
    assert_eq!(both.exit_code, 2);
    assert!(
        both.stderr
            .contains("Use either --request or --request_file, not both")
    );

    let missing_path = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec!["run".to_string(), "--request".to_string(), "{}".to_string()],
    )));
    assert_eq!(missing_path.exit_code, 2);
    assert!(missing_path.stderr.contains("missing <path>"));

    let bad_timeout = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec![
            "run".to_string(),
            "a.wasm".to_string(),
            "--timeout".to_string(),
            "soon".to_string(),
        ],
    )));
    assert_eq!(bad_timeout.exit_code, 2);
    assert!(bad_timeout.stderr.contains("invalid value 'soon'"));

    let unknown_option = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec![
            "run".to_string(),
            "a.wasm".to_string(),
            "--nope".to_string(),
        ],
    )));
    assert_eq!(unknown_option.exit_code, 2);
    assert!(unknown_option.stderr.contains("unknown option '--nope'"));
}

// Run reports a missing artifact as an addon failure.
#[test]
fn run_reports_missing_artifact() {
    let missing = std::env::temp_dir().join("xfetch-wasm-layer-missing-file.wasm");
    let _ = std::fs::remove_file(&missing);
    let reply = response(handle_request(&LayerRequest::command(
        "wasm",
        "wasm",
        vec![
            "run".to_string(),
            missing.display().to_string(),
            "--request".to_string(),
            "{}".to_string(),
        ],
    )));
    assert_eq!(reply.exit_code, 1);
    assert!(reply.stderr.contains("Failed to read wasm artifact"));
}

// Hook operations are accepted and return an empty response.
#[test]
fn hooks_return_empty_response() {
    for operation in [LayerOperation::PreFetch, LayerOperation::PostRender] {
        let request = LayerRequest::hook("wasm", operation, None, None, None);
        let reply = response(handle_request(&request));
        assert_eq!(reply.exit_code, 0);
        assert!(reply.stdout.is_empty());
        assert!(reply.stderr.is_empty());
        assert!(reply.config.is_none());
        assert!(reply.lines.is_none());
    }
}

// Invalid layer requests are surfaced as errors.
#[test]
fn invalid_requests_are_rejected() {
    let err = handle("not json").expect_err("invalid");
    assert!(err.contains("invalid layer request"));
    let err = handle(r#"{"version":2,"kind":"layer","layer":"wasm"}"#).expect_err("version");
    assert!(err.contains("unsupported"));
}
