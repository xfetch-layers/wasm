//! Layer protocol handling for `xfetch wasm ...`.
//!
//! The core writes one JSON [`LayerRequest`] to stdin and reads one JSON
//! response from stdout. For command operations, `argv` is parsed like the
//! historical `xfetch wasm` CLI: `inspect`, `run`, `wit` and help.

use crate::GuestKind;
use std::path::Path;
use std::time::Duration;
use xfetch_layer_api::{
    LayerCommand, LayerDescription, LayerOperation, LayerResponse, parse_layer_request,
};

/// Layer name advertised to the core.
pub const LAYER_NAME: &str = "wasm";
/// One-line layer summary.
pub const SUMMARY: &str = "WebAssembly guest runtime and tooling for xfetch";
/// Usage line advertised in `describe`.
pub const USAGE: &str = "xfetch wasm [inspect|run|wit]";

/// Output produced while handling one layer request.
#[derive(Debug)]
pub enum Reply {
    Response(LayerResponse),
    Description(LayerDescription),
}

/// Handles one layer request read from stdin.
pub fn handle(input: &str) -> Result<Reply, String> {
    let request = parse_layer_request(input)?;
    Ok(match request.operation {
        LayerOperation::Describe => Reply::Description(description()),
        LayerOperation::PreFetch | LayerOperation::PostRender => {
            Reply::Response(LayerResponse::default())
        }
        LayerOperation::Command => Reply::Response(command(&request.argv)),
    })
}

/// Builds the layer description returned for `describe` requests.
pub fn description() -> LayerDescription {
    let mut description = LayerDescription::new(LAYER_NAME, env!("CARGO_PKG_VERSION"), SUMMARY);
    description.usage = USAGE.to_string();
    description.commands = vec![
        LayerCommand {
            name: "inspect".to_string(),
            description: "Print the resolved kind, manifest, capabilities and limits of an artifact without executing it".to_string(),
            usage: "xfetch wasm inspect <path> [--json]".to_string(),
        },
        LayerCommand {
            name: "run".to_string(),
            description: "Execute a wasm guest with a raw JSON request and print its response. Useful for authors and for scripted end-to-end checks".to_string(),
            usage: "xfetch wasm run <path> [--request <JSON> | --request-file <PATH>] [--timeout <SECS>] [--kind <KIND>]".to_string(),
        },
        LayerCommand {
            name: "wit".to_string(),
            description: "Print the WIT package for component guests (componentize-py, componentize-js, wit-bindgen, ...)".to_string(),
            usage: "xfetch wasm wit".to_string(),
        },
    ];
    description
}

/// Help text for the layer command.
pub fn help() -> String {
    let mut text = String::new();
    text.push_str(
        "WebAssembly guest tooling: inspect artifacts, run them with a raw JSON request and \
         print the component protocol\n\n",
    );
    text.push_str("Usage: xfetch wasm <COMMAND>\n\n");
    text.push_str("Commands:\n");
    text.push_str(
        "  inspect <path> [--json]\n      Print the resolved kind, manifest, capabilities and \
         limits of an artifact without executing it\n",
    );
    text.push_str(
        "  run <path> [--request <JSON> | --request-file <PATH>] [--timeout <SECS>] \
         [--kind <KIND>]\n      Execute a wasm guest with a raw JSON request and print its \
         response. Useful for authors and for scripted end-to-end checks\n",
    );
    text.push_str(
        "  wit\n      Print the WIT package for component guests (componentize-py, \
         componentize-js, wit-bindgen, ...)\n",
    );
    text.push_str("  help\n      Print this message\n\n");
    text.push_str("Options:\n  -h, --help  Print help\n");
    text
}

fn command(argv: &[String]) -> LayerResponse {
    let Some(first) = argv.first() else {
        return help_response();
    };
    if wants_help(argv) {
        return help_response();
    }

    match first.as_str() {
        "inspect" => inspect_command(&argv[1..]),
        "run" => run_command(&argv[1..]),
        "wit" => {
            if let Some(extra) = argv.get(1) {
                return error_response(
                    2,
                    format!("unexpected argument '{}' for 'wit'\n\n{}", extra, help()),
                );
            }
            LayerResponse {
                stdout: crate::WIT.to_string(),
                ..LayerResponse::default()
            }
        }
        other => error_response(2, format!("unknown wasm command '{}'\n\n{}", other, help())),
    }
}

fn wants_help(argv: &[String]) -> bool {
    let Some(first) = argv.first().map(String::as_str) else {
        return true;
    };
    if matches!(first, "--help" | "-h" | "help") {
        return true;
    }
    argv.iter()
        .skip(1)
        .any(|arg| matches!(arg.as_str(), "--help" | "-h"))
}

fn help_response() -> LayerResponse {
    LayerResponse {
        stdout: help(),
        ..LayerResponse::default()
    }
}

fn error_response(exit_code: i32, message: String) -> LayerResponse {
    LayerResponse {
        exit_code,
        stderr: message,
        ..LayerResponse::default()
    }
}

fn inspect_command(args: &[String]) -> LayerResponse {
    let mut path: Option<&str> = None;
    let mut json = false;

    for arg in args {
        if arg == "--json" {
            json = true;
        } else if arg.starts_with('-') {
            return error_response(
                2,
                format!("unknown option '{}' for 'inspect'\n\n{}", arg, help()),
            );
        } else if path.is_none() {
            path = Some(arg.as_str());
        } else {
            return error_response(
                2,
                format!("unexpected argument '{}' for 'inspect'\n\n{}", arg, help()),
            );
        }
    }

    let Some(path) = path else {
        return error_response(2, format!("missing <path> for 'inspect'\n\n{}", help()));
    };

    match crate::inspect::inspect_text(Path::new(path), json) {
        Ok(text) => LayerResponse {
            stdout: text,
            ..LayerResponse::default()
        },
        Err(err) => error_response(1, err),
    }
}

struct RunOptions {
    path: Option<String>,
    request: Option<String>,
    request_file: Option<String>,
    timeout: Option<u64>,
    kind: String,
}

fn run_command(args: &[String]) -> LayerResponse {
    match parse_run_args(args) {
        Ok(options) => execute_run(options),
        Err(message) => error_response(2, message),
    }
}

fn parse_run_args(args: &[String]) -> Result<RunOptions, String> {
    let mut options = RunOptions {
        path: None,
        request: None,
        request_file: None,
        timeout: None,
        kind: "plugin".to_string(),
    };

    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        index += 1;

        if let Some(rest) = arg.strip_prefix("--") {
            let (name, inline) = match rest.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (rest, None),
            };
            match name {
                "request" => {
                    options.request = Some(next_value(args, &mut index, inline, "request")?);
                }
                "request-file" | "request_file" => {
                    options.request_file =
                        Some(next_value(args, &mut index, inline, "request-file")?);
                }
                "timeout" => {
                    let value = next_value(args, &mut index, inline, "timeout")?;
                    options.timeout = Some(value.parse::<u64>().map_err(|_| {
                        format!(
                            "invalid value '{}' for '--timeout': expected seconds",
                            value
                        )
                    })?);
                }
                "kind" => {
                    options.kind = next_value(args, &mut index, inline, "kind")?;
                }
                other => {
                    return Err(format!(
                        "unknown option '--{}' for 'run'\n\n{}",
                        other,
                        help()
                    ));
                }
            }
        } else if arg.starts_with('-') && arg != "-" {
            return Err(format!("unknown option '{}' for 'run'\n\n{}", arg, help()));
        } else if options.path.is_none() {
            options.path = Some(arg.clone());
        } else {
            return Err(format!(
                "unexpected argument '{}' for 'run'\n\n{}",
                arg,
                help()
            ));
        }
    }

    Ok(options)
}

fn next_value(
    args: &[String],
    index: &mut usize,
    inline: Option<&str>,
    flag: &str,
) -> Result<String, String> {
    if let Some(value) = inline {
        return Ok(value.to_string());
    }
    let Some(value) = args.get(*index) else {
        return Err(format!("missing value for '--{}'\n\n{}", flag, help()));
    };
    *index += 1;
    Ok(value.clone())
}

fn execute_run(options: RunOptions) -> LayerResponse {
    let Some(path) = options.path else {
        return error_response(2, format!("missing <path> for 'run'\n\n{}", help()));
    };

    let request = match (options.request, options.request_file) {
        (Some(_), Some(_)) => {
            return error_response(
                2,
                "Use either --request or --request_file, not both".to_string(),
            );
        }
        (Some(request), None) => request.into_bytes(),
        (None, Some(file)) => match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(err) => {
                return error_response(2, format!("Failed to read '{}': {}", file, err));
            }
        },
        (None, None) => b"{}".to_vec(),
    };

    let kind = GuestKind::parse_or_plugin(&options.kind);
    let timeout = options.timeout.map(Duration::from_secs);

    match crate::run_request(Path::new(&path), &request, timeout, kind) {
        Ok(response) => match String::from_utf8(response) {
            Ok(mut text) => {
                text.push('\n');
                LayerResponse {
                    stdout: text,
                    ..LayerResponse::default()
                }
            }
            Err(_) => error_response(
                1,
                format!("Wasm guest '{}' produced non-UTF-8 output", path),
            ),
        },
        Err(err) => error_response(1, err),
    }
}

#[cfg(test)]
mod tests;
