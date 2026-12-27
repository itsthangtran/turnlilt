#!/usr/bin/env bash
# Builds, packages and signs Turnlilt.app and prints its path. Needs Rust, CMake and Node.js. The
# speech model comes from .tools/speech. Without it there, the first build downloads 530 MB.
#
# The caption model (5.2 GB) comes from .tools/caption. A build that is signed with a certificate
# requires it and downloads it if needed. An ad hoc build takes it if it is there, and otherwise
# succeeds without captions and says so. TURNLILT_CAPTIONS=required or optional overrides this.
#
#   apps/turnlilt/scripts/build.sh                                   # ad hoc signature
#   TURNLILT_SIGN_IDENTITY=<certificate SHA-1> apps/turnlilt/scripts/build.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/../../.." && pwd)
cargo_out="${CARGO_TARGET_DIR:-$root/target}"
export MACOSX_DEPLOYMENT_TARGET=26.0
captions=${TURNLILT_CAPTIONS:-$([ -n "${TURNLILT_SIGN_IDENTITY:-}" ] && echo required || echo optional)}
case $captions in required | optional) ;; *) echo "TURNLILT_CAPTIONS is required or optional" >&2; exit 64 ;; esac

cargo build --locked --release --manifest-path "$root/Cargo.toml" \
  -p turnlilt-app --bin Turnlilt -p turnlilt-speech --bin turnlilt-speech-engine
# The caption helper is C++ against the pinned llama.cpp. Its own file is compiled again each time,
# because CMake, like Cargo, goes by file times.
llama=$(node "$root/scripts/fetch-models.mjs" llama)
rm -rf "$cargo_out/caption-engine/CMakeFiles/turnlilt-caption-engine.dir"
cmake -S "$root/core/crates/turnlilt-caption/engine" -B "$cargo_out/caption-engine" -DLLAMA_DIR="$llama" \
  -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_DEPLOYMENT_TARGET="$MACOSX_DEPLOYMENT_TARGET" >&2
cmake --build "$cargo_out/caption-engine" --target turnlilt-caption-engine -j "$(sysctl -n hw.ncpu)" >&2
app="$root/apps/turnlilt/.build/Turnlilt.app"
rm -rf "$app"
helper="$app/Contents/Helpers/turnlilt-speech-engine"
caption_helper="$app/Contents/Helpers/turnlilt-caption-engine"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources/speech" "$app/Contents/Resources/caption"
cp "$cargo_out/release/Turnlilt" "$app/Contents/MacOS/Turnlilt"
strip -x "$app/Contents/MacOS/Turnlilt" # a third of the file is local names
cp "$cargo_out/release/turnlilt-speech-engine" "$helper"
strip -x "$helper"
node "$root/scripts/fetch-models.mjs" speech --into "$app/Contents/Resources/speech" >/dev/null
cp "$cargo_out/caption-engine/turnlilt-caption-engine" "$caption_helper"
strip -x "$caption_helper"
if [ "$captions" = required ] || [ -f "$root/.tools/caption/translate.gguf" ]; then
  node "$root/scripts/fetch-models.mjs" caption --into "$app/Contents/Resources/caption" >/dev/null
else
  node "$root/scripts/fetch-models.mjs" caption --into "$app/Contents/Resources/caption" --licenses-only >/dev/null
  missing="THIS APP HAS NO CAPTION MODEL: captions will be unavailable. Fetch it with: node scripts/fetch-models.mjs caption"
  [ -z "${GITHUB_ACTIONS:-}" ] || echo "::warning::$missing" >&2
  printf '\n!!! %s !!!\n\n' "$missing" >&2
fi
cp "$root/apps/turnlilt/Info.plist" "$app/Contents/Info.plist"
sign() { codesign --force --options runtime --timestamp=none --sign "${TURNLILT_SIGN_IDENTITY:--}" "$@"; }
# From the inside out. Only the app may use the microphone, not the programs that run the models.
sign --identifier com.itsthangtran.turnlilt.speech-engine "$helper"
sign --identifier com.itsthangtran.turnlilt.caption-engine "$caption_helper"
sign --entitlements "$root/apps/turnlilt/entitlements.plist" "$app"
codesign --verify --strict --deep "$app"
echo "$app"
