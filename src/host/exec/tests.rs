use super::*;
use crate::host::{HostContext, HostErrorKind};
use crate::manifest::Manifest;
use crate::policy::Policy;
use std::time::{Duration, Instant};

fn context(json: &str) -> HostContext {
    let manifest: Manifest = serde_json::from_str(json).expect("manifest");
    HostContext {
        policy: Policy::from_manifest(&manifest),
        deadline: Instant::now() + Duration::from_secs(5),
        name: "test".to_string(),
        kind: crate::GuestKind::Plugin,
    }
}

// Denied program is rejected.
#[test]
fn denied_program_is_rejected() {
    let ctx = context("{}");
    let err = run(&json!({ "program": "curl" }), &ctx).expect_err("denied");
    assert_eq!(err.kind, HostErrorKind::Denied);
}

#[cfg(unix)]
// Allowlisted program returns output.
#[test]
fn allowlisted_program_returns_output() {
    let ctx = context(r#"{ "capabilities": { "exec": { "allow": ["echo"] } } }"#);
    let value = run(&json!({ "program": "echo", "args": ["hello"] }), &ctx).expect("run");
    assert_eq!(value["code"], 0);
    let stdout = crate::host::parse_bytes(&value, "stdout_base64")
        .expect("decode")
        .unwrap_or_default();
    assert_eq!(String::from_utf8_lossy(&stdout).trim(), "hello");
}

/// `echo` is a cmd builtin, not an executable, so the Windows
/// counterpart goes through `cmd /c`.
#[cfg(windows)]
// Allowlisted program returns output.
#[test]
fn allowlisted_program_returns_output() {
    let ctx = context(r#"{ "capabilities": { "exec": { "allow": ["cmd"] } } }"#);
    let value = run(
        &json!({ "program": "cmd", "args": ["/c", "echo", "hello"] }),
        &ctx,
    )
    .expect("run");
    assert_eq!(value["code"], 0);
    let stdout = crate::host::parse_bytes(&value, "stdout_base64")
        .expect("decode")
        .unwrap_or_default();
    assert_eq!(String::from_utf8_lossy(&stdout).trim(), "hello");
}

/// Windows allows `cmd.exe` for an allowlist entry written as `cmd`, and
/// seeds SystemRoot so child programs can resolve system paths.
#[cfg(windows)]
#[test]
fn windows_exe_allowlist_and_system_env() {
    let ctx = context(r#"{ "capabilities": { "exec": { "allow": ["cmd"] } } }"#);
    let value = run(
        &json!({ "program": "cmd.exe", "args": ["/c", "echo", "%SystemRoot%"] }),
        &ctx,
    )
    .expect("run");
    assert_eq!(value["code"], 0);
    let stdout = crate::host::parse_bytes(&value, "stdout_base64")
        .expect("decode")
        .unwrap_or_default();
    let text = String::from_utf8_lossy(&stdout);
    assert!(
        text.to_ascii_lowercase().contains(r"c:\windows"),
        "expected SystemRoot, got: {text}"
    );
}
