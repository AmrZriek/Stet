#!/bin/bash
# Build, sign and package Stet for macOS (Apple Silicon).
#
# Outputs (in <output-root>/<version>/ unless --output is given):
#   Stet.app/                  signed app bundle (ad-hoc unless --sign-identity)
#   Stet-macos.dmg             drag-to-Applications installer with README + Install command
#   Stet-macos-app.zip         ditto archive of Stet.app
#   Stet-macos-update.zip      signed updater archive (Stet.app + manifest + Ed25519 sidecar)
#   SHA256SUMS.txt             digests for the three archives
#   macos-release.json         build/signing/provenance summary
#
# The update archive is signed with the Ed25519 private seed file and verified
# against the public key pinned in .cargo/config.toml (STET_UPDATE_PUBLIC_KEY_HEX).
# The same manifest trust anchor is used by the in-app macOS updater. If the
# private key is missing the keygen command printed in the handoff creates a
# compatible seed+PEM pair; never commit the seed or PEM to the repository.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION=""
OUTPUT_ROOT=""
OUTPUT=""
SIGN_IDENTITY="${STET_SIGN_IDENTITY:--}"
SIGNING_KEY="${STET_UPDATE_SIGNING_KEY:-$HOME/.config/stet/update-signing-key.hex}"
NOTARY_PROFILE="${STET_NOTARY_PROFILE:-}"
SKIP_BUILD=0
SKIP_UPDATE=0
OFFLINE=0
OVERWRITE=0

usage() {
  cat <<'EOF'
Usage: tools/packaging/build-macos.sh [options]
  --version <x.y.z>        Bundle version (default: crates/stet-desktop/tauri.conf.json)
  --output <dir>           Output directory (default: target/macos-packaging/<version>)
  --sign-identity <id>     codesign identity; "-" (default) is ad-hoc
  --signing-key <file>     Ed25519 seed hex file for the update manifest
                           (default: $HOME/.config/stet/update-signing-key.hex)
  --notary-profile <name>  notarytool keychain profile; requires a Developer ID identity
  --skip-build             Reuse target/release/stet-v2-desktop
  --skip-update            Do not build Stet-macos-update.zip
  --offline                Pass --offline to cargo
  --overwrite              Replace an existing output directory
  -h, --help               Show this help
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="${2:?--version needs a value}"; shift 2 ;;
    --output) OUTPUT="${2:?--output needs a value}"; shift 2 ;;
    --sign-identity) SIGN_IDENTITY="${2:?--sign-identity needs a value}"; shift 2 ;;
    --signing-key) SIGNING_KEY="${2:?--signing-key needs a value}"; shift 2 ;;
    --notary-profile) NOTARY_PROFILE="${2:?--notary-profile needs a value}"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --skip-update) SKIP_UPDATE=1; shift ;;
    --offline) OFFLINE=1; shift ;;
    --overwrite) OVERWRITE=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "build-macos: unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

fail() { echo "build-macos: FAILED - $*" >&2; exit 1; }
note() { echo "build-macos: $*"; }

[ "$(uname -s)" = "Darwin" ] || fail "macOS is required to build and sign the .app bundle"
ARCH="$(uname -m)"
[ "$ARCH" = "arm64" ] || fail "this package targets Apple Silicon (arm64); host is $ARCH"
for tool in cargo codesign ditto hdiutil zip plutil python3 shasum security; do
  command -v "$tool" >/dev/null 2>&1 || fail "required tool not found: $tool"
done

NOTICE_TARGET="aarch64-apple-darwin"
NOTICE_SCRIPT="$ROOT/tools/packaging/write-dependency-notices.py"
PYTHON="${STET_PYTHON:-python3}"
"$PYTHON" -c 'import tomllib' >/dev/null 2>&1 \
  || fail "the third-party notices need Python 3.11 or newer; '$PYTHON' is missing or older (set STET_PYTHON)"
[ -f "$NOTICE_SCRIPT" ] || fail "missing notices generator: $NOTICE_SCRIPT"

# Stops unless <dir> holds a complete inventory and notices for this target and Cargo.lock.
check_notices() {
  local dir="$1" name
  for name in THIRD-PARTY-NOTICES.txt dependency-inventory.json; do
    [ -s "$dir/$name" ] || fail "third-party notices: $name is missing or empty in $dir"
  done
  "$PYTHON" - "$dir" "$NOTICE_TARGET" "$ROOT/Cargo.lock" <<'PY' || fail "third-party notices in $dir are not valid for $NOTICE_TARGET"
import hashlib, json, os, sys
folder, target, lock = sys.argv[1:]
with open(os.path.join(folder, "dependency-inventory.json"), encoding="utf-8") as handle:
    data = json.load(handle)
with open(os.path.join(folder, "THIRD-PARTY-NOTICES.txt"), "rb") as handle:
    head = handle.read(4096).decode("utf-8", "replace").splitlines()
with open(lock, "rb") as handle:
    digest = hashlib.sha256(handle.read()).hexdigest()
problems = []
if data.get("target") != target:
    problems.append(f"inventory target is {data.get('target')!r}")
if f"Target: {target}" not in head:
    problems.append("notices were not written for this target")
if data.get("blockers") != []:
    problems.append("inventory lists unresolved blockers")
if data.get("cargo_lock_sha256") != digest:
    problems.append("inventory was made from a different Cargo.lock")
for problem in problems:
    print(f"build-macos: {problem}", file=sys.stderr)
sys.exit(1 if problems else 0)
PY
}

if [ -z "$VERSION" ]; then
  VERSION="$(python3 - "$ROOT/crates/stet-desktop/tauri.conf.json" <<'PY'
import json, sys
with open(sys.argv[1]) as handle:
    print(json.load(handle)["version"])
PY
)"
fi
[[ "$VERSION" =~ ^[0-9]+(\.[0-9]+){1,3}$ ]] || fail "version '$VERSION' is not a dotted numeric version"

if [ -z "$OUTPUT" ]; then
  [ -n "$OUTPUT_ROOT" ] || OUTPUT_ROOT="$ROOT/target/macos-packaging"
  OUTPUT="$OUTPUT_ROOT/$VERSION"
fi
if [ -e "$OUTPUT" ]; then
  [ "$OVERWRITE" -eq 1 ] || fail "output already exists: $OUTPUT (pass --overwrite or choose another --output)"
fi

CARGO_FLAGS=()
if [ "$OFFLINE" -eq 1 ]; then CARGO_FLAGS+=(--offline); fi

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/stet-macos-release.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
OUT_STAGE="$STAGE/out"
mkdir -p "$OUT_STAGE"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
case "$TARGET_DIR" in
  /*) ;;
  *) TARGET_DIR="$ROOT/$TARGET_DIR" ;;
esac
export CARGO_TARGET_DIR="$TARGET_DIR"
UPDATER="$TARGET_DIR/release/stet-v2-update"
DESKTOP="$TARGET_DIR/release/stet-v2-desktop"
if [ "$SKIP_BUILD" -eq 0 ]; then
  note "building release desktop and update tool"
  (cd "$ROOT" && cargo build --release --locked ${CARGO_FLAGS[@]+"${CARGO_FLAGS[@]}"} -p stet-v2-desktop -p stet-v2-update)
fi
[ -x "$DESKTOP" ] || fail "missing release desktop binary: $DESKTOP"
[ -x "$UPDATER" ] || fail "missing release update tool: $UPDATER"

PINNED_KEY="$(sed -n 's/^STET_UPDATE_PUBLIC_KEY_HEX = "\([0-9a-f]*\)"/\1/p' "$ROOT/.cargo/config.toml" | head -1)"
[ "${#PINNED_KEY}" -eq 64 ] || fail ".cargo/config.toml does not pin a 64-hex STET_UPDATE_PUBLIC_KEY_HEX"
if [ "$SKIP_UPDATE" -eq 0 ]; then
  [ -f "$SIGNING_KEY" ] || fail "update signing seed not found: $SIGNING_KEY (run: stet-v2-update keygen <seed.hex> <key.pem>)"
  KEY_PUBLIC="$("$UPDATER" public-key "$SIGNING_KEY")"
  [ "$KEY_PUBLIC" = "$PINNED_KEY" ] || fail "signing key public half $KEY_PUBLIC does not match pinned key $PINNED_KEY"
  note "update signing key matches pinned public key $PINNED_KEY"
fi

# ---------------------------------------------------------------------------
# Third-party notices for this target. Generated before the bundle is assembled,
# so a missing license text stops the build before anything is signed.
# ---------------------------------------------------------------------------
note "collecting third-party notices for $NOTICE_TARGET"
if [ "$OFFLINE" -eq 0 ]; then
  (cd "$ROOT" && cargo fetch --locked --target "$NOTICE_TARGET") || fail "cargo fetch failed for $NOTICE_TARGET"
fi
NOTICE_DIR="$STAGE/licenses"
NOTICE_STATUS=0
"$PYTHON" "$NOTICE_SCRIPT" --workspace-root "$ROOT" --target "$NOTICE_TARGET" --output "$NOTICE_DIR" || NOTICE_STATUS=$?
if [ "$NOTICE_STATUS" -eq 2 ]; then
  REPORT_DIR="$TARGET_DIR/macos-notice-report"
  mkdir -p "$REPORT_DIR"
  cp "$NOTICE_DIR/dependency-inventory.json" "$NOTICE_DIR/THIRD-PARTY-NOTICES.txt" "$REPORT_DIR/"
  "$PYTHON" - "$REPORT_DIR/dependency-inventory.json" >&2 <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as handle:
    for item in json.load(handle)["blockers"]:
        print(f"  [{item['kind']}] {item['package']}: {item['detail']}")
PY
  fail "license texts are missing (listed above, report in $REPORT_DIR); add reviewed entries under tools/packaging/license-supplements"
fi
[ "$NOTICE_STATUS" -eq 0 ] || fail "notices generator failed with exit $NOTICE_STATUS"
check_notices "$NOTICE_DIR"

# ---------------------------------------------------------------------------
# Assemble the app bundle.
# ---------------------------------------------------------------------------
APP="$STAGE/Stet.app"
APP_STAGE="$OUT_STAGE/Stet.app"
note "assembling Stet.app $VERSION"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$DESKTOP" "$APP/Contents/MacOS/stet-v2-desktop"
chmod 755 "$APP/Contents/MacOS/stet-v2-desktop"
cp "$ROOT/crates/stet-desktop/icons/icon.icns" "$APP/Contents/Resources/icon.icns"
cp "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE"
mkdir -p "$APP/Contents/Resources/licenses"
cp "$NOTICE_DIR/THIRD-PARTY-NOTICES.txt" "$NOTICE_DIR/dependency-inventory.json" "$APP/Contents/Resources/licenses/"
check_notices "$APP/Contents/Resources/licenses"
[ -f "$ROOT/docs/MACOS.md" ] && cp "$ROOT/docs/MACOS.md" "$APP/Contents/Resources/MACOS.md"
printf 'APPL????' > "$APP/Contents/PkgInfo"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>Stet</string>
  <key>CFBundleExecutable</key><string>stet-v2-desktop</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundleIdentifier</key><string>local.stet.v2.development</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Stet</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>__VERSION__</string>
  <key>CFBundleVersion</key><string>__VERSION__</string>
  <key>CFBundleGetInfoString</key><string>Stet __VERSION__</string>
  <key>NSHumanReadableCopyright</key><string>Copyright © 2026 Amr Zriek. GPL-3.0-only.</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSAccessibilityUsageDescription</key><string>Stet reads your selected text and replaces it only when you confirm, using macOS Accessibility.</string>
</dict>
</plist>
PLIST
/usr/bin/sed -i '' "s/__VERSION__/$VERSION/g" "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null || fail "generated Info.plist is not valid"

# ---------------------------------------------------------------------------
# Sign. Ad-hoc is the local default; a real Developer ID identity enables
# hardened runtime, timestamping and optional notarization.
# ---------------------------------------------------------------------------
if [ "$SIGN_IDENTITY" = "-" ]; then
  [ -z "$NOTARY_PROFILE" ] || fail "--notary-profile requires a Developer ID --sign-identity, not ad-hoc"
  note "signing ad-hoc (no Developer ID identity configured)"
  codesign --force --sign - "$APP"
else
  if ! security find-identity -v -p codesigning 2>/dev/null | grep -Fq "$SIGN_IDENTITY"; then
    fail "codesigning identity not found in the keychain: $SIGN_IDENTITY"
  fi
  note "signing with identity: $SIGN_IDENTITY"
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP"
fi
codesign --verify --deep --strict --verbose=2 "$APP" 2>&1 | sed 's/^/  codesign: /'
CODESIGN_INFO="$(codesign -dv --verbose=4 "$APP" 2>&1)"
CDHASH="$(printf '%s\n' "$CODESIGN_INFO" | sed -n 's/^CDHash=//p' | head -1)"
SIGNATURE_KIND="$(printf '%s\n' "$CODESIGN_INFO" | sed -n 's/^Signature=//p' | head -1)"
TEAM_ID="$(printf '%s\n' "$CODESIGN_INFO" | sed -n 's/^TeamIdentifier=//p' | head -1)"

NOTARIZED=0
if [ -n "$NOTARY_PROFILE" ]; then
  note "notarizing with keychain profile: $NOTARY_PROFILE"
  ditto -c -k --keepParent "$APP" "$STAGE/notarize.zip"
  xcrun notarytool submit "$STAGE/notarize.zip" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$APP"
  xcrun stapler validate "$APP"
  spctl --assess --type execute --verbose=4 "$APP" 2>&1 | sed 's/^/  spctl: /'
  NOTARIZED=1
fi

# ---------------------------------------------------------------------------
# Drag-to-Applications DMG with README and an optional one-click Install command.
# ---------------------------------------------------------------------------
note "building DMG installer"
DMG_ROOT="$STAGE/dmg-root"
mkdir -p "$DMG_ROOT"
ditto "$APP" "$DMG_ROOT/Stet.app"
ln -s /Applications "$DMG_ROOT/Applications"
cat > "$DMG_ROOT/Install Stet.command" <<'INSTALL'
#!/bin/bash
# Optional one-click installer. Drag-to-Applications also works.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
SOURCE="$HERE/Stet.app"
if [ ! -d "$SOURCE" ]; then echo "Stet.app is missing beside this installer."; exit 1; fi
echo "Verifying Stet.app..."
/usr/bin/codesign --verify --deep --strict "$SOURCE"
if pgrep -f '/Stet.app/Contents/MacOS/stet-v2-desktop' >/dev/null 2>&1; then
  echo "Quit Stet before installing or updating."; exit 1
fi
DEST_DIR="/Applications"
if [ ! -w "$DEST_DIR" ]; then
  DEST_DIR="$HOME/Applications"
fi
echo ""
read -r -p "Install folder [$DEST_DIR]: " CUSTOM_DIR
if [ -n "${CUSTOM_DIR:-}" ]; then
  CUSTOM_DIR="${CUSTOM_DIR/#\~/$HOME}"
  DEST_DIR="$CUSTOM_DIR"
fi
mkdir -p "$DEST_DIR"
DEST="$DEST_DIR/Stet.app"
BACKUP=""
if [ -e "$DEST" ]; then
  BACKUP="$DEST_DIR/.Stet.app.install-backup.$$"
  mv "$DEST" "$BACKUP"
fi
if /usr/bin/ditto "$SOURCE" "$DEST" && /usr/bin/codesign --verify --deep --strict "$DEST"; then
  /usr/bin/xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true
  if [ -n "$BACKUP" ]; then rm -rf "$BACKUP"; fi
  echo "Installed to $DEST"
  /usr/bin/open "$DEST"
else
  echo "Install failed; restoring the previous copy."
  rm -rf "$DEST"
  if [ -n "$BACKUP" ]; then mv "$BACKUP" "$DEST"; fi
  exit 1
fi
INSTALL
chmod 755 "$DMG_ROOT/Install Stet.command"
cat > "$DMG_ROOT/README.txt" <<EOF
Stet $VERSION for macOS (Apple Silicon)

INSTALL
1. Open Stet.app from this disk image, or drag it onto the Applications folder.
2. If macOS blocks the first launch, right-click Stet in Finder and choose Open.
   This build is ad-hoc signed ($SIGNATURE_KIND); it is not notarized unless the
   release record says otherwise.
3. The optional "Install Stet.command" copies Stet.app into /Applications,
   verifies its signature, removes the download quarantine flag and opens it.
   (Use it only if you trust this disk image.)
4. On first launch, grant Stet Accessibility access in System Settings ->
   Privacy & Security -> Device Control and Data Access (called Accessibility on
   older macOS releases). Stet needs it for selected-text access and global hotkeys.
5. Choose or download StetLM in Settings -> Models and load the model.

SHORTCUTS
F9 = Full Correction in Review; F10 = Spelling Only applied silently;
Shift+F9 = Rewrite & Polish. On a MacBook keyboard hold fn (fn+F9, fn+F10,
fn+Shift+F9) or enable "Use F1, F2, etc. keys as standard function keys".
Change bindings in Settings -> Shortcuts; Command is shown as Cmd.

UPDATES
The app stores its data in ~/Library/Application Support/Stet/V2. In
Settings -> About & Diagnostics, "Check for updates" reads the latest GitHub
release and verifies a signed update archive before replacing Stet.app.
Because ad-hoc signatures pin the binary hash, macOS will ask you to grant
Accessibility again after each update; the updater resets only Stet's stale
grant before relaunching. Previous versions are kept for rollback.

UNINSTALL
Turn off Settings -> General -> Start Stet at login, quit Stet from the menu
bar, then move Stet.app to the Trash. Delete ~/Library/Application Support/Stet/V2
only if you also want to remove settings, history, models and runtime files.

Stet is free software under GPL-3.0-only. Model and llama.cpp licenses are
separate; see the in-app license links and https://github.com/AmrZriek/Stet.
EOF
if [ "$NOTARIZED" -eq 1 ]; then
  cat >> "$DMG_ROOT/README.txt" <<EOF

This release was Developer ID signed and notarized (Team ID: $TEAM_ID).
EOF
fi
BG_SRC="$ROOT/tools/packaging/assets/dmg-background.png"
if [ -f "$BG_SRC" ]; then
  mkdir -p "$DMG_ROOT/.background"
  cp "$BG_SRC" "$DMG_ROOT/.background/background.png"
fi
cp "$ROOT/crates/stet-desktop/icons/icon.icns" "$DMG_ROOT/.VolumeIcon.icns"
DMG_RW="$STAGE/Stet-rw.dmg"
VOL_NAME="Stet $VERSION"
hdiutil create -volname "$VOL_NAME" -srcfolder "$DMG_ROOT" -ov -format UDRW "$DMG_RW" >/dev/null
MOUNT_POINT="$(mktemp -d "${TMPDIR:-/tmp}/stet-dmg-mount.XXXXXX")"
if hdiutil attach -readwrite -noverify -noautoopen -nobrowse -mountpoint "$MOUNT_POINT" "$DMG_RW" >/dev/null 2>&1; then
  if command -v SetFile >/dev/null 2>&1; then
    SetFile -a C "$MOUNT_POINT" 2>/dev/null || true
    SetFile -a V "$MOUNT_POINT/.background" 2>/dev/null || true
    SetFile -a V "$MOUNT_POINT/.VolumeIcon.icns" 2>/dev/null || true
  fi
  if [ -f "$MOUNT_POINT/.background/background.png" ]; then
    osascript >/dev/null 2>&1 <<OSA || note "Finder DMG styling skipped (headless environment)"
tell application "Finder"
  tell disk "$VOL_NAME"
    open
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set the bounds of container window to {240, 180, 900, 608}
    set viewOptions to the icon view options of container window
    set arrangement of viewOptions to not arranged
    set icon size of viewOptions to 96
    set background picture of viewOptions to file ".background:background.png"
    set position of item "Stet.app" of container window to {185, 195}
    set position of item "Applications" of container window to {475, 195}
    set position of item "Install Stet.command" of container window to {210, 470}
    set position of item "README.txt" of container window to {450, 470}
    close
    open
    update without registering applications
    delay 1
  end tell
end tell
OSA
  fi
  sync
  hdiutil detach "$MOUNT_POINT" >/dev/null 2>&1 || hdiutil detach -force "$MOUNT_POINT" >/dev/null 2>&1 || true
fi
rmdir "$MOUNT_POINT" 2>/dev/null || true
hdiutil convert "$DMG_RW" -format UDZO -imagekey zlib-level=9 -o "$OUT_STAGE/Stet-macos.dmg" >/dev/null
hdiutil verify "$OUT_STAGE/Stet-macos.dmg" >/dev/null || fail "DMG verification failed"
if [ -n "$NOTARY_PROFILE" ]; then
  note "notarizing DMG"
  xcrun notarytool submit "$OUT_STAGE/Stet-macos.dmg" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$OUT_STAGE/Stet-macos.dmg"
  xcrun stapler validate "$OUT_STAGE/Stet-macos.dmg"
fi

note "building app zip"
ditto -c -k --keepParent "$APP" "$OUT_STAGE/Stet-macos-app.zip"

# ---------------------------------------------------------------------------
# Signed update archive for the in-app macOS updater.
# ---------------------------------------------------------------------------
if [ "$SKIP_UPDATE" -eq 0 ]; then
  note "building signed update archive"
  PAYLOAD="$STAGE/update-payload"
  mkdir -p "$PAYLOAD"
  ditto "$APP" "$PAYLOAD/Stet.app"
  "$UPDATER" manifest "$PAYLOAD" "$VERSION" "$PAYLOAD/stet-update-manifest.txt" >/dev/null
  "$UPDATER" sign "$PAYLOAD/stet-update-manifest.txt" "$PAYLOAD/stet-update-signature.txt" "$SIGNING_KEY"
  "$UPDATER" verify "$PAYLOAD" --release | sed 's/^/  verify: /'
  (cd "$PAYLOAD" && zip -qry "$OUT_STAGE/Stet-macos-update.zip" Stet.app stet-update-manifest.txt stet-update-signature.txt)
  # Re-extract the shipped zip and verify it again, so the archive itself is proven.
  CHECK="$STAGE/update-check"
  mkdir -p "$CHECK"
  ditto -x -k "$OUT_STAGE/Stet-macos-update.zip" "$CHECK"
  "$UPDATER" verify "$CHECK" --release >/dev/null
  codesign --verify --deep --strict "$CHECK/Stet.app"
  check_notices "$CHECK/Stet.app/Contents/Resources/licenses"
  note "update archive re-extracted and verified against the pinned key"
fi

# ---------------------------------------------------------------------------
# Stage the app beside the artifacts and record digests.
# ---------------------------------------------------------------------------
ditto "$APP" "$APP_STAGE"
cd "$OUT_STAGE"
if [ -f Stet-macos-update.zip ]; then
  shasum -a 256 Stet-macos.dmg Stet-macos-app.zip Stet-macos-update.zip > SHA256SUMS.txt
else
  shasum -a 256 Stet-macos.dmg Stet-macos-app.zip > SHA256SUMS.txt
fi
COMMIT="$(cd "$ROOT" && git rev-parse --verify HEAD 2>/dev/null || echo unknown)"
BRANCH="${STET_MACOS_BUILD_BRANCH:-$(cd "$ROOT" && git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)}"
BUILT_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
python3 - "$OUT_STAGE/macos-release.json" "$VERSION" "$COMMIT" "$BRANCH" "$BUILT_AT" \
  "$SIGN_IDENTITY" "$SIGNATURE_KIND" "$CDHASH" "$TEAM_ID" "$NOTARIZED" "$PINNED_KEY" "$UPDATER" <<'PY'
import json, os, sys
out, version, commit, branch, built_at, identity, sig_kind, cdhash, team, notarized, key, updater = sys.argv[1:]
artifacts = {}
for name in ("Stet-macos.dmg", "Stet-macos-app.zip", "Stet-macos-update.zip"):
    path = os.path.join(os.path.dirname(out), name)
    if os.path.exists(path):
        import hashlib
        digest = hashlib.sha256(open(path, "rb").read()).hexdigest()
        artifacts[name] = {"bytes": os.path.getsize(path), "sha256": digest}
public = key
fingerprint = None
try:
    import subprocess
    status = subprocess.check_output([updater, "status", "/tmp/stet-macos-release-status-check"], text=True, stderr=subprocess.DEVNULL)
    for line in status.splitlines():
        if line.startswith("release trust key fingerprint:"):
            fingerprint = line.split(":", 1)[1].strip()
except Exception:
    pass
data = {
    "schema": 1,
    "product": "Stet",
    "platform": "macos-arm64",
    "version": version,
    "commit": commit,
    "branch": branch,
    "built_at": built_at,
    "signing_identity": identity,
    "signature_kind": sig_kind,
    "cdhash": cdhash,
    "team_id": team,
    "notarized": notarized == "1",
    "update_public_key_hex": public,
    "update_public_key_fingerprint": fingerprint,
    "artifacts": artifacts,
}
with open(out, "w") as handle:
    json.dump(data, handle, indent=2)
    handle.write("\n")
PY

cd "$ROOT"
if [ -e "$OUTPUT" ]; then rm -rf "$OUTPUT"; fi
mkdir -p "$(dirname "$OUTPUT")"
mv "$OUT_STAGE" "$OUTPUT"

note "done: $OUTPUT"
cat "$OUTPUT/SHA256SUMS.txt"
echo "Stet.app CDHash: $CDHASH ($SIGNATURE_KIND)"
echo "Update public key: $PINNED_KEY"
