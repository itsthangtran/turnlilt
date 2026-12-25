# Turnlilt for macOS, in Rust

What is visible during a call is native AppKit, written in Rust. Every window that the user opens to
read or change something is [Rune](https://github.com/anomalyco/rune).

| Part | Made with | Where |
|---|---|---|
| Live panel, menu bar item and menu | AppKit | `src/platform/panel*`, `src/platform/menu.rs` |
| Global Hide shortcut | Carbon | `src/platform/shortcut.rs` |
| Settings, the questions before sharing and before leaving a meeting, meeting notes | Rune | the other files in `src` |

`src/platform` is the only place that may use `unsafe`, and `settings_page.rs` there is the only one
that opens anything outside Turnlilt. The reasons for this split, and what would
let a part move to Rune, are in the architecture decisions.

    apps/turnlilt/scripts/build.sh                                    # apps/turnlilt/.build/Turnlilt.app
    TURNLILT_VERIFY_APP=rust apps/macos/scripts/verify.sh run         # the journeys, on this app
