# Platform boundary

[ADR-010](../decisions/README.md#adr-010-shared-rust-core-with-native-applications) and [ADR-011](../decisions/README.md#adr-011-typed-in-process-native-integration) define this boundary. **Built**, except for the calendar, chosen files and stored keys. The Rust core decides when the panel may show. The Rust core must run headless on macOS, Windows and Linux. Only the Mac application is in scope.

The Mac app is written in Rust and calls the core's public API directly. [ADR-012](../decisions/README.md#adr-012-replace-the-swift-interface-with-rune) says what [Rune](https://github.com/anomalyco/rune) draws and what is AppKit. Start Meeting records the microphone and system audio of this Mac. Only the sample meeting uses made-up sound.

Speech needs no Swift layer: the [comparison](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-speech-engine-comparison.md#decision) chose an engine that runs in a helper process. Not decided: whether Rune stays if VoiceOver cannot learn the focus in an ordinary Rune window.

Below, “native app” means that app and its adapters. The core depends on no interface, device or platform code.

## Monorepo layout

| Location | Responsibility |
| --- | --- |
| `core/crates/turnlilt-core` | Shared domain and application logic, persistence and platform-neutral requests. Builds and tests without a UI runtime, device or production provider. |
| `core/crates/turnlilt-helper` | Starts, limits and ends the helper processes of the speech and caption crates below. Takes only the standard library. Knows no message and no retry rule. |
| `core/crates/turnlilt-speech` | Local speech recognition behind the core's `Speech` operation. The model runs in a helper process, `turnlilt-speech-engine`, so that native code cannot crash the app. Depend on the core, never the reverse. No policy or storage. |
| `core/crates/turnlilt-caption` | Local translation of one line behind the core's `Translate` operation. llama.cpp runs in a helper process, `turnlilt-caption-engine`, written in C++ and reached only through its pipes. Depend on the core, never the reverse. No policy or storage. |
| `core/crates/turnlilt-answer` | Answers from a project behind the core's `Answerer` operation. Asks the installed Claude Code in its own process and keeps to the [disclosure rules](disclosure.md#answers-from-a-project). Opens no connection itself. Depend on the core, never the reverse. No storage. |
| `apps/turnlilt` | The Mac app. Rune windows, and in `src/platform` the live panel, the menu bar item, the shortcut and every other call to macOS. No session rules or storage. |
| `apps/macos/capture` | Rust adapter for the microphone and system audio, see [recording](recording.md). It writes frames straight into the core's audio ring. |
| `apps/macos` | Scripts and Turnlilt Verify, the small Swift app that drives the Mac app from outside for the [journeys](../../.claude/skills/verify-turnlilt/SKILL.md). It is never shipped. |

Hand-written `unsafe` is allowed only in `apps/turnlilt/src/platform` and `apps/macos/capture`, each time with its reason.

Keep one Cargo workspace and lockfile at the repository root. The core, its speech, caption and answer crates and the helper crate under them are the only shared crates. The capture adapter belongs to the Mac application. The core depends on no bindings, GUI toolkits, native clients or platform implementations, even transitively. Native adapters implement operations defined by the core. A future client in another language goes through bindings and gets the same admission, authorization and ordering rules. Keep domain modules inside the core. Add a platform operation only when a feature consumes it. No empty client directories, plugin registry or per-domain crates. A future client implements the same operations and reuses the core tests rather than porting session rules.

## Application lifetime

At launch the native host opens one root core for its isolated app profile and retains it until shutdown. Share that instance across the menu, panel, Library, Settings and all note windows. Views own subscriptions, not the runtime. Closing a view detaches its subscription without stopping recording or shutting down other clients of the core. Failed initialization must not create a fallback store or a second coordinator.

## State and effects

Rust owns durable preferences, meeting records, migrations, retention and recovery. Its session coordinator alone admits capture. Rust chooses the captions and decides whether to hide or show the panel. The native app owns transient selection, focus, window geometry, accessibility and OS interactions. It reports observations and displays core state and never writes the database.

```mermaid
sequenceDiagram
  actor User
  participant UI as Mac menu
  participant Core as Rust core
  User->>UI: Change a preference
  UI->>Core: Set the preference
  Core->>Core: Validate and persist
  alt Committed
    Core-->>UI: Updated state and revision
    UI->>UI: Render the new value
  else Write failed
    Core-->>UI: Error and unchanged state
    UI->>UI: Keep old value and explain
  end
```

| Message | Contract |
| --- | --- |
| Command | What the user wants, with the session generation where one applies. Receiving it is not success. Serialize mutations in the core. Send explicit preference values, not a toggle that could run twice. |
| Query | Read a versioned snapshot such as the current preference or note. No side effects. Subscribe and reconcile revisions on launch, reconnect or a gap. Never overwrite newer state with a late reply. |
| Event | Core reports committed changes, failures and allowed presentation state in revision order. The native renderer reports actual visibility separately. |
| Platform effect and result | Rust requests a specific OS operation. The adapter performs it once and returns a correlated outcome: success, denied, unavailable, cancelled or failed. Match operation ID and session generation before accepting results. Release resources from rejected completions. |

The core exposes portable values, IDs and errors, not framework types or internal database records. The app and the core are one program from one locked build, so they cannot mismatch.

### Stable errors

Rust returns a stable machine-readable code and typed safe fields. For example, `capture.source_unavailable` identifies the selected input and `session.save_incomplete` distinguishes recoverable data from a complete save. Native clients localize the message and available actions. Never parse prose for control flow. An unfamiliar code maps to a safe failure, not success or automatic retry. Do not display raw provider or OS errors.

## Threading, ownership and shutdown

- Native UI updates run on the UI thread. Submit commands without blocking it. Core state transitions are serialized, but disk, capture and model work must not block admission or Stop. Never call back synchronously while holding a state lock. Take the core’s locks only in the order store, machine, panel, state, and call no client or input while holding one.
- The core has three threads of its own. One owns the inputs, their deadlines and the reader of the audio rings, and never waits for the disk or for speech. It also keeps the live transcript, which it stores with the audio and shows at most four times a second. One performs the store work of a recording in order. One wakes the clients, which then read the newest state. After Quit the app exits when the state says so, even if the disk hangs. The next launch recovers what was committed. If one of the first two threads breaks, the core tells the inputs to close, says so in its state and lets the app exit. The indicator stays on until each input has confirmed. It never goes on showing Recording.
- Borrowed input expires on return. Copy or transfer ownership only when work outlives the call. The allocating side provides the release operation. Each owned result or handle has one release path, including cancellation and failure. Convert recoverable failures to typed errors with safe context. Never unwind into a callback of macOS or include raw payloads in diagnostics.
- Cancellation closes the relevant request gate before asking workers to stop. Follow [session cutoffs](session-lifecycle.md#stop-and-finalization) and [delivery uncertainty](disclosure.md#cancellation-and-delivery). Repeated Stop is safe. A late successful device open must close the device, not start a new recording.
- On termination, stop admitting work, finalize active capture, detach subscriptions and drain or invalidate callbacks before releasing their targets and the core. On lost state, hide the panel at once, prevent new capture and close active inputs safely. Never fabricate Saved. A process crash requires recovery from committed data on relaunch.

## Audio data path

Use a separate bounded stream for each selected input. The native capture callback hands off batches with source identity, session generation, frame offset and format. Use preallocated buffers with explicit ownership transfer or a bounded copy into owned storage. Do not retain borrowed OS memory, serialize samples into control messages, wait on consumers or run inference on the callback thread.

Rust accepts frames only within each source cutoff, maps offsets to the session clock and routes accepted data to local ASR and, only with retention, the media writer. Return buffers once after all consumers finish. Account for overflow as a visible gap, not silence. Reserve an independent Stop path even if the stream is full. The ASR adapter reports normalized partials, revisions, final segments and faults regardless of engine. Rust controls ordering and publication.

## Capability differences

Report actual availability, OS permission and later loss separately. Unknown is not success. Native access never grants data disclosure.

| Native responsibility | Core response to absence or failure |
| --- | --- |
| Mic, system audio and local acceleration | Block invalid selected inputs before Start. During capture follow the [loss rules](session-lifecycle.md#ordering-and-failure-rules). Never silently change device or use remote inference. |
| Overlay, display and sharing signals | Use [presentation precedence](../lld.md#persistence-and-placement). Report unavailable surfaces. Preserve manual Hide and Stop. A share is any capture of the screen on this Mac. Settings says when macOS cannot tell. Never promise that the app finds every one. |
| Global shortcut. Calendar and notifications are not built. | Expose conflicts or unavailable automation. Keep menu controls and manual entry. |
| Chosen files (not built) | Keep platform handles native. Enforce [source scope](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md#source-scope) on every read. Report lost access and reconcile missed changes. |
| Private app directory and key store (keys are not built) | Supply approved storage locations and scoped credential access. A missing key disables affected remote work, not local review. Do not fall back to plaintext. |

## Binding decision and delivery

**UniFFI was chosen for the Swift app of 2026-12-18. Both are gone since [ADR-012](../decisions/README.md#adr-012-replace-the-swift-interface-with-rune).** The [comparison](https://github.com/itsthangtran/turnlilt/tree/c250db2/apps/macos/Comparison) with a C interface and its [measured run](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-native-meeting.md#s00-review) stay as evidence for a later client in another language.

The [build script](../../apps/turnlilt/scripts/build.sh) makes the app from one locked build and signs it as one unit. The app runs saves on a thread of its own, one after the other. At Quit it accepts no new requests and waits up to five seconds for the ones it already accepted, so a panel moved just before Quit is saved unless the disk hangs. Panel events and positions are answered from memory on the main thread and never wait for the disk. A notification from the core only wakes the app, which then reads the newest state, so a stale one cannot overwrite a newer one.

See [build and launch instructions](../../README.md#build-the-menu-app). Audio must still meet the [callback and buffer limits](recording.md#audio-path-limits). Control timings do not establish callback safety or audio performance.
