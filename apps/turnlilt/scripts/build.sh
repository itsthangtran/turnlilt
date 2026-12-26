#!/usr/bin/env bash
# Builds, packages and signs Turnlilt.app and prints its path. Needs Rust, CMake and Node.js. The
# speech model comes from .tools/speech. Without it there, the first build downloads 530 MB.
#
#   apps/turnlilt/scripts/build.sh                                   # ad hoc signature
#   TURNLILT_SIGN_IDENTITY=<certificate SHA-1> apps/turnlilt/scripts/build.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/../../.." && pwd)
cargo_out="${CARGO_TARGET_DIR:-$root/target}"
export MACOSX_DEPLOYMENT_TARGET=14.0

cargo build --locked --release --manifest-path "$root/Cargo.toml" \
  -p turnlilt-app --bin Turnlilt -p turnlilt-speech --bin turnlilt-speech-engine
app="$root/apps/turnlilt/.build/Turnlilt.app"
rm -rf "$app"
helper="$app/Contents/Helpers/turnlilt-speech-engine"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources/speech"
cp "$cargo_out/release/Turnlilt" "$app/Contents/MacOS/Turnlilt"
strip -x "$app/Contents/MacOS/Turnlilt" # a third of the file is local names
cp "$cargo_out/release/turnlilt-speech-engine" "$helper"
strip -x "$helper"
node "$root/scripts/fetch-speech-model.mjs" --into "$app/Contents/Resources/speech" >/dev/null
cp "$root/apps/turnlilt/Info.plist" "$app/Contents/Info.plist"
sign() { codesign --force --options runtime --timestamp=none --sign "${TURNLILT_SIGN_IDENTITY:--}" "$@"; }
# From the inside out. Only the app may use the microphone, not the program that runs the model.
sign --identifier com.itsthangtran.turnlilt.speech-engine "$helper"
sign --entitlements "$root/apps/turnlilt/entitlements.plist" "$app"
codesign --verify --strict --deep "$app"
echo "$app"
