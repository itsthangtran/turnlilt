#!/usr/bin/env bash
# Answers, on a real Mac, what no test can: which app macOS names when it asks about system audio,
# and what a tap delivers when it is denied, allowed, silent, after a change of output and after
# sleep. For the owner of the Mac, under ten minutes. Needs macOS 14.2 and an unlocked screen.
#
#   apps/macos/capture/device-session/run.sh build    # builds and signs, and starts nothing
#   apps/macos/capture/device-session/run.sh          # builds, then runs the session
#   apps/macos/capture/device-session/run.sh allowed  # from step 4, once Turnlilt has access
#
# It records only a soft tone that it plays itself, keeps levels and counts, and saves no audio. It
# first makes macOS forget its answer about system audio for Turnlilt, so that macOS asks again.
# LaunchServices starts it as Turnlilt, so that macOS asks for Turnlilt and never for the terminal.
#
# The app and its files are in the temporary directory of this user. From a checkout in Documents,
# macOS would first ask whether Turnlilt may read that folder.
set -euo pipefail

root=$(cd "$(dirname "$0")/../../../.." && pwd)
here="$root/apps/macos/capture/device-session"
part=${1:-denied}
case "$part" in
  build | denied | allowed) ;;
  *) echo "usage: run.sh [build | allowed]" >&2; exit 64 ;;
esac

identity=${TURNLILT_SIGN_IDENTITY:-$(security find-identity -v -p codesigning | awk '/"Apple Development:/ { print $2 }')}
if [ "$(wc -w <<<"$identity")" -ne 1 ]; then
  echo "Set TURNLILT_SIGN_IDENTITY to the SHA-1 of one Apple Development identity." >&2
  exit 2
fi
# Without symbolic links, as the list of processes shows it.
work="$(cd "$(getconf DARWIN_USER_TEMP_DIR)" && pwd -P)/turnlilt-device-session"
app="$work/Turnlilt.app"
# The app and its helper, by the full path of this copy and never by name.
ours() {
  ps -axww -o pid=,comm= |
    awk -v path="$app/Contents/MacOS/Turnlilt" '{ pid = $1; sub(/^ *[0-9]+ +/, ""); if ($0 == path) print pid }'
}
if [ -n "$(ours)" ]; then
  echo "A session is running already." >&2
  exit 2
fi
if [ "$part" != build ] && pgrep -x Turnlilt >/dev/null; then
  echo "Quit Turnlilt first." >&2
  exit 2
fi

export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --locked --release --manifest-path "$root/Cargo.toml" \
  -p turnlilt-capture-macos --features device-session --bin device-session
rm -rf "$work"
mkdir -p "$app/Contents/MacOS"
cp "${CARGO_TARGET_DIR:-$root/target}/release/device-session" "$app/Contents/MacOS/Turnlilt"
cp "$root/apps/turnlilt/Info.plist" "$app/Contents/Info.plist"
codesign --force --options runtime --timestamp=none --entitlements "$root/apps/turnlilt/entitlements.plist" \
  --sign "$identity" "$app" 2>/dev/null
codesign --verify --strict "$app"
if [ "$part" = build ]; then
  echo "Built and signed in $work. Nothing was started."
  exit
fi

run="$work/run"
results="$root/.evidence/device-session/$(date -u +%Y%m%dT%H%M%SZ)"
mkdir "$run"
: >"$run/in"
: >"$run/out"
{ sw_vers; git -C "$root" rev-parse HEAD; } >"$run/version"

limits() {
  echo "This session does not prove that Turnlilt records all other apps, because it records only its"
  echo "own tone. It proves nothing about a microphone."
}
finished() { grep -q '^Done\.$' "$run/out"; }
tail=
# Runs after every end, also after Control-C.
finish() {
  local pids complete=no
  if finished; then complete=yes; fi
  pids=$(ours)
  # shellcheck disable=SC2086 # one word for each process
  [ -z "$pids" ] || kill $pids 2>/dev/null || true
  if [ -n "$tail" ]; then
    kill "$tail" 2>/dev/null || true
    # Keeps the shell from reporting its end.
    wait "$tail" 2>/dev/null || true
  fi
  grep '^  = ' "$run/out" >"$run/summary" || true
  mkdir -p "$results" && cp "$run"/* "$results/" && rm -rf "$work"
  echo
  if [ "$complete" = yes ]; then
    echo "The session is complete."
  else
    echo "The session is NOT complete. What it found so far is saved."
    echo "If you had muted the Mac or changed its sound output, change that back now."
  fi
  limits
  echo "The results are in ${results#"$root"/}."
  echo "To take the permission away from Turnlilt again:"
  echo "  tccutil reset AudioCapture com.itsthangtran.turnlilt"
}
trap finish EXIT

limits
echo "You can stop at any time with Control-C. Then change the sound output and mute back yourself."
if [ "$part" = denied ]; then tccutil reset AudioCapture com.itsthangtran.turnlilt >/dev/null; fi
tail -n +1 -f "$run/out" &
tail=$!

session() {
  rm -f "$run/ended"
  # The app ends by itself once the process $$ is gone.
  (open -n -W "$app" --args session "$1" "$run" "$$" || true; touch "$run/ended" 2>/dev/null) &
  while [ ! -e "$run/ended" ]; do
    if IFS= read -r -t 1 line; then printf '%s\n' "$line" >>"$run/in"; fi
  done
  sleep 1
}

session "$part"
# macOS may quit an app whose access changes, or apply the change only to a new process.
if ! finished && [ "$part" = denied ]; then
  echo "Turnlilt starts again to use the new permission."
  : >"$run/in"
  session allowed
fi
finished
