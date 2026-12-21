#!/usr/bin/env bash
# Build the Machdock Objective-C test apps with `zig cc` (no Apple SDK needed).
# Usage: ./build.sh <path-to-zig> <output-dir>
set -euo pipefail
ZIG=${1:?Pfad zu zig fehlt}
OUT=${2:?Ausgabeordner fehlt}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT"
# -O2: debug builds pull in compiler-rt parts that need thread-local variables.
CC=("$ZIG" cc -target x86_64-macos -O2 -isystem "$HERE/include" -Wno-objc-root-class)
STUBS=("$HERE/stubs/libobjc.tbd" "$HERE/stubs/Foundation.tbd" "$HERE/stubs/CoreFoundation.tbd")
GUI=("${STUBS[@]}" "$HERE/stubs/AppKit.tbd")

"${CC[@]}" -fobjc-arc "$HERE/a_foundation.m" "${STUBS[@]}" -o "$OUT/a_foundation_arc"
"${CC[@]}" -fno-objc-arc "$HERE/a_foundation.m" "${STUBS[@]}" -o "$OUT/a_foundation_mrc"

make_app() { # name exe-source arc-flag bundle-id
    local app="$OUT/$1.app/Contents"
    mkdir -p "$app/MacOS"
    "${CC[@]}" "$3" "$HERE/$2" "${GUI[@]}" -o "$app/MacOS/$1"
    cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>$1</string>
    <key>CFBundleIdentifier</key><string>$4</string>
    <key>CFBundleName</key><string>$1</string>
    <key>CFBundleShortVersionString</key><string>1.0</string>
    <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
}
make_app "Hallo Fenster" b_hallo.m -fobjc-arc de.machdock.test.hallo
make_app "Rechner" c_rechner.m -fno-objc-arc de.machdock.test.rechner
echo "Fertig: $OUT"
