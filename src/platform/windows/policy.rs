use std::path::{Path, PathBuf};

pub(crate) fn normalize_exec_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(stripped) = lower.strip_suffix(suffix) {
            return stripped.to_string();
        }
    }
    lower
}

pub(crate) fn env_name_matches(pattern: &str, name: &str) -> bool {
    pattern == "*" || pattern.eq_ignore_ascii_case(name)
}

pub(crate) fn guest_path_from_host(host: &Path) -> String {
    let raw = host.to_string_lossy();
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let replaced = raw.replace('\\', "/");
    if replaced.starts_with('/') {
        replaced
    } else {
        format!("/{replaced}")
    }
}

pub(crate) fn normalize_guest_path(guest: &str) -> String {
    let normalized = guest.replace('\\', "/");
    if normalized.starts_with('/') {
        normalized
    } else {
        format!("/{normalized}")
    }
}

pub(crate) fn expand_tilde(path: &str) -> Option<PathBuf> {
    if path == "~" {
        return dirs::home_dir();
    }
    let rest = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"));
    if let Some(rest) = rest
        && let Some(home) = dirs::home_dir()
    {
        return Some(expand_windows_home(&home, rest));
    }
    Some(PathBuf::from(path))
}

/// On Windows xfetch stores its configuration under `%APPDATA%\xfetch`, not
/// the XDG `~/.config/xfetch` path that cross-platform manifests reference.
/// When the XDG directory does not exist, remap `~/.config/xfetch[/...]` to
/// `%APPDATA%\xfetch[/...]` so config addons work on a fresh Windows install.
fn expand_windows_home(home: &Path, rest: &str) -> PathBuf {
    let normalized = rest.replace('\\', "/");
    if let Some(after) = normalized.strip_prefix(".config/xfetch") {
        let xdg = home.join(rest);
        if xdg.exists() {
            return xdg;
        }
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|value| !value.is_empty()) {
            let base = PathBuf::from(appdata).join("xfetch");
            let suffix = after.trim_start_matches('/');
            return if suffix.is_empty() {
                base
            } else {
                base.join(suffix)
            };
        }
    }
    home.join(rest)
}
