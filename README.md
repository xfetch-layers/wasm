# xfetch wasm layer

[![CI](https://github.com/xfetch-layers/wasm/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/xfetch-layers/wasm/actions/workflows/ci.yml)
[![License: GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](https://www.gnu.org/licenses/gpl-3.0.html)

WebAssembly guest runtime and tooling for xfetch, packaged as one installable
layer (`wasm`) and one publishable crate (`xfetch-layer-wasm`, library name
`xfetch_wasm_runtime`). The layer keeps the wasmtime engine, WASI and
component-model runners, capability policy, manifests, inspection, installers
and prebuilt resolution out of the xfetch core.

```bash
xfetch layer install wasm
xfetch wasm inspect ./xfetch-plugin-weather.wasm
xfetch wasm inspect ./xfetch-plugin-weather.wasm --json
xfetch wasm run ./xfetch-plugin-weather.wasm --request '{"kind":"info_provider"}'
xfetch wasm wit
```

The layer is installed from a prebuilt native binary when one is published for
the host, or built from source with Cargo otherwise. `xfetch-artifacts.json`
starts with an empty `artifacts` map; the release workflow fills it after the
first tagged release builds and verifies every target.

## Commands

| Command | Description |
| --- | --- |
| `xfetch wasm inspect <path> [--json]` | Print the resolved kind, manifest, capabilities and limits of an artifact without executing it |
| `xfetch wasm run <path> [--request <JSON> \| --request-file <PATH>] [--timeout <SECS>] [--kind plugin\|effect\|extension\|command\|layer]` | Execute a wasm guest with a raw JSON request and print its response. Useful for authors and for scripted end-to-end checks |
| `xfetch wasm wit` | Print the WIT package for component guests (`componentize-py`, `componentize-js`, `wit-bindgen`, ...) |
| `xfetch wasm --help` | Print usage and the command list |

Logs, guest stderr and child-process output go to stderr; stdout only carries
the JSON layer response (or the provider response).

## Guest contracts

Two artifact shapes are recognized from the 8-byte wasm preamble, never from
the file name:

- **Core modules** (version `1`, typically `wasm32-wasip1`): the JSON request
  arrives on stdin, the JSON response goes to stdout, and host capabilities are
  exposed through the `xfetch.host_call` import (`http`, `exec`, `log`,
  `version`).
- **Components** (version `13`, layer `1`): one of the `plugin`, `effect`,
  `extension`, `command` or `layer` worlds in
  [`wit/xfetch-runtime.wit`](wit/xfetch-runtime.wit), run through WASI preview
  2 with typed `host` imports.

Manifests are resolved in order: sidecar `<stem>.json`, an embedded
`xfetch:manifest` custom section, then a restrictive default (no HTTP, exec,
filesystem, environment or args). Capabilities are deny-by-default. HTTP
redirects are re-checked on every hop, exec runs without a shell and kills the
process tree on timeout, and wasmtime epoch interruption enforces `timeout_ms`.
See [SECURITY.md](SECURITY.md) for the full trust boundary.

## Runtime provider protocol

The xfetch core drives the layer through a private versioned JSON protocol on
stdin/stdout. A request is recognized when its `protocol` field starts with
`xfetch-runtime/`:

```json
{ "protocol": "xfetch-runtime/1", "operation": "detect", "args": { "path": "/path/to/guest.wasm" } }
```

Responses always exit with status `0` (errors are encoded in JSON):

```json
{ "protocol": "xfetch-runtime/1", "ok": true, "result": { "handles": true, "kind": "core-module" } }
{ "protocol": "xfetch-runtime/1", "ok": false, "error": "unknown runtime operation 'nope'" }
```

| Operation | Arguments | Result |
| --- | --- | --- |
| `detect` | `path` | `{ handles, kind }` (`core-module`, `component` or `null`) |
| `describe` | `path` | `{ handles, runtime, manifest_source, info }` mirroring the core `AddonEntry` view |
| `execute` | `path`, `kind`, `request_base64`, `timeout_ms` | `{ stdout_base64 }` |
| `install_file` | `artifact`, `sha256`, `dest_dir`, `prefix`, `name`, `label` | `{ installed: true }` |
| `download_install` | `url`, `manifest`, `sha256`, `dest_dir`, `prefix`, `name`, `label` | `{ installed: true }` |
| `install_source` | `dir`, `label`, `name`, `sha256`, `dest_dir`, `prefix` | `{ handled }` |
| `name_from_path` | `path` | `{ name }` |
| `prebuilt_resolve` | `kind`, `repo`, `reference`, `path` | `{ found, artifact? }` |
| `prebuilt_install` | `artifact`, `name`, `label`, `sha256_override`, `dest_dir`, `prefix` | `{ installed: true }` |

`describe` reports `manifest_source` as `sidecar`, `embedded` or `default`. For
`default` the manifest fields are `null`, `timeout_ms` is `30000`,
`capability_lines` contains the deny-by-default notice and `limits_line` is
`null`. Otherwise `capability_lines` and `limits_line` match the historical
`AddonEntry` output verbatim.

## Library

```rust
use std::path::Path;
use std::time::Duration;
use xfetch_wasm_runtime::{GuestKind, inspect, run_request};

fn main() -> Result<(), String> {
    let path = Path::new("guest.wasm");
    let report = inspect::inspect_text(path, true)?;
    println!("{}", report);

    let response = run_request(path, br#"{"kind":"info_provider"}"#, Some(Duration::from_secs(10)), GuestKind::Plugin)?;
    println!("{}", String::from_utf8_lossy(&response));
    Ok(())
}
```

The crate has no `anyhow` dependency and targets Rust 1.98.0 with edition
2024.

## Repository layout

```text
Cargo.toml                  package xfetch-layer-wasm (lib xfetch_wasm_runtime + bin)
wit/xfetch-runtime.wit      vendored component contract (canonical: xfetch-cli/api)
src/lib.rs                  library facade (WIT, GuestKind, run_request)
src/main.rs                 layer + provider binary entry point
src/layer.rs                layer protocol: describe, inspect, run, wit, help, hooks
src/provider/               xfetch-runtime/1 JSON provider operations
src/detect.rs               wasm header classification
src/manifest/               manifest model, sidecar/embedded loading, defaults
src/policy.rs               capability policy + glob matching
src/platform/               target-selected facades for fs, host, install, policy, process
src/platform/shared/        non-Windows shared implementations
src/platform/unix/          Unix process helpers (PATH probe, WSL mount filter)
src/platform/windows/       Windows-specific implementations
src/inspect.rs              runtime-free inspection report
src/engine.rs               shared wasmtime engine, cache and epoch ticker
src/host/                   host-call dispatch: http, exec, log
src/runner/                 WASI preview 1 core runner + component-model runner
src/install/                install plans, downloads, build, atomic writes
src/prebuilt.rs             wasm prebuilt manifest resolution
src/hash.rs                 SHA-256 helpers
src/atomic_fs.rs            atomic file replacement
src/subprocess.rs           bounded process execution for the exec host call
src/console.rs              stderr-only logging and child-process forwarding
src/net.rs                  HTTPS policy + bounded optional fetch
xfetch-layer.json           layer manifest (with guest_runtime metadata)
index.json                  layer catalog entry
xfetch-artifacts.json       per-target prebuilt artifacts sidecar
scripts/                    local CI + catalog generation + artifact release script
.github/workflows/          CI and native artifact release workflows
```

## Building and testing

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
bash scripts/ci.sh          # includes catalog/artifact JSON checks and optional cargo audit
```

Tests include unit tests for every moved module, provider protocol tests and
an end-to-end suite (`tests/wasm_e2e.rs`) that compiles WAT fixtures at test
time and drives the built binary through both the layer protocol and the
runtime provider protocol. No external network access is required; loopback
HTTP servers exercise download and prebuilt installation.

## Releases

`.github/workflows/native-artifacts.yml` runs the local CI, plans the five
supported targets (`aarch64-apple-darwin`, `aarch64-unknown-linux-gnu`,
`x86_64-apple-darwin`, `x86_64-pc-windows-msvc`,
`x86_64-unknown-linux-gnu`), creates the `v<version>` GitHub release, builds
and uploads `xfetch-layer-wasm-<target>`, then verifies the published assets
and writes their URLs and SHA-256 digests into `xfetch-artifacts.json` on
`main`. Until that workflow runs for a version, the empty `artifacts` map makes
installers fall back to building the layer from source.

## License

GPL-3.0-only. See [LICENSE](LICENSE).
