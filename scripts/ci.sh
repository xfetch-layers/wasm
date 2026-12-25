#!/usr/bin/env bash
# Local CI for the wasm layer.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
python3 scripts/generate_catalog.py --check
python3 -m json.tool index.json >/dev/null
python3 - <<'PY'
import json
from pathlib import Path

data = json.loads(Path("xfetch-artifacts.json").read_text(encoding="utf-8"))
if data.get("schema_version") != 1:
    raise SystemExit("xfetch-artifacts.json: schema_version must be 1")
if data.get("kind") != "layer":
    raise SystemExit("xfetch-artifacts.json: kind must be 'layer'")
if not isinstance(data.get("artifacts"), dict):
    raise SystemExit("xfetch-artifacts.json: artifacts must be an object")
PY

if command -v cargo-audit >/dev/null 2>&1; then
  cargo audit
else
  echo "warning: cargo-audit is not installed; skipping RustSec audit." >&2
  echo "install it with: cargo install --locked cargo-audit" >&2
fi
