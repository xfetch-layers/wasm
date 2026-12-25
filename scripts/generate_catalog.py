#!/usr/bin/env python3
"""Generate wasm/index.json from the root xfetch-layer.json."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "xfetch-layer.json"
INDEX = ROOT / "index.json"
NAME_RE = re.compile(r"^[a-z0-9][a-z0-9._-]*$")
SEMVER_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$")


def build() -> tuple[dict, str]:
    try:
        data = json.loads(MANIFEST.read_text(encoding="utf-8"))
    except FileNotFoundError:
        print(f"missing {MANIFEST}", file=sys.stderr)
        raise SystemExit(1)
    except json.JSONDecodeError as error:
        print(f"invalid JSON in {MANIFEST}: {error}", file=sys.stderr)
        raise SystemExit(1)

    name = data.get("name")
    if not isinstance(name, str) or not NAME_RE.match(name):
        print(f"{MANIFEST}: invalid name", file=sys.stderr)
        raise SystemExit(1)
    if data.get("kind") != "layer":
        print(f"{MANIFEST}: kind must be 'layer'", file=sys.stderr)
        raise SystemExit(1)
    runtime = data.get("runtime")
    if runtime not in {"native", "wasm"}:
        print(f"{MANIFEST}: runtime must be 'native' or 'wasm'", file=sys.stderr)
        raise SystemExit(1)
    version = data.get("version")
    if not isinstance(version, str) or not SEMVER_RE.match(version):
        print(f"{MANIFEST}: version must be semver", file=sys.stderr)
        raise SystemExit(1)
    description = data.get("description")
    if not isinstance(description, str) or not description:
        print(f"{MANIFEST}: description is required", file=sys.stderr)
        raise SystemExit(1)

    entry = {
        "name": name,
        "description": description,
        "version": version,
        "kind": "layer",
        "runtime": runtime,
        "path": ".",
        "install": name,
    }
    for field in ("sdk_version", "min_xfetch_version", "repo", "ref"):
        value = data.get(field)
        if value is not None:
            entry[field] = value

    catalog = {
        "schema_version": 1,
        "catalog_version": version,
        "entries": [entry],
    }
    return catalog, json.dumps(catalog, indent=2) + "\n"


def main() -> int:
    catalog, body = build()
    if "--check" in sys.argv[1:]:
        current = INDEX.read_text(encoding="utf-8") if INDEX.is_file() else ""
        if current != body:
            print("index.json is out of date; run scripts/generate_catalog.py", file=sys.stderr)
            return 1
        print("index.json is up to date")
        return 0
    INDEX.write_text(body, encoding="utf-8")
    print(f"wrote {INDEX.relative_to(ROOT)} with {len(catalog['entries'])} layer")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
