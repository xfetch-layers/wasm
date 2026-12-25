//! Console helpers for the wasm layer process.
//!
//! The layer binary speaks JSON over stdout, so every log line, warning and
//! child-process output must go to stderr. These helpers mirror the subset of
//! the xfetch core runtime API used by the wasm installer code.

use std::io::Write;
use std::process::{Command, ExitStatus, Stdio};

/// True when output capture is active. The layer process never captures, so
/// warnings are always written immediately to stderr.
pub fn capture_active() -> bool {
    false
}

/// Writes one informational line to stderr.
pub fn info(message: impl AsRef<str>) {
    eprintln!("{}", message.as_ref());
}

/// Writes one warning line to stderr.
pub fn warn(message: impl AsRef<str>) {
    eprintln!("{}", message.as_ref());
}

/// Writes one warning line to stderr without buffering.
pub fn warn_immediate(message: impl AsRef<str>) {
    eprintln!("{}", message.as_ref());
}

/// Runs a child process, forwarding its stdout and stderr to this process's
/// stderr so the JSON protocol on stdout stays clean.
pub fn run_command_status(command: &mut Command) -> std::io::Result<ExitStatus> {
    let output = command.stdin(Stdio::null()).output()?;
    let mut stderr = std::io::stderr().lock();
    if !output.stdout.is_empty() {
        let _ = stderr.write_all(&output.stdout);
    }
    if !output.stderr.is_empty() {
        let _ = stderr.write_all(&output.stderr);
    }
    let _ = stderr.flush();
    Ok(output.status)
}
