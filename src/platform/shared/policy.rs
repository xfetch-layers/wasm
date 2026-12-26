use std::path::{Path, PathBuf};

pub(crate) fn normalize_exec_name(name: &str) -> String {
    name.to_string()
}

pub(crate) fn env_name_matches(pattern: &str, name: &str) -> bool {
    pattern == "*" || pattern == name
}

pub(crate) fn guest_path_from_host(host: &Path) -> String {
    host.to_string_lossy().into_owned()
}

pub(crate) fn normalize_guest_path(guest: &str) -> String {
    guest.to_string()
}

pub(crate) fn expand_tilde(path: &str) -> Option<PathBuf> {
    if path == "~" {
        return dirs::home_dir();
    }
    let rest = path.strip_prefix("~/");
    if let Some(rest) = rest
        && let Some(home) = dirs::home_dir()
    {
        return Some(home.join(rest));
    }
    Some(PathBuf::from(path))
}
