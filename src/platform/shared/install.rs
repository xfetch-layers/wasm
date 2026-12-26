pub(crate) fn name_from_path(path: &str) -> Option<String> {
    let trimmed = path.split(['?', '#']).next().unwrap_or(path);
    let file = trimmed.rsplit('/').next()?;
    let stem = file.strip_suffix(".wasm").unwrap_or(file);
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_string())
    }
}
