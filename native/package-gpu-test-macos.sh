#!/bin/sh
# Separate opt-in GPU flight preview. Does not launch/stop an existing app.
set -eu
cd "$(dirname "$0")"
./package-test-macos.sh "$@" >/dev/null
bundle="$(pwd)/target/STRATA-GPU-Test.app"
mkdir -p "$bundle/Contents/MacOS"
cp -R target/STRATA-Test.app/Contents/Resources "$bundle/Contents/"
cp target/STRATA-Test.app/Contents/Info.plist "$bundle/Contents/Info.plist"
binary_tmp="$bundle/Contents/MacOS/.strata-native.$$"
cp target/debug/strata-native "$binary_tmp"
mv -f "$binary_tmp" "$bundle/Contents/MacOS/strata-native"
cat > "$bundle/Contents/MacOS/strata-gpu" <<'RUNNER'
#!/bin/sh
exec "$(dirname "$0")/strata-native" --gpu-grains "$@"
RUNNER
chmod +x "$bundle/Contents/MacOS/strata-gpu"
/usr/libexec/PlistBuddy -c 'Set :CFBundleExecutable strata-gpu' "$bundle/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleIdentifier local.strata.native.gpu-test' "$bundle/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleName STRATA GPU Test' "$bundle/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Set :CFBundleDisplayName STRATA GPU Test' "$bundle/Contents/Info.plist"
codesign --force --sign - "$bundle"
echo "$bundle"
