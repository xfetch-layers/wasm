# Changelog

## [Unreleased]

### Changed

- Platform-specific implementations (atomic replacement, path/name/exec/mount rules, process helpers, Windows environment seeding) moved under `src/platform/` behind target-agnostic facades; behavior and public API are unchanged.

### Fixed

- Windows support:
  - `exec.allow` matching is case-insensitive and ignores `.exe`, `.cmd`,
    `.bat` and `.com` suffixes, so `git` allows `git.exe` and full Windows
    paths; `exec.env` and `env` allowlist names compare case-insensitively.
  - Host `exec` always seeds the Windows system variables required by
    `CreateProcess` (`SystemRoot`, `SystemDrive`, `ComSpec`, `PATHEXT`, `OS`)
    unless the guest supplies them.
  - Filesystem preopens normalize guest paths to POSIX-style paths on Windows,
    accept `~\`, remap a missing `~/.config/xfetch` to `%APPDATA%\xfetch`,
    and create missing host directories for read-write mounts.
  - `atomic_fs` clears the read-only attribute on staged copies before
    flushing and on existing destinations before replacing, retrying briefly
    on sharing violations.
  - `taskkill` resolves from `%SystemRoot%\System32` and runs without a console
    window; environment forwarding uses `vars_os()` so non-Unicode Windows
    entries cannot panic.
  - `name_from_path` handles Windows separators, drive prefixes, `\\?\`
    extended paths and case-insensitive `.wasm` suffixes.
  - The vendored WIT drift test normalizes line endings and `.gitattributes`
    keeps WIT, scripts and sources LF on Windows; CI adds a `windows-latest`
    job.
- The engine cache fallback keeps epoch interruption enabled, so guest
  timeouts still apply when the wasmtime cache cannot be configured.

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
