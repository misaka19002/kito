#!/bin/sh
# Build kito for Intel Mac with macOS 15 as the deployment floor, then prove it.
#
# Run on an Intel (or Apple Silicon) Mac. Needs no CI runner, so it works on accounts
# where GitHub cancels the macOS jobs before they start.
#
#   ./scripts/mac-build.sh          # build, verify, tarball into target/
#   ./scripts/mac-build.sh --check  # verify only, no tarball
set -eu

cd "$(dirname "$0")/.."

command -v cargo >/dev/null 2>&1 || { echo "cargo not found: install Rust first" >&2; exit 1; }

echo "==> target x86_64-apple-darwin"
rustup target add x86_64-apple-darwin >/dev/null 2>&1 || true

# .cargo/config.toml already pins MACOSX_DEPLOYMENT_TARGET=15.0 in [env]; export it too so a
# build script that ignores cargo's env block still agrees.
MACOSX_DEPLOYMENT_TARGET=15.0 cargo build --release --target x86_64-apple-darwin

bin="target/x86_64-apple-darwin/release/kito"
wanted="15.0"
got=$(otool -l "$bin" | awk '/LC_BUILD_VERSION/{f=1} f&&/minos/{print $2; exit}')
echo "==> minos=$got (want $wanted)"
[ "$got" = "$wanted" ] || { echo "deployment target is $got, not $wanted" >&2; exit 1; }

arch=$(lipo -archs "$bin")
echo "==> archs=$arch"
[ "$arch" = "x86_64" ] || { echo "not an x86_64 binary" >&2; exit 1; }

[ "${1:-}" = "--check" ] && { echo "ok"; exit 0; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

# Same bundle layout and plist keys as .github/workflows/ci.yml, so the local dmg and the
# released one are interchangeable.
app="dist/kito.app"
rm -rf dist
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/kito"
WANTED_MACOS="$wanted" GITHUB_REF_NAME="v$version" python3 -c "import os,plistlib;v=os.environ['GITHUB_REF_NAME'].lstrip('v');plistlib.dump({'CFBundleName':'kito','CFBundleDisplayName':'kito','CFBundleIdentifier':'io.github.misaka19002.kito','CFBundleExecutable':'kito','CFBundlePackageType':'APPL','CFBundleShortVersionString':v,'CFBundleVersion':v,'CFBundleInfoDictionaryVersion':'6.0','LSMinimumSystemVersion':os.environ['WANTED_MACOS'],'NSHighResolutionCapable':True,'NSSupportsAutomaticGraphicsSwitching':True},open('$app/Contents/Info.plist','wb'))"
plutil -lint "$app/Contents/Info.plist" >/dev/null

codesign --force --timestamp=none --sign - "$app"
codesign --verify --deep --strict "$app"
echo "==> signature=$(codesign -dv "$app" 2>&1 | sed -n 's/^Signature=//p')"

ln -sfn /Applications dist/Applications
dmg="kito-v$version.dmg"
zip="kito-v$version.zip"
rm -f "$dmg" "$zip"
hdiutil create -volname "kito" -srcfolder dist -ov -format UDZO "$dmg" >/dev/null
hdiutil verify "$dmg" >/dev/null
# ditto rather than zip: it keeps the bundle's extended attributes and symlinks.
ditto -c -k --sequesterRsrc --keepParent dist/kito.app "$zip"
echo "==> $dmg  $(shasum -a 256 "$dmg" | awk '{print $1}')"
echo "==> $zip  $(shasum -a 256 "$zip" | awk '{print $1}')"
echo "==> cask:"
echo "    version \"$version\""
echo "    sha256 \"$(shasum -a 256 "$dmg" | awk '{print $1}')\""
