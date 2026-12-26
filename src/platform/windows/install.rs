pub(crate) fn name_from_path(path: &str) -> Option<String> {
    let trimmed = if path.starts_with("http://") || path.starts_with("https://") {
        path.split(['?', '#']).next().unwrap_or(path)
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path)
    };
    let file = trimmed.rsplit(['/', '\\']).next()?;
    let file = file.rsplit(':').next().unwrap_or(file);
    let stem = if file.to_ascii_lowercase().ends_with(".wasm") {
        &file[..file.len() - 5]
    } else {
        file
    };
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_string())
    }
}
