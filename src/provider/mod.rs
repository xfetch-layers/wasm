//! JSON runtime provider used by the xfetch core to drive the wasm runtime.
//!
//! The protocol is private to the core/layer pair and versioned by the
//! `protocol` field:
//!
//! ```text
//! request:  {"protocol":"xfetch-runtime/1","operation":"<op>","args":{...}}
//! response: {"protocol":"xfetch-runtime/1","ok":true,"result":<value>}
//!        or {"protocol":"xfetch-runtime/1","ok":false,"error":"<message>"}
//! ```
//!
//! Stdout carries exactly one JSON response; logs and errors from underlying
//! operations always go to stderr.

mod args;
mod describe;
mod execute;
mod install;
mod prebuilt;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Runtime provider protocol version string.
pub const PROTOCOL: &str = "xfetch-runtime/1";

#[derive(Debug, Deserialize)]
struct ProviderRequest {
    #[serde(default)]
    protocol: String,
    operation: String,
    #[serde(default)]
    args: Value,
}

#[derive(Debug, Serialize)]
struct Envelope {
    protocol: &'static str,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// True when `input` is a runtime provider request envelope.
///
/// Any `xfetch-runtime/*` protocol value is treated as a provider request so
/// an unsupported version gets a structured error instead of a layer parse
/// failure.
pub fn is_provider_request(input: &str) -> bool {
    protocol_of(input).is_some_and(|protocol| protocol.starts_with("xfetch-runtime/"))
}

/// Handles one provider request and returns the JSON response to print.
pub fn handle(input: &str) -> String {
    let request: ProviderRequest = match serde_json::from_str(input) {
        Ok(request) => request,
        Err(err) => return error_response(format!("invalid runtime request: {err}")),
    };
    if request.protocol != PROTOCOL {
        return error_response(format!(
            "unsupported runtime protocol '{}'",
            request.protocol
        ));
    }
    match dispatch(&request.operation, &request.args) {
        Ok(result) => success_response(result),
        Err(message) => error_response(message),
    }
}

/// Runs one provider operation against parsed JSON arguments.
pub fn dispatch(operation: &str, raw_args: &Value) -> Result<Value, String> {
    match operation {
        "detect" => detect(raw_args),
        "describe" => describe::run(raw_args),
        "execute" => execute::run(raw_args),
        "install_file" => install::install_file(raw_args),
        "download_install" => install::download_install(raw_args),
        "install_source" => install::install_source(raw_args),
        "name_from_path" => install::name_from_path(raw_args),
        "prebuilt_resolve" => prebuilt::resolve(raw_args),
        "prebuilt_install" => prebuilt::install(raw_args),
        other => Err(format!("unknown runtime operation '{}'", other)),
    }
}

fn protocol_of(input: &str) -> Option<String> {
    let value: Value = serde_json::from_str(input).ok()?;
    value.get("protocol")?.as_str().map(str::to_string)
}

fn detect(raw_args: &Value) -> Result<Value, String> {
    #[derive(Debug, Deserialize)]
    struct DetectArgs {
        path: String,
    }

    let request: DetectArgs = args::parse("detect", raw_args)?;
    let kind = crate::detect::kind_of_file(std::path::Path::new(&request.path));
    Ok(json!({
        "handles": kind.is_some(),
        "kind": kind.map(|kind| kind.as_str()),
    }))
}

fn success_response(result: Value) -> String {
    let envelope = Envelope {
        protocol: PROTOCOL,
        ok: true,
        result: Some(result),
        error: None,
    };
    serde_json::to_string(&envelope)
        .unwrap_or_else(|err| error_response(format!("failed to serialize response: {}", err)))
}

fn error_response(message: String) -> String {
    let envelope = Envelope {
        protocol: PROTOCOL,
        ok: false,
        result: None,
        error: Some(message),
    };
    serde_json::to_string(&envelope).unwrap_or_else(|_| {
        format!(
            r#"{{"protocol":"{}","ok":false,"error":"failed to serialize error"}}"#,
            PROTOCOL
        )
    })
}

#[cfg(test)]
mod tests;
