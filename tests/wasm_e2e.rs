//! End-to-end tests for the wasm layer binary and runtime provider.
//!
//! Fixtures are compiled from WAT at test time, so the suite needs no wasm
//! toolchain and no checked-in binaries. Layer tests drive
//! `xfetch-layer-wasm` with the JSON layer protocol; provider tests drive the
//! private `xfetch-runtime/1` protocol. Both exercise header detection, the
//! WASI stdio protocol, host calls, capability denial and the epoch timeout.

use base64::Engine as _;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use xfetch_layer_api::{LayerDescription, LayerRequest, LayerResponse};
use xfetch_wasm_runtime::{GuestKind, WIT, provider};

struct RawRun {
    output: std::process::Output,
    elapsed: Duration,
}

/// Scratch directory unique to one test process.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xfetch-wasm-e2e-{}-{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// Compiles WAT text and writes it as `<dir>/<name>.wasm`.
fn write_fixture(dir: &Path, name: &str, wat_source: &str) -> PathBuf {
    let bytes = wat::parse_str(wat_source).expect("compile fixture");
    let path = dir.join(format!("{}.wasm", name));
    fs::write(&path, bytes).expect("write fixture");
    path
}

fn run_raw(input: &[u8]) -> RawRun {
    let started = Instant::now();
    let mut child = Command::new(env!("CARGO_BIN_EXE_xfetch-layer-wasm"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn layer binary");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input)
        .expect("write request");
    let output = child.wait_with_output().expect("wait for layer binary");
    RawRun {
        output,
        elapsed: started.elapsed(),
    }
}

fn run_layer(request: &LayerRequest) -> RawRun {
    let input = serde_json::to_vec(request).expect("serialize layer request");
    run_raw(&input)
}

fn layer_response(run: &RawRun) -> LayerResponse {
    serde_json::from_slice(&run.output.stdout).unwrap_or_else(|err| {
        panic!(
            "invalid layer response JSON: {}\nstdout: {}\nstderr: {}",
            err,
            String::from_utf8_lossy(&run.output.stdout),
            String::from_utf8_lossy(&run.output.stderr)
        )
    })
}

fn wasm_command(argv: &[&str]) -> LayerRequest {
    LayerRequest::command(
        "wasm",
        "wasm",
        argv.iter().map(|arg| arg.to_string()).collect(),
    )
}

fn run_provider(operation: &str, args: Value) -> (bool, Value) {
    let request = json!({
        "protocol": provider::PROTOCOL,
        "operation": operation,
        "args": args,
    });
    let run = run_raw(request.to_string().as_bytes());
    assert!(
        run.output.status.success(),
        "provider must exit 0, stderr: {}",
        String::from_utf8_lossy(&run.output.stderr)
    );
    let response: Value = serde_json::from_slice(&run.output.stdout).unwrap_or_else(|err| {
        panic!(
            "provider stdout must be one JSON object: {}\nstdout: {}\nstderr: {}",
            err,
            String::from_utf8_lossy(&run.output.stdout),
            String::from_utf8_lossy(&run.output.stderr)
        )
    });
    assert_eq!(response["protocol"], provider::PROTOCOL);
    (run.output.status.success(), response)
}

/// Runs `xfetch wasm run` through the layer protocol and returns
/// (success, stdout, stderr, elapsed).
fn run_guest(path: &Path, request: &str, timeout_secs: u64) -> (bool, String, String, Duration) {
    let timeout = timeout_secs.to_string();
    let request = wasm_command(&[
        "run",
        path.to_str().expect("utf-8 path"),
        "--request",
        request,
        "--timeout",
        &timeout,
    ]);
    let run = run_layer(&request);
    let response = layer_response(&run);
    (
        response.exit_code == 0,
        response.stdout,
        response.stderr,
        run.elapsed,
    )
}

/// Escapes a Rust string for a WAT text-format string literal.
fn wat_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A WASI command that ignores stdin and writes a fixed JSON response.
fn writer_wat(response: &str) -> String {
    format!(
        r#"(module
            (import "wasi_snapshot_preview1" "fd_write"
                (func $fd_write (param i32 i32 i32 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 100) "{response}")
            (func (export "_start")
                (i32.store (i32.const 0) (i32.const 100))
                (i32.store (i32.const 4) (i32.const {len}))
                (drop (call $fd_write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8)))))"#,
        response = wat_string(response),
        len = response.len()
    )
}

// Core module writes a JSON response through the layer run command.
#[test]
fn layer_run_core_module_writes_json_response() {
    let dir = scratch("writer");
    let path = write_fixture(&dir, "writer", &writer_wat(r#"{"lines":["from-wasm"]}"#));

    let run = run_layer(&wasm_command(&[
        "run",
        path.to_str().expect("utf-8 path"),
        "--request",
        "{}",
        "--timeout",
        "10",
    ]));
    let response = layer_response(&run);

    assert_eq!(response.exit_code, 0, "guest failed: {}", response.stderr);
    assert!(run.output.status.success());
    assert_eq!(response.stdout.trim(), r#"{"lines":["from-wasm"]}"#);
    assert!(response.stdout.ends_with('\n'));
    let _ = fs::remove_dir_all(&dir);
}

// Inspect through the layer reports the sidecar manifest and limits.
#[test]
fn layer_inspect_returns_manifest_report() {
    let dir = scratch("manifest");
    let path = write_fixture(&dir, "writer", &writer_wat(r#"{"lines":["ok"]}"#));
    fs::write(
        dir.join("writer.json"),
        r#"{
            "manifest_version": 1,
            "name": "writer",
            "kind": "info_provider",
            "limits": { "timeout_ms": 5000, "memory_mb": 32 }
        }"#,
    )
    .expect("write manifest");

    let run = run_layer(&wasm_command(&[
        "inspect",
        path.to_str().expect("utf-8 path"),
        "--json",
    ]));
    let response = layer_response(&run);
    assert_eq!(response.exit_code, 0, "inspect failed: {}", response.stderr);
    assert!(run.output.status.success());

    let report: Value = serde_json::from_str(&response.stdout).expect("inspect JSON");
    assert_eq!(report["kind"], "core-module");
    assert_eq!(report["manifest_source"], "sidecar");
    assert_eq!(report["manifest"]["limits"]["memory_mb"], 32);
    assert_eq!(report["manifest"]["kind"], "info_provider");
    let _ = fs::remove_dir_all(&dir);
}

// Runaway guests are interrupted by the epoch timeout.
#[test]
fn layer_run_infinite_loop_is_interrupted_by_the_timeout() {
    let dir = scratch("timeout");
    let path = write_fixture(
        &dir,
        "spin",
        r#"(module
            (memory (export "memory") 1)
            (func (export "_start")
                (loop $forever (br $forever))))"#,
    );

    let (success, _, stderr, elapsed) = run_guest(&path, "{}", 1);

    assert!(!success, "runaway guest must be killed");
    assert!(
        stderr.contains("timeout"),
        "expected a timeout error, got: {}",
        stderr
    );
    assert!(
        elapsed < Duration::from_secs(10),
        "timeout took too long: {:?}",
        elapsed
    );
    let _ = fs::remove_dir_all(&dir);
}

// Host-call denials are returned to the guest as structured JSON errors.
#[test]
fn layer_run_host_call_denial_is_returned_to_the_guest() {
    let dir = scratch("hostcall");
    let args = r#"{"url":"https://denied.example/"}"#;
    let wat_source = format!(
        r#"(module
            (import "wasi_snapshot_preview1" "fd_write"
                (func $fd_write (param i32 i32 i32 i32) (result i32)))
            (import "xfetch" "host_call"
                (func $host_call (param i32 i32 i32 i32) (result i64)))
            (memory (export "memory") 1)
            (global $bump (mut i32) (i32.const 4096))
            (data (i32.const 100) "http")
            (data (i32.const 200) "{args}")
            (func (export "xfetch_alloc") (param $size i32) (result i32)
                (local $ptr i32)
                (local.set $ptr (global.get $bump))
                (global.set $bump (i32.add (global.get $bump) (local.get $size)))
                (local.get $ptr))
            (func (export "_start")
                (local $packed i64) (local $ptr i32) (local $len i32)
                (local.set $packed
                    (call $host_call
                        (i32.const 100) (i32.const 4)
                        (i32.const 200) (i32.const {args_len})))
                (local.set $ptr (i32.wrap_i64 (local.get $packed)))
                (local.set $len (i32.wrap_i64 (i64.shr_u (local.get $packed) (i64.const 32))))
                (i32.store (i32.const 0) (local.get $ptr))
                (i32.store (i32.const 4) (local.get $len))
                (drop (call $fd_write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8)))))"#,
        args = wat_string(args),
        args_len = args.len()
    );

    let path = write_fixture(&dir, "hostcall", &wat_source);
    let (success, stdout, stderr, _) = run_guest(&path, "{}", 10);

    assert!(success, "guest failed: {}", stderr);
    let response: Value = serde_json::from_str(stdout.trim()).expect("JSON response");
    assert_eq!(response["ok"], false);
    assert_eq!(response["error"]["kind"], "denied");
    let _ = fs::remove_dir_all(&dir);
}

// A missing _start export reports a clear diagnostic.
#[test]
fn layer_run_missing_start_export_reports_a_clear_error() {
    let dir = scratch("nostart");
    let path = write_fixture(
        &dir,
        "lib",
        r#"(module
            (memory (export "memory") 1)
            (func (export "not_start")))"#,
    );

    let (success, _, stderr, _) = run_guest(&path, "{}", 5);

    assert!(!success);
    assert!(
        stderr.contains("_start"),
        "expected a _start diagnostic, got: {}",
        stderr
    );
    let _ = fs::remove_dir_all(&dir);
}

// Inspect rejects non-wasm files with a non-zero layer exit code.
#[test]
fn layer_inspect_rejects_non_wasm_files() {
    let dir = scratch("badfile");
    let path = dir.join("not-wasm.bin");
    fs::write(&path, b"#!/bin/sh\necho nope\n").expect("write file");

    let run = run_layer(&wasm_command(&[
        "inspect",
        path.to_str().expect("utf-8 path"),
    ]));
    let response = layer_response(&run);

    assert_ne!(response.exit_code, 0);
    assert!(!run.output.status.success());
    assert!(
        response.stderr.contains("not a WebAssembly binary"),
        "unexpected error: {}",
        response.stderr
    );
    let _ = fs::remove_dir_all(&dir);
}

// Describe exposes name, version, usage and the three command entries.
#[test]
fn layer_describe_returns_metadata() {
    let run = run_layer(&LayerRequest::describe("wasm", None));
    assert!(run.output.status.success());
    let description: LayerDescription =
        serde_json::from_slice(&run.output.stdout).expect("describe JSON");
    assert_eq!(description.name, "wasm");
    assert_eq!(description.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(description.kind, "layer");
    assert_eq!(
        description.description,
        "WebAssembly guest runtime and tooling for xfetch"
    );
    assert_eq!(description.usage, "xfetch wasm [inspect|run|wit]");
    let names: Vec<&str> = description
        .commands
        .iter()
        .map(|command| command.name.as_str())
        .collect();
    assert_eq!(names, vec!["inspect", "run", "wit"]);
    assert!(description.hooks.is_empty());
    assert!(description.options.is_empty());
}

// Help and wit commands answer through the layer protocol.
#[test]
fn layer_help_and_wit_commands() {
    let help = run_layer(&wasm_command(&["--help"]));
    let response = layer_response(&help);
    assert_eq!(response.exit_code, 0);
    assert!(response.stdout.contains("Usage: xfetch wasm <COMMAND>"));
    assert!(response.stdout.contains("inspect"));

    let wit = run_layer(&wasm_command(&["wit"]));
    let response = layer_response(&wit);
    assert_eq!(response.exit_code, 0);
    assert_eq!(response.stdout, WIT);
}

// Provider detect, describe and execute round trip without extra stdout.
#[test]
fn provider_detect_describe_and_execute_round_trip() {
    let dir = scratch("provider");
    let guest_response = r#"{"lines":["provider"]}"#;
    let path = write_fixture(&dir, "writer", &writer_wat(guest_response));
    let path_str = path.to_str().expect("utf-8 path").to_string();

    let (_, detect) = run_provider("detect", json!({ "path": path_str }));
    assert_eq!(detect["ok"], true);
    assert_eq!(detect["result"]["handles"], true);
    assert_eq!(detect["result"]["kind"], "core-module");

    let (_, describe) = run_provider("describe", json!({ "path": path_str }));
    assert_eq!(describe["ok"], true);
    assert_eq!(describe["result"]["handles"], true);
    assert_eq!(describe["result"]["runtime"], "wasm");
    assert_eq!(describe["result"]["manifest_source"], "default");
    assert_eq!(
        describe["result"]["info"]["capability_lines"],
        json!(["No manifest: HTTP, exec, filesystem, environment and args are denied by default."])
    );

    let request = base64::engine::general_purpose::STANDARD.encode(b"{}");
    let (_, execute) = run_provider(
        "execute",
        json!({
            "path": path_str,
            "kind": "plugin",
            "request_base64": request,
            "timeout_ms": 10_000,
        }),
    );
    assert_eq!(execute["ok"], true);
    let encoded = execute["result"]["stdout_base64"]
        .as_str()
        .expect("stdout_base64");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("decode stdout");
    assert_eq!(String::from_utf8(bytes).expect("utf-8"), guest_response);
    let _ = fs::remove_dir_all(&dir);
}

// Provider errors are encoded in JSON and still exit with status 0.
#[test]
fn provider_errors_exit_zero_with_error_envelope() {
    let (success, response) = run_provider("does_not_exist", json!({}));
    assert!(success);
    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .expect("error")
            .contains("unknown runtime operation")
    );

    let request = json!({ "protocol": "xfetch-runtime/1", "operation": "detect" });
    let run = run_raw(request.to_string().as_bytes());
    assert!(run.output.status.success());
    let response: Value = serde_json::from_slice(&run.output.stdout).expect("provider JSON");
    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .expect("error")
            .contains("invalid arguments")
    );
}

// Guest kind parsing is exposed for library consumers.
#[test]
fn guest_kind_parsing_is_stable() {
    assert_eq!(GuestKind::parse("layer"), Some(GuestKind::Layer));
    assert_eq!(GuestKind::parse_or_plugin("unknown"), GuestKind::Plugin);
}
