# Changelog

## [0.1.0] - 2026-12-25

### Added

- Initial extraction of the xfetch WebAssembly runtime into the standalone
  `wasm` layer and publishable `xfetch-layer-wasm` crate.
- Runtime modules moved from the core: artifact detection, manifest loading
  (sidecar, embedded `xfetch:manifest` section and restrictive defaults),
  capability policy, inspection, wasmtime engine with epoch timeouts and
  compilation cache, host operations (HTTP, exec, log), WASI preview 1 core
  module runner, component-model runner for the five WIT worlds, and wasm
  installers.
- Vendored `wit/xfetch-runtime.wit` component contract with a drift test
  against a sibling `xfetch-cli/api` checkout.
- Layer protocol surface: `describe` metadata, `inspect <path> [--json]`,
  `run <path> [--request <JSON> | --request-file <PATH>] [--timeout <SECS>]
  [--kind <KIND>]`, `wit` and `--help`, with logs and child-process output on
  stderr so stdout stays valid JSON.
- Private `xfetch-runtime/1` JSON provider protocol: `detect`, `describe`,
  `execute`, `install_file`, `download_install`, `install_source`,
  `name_from_path`, `prebuilt_resolve` and `prebuilt_install`. Errors are
  encoded as `{"ok": false, "error": "..."}` responses while the process exits
  with status 0.
- Wasm prebuilt manifest resolution (`xfetch-<label>.json` with
  `artifact_url` + 64-hex `sha256`), HTTPS enforcement for artifact URLs and
  safe repository path validation matching the core behavior.
- Layer metadata (`xfetch-layer.json` with `guest_runtime`), catalog index,
  `xfetch-artifacts.json` sidecar, local CI script, GitHub Actions CI and
  native artifact release workflow, README, CHANGELOG and SECURITY.
- Unit tests for the copied runtime modules and provider protocol, plus an
  end-to-end suite that drives the built binary through both protocols using
  WAT fixtures compiled at test time.
