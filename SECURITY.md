# Security policy

## Reporting a vulnerability

Contact the maintainer privately at <x@xscriptor.com>. Include the affected
version, platform, impact and relevant diagnostics. Remove credentials, tokens,
private paths and guest payloads that are not required to reproduce the issue.

Do not open a public issue for an unpatched vulnerability.

## Supported versions

Maintainers investigate reports against the latest published release and the
current `main` branch. Builds from development branches are intended for review
and testing.

## Trust boundaries

The `wasm` layer is a native executable (`xfetch-layer-wasm`) with the invoking
user's permissions. It embeds wasmtime and runs WebAssembly guests in-process:

- Guests are deny-by-default. HTTP, process execution, filesystem preopens,
  environment variables and `argv` are only exposed when the resolved
  `xfetch-*.json` manifest (or an embedded `xfetch:manifest` custom section)
  allowlists them. Each host call re-checks the policy and the invocation
  deadline.
- HTTP redirects are followed manually (at most five hops) and every hop is
  re-checked against the `http.allow` patterns. Response bodies and host-call
  outputs are bounded by the manifest limits.
- Process execution never uses a shell; programs must match `exec.allow` by
  file name, the child environment is cleared and rebuilt from `exec.env`, and
  timeouts kill the process tree.
- Wall-clock timeouts use wasmtime epoch interruption. Linear memory, stdout
  output and host-call sizes are capped by the manifest limits.

Two paths intentionally leave the sandbox and must be treated as trusted
input:

- Manifest `build` commands run on the host with your user privileges. They
  are printed and require confirmation on a terminal, or `XFETCH_ALLOW_BUILD=1`
  when non-interactive.
- Installation downloads (`download_install` and `prebuilt_install`) refuse to
  install without a SHA-256 digest, verify the bytes before writing, cap the
  download at 64 MiB, and validate the wasm header. Prebuilt resolution
  requires HTTPS (loopback HTTP is allowed for development) for artifact URLs.

The layer process speaks JSON on stdout; logs and child-process output go to
stderr so the protocol stays parseable. Only install the layer and guests from
trusted sources.
