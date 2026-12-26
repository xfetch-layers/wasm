//! Capability policy derived from a manifest.
//!
//! The policy is the single authority consulted by every host call. It is
//! intentionally small and pure: patterns in, boolean decisions out, with unit
//! tests covering the edge cases. The runtime never inspects the environment
//! directly; everything goes through this module.

use crate::manifest::{Capabilities, FsEntry, FsMode, Manifest};
use std::path::PathBuf;

/// One resolved filesystem preopen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsMount {
    pub host: PathBuf,
    pub guest: String,
    pub mode: FsMode,
}

/// Resolved capability decisions for one guest invocation.
#[derive(Debug, Clone, Default)]
pub struct Policy {
    http_allow: Vec<String>,
    exec_allow: Vec<String>,
    exec_env: Vec<String>,
    env: Vec<String>,
    fs: Vec<FsMount>,
    /// Whether `wasi:cli` arguments are exposed beyond `argv[0]`.
    pub args: bool,
    /// Cap for a single host-call response, in bytes.
    pub host_call_bytes: usize,
}

impl Policy {
    /// Builds a policy from a manifest, expanding `~` in filesystem hosts.
    pub fn from_manifest(manifest: &Manifest) -> Self {
        let Capabilities {
            http,
            exec,
            fs,
            env,
            args,
        } = &manifest.capabilities;

        let fs = fs.iter().filter_map(resolve_mount).collect();

        Self {
            http_allow: http.allow.clone(),
            exec_allow: exec.allow.clone(),
            exec_env: exec.env.clone(),
            env: env.clone(),
            fs,
            args: *args,
            host_call_bytes: manifest.limits.host_call_bytes(),
        }
    }

    /// True when the URL matches an `http.allow` pattern.
    ///
    /// Patterns glob-match the full URL, so `https://wttr.in/*` allows query
    /// strings and `https://*.example.com/api/*` restricts by host and path.
    pub fn http_allowed(&self, url: &str) -> bool {
        self.http_allow
            .iter()
            .any(|pattern| glob_match(pattern, url))
    }

    /// True when the program name matches an `exec.allow` pattern.
    ///
    /// Matching is done against the file name so `curl` allows `/usr/bin/curl`
    /// while `../evil` still has to match explicitly. On Windows the match is
    /// case-insensitive and ignores a trailing `.exe`, `.cmd`, `.bat` or
    /// `.com`, so `git` allows `git.exe` and `C:\Program Files\Git\cmd\git.exe`.
    pub fn exec_allowed(&self, program: &str) -> bool {
        let name = PathBuf::from(program)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| program.to_string());
        let name = normalize_exec_name(&name);
        self.exec_allow
            .iter()
            .any(|pattern| glob_match(&normalize_exec_name(pattern), &name))
    }

    /// True when a child-process environment variable may be forwarded.
    pub fn exec_env_allowed(&self, name: &str) -> bool {
        self.exec_env
            .iter()
            .any(|pattern| env_name_matches(pattern, name))
    }

    /// True when a WASI environment variable may be exposed to the guest.
    pub fn env_allowed(&self, name: &str) -> bool {
        self.env
            .iter()
            .any(|pattern| env_name_matches(pattern, name))
    }

    /// Resolved filesystem preopens.
    pub fn fs_mounts(&self) -> &[FsMount] {
        &self.fs
    }
}

#[cfg(windows)]
fn normalize_exec_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(stripped) = lower.strip_suffix(suffix) {
            return stripped.to_string();
        }
    }
    lower
}

#[cfg(not(windows))]
fn normalize_exec_name(name: &str) -> String {
    name.to_string()
}

#[cfg(windows)]
fn env_name_matches(pattern: &str, name: &str) -> bool {
    pattern == "*" || pattern.eq_ignore_ascii_case(name)
}

#[cfg(not(windows))]
fn env_name_matches(pattern: &str, name: &str) -> bool {
    pattern == "*" || pattern == name
}

/// Expands an `FsEntry` into an `FsMount`. Missing homes and empty paths are
/// dropped rather than producing a broken preopen.
fn resolve_mount(entry: &FsEntry) -> Option<FsMount> {
    match entry {
        FsEntry::Path(path) => {
            let host = expand_tilde(path)?;
            let guest = guest_path_from_host(&host);
            Some(FsMount {
                host,
                guest,
                mode: FsMode::Ro,
            })
        }
        FsEntry::Mount { host, guest, mode } => {
            if guest.trim().is_empty() {
                return None;
            }
            Some(FsMount {
                host: expand_tilde(host)?,
                guest: normalize_guest_path(guest),
                mode: *mode,
            })
        }
    }
}

/// WASI guest paths are POSIX-like on every host: an implicit mount derived
/// from a Windows host path (`C:\data`) becomes `/C:/data` instead of leaking
/// backslashes and a drive colon into the guest namespace.
fn guest_path_from_host(host: &std::path::Path) -> String {
    #[cfg(windows)]
    {
        let raw = host.to_string_lossy();
        let raw = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
        let replaced = raw.replace('\\', "/");
        if replaced.starts_with('/') {
            replaced
        } else {
            format!("/{replaced}")
        }
    }
    #[cfg(not(windows))]
    {
        host.to_string_lossy().into_owned()
    }
}

#[cfg(windows)]
fn normalize_guest_path(guest: &str) -> String {
    let normalized = guest.replace('\\', "/");
    if normalized.starts_with('/') {
        normalized
    } else {
        format!("/{normalized}")
    }
}

#[cfg(not(windows))]
fn normalize_guest_path(guest: &str) -> String {
    guest.to_string()
}

/// Expands a leading `~` using the user's home directory. On Windows both `/`
/// and `\` separators are accepted after `~` so manifests can write `~\dir`.
pub fn expand_tilde(path: &str) -> Option<PathBuf> {
    if path == "~" {
        return dirs::home_dir();
    }
    #[cfg(windows)]
    let rest = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"));
    #[cfg(not(windows))]
    let rest = path.strip_prefix("~/");
    if let Some(rest) = rest
        && let Some(home) = dirs::home_dir()
    {
        #[cfg(windows)]
        {
            return Some(expand_windows_home(&home, rest));
        }
        #[cfg(not(windows))]
        {
            return Some(home.join(rest));
        }
    }
    Some(PathBuf::from(path))
}

/// On Windows xfetch stores its configuration under `%APPDATA%\xfetch`, not
/// the XDG `~/.config/xfetch` path that cross-platform manifests reference.
/// When the XDG directory does not exist, remap `~/.config/xfetch[/...]` to
/// `%APPDATA%\xfetch[/...]` so config addons work on a fresh Windows install.
#[cfg(windows)]
fn expand_windows_home(home: &std::path::Path, rest: &str) -> PathBuf {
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

/// Minimal glob matcher supporting `*` (any sequence) and `?` (one character).
///
/// Implemented with the classic linear backtracking algorithm so patterns
/// cannot blow up exponentially.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern = pattern.as_bytes();
    let text = text.as_bytes();
    let (mut p, mut t) = (0usize, 0usize);
    let (mut star, mut retry) = (None, 0usize);

    while t < text.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            retry = t;
            p += 1;
        } else if let Some(star_pos) = star {
            p = star_pos + 1;
            retry += 1;
            t = retry;
        } else {
            return false;
        }
    }

    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }

    p == pattern.len()
}

#[cfg(test)]
mod tests;
