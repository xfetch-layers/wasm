pub(crate) fn seed_env(env: &mut Vec<(String, String)>) {
    for name in ["SystemRoot", "SystemDrive", "ComSpec", "PATHEXT", "OS"] {
        let already = env
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(name));
        if !already && let Some(value) = std::env::var_os(name) {
            env.push((name.to_string(), value.to_string_lossy().into_owned()));
        }
    }
}
