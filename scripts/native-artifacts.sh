#!/usr/bin/env bash
# Build and publish prebuilt native artifacts for the wasm layer repository.
#
# The workflow checks out the repository at the run ref and passes its path as
# REPO_DIR. The layer advertises itself with a root `xfetch-artifacts.json`
# sidecar (schema_version 1, kind "layer"). This script:
#
#   plan      discover the layer and emit the build matrix
#   release   ensure one GitHub release for the layer version exists
#   build     build one target on one runner or reuse an existing asset
#   finalize  write asset URLs + digests back into the sidecar on TARGET_BRANCH
#   verify    download every published asset and compare it with its sidecar
#
# Published assets are immutable: a version tag is built once, later runs reuse
# the existing asset instead of rebuilding or overwriting it, and the plan
# skips the layer when its sidecar already pins every platform for the current
# version.
#
# The sidecar is committed and pushed straight back to TARGET_BRANCH (main).
set -uo pipefail
IFS=$'\n\t'

REPO_DIR="${REPO_DIR:?REPO_DIR is required}"
REPO_SLUG="${REPO_SLUG:?REPO_SLUG is required}"
TARGET_BRANCH="${TARGET_BRANCH:-main}"
FORCE="${FORCE:-0}"
BUILD_SHA="${BUILD_SHA:-$(git -C "$REPO_DIR" rev-parse HEAD)}"
ACTION="${1:?usage: native-artifacts.sh plan|release|build|finalize}"
TMP="${RUNNER_TEMP:-/tmp}/native-artifacts"
SHAS_DIR="${SHAS_DIR:-$TMP/shas}"
SUMMARY="${GITHUB_STEP_SUMMARY:-/dev/null}"
GITHUB_OUTPUT="${GITHUB_OUTPUT:-/dev/null}"

PLATFORMS_JSON='[
  {"os":"ubuntu-latest","triple":"x86_64-unknown-linux-gnu","ext":"","cargo_target":"","rust_targets":""},
  {"os":"ubuntu-24.04-arm","triple":"aarch64-unknown-linux-gnu","ext":"","cargo_target":"","rust_targets":""},
  {"os":"macos-15-intel","triple":"x86_64-apple-darwin","ext":"","cargo_target":"","rust_targets":""},
  {"os":"macos-15-intel","triple":"aarch64-apple-darwin","ext":"","cargo_target":"aarch64-apple-darwin","rust_targets":"aarch64-apple-darwin"},
  {"os":"windows-latest","triple":"x86_64-pc-windows-msvc","ext":".exe","cargo_target":"","rust_targets":""}
]'

error() { echo "::error::$*"; }
warn() { echo "::warning::$*"; }
note() { echo "$*"; }

sha256_file() {
    local line hash
    if command -v sha256sum >/dev/null 2>&1; then
        line="$(sha256sum "$1")"
    else
        line="$(shasum -a 256 "$1")"
    fi
    # MSYS/Git Bash prefixes the digest with a backslash for binary files.
    hash="$(printf '%s\n' "$line" \
        | sed -n 's/^[\\*]*\([0-9a-fA-F]\{64\}\).*/\1/p' \
        | head -n1 \
        | tr 'A-F' 'a-f')"
    if [ "${#hash}" -ne 64 ]; then
        error "failed to compute SHA-256 for $1"
        return 1
    fi
    printf '%s\n' "$hash"
}

# Prints a compact JSON array of native addons found in REPO_DIR.
discover() {
    PLATFORMS_JSON="$PLATFORMS_JSON" REPO_SLUG="$REPO_SLUG" python3 - "$REPO_DIR" <<'PY'
import json
import os
import re
import sys
import tomllib
from pathlib import Path

root = Path(sys.argv[1]).resolve()
platforms = json.loads(os.environ["PLATFORMS_JSON"])
addons = []
for sidecar in sorted(root.rglob("xfetch-artifacts.json")):
    if ".git" in sidecar.parts:
        continue
    directory = sidecar.parent
    try:
        document = json.loads(sidecar.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as err:
        raise SystemExit(f"{sidecar}: {err}") from err
    kind = document.get("kind")
    if kind not in ("plugin", "effect", "extension", "layer"):
        raise SystemExit(f"{sidecar}: unsupported kind {kind!r}")
    cargo_path = directory / "Cargo.toml"
    if not cargo_path.is_file():
        raise SystemExit(f"{sidecar}: missing Cargo.toml")
    package = tomllib.loads(cargo_path.read_text(encoding="utf-8"))["package"]
    crate = package["name"]
    version = package["version"]
    if kind == "layer":
        if directory != root:
            raise SystemExit(
                f"{sidecar}: layer artifacts must live at the repository root"
            )
        manifest_path = directory / "xfetch-layer.json"
        if not manifest_path.is_file():
            raise SystemExit(f"{sidecar}: missing xfetch-layer.json")
        try:
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as err:
            raise SystemExit(f"{manifest_path}: {err}") from err
        if manifest.get("kind") != "layer":
            raise SystemExit(f"{manifest_path}: kind must be 'layer'")
        layer_name = manifest.get("name")
        if not isinstance(layer_name, str) or not layer_name:
            raise SystemExit(f"{manifest_path}: name is required")
        if crate != f"xfetch-layer-{layer_name}":
            raise SystemExit(
                f"{cargo_path}: package {crate!r} does not match "
                f"'xfetch-layer-{layer_name}'"
            )
        if manifest.get("version") != version:
            raise SystemExit(
                f"{manifest_path}: version {manifest.get('version')!r} "
                f"does not match Cargo.toml {version!r}"
            )
        if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
            raise SystemExit(
                f"{cargo_path}: layer release version must be X.Y.Z, got {version!r}"
            )
        index_path = directory / "index.json"
        if index_path.is_file():
            try:
                catalog = json.loads(index_path.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError) as err:
                raise SystemExit(f"{index_path}: {err}") from err
            if catalog.get("catalog_version") not in (None, version):
                raise SystemExit(
                    f"{index_path}: catalog_version {catalog.get('catalog_version')!r} "
                    f"does not match {version!r}"
                )
            entries = catalog.get("entries") or []
            matching = [
                entry for entry in entries
                if isinstance(entry, dict) and entry.get("name") == layer_name
            ]
            if len(matching) != 1 or matching[0].get("version") != version:
                raise SystemExit(
                    f"{index_path}: expected one entry for {layer_name!r} at {version!r}"
                )
        name = layer_name
        tag = f"v{version}"
        asset_prefix = crate
    else:
        prefix = f"xfetch-{kind}-"
        if crate != f"{prefix}{directory.name}":
            raise SystemExit(
                f"{cargo_path}: package {crate!r} does not match "
                f"'{prefix}{directory.name}'"
            )
        name = directory.name
        tag = f"native-{name}-v{version}"
        asset_prefix = name
    artifacts = document.get("artifacts", {})
    repo_slug = os.environ.get("REPO_SLUG", "")
    url_prefix = f"https://github.com/{repo_slug}/releases/download/{tag}/"
    published = all(
        isinstance(artifacts.get(platform["triple"]), dict)
        and str(artifacts[platform["triple"]].get("url", ""))
        == f"{url_prefix}{asset_prefix}-{platform['triple']}"
        and bool(re.fullmatch(
            r"[0-9a-fA-F]{64}",
            str(artifacts[platform["triple"]].get("sha256", "")),
        ))
        for platform in platforms
    )
    addons.append(
        {
            "name": name,
            "kind": kind,
            "version": version,
            "crate": crate,
            "binary": crate,
            "dir": str(directory.relative_to(root)),
            "sidecar": str(sidecar.relative_to(root)),
            "tag": tag,
            "asset_prefix": asset_prefix,
            "published": published,
        }
    )
addons.sort(key=lambda addon: addon["name"])
print(json.dumps(addons, separators=(",", ":")))
PY
}

plan() {
    local addons builds count
    addons="$(discover)" || { error "native addon discovery failed"; return 1; }
    if [ "$FORCE" != "1" ]; then
        addons="$(jq -c 'map(select(.published != true))' <<<"$addons")"
    fi
    count="$(jq 'length' <<<"$addons")"
    builds="$(jq -c --argjson platforms "$PLATFORMS_JSON" \
        '[.[] as $addon | $platforms[] |
          $addon + {
            "os": .os,
            "triple": .triple,
            "ext": .ext,
            "cargo_target": .cargo_target,
            "rust_targets": .rust_targets,
            "asset": ($addon.asset_prefix + "-" + .triple)
          }]' <<<"$addons")"

    {
        echo "addons=$addons"
        echo "builds=$builds"
        if [ "$count" -gt 0 ]; then
            echo "has_addons=true"
        else
            echo "has_addons=false"
        fi
    } >> "$GITHUB_OUTPUT"

    note "Discovered $count native addon(s) needing publication; ${count} x 5 runner builds."
}

asset_url() {
    printf 'https://github.com/%s/releases/download/%s/%s\n' "$REPO_SLUG" "$1" "$2"
}

release() {
    local name="${ADDON_NAME:?ADDON_NAME is required}"
    local version="${ADDON_VERSION:?ADDON_VERSION is required}"
    local tag="${ADDON_TAG:?ADDON_TAG is required}"
    local repo_api="repos/${REPO_SLUG}"
    local resolved tag_obj tag_ready=0 is_draft

    if gh api "$repo_api/git/ref/tags/$tag" >/dev/null 2>&1; then
        if ! resolved="$(gh api "$repo_api/commits/$tag" --jq '.sha')"; then
            error "failed to resolve existing tag $tag"
            return 1
        fi
        if [ "$resolved" = "$BUILD_SHA" ]; then
            note "Tag $tag already exists at $BUILD_SHA."
            tag_ready=1
        else
            is_draft="$(gh release view "$tag" --repo "$REPO_SLUG" \
                --json isDraft --jq '.isDraft' 2>/dev/null || true)"
            if [ "$is_draft" != "true" ]; then
                error "tag $tag points to $resolved, expected $BUILD_SHA"
                return 1
            fi
            note "Draft release $tag points to stale $resolved; recreating at $BUILD_SHA."
            if ! gh release delete "$tag" --repo "$REPO_SLUG" --yes >/dev/null; then
                error "failed to delete stale draft release $tag"
                return 1
            fi
            if ! gh api --method DELETE "$repo_api/git/refs/tags/$tag" >/dev/null; then
                error "failed to delete stale tag $tag"
                return 1
            fi
        fi
    fi

    if [ "$tag_ready" -eq 0 ]; then
        note "Creating tag $tag at $BUILD_SHA."
        if ! tag_obj="$(gh api "$repo_api/git/tags" \
            -f tag="$tag" -f message="Release $tag" \
            -f object="$BUILD_SHA" -f type=commit --jq '.sha')"; then
            error "failed to create annotated tag object $tag"
            return 1
        fi
        if ! gh api "$repo_api/git/refs" -f ref="refs/tags/$tag" -f sha="$tag_obj" >/dev/null; then
            error "failed to create tag ref $tag"
            return 1
        fi
    fi

    if gh release view "$tag" --repo "$REPO_SLUG" >/dev/null 2>&1; then
        note "Release $tag already exists."
        return 0
    fi
    note "Creating draft release $tag."
    if ! gh release create "$tag" --repo "$REPO_SLUG" --draft --verify-tag \
        --title "$name $version" \
        --notes "Prebuilt native artifacts for $name $version."; then
        if gh release view "$tag" --repo "$REPO_SLUG" >/dev/null 2>&1; then
            note "Release $tag was created concurrently."
            return 0
        fi
        error "failed to create release $tag"
        return 1
    fi
}

prepare() {
    local tag="${ADDON_TAG:?ADDON_TAG is required}"
    local triple="${TRIPLE:?TRIPLE is required}"
    local asset="${ASSET:?ASSET is required}"
    local asset_exists=0 asset_path sha expected_sha sidecar

    mkdir -p "$SHAS_DIR" "$TMP"
    if gh release view "$tag" --repo "$REPO_SLUG" --json assets \
        --jq '.assets[].name' 2>/dev/null | grep -qx "$asset"; then
        asset_exists=1
    fi

    asset_path="$TMP/$asset"
    if [ "$asset_exists" -eq 1 ]; then
        note "Reusing published $asset from $tag."
        rm -f "$asset_path"
        if ! gh release download "$tag" --repo "$REPO_SLUG" \
            --pattern "$asset" --dir "$TMP" --clobber; then
            error "$asset: failed to download existing asset from $tag"
            return 1
        fi
        if [ ! -f "$asset_path" ]; then
            error "$asset: downloaded asset not found at $asset_path"
            return 1
        fi
        if ! sha="$(sha256_file "$asset_path")"; then
            error "$asset: failed to hash $asset_path"
            return 1
        fi
        sidecar="$REPO_DIR/xfetch-artifacts.json"
        if [ -f "$sidecar" ]; then
            expected_sha="$(jq -r --arg t "$triple" --arg url "$(asset_url "$tag" "$asset")" \
                '.artifacts[$t] // empty | select(.url == $url) | .sha256' "$sidecar")"
            if [ -n "$expected_sha" ] && [ "$expected_sha" != "$sha" ]; then
                error "$asset: published digest $sha does not match sidecar digest $expected_sha"
                return 1
            fi
        fi
        printf '%s  %s\n' "$sha" "$asset" > "$SHAS_DIR/${asset}.sha"
        echo "needs_build=false" >> "$GITHUB_OUTPUT"
    else
        echo "needs_build=true" >> "$GITHUB_OUTPUT"
    fi
}

build() {
    local name="${ADDON_NAME:?ADDON_NAME is required}"
    local crate="${CRATE:?CRATE is required}"
    local binary="${BINARY:?BINARY is required}"
    local triple="${TRIPLE:?TRIPLE is required}"
    local ext="${EXT:-}"
    local asset="${ASSET:?ASSET is required}"
    local target="${TARGET:-}"
    local binary_path sha asset_path

    mkdir -p "$SHAS_DIR" "$TMP"
    asset_path="$TMP/$asset"
    if [ -n "$target" ]; then
        note "Building $name for $triple ($crate, cross target $target)."
        if ! (cd "$REPO_DIR" && cargo build --release --locked --target "$target" -p "$crate"); then
            error "$name: cargo build failed for $triple"
            return 1
        fi
        binary_path="$REPO_DIR/target/$target/release/${binary}${ext}"
    else
        note "Building $name for $triple ($crate)."
        if ! (cd "$REPO_DIR" && cargo build --release --locked -p "$crate"); then
            error "$name: cargo build failed for $triple"
            return 1
        fi
        binary_path="$REPO_DIR/target/release/${binary}${ext}"
    fi
    if [ ! -f "$binary_path" ]; then
        error "$name: built binary not found at $binary_path"
        return 1
    fi
    cp "$binary_path" "$asset_path"
    if ! sha="$(sha256_file "$asset_path")"; then
        error "$name: failed to hash $asset_path"
        return 1
    fi
    printf '%s  %s\n' "$sha" "$asset" > "$SHAS_DIR/${asset}.sha"
    note "$name $triple: $sha"
}

publish() {
    local name="${ADDON_NAME:?ADDON_NAME is required}"
    local tag="${ADDON_TAG:?ADDON_TAG is required}"
    local asset="${ASSET:?ASSET is required}"
    local asset_path="$TMP/$asset"

    if [ ! -f "$asset_path" ]; then
        error "$name: built asset not found at $asset_path"
        return 1
    fi
    if gh release view "$tag" --repo "$REPO_SLUG" --json assets \
        --jq '.assets[].name' 2>/dev/null | grep -qx "$asset"; then
        error "$name: $asset already exists in release $tag; refusing to overwrite"
        return 1
    fi
    if ! gh release upload "$tag" "$asset_path" --repo "$REPO_SLUG"; then
        error "$name: failed to upload $asset to $tag"
        return 1
    fi
    note "Published $name ($asset) to $tag."
}

verify() {
    local sidecar triple url sha actual tmp failures=0 checked=0
    local expected platform tag asset outdir
    mkdir -p "$TMP"
    expected="$(jq -r '.[].triple' <<<"$PLATFORMS_JSON")" || {
        error "invalid PLATFORMS_JSON"
        return 1
    }
    while IFS= read -r sidecar; do
        [ -n "$sidecar" ] || continue
        if ! jq -e '.schema_version == 1 and (.artifacts | type == "object")' "$sidecar" >/dev/null; then
            error "invalid sidecar $sidecar"
            failures=$((failures + 1))
            continue
        fi
        for platform in $expected; do
            if ! jq -e --arg t "$platform" \
                '.artifacts[$t] | type == "object" and (.url | type == "string") and (.sha256 | type == "string")' \
                "$sidecar" >/dev/null; then
                error "missing artifact entry for $platform in $sidecar"
                failures=$((failures + 1))
            fi
        done
        while IFS=$'\t' read -r triple url sha; do
            [ -n "$url" ] || continue
            checked=$((checked + 1))
            if ! printf '%s' "$sha" | grep -Eq '^[0-9a-fA-F]{64}$'; then
                error "invalid SHA-256 for $sidecar ($triple): $sha"
                failures=$((failures + 1))
                continue
            fi
            tmp="$TMP/verify-${checked}.bin"
            rm -f "$tmp"
            if [ -n "${GH_TOKEN:-}" ] && [[ "$url" =~ ^https://github\.com/[^/]+/[^/]+/releases/download/([^/]+)/([^/]+)$ ]]; then
                tag="${BASH_REMATCH[1]}"
                asset="${BASH_REMATCH[2]}"
                outdir="$TMP/verify-dl"
                rm -rf "$outdir"
                mkdir -p "$outdir"
                if ! gh release download "$tag" --repo "$REPO_SLUG" \
                    --pattern "$asset" --dir "$outdir" --clobber; then
                    error "failed to download $triple artifact for $sidecar: $url"
                    failures=$((failures + 1))
                    continue
                fi
                if [ ! -f "$outdir/$asset" ]; then
                    error "downloaded artifact missing for $sidecar ($triple): $asset"
                    failures=$((failures + 1))
                    continue
                fi
                mv "$outdir/$asset" "$tmp"
            elif ! curl -fsSL --retry 3 --max-time 300 "$url" -o "$tmp"; then
                error "failed to download $triple artifact for $sidecar: $url"
                failures=$((failures + 1))
                continue
            fi
            if ! actual="$(sha256_file "$tmp")"; then
                failures=$((failures + 1))
                rm -f "$tmp"
                continue
            fi
            rm -f "$tmp"
            if [ "$actual" != "${sha,,}" ]; then
                error "SHA-256 mismatch for $sidecar ($triple): sidecar=$sha actual=$actual"
                failures=$((failures + 1))
            fi
        done < <(jq -r '.artifacts // {} | to_entries[] | [.key, .value.url, .value.sha256] | @tsv' "$sidecar")
    done < <(find "$REPO_DIR" -name 'xfetch-artifacts.json' -not -path '*/.git/*' | sort)

    note "Verified ${checked} artifact(s)."
    if [ "$checked" -eq 0 ]; then
        error "no artifacts to verify"
        return 1
    fi
    if [ "$failures" -ne 0 ]; then
        error "${failures} artifact verification failure(s)"
        return 1
    fi
}

finalize() {
    local addons changed updated_count tag is_draft remote_sha
    addons="${ADDONS_JSON:?ADDONS_JSON is required}"
    if ! jq -e 'length > 0' <<<"$addons" >/dev/null; then
        note "No native addons; nothing to finalize."
        echo "updated=0" >> "$GITHUB_OUTPUT"
        return 0
    fi

    mkdir -p "$SHAS_DIR"
    {
        echo "## Native artifacts (${REPO_SLUG})"
        echo
        echo "| Layer | Version | Result |"
        echo "| --- | --- | --- |"
    } >> "$SUMMARY"

    cd "$REPO_DIR" || {
        error "cannot enter $REPO_DIR"
        return 1
    }
    git config user.name "github-actions[bot]"
    git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
    if ! git fetch origin "$TARGET_BRANCH"; then
        error "failed to fetch $TARGET_BRANCH"
        return 1
    fi
    remote_sha="$(git rev-parse "origin/$TARGET_BRANCH")" || {
        error "failed to resolve origin/$TARGET_BRANCH"
        return 1
    }
    if [ -n "${BUILD_SHA:-}" ] && [ "$remote_sha" != "$BUILD_SHA" ]; then
        error "$TARGET_BRANCH advanced to $remote_sha while building $BUILD_SHA; refusing to update the sidecar"
        return 1
    fi
    if ! git checkout -B "$TARGET_BRANCH" "origin/$TARGET_BRANCH"; then
        error "failed to check out $TARGET_BRANCH from origin/$TARGET_BRANCH"
        return 1
    fi

    changed="$(ADDONS_JSON="$addons" PLATFORMS_JSON="$PLATFORMS_JSON" \
        SHAS_DIR="$SHAS_DIR" REPO_SLUG="$REPO_SLUG" REPO_DIR="$REPO_DIR" \
        SUMMARY="$SUMMARY" TARGET_BRANCH="$TARGET_BRANCH" python3 - <<'PYINNER'
import json
import os
import re
import sys
import tomllib
from pathlib import Path

repo = Path(os.environ["REPO_DIR"]).resolve()
shas = Path(os.environ["SHAS_DIR"])
summary = os.environ["SUMMARY"]
repo_slug = os.environ["REPO_SLUG"]
addons = json.loads(os.environ["ADDONS_JSON"])
platforms = json.loads(os.environ["PLATFORMS_JSON"])

errors = []
missing = []
pending = []

for addon in addons:
    addon_dir = repo / addon["dir"]
    sidecar = repo / addon["sidecar"]
    cargo_path = addon_dir / "Cargo.toml"
    if not cargo_path.is_file() or not sidecar.is_file():
        errors.append(f"{addon['sidecar']}: missing on {os.environ['TARGET_BRANCH']}")
        continue
    package = tomllib.loads(cargo_path.read_text(encoding="utf-8"))["package"]
    if package["name"] != addon["crate"] or package["version"] != addon["version"]:
        errors.append(
            f"{addon['sidecar']}: target branch has "
            f"{package['name']}@{package['version']}, built "
            f"{addon['crate']}@{addon['version']}; refusing to update"
        )
        continue

    if addon["kind"] == "layer":
        manifest_path = addon_dir / "xfetch-layer.json"
        if not manifest_path.is_file():
            errors.append(f"{manifest_path}: missing on {os.environ['TARGET_BRANCH']}")
            continue
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        if (
            manifest.get("kind") != "layer"
            or manifest.get("name") != addon["name"]
            or manifest.get("version") != addon["version"]
        ):
            errors.append(
                f"{manifest_path}: layer manifest versions do not match "
                f"{addon['name']}@{addon['version']}"
            )
            continue
        index_path = addon_dir / "index.json"
        if not index_path.is_file():
            errors.append(f"{index_path}: missing on {os.environ['TARGET_BRANCH']}")
            continue
        catalog = json.loads(index_path.read_text(encoding="utf-8"))
        entries = [
            entry for entry in catalog.get("entries", [])
            if isinstance(entry, dict) and entry.get("name") == addon["name"]
        ]
        if (
            catalog.get("catalog_version") != addon["version"]
            or len(entries) != 1
            or entries[0].get("version") != addon["version"]
        ):
            errors.append(
                f"{index_path}: catalog_version/entry must match "
                f"{addon['name']}@{addon['version']}"
            )
            continue

    artifacts = {}
    for platform in platforms:
        asset = f"{addon['asset_prefix']}-{platform['triple']}"
        sha_file = shas / f"{asset}.sha"
        if not sha_file.is_file():
            missing.append(asset)
            continue
        sha = sha_file.read_text(encoding="utf-8").split()[0].lstrip("\\*").lower()
        if not re.fullmatch(r"[0-9a-f]{64}", sha):
            errors.append(f"invalid SHA-256 for {asset}")
            continue
        artifacts[platform["triple"]] = {
            "url": f"https://github.com/{repo_slug}/releases/download/{addon['tag']}/{asset}",
            "sha256": sha,
        }

    try:
        current = json.loads(sidecar.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as err:
        errors.append(f"{sidecar}: {err}")
        continue
    version_tag = f"/releases/download/{addon['tag']}/"
    preserved = {
        target: entry
        for target, entry in current.get("artifacts", {}).items()
        if isinstance(entry, dict) and version_tag in str(entry.get("url", ""))
    }
    preserved.update(artifacts)
    updated = dict(current)
    updated["schema_version"] = 1
    updated["kind"] = current.get("kind", addon["kind"])
    updated["artifacts"] = dict(sorted(preserved.items()))
    pending.append((addon, sidecar, current, updated))

if errors or missing:
    for message in errors:
        print(f"::error::{message}", file=sys.stderr)
    for asset in missing:
        print(f"::error::missing artifact {asset}", file=sys.stderr)
    sys.exit(1)

changed = 0
for addon, sidecar, current, updated in pending:
    if updated != current:
        sidecar.write_text(json.dumps(updated, indent=2) + "\n", encoding="utf-8")
        changed += 1
    with open(summary, "a", encoding="utf-8") as handle:
        handle.write(f"| {addon['name']} | {addon['version']} | verified |\n")
print(f"changed={changed}")
PYINNER
)" || return 1

    note "Finalize: $changed"
    if ! verify; then
        error "published assets failed verification; sidecar not updated"
        return 1
    fi

    while IFS= read -r tag; do
        [ -n "$tag" ] || continue
        is_draft="$(gh release view "$tag" --repo "$REPO_SLUG" --json isDraft --jq '.isDraft' 2>/dev/null || true)"
        if [ "$is_draft" = "true" ]; then
            note "Publishing release $tag."
            if ! gh release edit "$tag" --repo "$REPO_SLUG" --draft=false; then
                error "failed to publish release $tag"
                return 1
            fi
        fi
    done < <(jq -r '.[].tag' <<<"$addons" | sort -u)

    updated_count="$(sed -n 's/^changed=\([0-9]*\).*/\1/p' <<<"$changed")"
    if [ "${updated_count:-0}" -gt 0 ]; then
        mapfile -t sidecars < <(jq -r '.[].sidecar' <<<"$addons")
        if ! git add -- "${sidecars[@]}"; then
            error "failed to stage sidecar changes"
            return 1
        fi
        if ! git diff --cached --quiet; then
            git commit -m "chore(native): publish prebuilt artifacts [native-artifacts]" || return 1
            if ! git push origin "HEAD:$TARGET_BRANCH"; then
                error "failed to push $TARGET_BRANCH"
                return 1
            fi
            echo "updated=1" >> "$GITHUB_OUTPUT"
            return 0
        fi
    fi
    echo "updated=0" >> "$GITHUB_OUTPUT"
}

case "$ACTION" in
    plan) plan ;;
    release) release ;;
    prepare) prepare ;;
    build) build ;;
    publish) publish ;;
    finalize) finalize ;;
    verify) verify ;;
    *)
        error "unknown action '$ACTION'"
        exit 2
        ;;
esac
