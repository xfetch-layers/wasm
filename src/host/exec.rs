//! Process execution host operation.
//!
//! Only programs matched by the `exec.allow` manifest patterns can run, the
//! environment is cleared and repopulated from the allowlist (on Windows the
//! few system variables required by `CreateProcess` are always seeded), and
//! argv is passed verbatim (no shell is involved at any point). Reuses the
//! shared subprocess machinery so timeouts kill the whole process tree, same
//! as native plugins.

use super::{
    HostCallError, HostCallResult, HostContext, parse_bytes, parse_timeout, require_str, to_base64,
};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Instant;

/// Runs an allowlisted program with the provided stdin and environment.
pub fn run(args: &Value, ctx: &HostContext) -> HostCallResult {
    let program = require_str(args, "program")?;
    if !ctx.policy.exec_allowed(program) {
        return Err(HostCallError::denied(format!(
            "program '{}' is not allowed by the manifest",
            program
        )));
    }

    let argv: Vec<String> = args
        .get("args")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let stdin = parse_bytes(args, "stdin_base64")?;
    let timeout = parse_timeout(args, ctx)?;
    let env = parse_env(args, ctx);

    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let started = Instant::now();
    let output = crate::subprocess::run_cmd_env_with_stdin_timeout(
        Path::new(program),
        &arg_refs,
        Some(&env),
        stdin.as_deref(),
        Some(timeout),
    )
    .ok_or_else(|| execution_error(program, started, timeout))?;

    let cap = ctx.policy.host_call_bytes;
    if output.stdout.len() > cap {
        return Err(HostCallError::too_large(format!(
            "'{}' stdout exceeds the {} KiB host_call limit",
            program,
            cap / 1024
        )));
    }
    if output.stderr.len() > cap {
        return Err(HostCallError::too_large(format!(
            "'{}' stderr exceeds the {} KiB host_call limit",
            program,
            cap / 1024
        )));
    }

    Ok(json!({
        "code": output.status.code().unwrap_or(-1),
        "stdout_base64": to_base64(&output.stdout),
        "stderr_base64": to_base64(&output.stderr),
    }))
}

/// Builds the environment passed to the child: only names present in the
/// manifest `exec.env` allowlist survive. On Windows a few system variables
/// required by `CreateProcess` and common tools are always seeded from the
/// parent unless the guest supplied their own value.
fn parse_env(args: &Value, ctx: &HostContext) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = Vec::new();
    if let Some(map) = args.get("env").and_then(Value::as_object) {
        for (name, value) in map {
            if !ctx.policy.exec_env_allowed(name) {
                continue;
            }
            if let Some(value) = value.as_str() {
                env.push((name.clone(), value.to_string()));
            }
        }
    }
    #[cfg(windows)]
    for name in ["SystemRoot", "SystemDrive", "ComSpec", "PATHEXT", "OS"] {
        let already = env
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(name));
        if !already && let Some(value) = std::env::var_os(name) {
            env.push((name.to_string(), value.to_string_lossy().into_owned()));
        }
    }
    env
}

/// Distinguishes a deadline hit from a spawn failure.
fn execution_error(program: &str, started: Instant, timeout: std::time::Duration) -> HostCallError {
    let elapsed = started.elapsed();
    if elapsed >= timeout.saturating_sub(std::time::Duration::from_millis(100)) {
        HostCallError::timeout(format!("'{}' timed out after {:?}", program, timeout))
    } else {
        HostCallError::failed(format!("failed to start '{}'", program))
    }
}

#[cfg(test)]
mod tests;
