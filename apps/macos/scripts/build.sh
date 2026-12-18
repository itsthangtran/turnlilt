#!/usr/bin/env bash
# Builds the Rust core, generates the matching Swift bindings and XCFramework, then packages
# and signs Turnlilt.app. Every product is regenerated from the checkout; nothing is copied in.
#
#   apps/macos/scripts/build.sh                                   # ad hoc signature
#   TURNLILT_SIGN_IDENTITY=<certificate SHA-1> apps/macos/scripts/build.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/../../.." && pwd)
package="$root/apps/macos"
generated="$package/Generated"
bindings="$root/core/crates/turnlilt-bindings"
cargo_out="${CARGO_TARGET_DIR:-$root/target}"
export MACOSX_DEPLOYMENT_TARGET=14.0

cargo build --locked --release --manifest-path "$root/Cargo.toml" -p turnlilt-bindings
library="$cargo_out/release/libturnlilt_bindings.a"

rm -rf "$generated"
mkdir -p "$generated/include" "$generated/Sources/TurnliltBindings"
# The generator runs as a debug build so its `cli` feature never touches the release library.
bindgen=(cargo run --locked --quiet --manifest-path "$root/Cargo.toml" -p turnlilt-bindings
  --features cli --bin uniffi-bindgen-swift --)
"${bindgen[@]}" "$library" "$generated/include" --headers --modulemap --module-name turnlilt_bindingsFFI \
  --modulemap-filename module.modulemap
"${bindgen[@]}" "$library" "$generated/Sources/TurnliltBindings" --swift-sources

# Declares the plain C hash export next to the UniFFI header (see turnlilt-bindings/build.rs).
header=$(ls "$generated"/include/*.h)
printf '\nuint64_t turnlilt_bindings_interface_hash(void);\n' >> "$header"
ffi_module=$(basename "$header" .h)
hash=$(shasum -a 256 "$bindings/src/lib.rs" | cut -c1-16)
cat > "$generated/Sources/TurnliltBindings/InterfaceHash.swift" <<EOF
import $ffi_module

/// False when the linked core was built from a different FFI interface than these bindings.
/// Check before the first UniFFI call, whose own checksum mismatch is fatal.
public func bindingsMatchLinkedCore() -> Bool {
    turnlilt_bindings_interface_hash() == 0x$hash
}
EOF

xcodebuild -create-xcframework -library "$library" -headers "$generated/include" \
  -output "$generated/turnlilt_bindingsFFI.xcframework" >/dev/null

swift build --package-path "$package" -c release --product Turnlilt
bin=$(swift build --package-path "$package" -c release --show-bin-path)
app="$package/.build/Turnlilt.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp "$bin/Turnlilt" "$app/Contents/MacOS/Turnlilt"
cp "$package/Resources/Info.plist" "$app/Contents/Info.plist"
codesign --force --options runtime --timestamp=none \
  --sign "${TURNLILT_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict "$app"
echo "$app"
