#!/bin/bash
# Uninstall Stet from macOS without touching user data unless --purge-data is passed.
#
#   tools/packaging/uninstall-macos.sh [--app /path/to/Stet.app] [--purge-data] [--yes]
#
# Removes:
#   - the installed Stet.app (moved to the Trash, not deleted outright)
#   - ~/Library/LaunchAgents/local.stet.v2.development.plist only when its
#     ProgramArguments point at that Stet.app
# With --purge-data (and --yes or an interactive confirmation):
#   - ~/Library/Application Support/Stet/V2 (settings, history, models, runtime)
#   - Stet's Accessibility grant (tccutil reset Accessibility local.stet.v2.development)
set -euo pipefail

APP=""
PURGE=0
ASSUME_YES=0
while [ $# -gt 0 ]; do
  case "$1" in
    --app) APP="${2:?--app needs a path}"; shift 2 ;;
    --purge-data) PURGE=1; shift ;;
    --yes) ASSUME_YES=1; shift ;;
    -h|--help)
      sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    *) echo "uninstall-macos: unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ -z "$APP" ]; then
  for candidate in "/Applications/Stet.app" "$HOME/Applications/Stet.app"; do
    if [ -d "$candidate" ]; then APP="$candidate"; break; fi
  done
fi
[ -n "$APP" ] && [ -d "$APP" ] || { echo "uninstall-macos: Stet.app was not found in /Applications or ~/Applications; pass --app." >&2; exit 1; }
APP="$(cd "$(dirname "$APP")" && pwd)/$(basename "$APP")"
PLIST="$HOME/Library/LaunchAgents/local.stet.v2.development.plist"
DATA="$HOME/Library/Application Support/Stet/V2"
BUNDLE_ID="local.stet.v2.development"

echo "Stet app: $APP"
if pgrep -f "$APP/Contents/MacOS/stet-v2-desktop" >/dev/null 2>&1; then
  echo "Quitting running Stet..."
  osascript -e "tell application id \"$BUNDLE_ID\" to quit" >/dev/null 2>&1 || true
  sleep 2
fi

if [ -f "$PLIST" ]; then
  # Remove the login item only when it launches this exact app bundle.
  if /usr/bin/python3 - "$PLIST" "$APP/Contents/MacOS/stet-v2-desktop" <<'PY'
import plistlib, sys
plist_path, executable = sys.argv[1], sys.argv[2]
try:
    with open(plist_path, "rb") as handle:
        args = plistlib.load(handle).get("ProgramArguments", [])
except Exception:
    sys.exit(1)
sys.exit(0 if args and args[0] == executable else 1)
PY
  then
    launchctl bootout "gui/$(id -u)/$BUNDLE_ID" >/dev/null 2>&1 || true
    rm -f "$PLIST"
    echo "Removed login item $PLIST"
  else
    echo "Preserved $PLIST because it does not point at $APP."
  fi
else
  echo "No login item at $PLIST"
fi

if [ "$PURGE" -eq 1 ]; then
  if [ "$ASSUME_YES" -ne 1 ]; then
    printf 'Delete %s (settings, history, models, runtime)? [y/N] ' "$DATA"
    read -r answer || answer=""
    case "$answer" in y|Y|yes|YES) ;; *) echo "Aborted; nothing removed."; exit 1 ;; esac
  fi
  if [ -d "$DATA" ]; then
    rm -rf "$DATA"
    echo "Removed $DATA"
  fi
  /usr/bin/tccutil reset Accessibility "$BUNDLE_ID" >/dev/null 2>&1 || true
  echo "Reset Stet's Accessibility grant."
else
  echo "Kept user data at $DATA (pass --purge-data to remove it)."
fi

mkdir -p "$HOME/.Trash"
TRASHED="$HOME/.Trash/$(basename "$APP" .app)-$(date +%Y%m%d-%H%M%S).app"
mv "$APP" "$TRASHED"
echo "Moved $APP to $TRASHED"
echo "Stet is uninstalled."
