#!/bin/bash
# Black-box tests for tools/packaging/build-macos-from-git.sh.
# Uses a synthetic Git repository whose build-macos.sh is a stub, so no Rust
# build or signing key is needed. Run on macOS (the builder enforces Darwin arm64).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
BUILDER="$HERE/../build-macos-from-git.sh"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/stet-git-builder-test.XXXXXX")"
TMP="$(cd "$TMP" && pwd -P)"
trap '[ -n "${KEEP_TEST_TMP:-}" ] || rm -rf "$TMP"' EXIT

PASS=0
FAIL=0
TOTAL=0
ok() { TOTAL=$((TOTAL + 1)); PASS=$((PASS + 1)); echo "ok $TOTAL - $1"; }
bad() { TOTAL=$((TOTAL + 1)); FAIL=$((FAIL + 1)); echo "not ok $TOTAL - $1"; }
check() {
  local desc="$1"; shift
  if "$@"; then ok "$desc"; else bad "$desc"; fi
}

REMOTE="$TMP/remote"
mkdir -p "$REMOTE/tools/packaging" "$REMOTE/crates/stet-desktop" "$REMOTE/.cargo"
git init -q -b main "$REMOTE"
printf 'STET_UPDATE_PUBLIC_KEY_HEX = "test"\n' > "$REMOTE/.cargo/config.toml"
cat > "$REMOTE/Cargo.toml" <<'EOF'
[workspace]
members = []

[workspace.package]
version = "2.0.0"
EOF
cat > "$REMOTE/crates/stet-desktop/tauri.conf.json" <<'EOF'
{"version": "2.0.0"}
EOF
cat > "$REMOTE/tools/packaging/build-macos.sh" <<'EOF'
#!/bin/bash
set -euo pipefail
OUTPUT=""
SKIP_UPDATE=0
ARGS=("$@")
while [ $# -gt 0 ]; do
  case "$1" in
    --output) OUTPUT="${2:?}"; shift 2 ;;
    --skip-update) SKIP_UPDATE=1; shift ;;
    --overwrite|--offline) shift ;;
    --sign-identity|--signing-key|--notary-profile) shift 2 ;;
    *) echo "stub: unexpected argument $1" >&2; exit 2 ;;
  esac
done
[ -n "$OUTPUT" ]
[ -z "$(git status --porcelain)" ] || { echo "stub: source tree is dirty" >&2; exit 3; }
VERSION="$(python3 -c 'import json; print(json.load(open("crates/stet-desktop/tauri.conf.json"))["version"])')"
COMMIT="$(git rev-parse HEAD)"
BRANCH="${STET_MACOS_BUILD_BRANCH:-$(git rev-parse --abbrev-ref HEAD)}"
if [ -e "$OUTPUT" ]; then rm -rf "$OUTPUT"; fi
mkdir -p "$OUTPUT"
printf 'dmg %s\n' "$COMMIT" > "$OUTPUT/Stet-macos.dmg"
printf 'app %s\n' "$COMMIT" > "$OUTPUT/Stet-macos-app.zip"
if [ "$SKIP_UPDATE" -eq 0 ]; then
  printf 'update %s\n' "$COMMIT" > "$OUTPUT/Stet-macos-update.zip"
  printf '%s\n' "${ARGS[@]}" > "$OUTPUT/build-args.txt"
  (cd "$OUTPUT" && shasum -a 256 Stet-macos.dmg Stet-macos-app.zip Stet-macos-update.zip > SHA256SUMS.txt)
else
  printf '%s\n' "${ARGS[@]}" > "$OUTPUT/build-args.txt"
  (cd "$OUTPUT" && shasum -a 256 Stet-macos.dmg Stet-macos-app.zip > SHA256SUMS.txt)
fi
printf '%s\n' "${CARGO_TARGET_DIR:-}" > "$OUTPUT/target-dir.txt"
python3 - "$OUTPUT/macos-release.json" "$VERSION" "$COMMIT" "$BRANCH" <<'PY'
import json, sys
out, version, commit, branch = sys.argv[1:]
with open(out, "w") as handle:
    json.dump({"schema": 1, "version": version, "commit": commit, "branch": branch,
               "artifacts": {}}, handle)
PY
EOF
chmod 755 "$REMOTE/tools/packaging/build-macos.sh"
git -C "$REMOTE" add .
git -C "$REMOTE" -c user.name="Test" -c user.email="test@example.invalid" commit -q -m "base"
BASE_COMMIT="$(git -C "$REMOTE" rev-parse HEAD)"
git -C "$REMOTE" switch -q -c feat/test
printf 'second\n' > "$REMOTE/marker.txt"
git -C "$REMOTE" add marker.txt
git -C "$REMOTE" -c user.name="Test" -c user.email="test@example.invalid" commit -q -m "second"
HEAD_COMMIT="$(git -C "$REMOTE" rev-parse HEAD)"

# 1. Branch build from a clean clone, with pass-through flags and shared target dir.
OUT1="$TMP/out-branch"
set +e
"$BUILDER" --repo "$REMOTE" --ref feat/test --output "$OUT1" --offline --target-dir "$TMP/target" > "$TMP/out1.log" 2>&1
RC1=$?
set -e
check "branch build succeeds" test "$RC1" -eq 0
check "branch build reports requested commit" test "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["commit"])' "$OUT1/macos-release.json")" = "$HEAD_COMMIT"
check "branch build records requested branch" test "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["branch"])' "$OUT1/macos-release.json")" = "feat/test"
check "branch build includes update archive" test -f "$OUT1/Stet-macos-update.zip"
check "builder passes --offline" grep -qx -- '--offline' "$OUT1/build-args.txt"
check "builder forwards target dir" test "$(cat "$OUT1/target-dir.txt")" = "$TMP/target"
check "builder writes source record" python3 - "$OUT1/macos-build-source.json" "$HEAD_COMMIT" "$REMOTE" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
assert data["commit"] == sys.argv[2]
assert data["requested_ref"] == "feat/test"
assert data["repo"] == sys.argv[3]
assert data["clean_checkout"] is True
assert data["update_included"] is True
PY

# 2. Exact commit SHA, without update archive.
OUT2="$TMP/out-commit"
set +e
"$BUILDER" --repo "$REMOTE" --ref "$BASE_COMMIT" --output "$OUT2" --skip-update > "$TMP/out2.log" 2>&1
RC2=$?
set -e
check "commit-SHA build succeeds" test "$RC2" -eq 0
check "commit-SHA build pins exact commit" test "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["commit"])' "$OUT2/macos-release.json")" = "$BASE_COMMIT"
check "skip-update omits update archive" test ! -e "$OUT2/Stet-macos-update.zip"
check "skip-update recorded honestly" python3 - "$OUT2/macos-build-source.json" "$BASE_COMMIT" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
assert data["update_included"] is False
assert data["requested_ref"] == sys.argv[2]
PY

# 3. A version override is refused before building.
OUT3="$TMP/out-version"
set +e
"$BUILDER" --repo "$REMOTE" --ref feat/test --version 2.0.1 --output "$OUT3" > "$TMP/out3.log" 2>&1
RC3=$?
set -e
check "version mismatch is refused" test "$RC3" -ne 0
check "version mismatch explains the rule" grep -q "does not match source version 2.0.0" "$TMP/out3.log"
check "version mismatch creates no output" test ! -e "$OUT3"

# 4. Existing output is refused unless --overwrite is passed.
set +e
"$BUILDER" --repo "$REMOTE" --ref feat/test --output "$OUT1" > "$TMP/out4.log" 2>&1
RC4=$?
set -e
check "existing output is refused" test "$RC4" -ne 0
check "existing-output error names the path" grep -q "output already exists" "$TMP/out4.log"
set +e
"$BUILDER" --repo "$REMOTE" --ref feat/test --output "$OUT1" --overwrite > "$TMP/out4b.log" 2>&1
RC4B=$?
set -e
check "overwrite rebuild succeeds" test "$RC4B" -eq 0

# 5. Unknown ref fails without creating output.
OUT5="$TMP/out-missing"
set +e
"$BUILDER" --repo "$REMOTE" --ref does-not-exist --output "$OUT5" > "$TMP/out5.log" 2>&1
RC5=$?
set -e
check "unknown ref is refused" test "$RC5" -ne 0
check "unknown ref creates no output" test ! -e "$OUT5"
check "unknown ref error mentions the ref" grep -q "does-not-exist" "$TMP/out5.log"

# 6. Usage/help exits 0 without cloning.
set +e
"$BUILDER" --help > "$TMP/help.log" 2>&1
RC6=$?
set -e
check "help exits 0" test "$RC6" -eq 0
check "help documents remote repo option" grep -q -- "--repo" "$TMP/help.log"

echo "# pass $PASS"
echo "# fail $FAIL"
[ "$FAIL" -eq 0 ]
