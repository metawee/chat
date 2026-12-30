#!/bin/bash
# Checks the built Mac program: first run, saved settings and the chosen link name.
# Usage: tests/mac-smoke.sh CWS-WhatsApp-Mac.dmg
# It tries a copy under a different id, so an installed program and its settings are never touched.
# The copy sits in ~/Applications for a moment: macOS does not find programs in temporary folders by id.
set -uo pipefail
fail() { echo "failed: $1"; exit 1; }
DMG=$1; REAL=com.shawkygroup.whatsapp; TEST=com.shawkygroup.whatsapt; SCHEME=cwssmokemac
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
WORK=$(mktemp -d); MOUNT=$WORK/disk; APP="$HOME/Applications/CWS Smoke.app"; DATA="$HOME/Library/Application Support/$TEST"
PID=; WEB=

stop_app() { [ -n "$PID" ] && kill "$PID" 2>/dev/null && wait "$PID" 2>/dev/null; PID=; }
clean() {
  stop_app; [ -n "$WEB" ] && kill "$WEB" 2>/dev/null && wait "$WEB" 2>/dev/null
  "$LSREGISTER" -u "$DATA/link/CWS WhatsApp Link.app" 2>/dev/null; "$LSREGISTER" -u "$APP" 2>/dev/null
  hdiutil detach -quiet "$MOUNT" 2>/dev/null
  rm -rf "$WORK" "$APP" "$DATA" "$HOME/Library/WebKit/$TEST" "$HOME/Library/Caches/$TEST"
}
for old in "$DATA" "$APP"; do [ -e "$old" ] && fail "$old is already there"; done
trap clean EXIT
wait_for() { for _ in $(seq 1 30); do "$2" && { echo "ok: $1"; return; }; sleep 0.5; done; fail "$1"; }
start_app() { "$APP/Contents/MacOS/cws-whatsapp" >"$WORK/app.log" 2>&1 & PID=$!; }
# Widths of the program's ordinary windows. Needs no permission from the user.
widths() { osascript -l JavaScript -e "ObjC.import('CoreGraphics'); ObjC.import('Foundation');
  ObjC.deepUnwrap(ObjC.castRefToObject(\$.CGWindowListCopyWindowInfo(1, 0)))
    .filter(w => w.kCGWindowOwnerPID == $PID && w.kCGWindowLayer == 0).map(w => w.kCGWindowBounds.Width).join(' ')"; }
settings_shown() { [ "$(widths)" = 560 ]; }
site_asked() { grep -q 'GET / ' "$WORK/web.log"; }
link_asked() { grep -q 's_smoketest12345' "$WORK/web.log"; }

mkdir "$MOUNT"; hdiutil attach -quiet -nobrowse -readonly -mountpoint "$MOUNT" "$DMG" || fail 'the disk image opens'
SOURCE=$(ls -d "$MOUNT"/*.app)
codesign --verify --deep --strict "$SOURCE" || fail 'the signature is whole'
[ "$(lipo -archs "$SOURCE/Contents/MacOS/cws-whatsapp" | tr ' ' '\n' | sort | xargs)" = 'arm64 x86_64' ] || fail 'one file for both kinds of Mac'
echo "ok: signed, for both kinds of Mac, version $(defaults read "$SOURCE/Contents/Info" CFBundleShortVersionString)"

mkdir -p "$HOME/Applications"; cp -R "$SOURCE" "$APP"
perl -0777 -pi -e "s/\Q$REAL\E/$TEST/g" "$APP/Contents/MacOS/cws-whatsapp"
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $TEST" "$APP/Contents/Info.plist"
codesign --force --sign - "$APP" 2>/dev/null || fail 'the test copy is signed'
"$LSREGISTER" -f "$APP"

start_app
wait_for 'first run opens the settings, not a site' settings_shown
[ -e "$DATA/settings.json" ] && fail 'settings were saved before anyone pressed save'
stop_app

mkdir -p "$WORK/site"; echo '<title>smoke</title>' >"$WORK/site/index.html"
python3 -I -u -m http.server 18765 --bind 127.0.0.1 --directory "$WORK/site" >"$WORK/web.log" 2>&1 & WEB=$!
mkdir -p "$DATA"; printf '{"url":"http://127.0.0.1:18765/","scheme":"%s"}' "$SCHEME" >"$DATA/settings.json"
start_app
wait_for 'saved settings open the site directly' site_asked
helper_ready() { [ -d "$DATA/link/CWS WhatsApp Link.app/Contents/_CodeSignature" ]; }
wait_for 'the chosen link name is made on this computer' helper_ready
sleep 2
open "$SCHEME://launch?session=s_smoketest12345"
wait_for 'the chosen link opens the chat in the open window' link_asked
[ "$(pgrep -f "$APP/Contents/MacOS" | wc -l | tr -d ' ')" = 1 ] || fail 'the link opened a second copy'
echo 'ok: still one copy'
stop_app; start_app; : >"$WORK/web.log"
wait_for 'settings are still there after closing the program' site_asked
