#!/bin/sh
# Fast preview bundle; independent from the normal release app and its running process.
set -eu
cd "$(dirname "$0")"
if [ "$(uname -s)" != Darwin ]; then
    echo 'This packaging script requires macOS.' >&2
    exit 1
fi
if [ "${1-}" = --use-built ]; then
    shift
    test "$#" -eq 0
else
    ./run.sh build "$@"
fi
bundle="$(pwd)/target/STRATA-Test.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources/games"
binary_tmp="$bundle/Contents/MacOS/.strata-native.$$"
cp target/debug/strata-native "$binary_tmp"
mv -f "$binary_tmp" "$bundle/Contents/MacOS/strata-native"
cat > "$bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>strata-native</string>
<key>CFBundleIdentifier</key><string>local.strata.native.test</string>
<key>CFBundleName</key><string>STRATA Test</string>
<key>CFBundleDisplayName</key><string>STRATA Test</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
cp -R ../games/strata "$bundle/Contents/Resources/games/"
mkdir -p "$bundle/Contents/Resources/config" "$bundle/Contents/Resources/tools" "$bundle/Contents/Resources/Licenses"
cp ../games/strata/catalog/materials.json ../games/strata/catalog/objects.json "$bundle/Contents/Resources/config/"
cp tools/import-atlas.mjs tools/import-guide.mjs "$bundle/Contents/Resources/tools/"
cp ../engine-data/ui/Cantarell-LICENSE.txt "$bundle/Contents/Resources/Licenses/Cantarell.txt"
codesign --force --sign - "$bundle"
echo "$bundle"
