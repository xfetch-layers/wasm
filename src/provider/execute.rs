//! `execute` provider operation: run a guest with raw request bytes.

use super::args::parse;
use crate::GuestKind;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Deserialize)]
struct ExecuteArgs {
    path: String,
    kind: String,
    request_base64: String,
    #[serde(default)]
    timeout_ms: Option<u64>,
}

pub(super) fn run(raw_args: &Value) -> Result<Value, String> {
    let args: ExecuteArgs = parse("execute", raw_args)?;
    let request = base64::engine::general_purpose::STANDARD
        .decode(&args.request_base64)
        .map_err(|err| format!("invalid request_base64: {}", err))?;
    let kind = GuestKind::parse(&args.kind)
        .ok_or_else(|| format!("invalid guest kind '{}'", args.kind))?;
    let timeout = args.timeout_ms.map(Duration::from_millis);

    let stdout = crate::run_request(Path::new(&args.path), &request, timeout, kind)?;
    Ok(json!({
        "stdout_base64": base64::engine::general_purpose::STANDARD.encode(stdout),
    }))
}
