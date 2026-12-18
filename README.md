# Turnlilt

Turnlilt is a proposed macOS meeting prompter for people working in English as a second language. It follows a conversation and suggests a response the participant can say aloud. The transcript supports evidence and review, not the main live interface.

**Status:** S00 implements one menu preference, not meeting capture. The [sprint record](plans/261215-1455-turnlilt/phase-01-native-meeting.md) tracks verification and review. There is no installer or migration tool.

## Build the menu app

On an Apple Silicon Mac with Xcode and Rustup, run these commands from the repository root. Cargo uses the pinned toolchain and lockfile. The build generates Swift bindings and a static XCFramework before assembling the app. Leave `TURNLILT_SIGN_IDENTITY` unset for ad hoc signing, or set it locally to the SHA-1 of your Apple Development identity for signed verification.

```sh
apps/macos/scripts/build.sh
swift test --package-path apps/macos
profile=$(mktemp -d)
open -n apps/macos/.build/Turnlilt.app --args --profile "$profile"
```

Choose **Turnlilt > Keep Suggestions Floating**, then reopen the menu to check the result. Quit Turnlilt and repeat the `open` command with the same profile. The checkmark should persist. The app does not show suggestions yet.

## Check the portable core

```sh
cargo test --locked --no-fail-fast -p turnlilt-core
node scripts/check-core-dependencies.mjs
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
```

The [platform boundary](docs/architecture/platform-boundary.md) pairs one portable Rust core with native applications. Only the macOS app is in scope. Testing the core on Windows and Linux does not imply an app release there.

- [Design guide](docs/README.md): product flow, architecture, decisions and evidence standards.
- [Delivery plan](plans/261215-1455-turnlilt/plan.md): sprint backlog, dependencies and review gates.
- [Agent context](AGENTS.md): scope and safety rules for contributors using coding agents.
