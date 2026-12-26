#[cfg(not(unix))]
use std::path::Path;
use std::process::{Child, Command};

#[cfg(not(unix))]
pub(crate) fn command_reachable(_cmd: &Path) -> bool {
    true
}

pub(crate) fn kill_child_tree(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

pub(crate) fn shell_command(command: &str) -> Command {
    let mut builder = Command::new("sh");
    builder.arg("-c").arg(command);
    builder
}
