//! Bounded subprocess execution used by the wasm `exec` host operation.
//!
//! Pipes are drained on detached reader threads with a bounded grace period
//! (grandchildren that inherited the pipe cannot hang the caller forever), the
//! deadline kills the whole process tree, and stdin can be fed for commands
//! that read it. This mirrors the core xfetch subprocess machinery so wasm
//! host calls time out identically to native addons.

use crate::platform;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

/// Runs a command with piped stdout/stderr and a deadline, optionally feeding
/// `stdin_data`.
///
/// Returns `None` when the command cannot be started, fails, or does not exit
/// within `timeout` (in which case its whole process tree is killed). With
/// `timeout: None` the command may run indefinitely.
///
/// Output is collected on detached reader threads drained with a bounded
/// grace period after the child exits: on Windows, tools such as winget can
/// leave a grandchild holding the pipe, so EOF may never arrive. The wait is
/// bounded instead of hanging the caller forever.
pub fn run_cmd_with_stdin_timeout(
    cmd: &Path,
    args: &[&str],
    stdin_data: Option<&[u8]>,
    timeout: Option<Duration>,
) -> Option<Output> {
    run_cmd_env_inner(cmd, args, None, &[], stdin_data, timeout)
}

/// Runs a command with piped stdout/stderr and a mandatory deadline, closed
/// stdin and an inherited environment.
pub fn run_cmd_with_timeout(cmd: &str, args: &[&str], timeout: Duration) -> Option<Output> {
    run_cmd_with_stdin_timeout(Path::new(cmd), args, None, Some(timeout))
}

/// Same as [`run_cmd_with_stdin_timeout`] with explicit environment control.
///
/// `env: None` inherits the parent environment. `env: Some(pairs)` clears the
/// environment and sets exactly `pairs`, which is what the wasm `exec` host
/// operation uses to enforce `exec.env`.
pub fn run_cmd_env_with_stdin_timeout(
    cmd: &Path,
    args: &[&str],
    env: Option<&[(String, String)]>,
    stdin_data: Option<&[u8]>,
    timeout: Option<Duration>,
) -> Option<Output> {
    run_cmd_env_inner(cmd, args, env, &[], stdin_data, timeout)
}

fn run_cmd_env_inner(
    cmd: &Path,
    args: &[&str],
    env: Option<&[(String, String)]>,
    env_extra: &[(String, String)],
    stdin_data: Option<&[u8]>,
    timeout: Option<Duration>,
) -> Option<Output> {
    if !platform::process::command_reachable(cmd) {
        return None;
    }
    let mut command = std::process::Command::new(cmd);
    command
        .args(args)
        .stdin(if stdin_data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(env) = env {
        command.env_clear();
        command.envs(env.iter().map(|(name, value)| (name, value)));
    }
    if !env_extra.is_empty() {
        command.envs(env_extra.iter().map(|(name, value)| (name, value)));
    }
    let mut child = command.spawn().ok()?;

    if let (Some(mut stdin), Some(data)) = (child.stdin.take(), stdin_data) {
        // The child may exit early (e.g. invalid request): ignore the write
        // error, the wait loop reports the real status.
        let _ = stdin.write_all(data);
    }

    let out_rx = spawn_pipe_reader(child.stdout.take()?);
    let err_rx = spawn_pipe_reader(child.stderr.take()?);

    let deadline = timeout.map(|t| Instant::now() + t);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if let Some(d) = deadline
                    && Instant::now() >= d
                {
                    platform::process::kill_child_tree(&mut child);
                    let _ = drain_bounded(&out_rx);
                    let _ = drain_bounded(&err_rx);
                    return None;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                platform::process::kill_child_tree(&mut child);
                let _ = drain_bounded(&out_rx);
                let _ = drain_bounded(&err_rx);
                return None;
            }
        }
    };

    let stdout = drain_bounded(&out_rx)?;
    let stderr = drain_bounded(&err_rx)?;
    Some(Output {
        status,
        stdout,
        stderr,
    })
}

/// Grace period for a pipe reader to finish after the direct child exits.
/// Grandchildren that inherited the pipe may keep it open; beyond this window
/// the output is discarded (the detached reader thread is leaked) rather than
/// blocking the caller.
const READER_GRACE: Duration = Duration::from_millis(500);

/// Spawns a thread that reads `pipe` to EOF and sends the buffer on a
/// channel. The reader is detached by design: nothing ever joins it, so a
/// pipe that never reaches EOF cannot block the caller.
fn spawn_pipe_reader<R: Read + Send + 'static>(pipe: R) -> Receiver<Vec<u8>> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        let mut pipe = pipe;
        let _ = pipe.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    rx
}

/// Receives the reader's buffer, waiting at most `READER_GRACE`. Returns
/// `None` when the pipe is still open (no EOF) after the grace period.
fn drain_bounded(rx: &Receiver<Vec<u8>>) -> Option<Vec<u8>> {
    rx.recv_timeout(READER_GRACE).ok()
}

#[cfg(test)]
mod tests;
