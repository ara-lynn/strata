#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ "$(uname -s)" != Darwin ]; then
    echo 'This packaging script requires macOS.' >&2
    exit 1
fi
./run.sh build --release "$@"
bundle="$(pwd)/target/STRATA.app"
mkdir -p "$bundle/Contents/MacOS"
binary_tmp="$bundle/Contents/MacOS/.strata-native.$$"
cp target/release/strata-native "$binary_tmp"
mv -f "$binary_tmp" "$bundle/Contents/MacOS/strata-native"
cat > "$bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>strata-native</string>
<key>CFBundleIdentifier</key><string>local.strata.native</string>
<key>CFBundleName</key><string>STRATA</string>
<key>CFBundleDisplayName</key><string>STRATA Native</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
mkdir -p "$bundle/Contents/Resources/games"
cp -R ../games/strata "$bundle/Contents/Resources/games/"
mkdir -p "$bundle/Contents/Resources/config"
cp ../games/strata/catalog/materials.json ../games/strata/catalog/objects.json "$bundle/Contents/Resources/config/"
mkdir -p "$bundle/Contents/Resources/tools"
cp tools/import-atlas.mjs tools/import-guide.mjs "$bundle/Contents/Resources/tools/"
mkdir -p "$bundle/Contents/Resources/Licenses"
cp ../engine-data/ui/Cantarell-LICENSE.txt "$bundle/Contents/Resources/Licenses/Cantarell.txt"
codesign --force --sign - "$bundle"
echo "$bundle"
