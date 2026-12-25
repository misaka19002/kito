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

# Ad-hoc signature: no certificate here, and it is not what clears Gatekeeper either. Homebrew
# installs the cask without a quarantine bit, which is what actually avoids the prompt.
codesign --force --timestamp=none --sign - "$bin"
codesign --verify --strict "$bin"
echo "==> signature=$(codesign -dv "$bin" 2>&1 | sed -n 's/^Signature=//p')"

[ "${1:-}" = "--check" ] && { echo "ok"; exit 0; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tarball="target/kito-v$version-x86_64-apple-darwin.tar.gz"
tar czf "$tarball" -C "$(dirname "$bin")" kito
echo "==> $tarball"
echo "==> cask:"
echo "    version \"$version\""
echo "    sha256 \"$(shasum -a 256 "$tarball" | awk '{print $1}')\""
