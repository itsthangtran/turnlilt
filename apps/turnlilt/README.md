# Turnlilt for macOS

What is visible during a call is native AppKit, written in Rust. Every window that the user opens to
read or change something is [Rune](https://github.com/anomalyco/rune).

| Part | Made with | Where |
|---|---|---|
| Live panel, menu bar item and menu | AppKit | `src/platform/panel*`, `src/platform/menu.rs` |
| Global Hide shortcut | Carbon | `src/platform/shortcut.rs` |
| The Library, meeting notes, Settings, the questions before sharing and before leaving a meeting | Rune | the other files in `src` |

`src/platform` is the only place that may use `unsafe`, and `settings_page.rs` there is the only one
that opens anything outside Turnlilt. The reasons for this split, and what would
let a part move to Rune, are in the architecture decisions.

The app opens the microphone, system audio and the speech engine only in `src/capture.rs`. The engine is
a program of its own in `Contents/Helpers`, with its model and licences in `Contents/Resources/speech`.
The caption engine is a second one, with its files in `Contents/Resources/caption`. A build without the
caption model still has the helper and reports captions as unavailable.
`examples/caption_times.rs` plays a recorded call through both engines without a window and prints how late its captions are.
With `--trace` it also writes down every word of the call, so use made-up calls or public recordings only.
Only the app has the entitlement for the microphone. `--sample-meeting` uses made-up sound and the
made-up engine of `src/sample_speech.rs` instead. A launch with `--profile` cannot record real sound
unless it also has `--real-inputs`, and the real inputs are not compiled into the tests.

    apps/turnlilt/scripts/build.sh          # apps/turnlilt/.build/Turnlilt.app
    cargo test -p turnlilt-app               # the tests
    apps/macos/scripts/verify.sh run core-journeys   # the usual journeys
