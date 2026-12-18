#!/usr/bin/env bash
# S00 binding comparison: the same preference round trip through UniFFI and a thin C ABI.
# Run after apps/macos/scripts/build.sh. Reuses its generated Swift bindings and header and
# builds the opt-in `comparison` library in target/comparison, so the app's library,
# Generated/ and Turnlilt.app stay untouched. Profiles are temporary and removed on exit.
#
#   apps/macos/Comparison/run.sh [echo_iterations] [read_iterations] [write_iterations]
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
generated="$root/apps/macos/Generated"
header="$generated/include/turnlilt_bindingsFFI.h"
target="$root/target/comparison"
work="$target/swift"
export MACOSX_DEPLOYMENT_TARGET=14.0

if [[ ! -f $header || ! -f $generated/Sources/TurnliltBindings/InterfaceHash.swift ]]; then
  echo "missing generated bindings: run apps/macos/scripts/build.sh first" >&2
  exit 1
fi

CARGO_TARGET_DIR="$target" cargo build --locked --release \
  --manifest-path "$root/Cargo.toml" -p turnlilt-bindings --features comparison

# One clang module holding both headers, so the C ABI header sees the generated RustBuffer.
rm -rf "$work"
mkdir -p "$work/include"
cat > "$work/include/module.modulemap" <<EOF
module turnlilt_bindingsFFI {
    header "$header"
    header "$here/turnlilt_comparison.h"
    export *
}
EOF

swiftc -O -module-name TurnliltComparison -I "$work/include" \
  "$generated"/Sources/TurnliltBindings/*.swift "$here/main.swift" \
  -L "$target/release" -lturnlilt_bindings -o "$work/turnlilt-comparison"

"$work/turnlilt-comparison" "$@"
