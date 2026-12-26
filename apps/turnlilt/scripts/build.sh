#!/usr/bin/env bash
# Builds, packages and signs Turnlilt.app and prints its path.
#
#   apps/turnlilt/scripts/build.sh                                   # ad hoc signature
#   TURNLILT_SIGN_IDENTITY=<certificate SHA-1> apps/turnlilt/scripts/build.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/../../.." && pwd)
cargo_out="${CARGO_TARGET_DIR:-$root/target}"
export MACOSX_DEPLOYMENT_TARGET=14.0

cargo build --locked --release --manifest-path "$root/Cargo.toml" -p turnlilt-app --bin Turnlilt
app="$root/apps/turnlilt/.build/Turnlilt.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp "$cargo_out/release/Turnlilt" "$app/Contents/MacOS/Turnlilt"
strip -x "$app/Contents/MacOS/Turnlilt" # a third of the file is local names
cp "$root/apps/turnlilt/Info.plist" "$app/Contents/Info.plist"
codesign --force --options runtime --timestamp=none \
  --sign "${TURNLILT_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict "$app"
echo "$app"
