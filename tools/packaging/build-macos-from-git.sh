#!/bin/bash
# Build Stet for macOS from a clean checkout of a Git ref.
#
# This is the repeatable remote-Git builder: it clones --repo into a fresh
# temporary directory, resolves --ref to an exact commit, verifies that the
# checkout is clean and that Cargo.toml and tauri.conf.json agree on the version,
# then runs that checkout's tools/packaging/build-macos.sh. It never modifies or
# pushes the caller's checkout and never publishes a GitHub release.
set -euo pipefail

SCRIPT_PATH="$0"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
DEFAULT_REPO="${STET_GIT_REPO:-}"
if [ -z "$DEFAULT_REPO" ] && git -C "$SCRIPT_DIR/../.." rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  DEFAULT_REPO="$(git -C "$SCRIPT_DIR/../.." remote get-url origin 2>/dev/null || true)"
fi

REPO="$DEFAULT_REPO"
REF="${STET_GIT_REF:-main}"
VERSION=""
OUTPUT=""
TARGET_DIR="${CARGO_TARGET_DIR:-}"
SIGN_IDENTITY=""
SIGNING_KEY=""
NOTARY_PROFILE=""
OFFLINE=0
OVERWRITE=0
SKIP_UPDATE=0
KEEP_WORK=0

usage() {
  cat <<'EOF'
Usage: tools/packaging/build-macos-from-git.sh --repo <url|path|bundle> [options]
  --repo <url|path|bundle>  Git remote, local repository or bundle
                            (default: origin of this checkout; env STET_GIT_REPO)
  --ref <branch|tag|commit> Git ref to build (default: main; env STET_GIT_REF)
  --version <x.y.z>         Must equal the version in the checkout
                            (default: checkout's Cargo.toml/tauri.conf.json)
  --output <dir>            Artifact directory (default: ~/Developer/Stet-macos-release-<version>)
  --target-dir <dir>        Shared CARGO_TARGET_DIR for faster repeat builds
  --sign-identity <id>      Passed to build-macos.sh; "-" (default) is ad-hoc
  --signing-key <file>      Ed25519 seed for the update manifest (build-macos default:
                            $HOME/.config/stet/update-signing-key.hex)
  --notary-profile <name>   Passed to build-macos.sh with a Developer ID identity
  --skip-update             Do not build Stet-macos-update.zip
  --offline                 Pass --offline to cargo inside build-macos.sh
  --overwrite               Replace an existing --output directory
  --keep-work               Keep the temporary clean checkout for inspection
  -h, --help                Show this help

The checkout is clean and detached at the exact commit; uncommitted changes in
the caller's working tree are never included. The builder refuses a --version
that differs from the committed Cargo.toml/tauri.conf.json version, so release
artifacts cannot be relabelled without bumping the version in Git. The private
update key stays outside Git and is validated against the pinned public key.
EOF
}

fail() { echo "build-macos-from-git: FAILED - $*" >&2; exit 1; }
note() { echo "build-macos-from-git: $*"; }

while [ $# -gt 0 ]; do
  case "$1" in
    --repo) REPO="${2:?--repo needs a value}"; shift 2 ;;
    --ref) REF="${2:?--ref needs a value}"; shift 2 ;;
    --version) VERSION="${2:?--version needs a value}"; shift 2 ;;
    --output) OUTPUT="${2:?--output needs a value}"; shift 2 ;;
    --target-dir) TARGET_DIR="${2:?--target-dir needs a value}"; shift 2 ;;
    --sign-identity) SIGN_IDENTITY="${2:?--sign-identity needs a value}"; shift 2 ;;
    --signing-key) SIGNING_KEY="${2:?--signing-key needs a value}"; shift 2 ;;
    --notary-profile) NOTARY_PROFILE="${2:?--notary-profile needs a value}"; shift 2 ;;
    --offline) OFFLINE=1; shift ;;
    --overwrite) OVERWRITE=1; shift ;;
    --skip-update) SKIP_UPDATE=1; shift ;;
    --keep-work) KEEP_WORK=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "build-macos-from-git: unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

[ -n "$REPO" ] || fail "no --repo supplied and no origin remote found (pass --repo <url|path|bundle>)"
[ -n "$REF" ] || fail "--ref must not be empty"
[ "$(uname -s)" = "Darwin" ] || fail "macOS is required to build and sign the .app bundle"
[ "$(uname -m)" = "arm64" ] || fail "this package targets Apple Silicon (arm64); host is $(uname -m)"
for tool in git python3 shasum; do
  command -v "$tool" >/dev/null 2>&1 || fail "required tool not found: $tool"
done

absolute_path() {
  python3 - "$1" <<'PY'
import os, sys
print(os.path.abspath(sys.argv[1]))
PY
}

sanitize_repo() {
  python3 - "$1" <<'PY'
import sys
from urllib.parse import urlsplit, urlunsplit
raw = sys.argv[1]
if "://" in raw:
    parts = urlsplit(raw)
    host = parts.hostname or ""
    if parts.port:
        host = f"{host}:{parts.port}"
    print(urlunsplit((parts.scheme, host, parts.path, "", "")))
elif "@" in raw and ":" in raw and "/" not in raw.split(":", 1)[0]:
    print(raw.split("@", 1)[1])
else:
    print(raw)
PY
}

REPO_DISPLAY="$(sanitize_repo "$REPO")"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/stet-macos-from-git.XXXXXX")"
SRC="$WORK/src"

cleanup() {
  local rc=$?
  trap - EXIT
  if [ "$KEEP_WORK" -eq 1 ]; then
    echo "build-macos-from-git: kept clean checkout: $SRC" >&2
  else
    rm -rf "$WORK"
  fi
  exit "$rc"
}
trap cleanup EXIT

note "cloning clean source from $REPO_DISPLAY"
git clone --quiet --no-checkout -- "$REPO" "$SRC" || fail "could not clone repository: $REPO_DISPLAY"

resolve_ref() {
  local ref="$1" stripped candidate resolved
  stripped="${ref#refs/heads/}"
  for candidate in \
    "refs/remotes/origin/$stripped" \
    "refs/tags/${ref#refs/tags/}" \
    "$ref"; do
    if resolved="$(git -C "$SRC" rev-parse --verify --quiet "$candidate^{commit}" 2>/dev/null)"; then
      printf '%s\n' "$resolved"
      return 0
    fi
  done
  return 1
}

COMMIT="$(resolve_ref "$REF")" || fail "Git ref not found in $REPO_DISPLAY: $REF"
git -C "$SRC" checkout --quiet --detach "$COMMIT" || fail "could not check out commit $COMMIT"
[ "$(git -C "$SRC" rev-parse HEAD)" = "$COMMIT" ] || fail "checkout HEAD does not match resolved commit $COMMIT"
[ -z "$(git -C "$SRC" status --porcelain)" ] || fail "fresh checkout is unexpectedly dirty"
note "source commit: $(git -C "$SRC" log -1 --format='%H %s')"

for required in \
  Cargo.toml \
  crates/stet-desktop/tauri.conf.json \
  .cargo/config.toml \
  tools/packaging/build-macos.sh; do
  [ -e "$SRC/$required" ] || fail "requested ref $REF is missing required file: $required"
done
[ -x "$SRC/tools/packaging/build-macos.sh" ] || fail "tools/packaging/build-macos.sh is not executable in commit $COMMIT"

SOURCE_VERSION="$(python3 - "$SRC/Cargo.toml" "$SRC/crates/stet-desktop/tauri.conf.json" <<'PY'
import json, re, sys
cargo = open(sys.argv[1], encoding="utf-8").read()
match = re.search(r"(?ms)^\[workspace\.package\]\s*(.*?)(?=^\[|\Z)", cargo)
if not match:
    raise SystemExit("Cargo.toml has no [workspace.package] section")
vmatch = re.search(r'(?m)^version\s*=\s*"([^"]+)"', match.group(1))
if not vmatch:
    raise SystemExit("Cargo.toml [workspace.package] has no version")
cargo_version = vmatch.group(1)
tauri_version = json.load(open(sys.argv[2], encoding="utf-8")).get("version")
if not isinstance(tauri_version, str) or not tauri_version:
    raise SystemExit("tauri.conf.json has no string version")
if cargo_version != tauri_version:
    raise SystemExit(f"version mismatch: Cargo.toml={cargo_version} tauri.conf.json={tauri_version}")
print(cargo_version)
PY
)" || fail "source version check failed for commit $COMMIT"

[[ "$SOURCE_VERSION" =~ ^[0-9]+(\.[0-9]+){1,3}$ ]] || fail "source version '$SOURCE_VERSION' is not a dotted numeric version"
if [ -z "$VERSION" ]; then
  VERSION="$SOURCE_VERSION"
elif [ "$VERSION" != "$SOURCE_VERSION" ]; then
  fail "requested version $VERSION does not match source version $SOURCE_VERSION; bump Cargo.toml and tauri.conf.json in Git instead of relabelling artifacts"
fi

if [ -z "$OUTPUT" ]; then
  OUTPUT="$HOME/Developer/Stet-macos-release-$VERSION"
else
  OUTPUT="$(absolute_path "$OUTPUT")"
fi
if [ -e "$OUTPUT" ] && [ "$OVERWRITE" -ne 1 ]; then
  fail "output already exists: $OUTPUT (pass --overwrite or choose another --output)"
fi

if [ -n "$TARGET_DIR" ]; then
  TARGET_DIR="$(absolute_path "$TARGET_DIR")"
  mkdir -p "$TARGET_DIR"
  export CARGO_TARGET_DIR="$TARGET_DIR"
  note "using CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
fi

BUILD_ARGS=(--output "$OUTPUT")
if [ "$OVERWRITE" -eq 1 ]; then BUILD_ARGS+=(--overwrite); fi
if [ "$OFFLINE" -eq 1 ]; then BUILD_ARGS+=(--offline); fi
if [ "$SKIP_UPDATE" -eq 1 ]; then BUILD_ARGS+=(--skip-update); fi
if [ -n "$SIGN_IDENTITY" ]; then BUILD_ARGS+=(--sign-identity "$SIGN_IDENTITY"); fi
if [ -n "$SIGNING_KEY" ]; then
  SIGNING_KEY="$(absolute_path "$SIGNING_KEY")"
  BUILD_ARGS+=(--signing-key "$SIGNING_KEY")
fi
if [ -n "$NOTARY_PROFILE" ]; then BUILD_ARGS+=(--notary-profile "$NOTARY_PROFILE"); fi

note "building Stet $VERSION from $REF ($COMMIT)"
(cd "$SRC" && STET_MACOS_BUILD_BRANCH="$REF" ./tools/packaging/build-macos.sh "${BUILD_ARGS[@]}")

[ -f "$OUTPUT/macos-release.json" ] || fail "build did not produce macos-release.json in $OUTPUT"
[ -f "$OUTPUT/SHA256SUMS.txt" ] || fail "build did not produce SHA256SUMS.txt in $OUTPUT"
python3 - "$OUTPUT/macos-release.json" "$COMMIT" "$VERSION" <<'PY'
import json, sys
release, commit, version = sys.argv[1:]
data = json.load(open(release, encoding="utf-8"))
if data.get("commit") != commit:
    raise SystemExit(f"macos-release.json commit {data.get('commit')!r} does not match resolved commit {commit!r}")
if data.get("version") != version:
    raise SystemExit(f"macos-release.json version {data.get('version')!r} does not match source version {version!r}")
PY
(cd "$OUTPUT" && shasum -a 256 -c SHA256SUMS.txt) | sed 's/^/  verify: /'

BUILDER_SHA="$(shasum -a 256 "$SCRIPT_PATH" | awk '{print $1}')"
python3 - "$OUTPUT/macos-build-source.json" "$REPO_DISPLAY" "$REF" "$COMMIT" "$VERSION" "$SKIP_UPDATE" "$BUILDER_SHA" <<'PY'
import datetime, json, sys
out, repo, ref, commit, version, skip_update, builder_sha = sys.argv[1:]
data = {
    "schema": 1,
    "product": "Stet",
    "platform": "macos-arm64",
    "version": version,
    "commit": commit,
    "requested_ref": ref,
    "repo": repo,
    "clean_checkout": True,
    "update_included": skip_update != "1",
    "built_by": "tools/packaging/build-macos-from-git.sh",
    "builder_script_sha256": builder_sha,
    "recorded_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
}
with open(out, "w", encoding="utf-8") as handle:
    json.dump(data, handle, indent=2)
    handle.write("\n")
PY

note "done: $OUTPUT"
echo "source commit: $COMMIT"
echo "source ref: $REF"
echo "version: $VERSION"
echo "source record: $OUTPUT/macos-build-source.json"
