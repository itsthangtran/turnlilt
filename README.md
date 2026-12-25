# Turnlilt

Turnlilt is a proposed macOS meeting prompter for people working in English as a second language. It follows a conversation and suggests a response the participant can say aloud. The transcript supports evidence and review, not the main live interface.

**Status:** The app has the live panel, but no meetings, recording or suggestions yet. The [sprint record](plans/261215-1455-turnlilt/phase-01-native-meeting.md) tracks verification and review. There is no installer.

## Build the menu app

On an Apple Silicon Mac with Xcode and Rustup, run these commands from the repository root. Cargo uses the pinned toolchain and lockfile. The build generates Swift bindings and a static XCFramework before assembling the app. Leave `TURNLILT_SIGN_IDENTITY` unset for ad hoc signing, or set it locally to the SHA-1 of your Apple Development identity for signed verification.

```sh
apps/macos/scripts/build.sh
swift test --package-path apps/macos
profile=$(mktemp -d)
open -n apps/macos/.build/Turnlilt.app --args --profile "$profile"
```

The menu bar shows **Turnlilt** with **Settings…** and **Quit Turnlilt**. To try the panel, quit and open the app again with made-up replies. This records nothing and needs a separate profile:

```sh
open -n apps/macos/.build/Turnlilt.app --args --profile "$profile" --sample-meeting
```

Choose **Turnlilt > Sample Data > Next Reply** to change the reply. Drag the panel, quit, and repeat the command with the same profile. The panel should return to the same place. Control-Shift-Command-H hides it from any app, and **Turnlilt > Show Suggestions** brings it back. Change the shortcut in Settings.

When this version opens a profile from an earlier one, it keeps a copy of the old data beside the new data, in a file such as `turnlilt.sqlite3.v2-backup`, named after the old version. An older profile gets one copy for each version it passes. It never replaces an existing file. If the name is taken, a number follows it, as in `turnlilt.sqlite3.v1-backup-2`.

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
