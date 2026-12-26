use super::*;

#[cfg(unix)]
use crate::platform::unix::process::{binary_reachable, is_windows_mount};

// Cmd timeout kills hanging command.
#[test]
fn test_cmd_timeout_kills_hanging_command() {
    #[cfg(unix)]
    let (cmd, args) = ("sleep", &["10"]);
    // Windows `timeout.exe` exits immediately when stdin is redirected;
    // `ping -n 10` genuinely hangs for ~9 s without needing stdin.
    #[cfg(windows)]
    let (cmd, args) = ("ping", &["-n", "10", "127.0.0.1"]);

    let start = Instant::now();
    let result = run_cmd_with_timeout(cmd, args, Duration::from_secs(1));
    assert!(result.is_none(), "hanging command should time out");
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "timeout must not wait for the full hang"
    );
}

// Cmd missing binary fails fast.
#[test]
fn test_cmd_missing_binary_fails_fast() {
    let start = Instant::now();
    let result = run_cmd_with_timeout(
        "nonexistent_cmd_xyz",
        &["--version"],
        Duration::from_secs(2),
    );
    assert!(result.is_none());
    assert!(start.elapsed() < Duration::from_secs(1));
}

// Cmd fast command succeeds.
#[test]
fn test_cmd_fast_command_succeeds() {
    #[cfg(unix)]
    let (cmd, args) = ("true", &[] as &[&str]);
    #[cfg(windows)]
    let (cmd, args) = ("cmd", &["/c", "exit 0"]);

    let output = run_cmd_with_timeout(cmd, args, Duration::from_secs(5));
    assert!(output.is_some());
    assert!(output.unwrap().status.success());
}

#[cfg(unix)]
// Stdin data reaches the child and explicit environment replaces inherited one.
#[test]
fn test_stdin_and_env_are_applied() {
    let env = vec![("XFETCH_TEST_VALUE".to_string(), "hola".to_string())];
    let output = run_cmd_env_with_stdin_timeout(
        Path::new("sh"),
        &["-c", "cat; printf '%s' \"$XFETCH_TEST_VALUE\""],
        Some(&env),
        Some(b"payload"),
        Some(Duration::from_secs(5)),
    )
    .expect("run command");
    assert!(output.status.success());
    assert_eq!(output.stdout, b"payloadhola");
}

#[cfg(unix)]
// Is windows mount.
#[test]
fn test_is_windows_mount() {
    assert!(is_windows_mount(Path::new("/mnt/c/Users")));
    assert!(is_windows_mount(Path::new("/mnt/d")));
    assert!(!is_windows_mount(Path::new("/mnt/data")));
    assert!(!is_windows_mount(Path::new("/usr/bin")));
    assert!(!is_windows_mount(Path::new("/")));
}

#[cfg(unix)]
// Binary reachable.
#[test]
fn test_binary_reachable() {
    assert!(binary_reachable("sh"), "sh should be reachable");
    assert!(
        !binary_reachable("definitely_not_a_binary_xyz_123"),
        "missing binaries should fail the pre-check"
    );
}
