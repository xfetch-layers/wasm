use super::*;
use std::fs;

const MINIMAL_WASM: &[u8] = b"\0asm\x01\0\0\0";

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xfetch-wasm-source-test-{}-{}",
        tag,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

// Declared runtime without artifact, url or build is an error.
#[test]
fn declared_wasm_source_without_artifact_is_an_error() {
    let dir = temp_dir("missing");
    fs::write(dir.join("xfetch-plugin.json"), r#"{ "runtime": "core" }"#).expect("write manifest");
    let err = plan(&dir, "plugin", "foo").expect_err("missing artifact");
    assert!(err.contains("declares a wasm runtime"), "{}", err);
    let _ = fs::remove_dir_all(&dir);
}

// A checked in artifact is installed and reported as handled.
#[test]
fn checked_in_artifact_is_installed() {
    let dir = temp_dir("checked-in");
    let dest = dir.join("plugins");
    fs::write(dir.join("chosen.wasm"), MINIMAL_WASM).expect("write wasm");
    fs::write(
        dir.join("xfetch-plugin.json"),
        r#"{ "artifact": "chosen.wasm" }"#,
    )
    .expect("write manifest");

    let handled = install_source(&dir, "plugin", "sample", None, &dest, "xfetch-plugin-")
        .expect("install source");
    assert!(handled);
    assert_eq!(
        fs::read(dest.join("xfetch-plugin-sample.wasm")).expect("read installed"),
        MINIMAL_WASM
    );
    let _ = fs::remove_dir_all(&dir);
}

// Native crate directories are not handled.
#[test]
fn native_crate_directory_is_not_handled() {
    let dir = temp_dir("native");
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"foo\"").expect("write cargo");
    let handled = install_source(
        &dir,
        "plugin",
        "foo",
        None,
        &dir.join("plugins"),
        "xfetch-plugin-",
    )
    .expect("plan native");
    assert!(!handled);
    let _ = fs::remove_dir_all(&dir);
}
