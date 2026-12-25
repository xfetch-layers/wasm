use crate::hash::normalize_sha256;
use crate::manifest::Manifest;

/// Resolves the digest to enforce: an explicit `--sha256` value wins over the
/// manifest field. Both are normalized before use, so malformed digests fail
/// before anything is downloaded or written.
pub(super) fn expected_sha256(
    flag: Option<&str>,
    manifest: Option<&Manifest>,
) -> Result<Option<String>, String> {
    let value = match flag {
        Some(value) => Some(value),
        None => manifest.and_then(|manifest| manifest.sha256.as_deref()),
    };
    value.map(normalize_sha256).transpose()
}

/// Validates a guest name before it is used in a filesystem path.
///
/// Only `[A-Za-z0-9._-]` is accepted; empty names, `.`/`..` and path
/// separators are rejected.
pub fn validate_guest_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Guest name must not be empty".to_string());
    }
    if name == "." || name == ".." {
        return Err(format!("Invalid guest name '{}'", name));
    }
    if name.contains('/') || name.contains('\\') {
        return Err(format!(
            "Invalid guest name '{}': path separators are not allowed",
            name
        ));
    }
    if !name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(format!(
            "Invalid guest name '{}': only ASCII letters, digits, '.', '_' and '-' are allowed",
            name
        ));
    }
    Ok(())
}
