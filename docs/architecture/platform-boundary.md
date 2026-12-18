# Platform boundary

[ADR-010](../decisions/README.md#adr-010-shared-rust-core-with-native-applications) and [ADR-011](../decisions/README.md#adr-011-typed-in-process-native-integration) define the target, not an existing build. The Rust core must run headless on macOS, Windows and Linux. Only the Mac application is in scope.

## Monorepo layout

| Planned location | Responsibility |
| --- | --- |
| `crates/turnlilt-core` | Shared domain and application logic, persistence and platform-neutral requests. Builds and tests without bindings, a UI runtime, device or production provider. |
| `crates/turnlilt-bindings` | Typed foreign function interface (FFI). Convert values, validate inputs, manage handles and deliver events. Depend on the core, never the reverse. No policy or storage. |
| `apps/macos` | Swift application, SwiftUI and AppKit views, bridge and native adapters. Package the matching bindings and core together. |

Start with these two crates in one workspace. Keep domain modules inside the core. Add a platform operation only when a feature consumes it. No empty client directories, plugin registry or per-domain crates. A future client implements the same operations and reuses the core tests rather than porting session rules.

## State and effects

Rust owns durable preferences, meeting records, migrations, retention and recovery. Its session coordinator alone admits capture and publishes live replies. Rust owns evidence validation, disclosure, inference routing and the decision to hide, float or dock. The native app owns transient selection, focus, window geometry, accessibility and OS interactions. It reports observations and displays core state, never writes the domain database or independently approves a send.

```mermaid
sequenceDiagram
  actor User
  participant UI as Mac menu
  participant Bridge as Typed bridge
  participant Core as Rust core
  User->>UI: Toggle Keep Suggestions Floating
  UI->>Bridge: Request explicit value
  Bridge->>Core: Set preference with request ID
  Core->>Core: Validate and persist
  alt Committed
    Core-->>Bridge: Updated state and revision
    Bridge-->>UI: Render checkmark
  else Write failed
    Core-->>Bridge: Error and unchanged state
    Bridge-->>UI: Keep old value and explain
  end
```

| Message | Contract |
| --- | --- |
| Command | Native intent with a request ID and applicable session generation. Acknowledging receipt is not success. Serialize mutations in the core. Send explicit preference values, not a toggle that could run twice. |
| Query | Read a versioned snapshot such as the current preference or note. No side effects. Subscribe and reconcile revisions on launch, reconnect or a gap. Never overwrite newer state with a late reply. |
| Event | Core reports committed changes, failures and allowed presentation state in revision order. The native renderer reports actual visibility separately. A redraw is not a new suggestion. |
| Platform effect and result | Rust requests a specific OS operation. The adapter performs it once and returns a correlated outcome: success, denied, unavailable, cancelled or failed. Match operation ID and session generation before accepting results. Release resources from rejected completions. |

The binding exposes portable values, IDs and errors, not Swift objects, framework types or internal database records. Check boundary compatibility at initialization. A mismatch prevents startup of core-dependent actions. Require matching signed components, not independent version negotiation.

## Threading, ownership and shutdown

- Native UI updates run on the UI thread. Submit commands without blocking it. Core state transitions are serialized, but disk, capture and model work must not block admission or Stop. Never call back synchronously while holding a state lock.
- Borrowed input expires on return. Copy or transfer ownership only when work outlives the call. The allocating side provides the release operation. Each owned result or handle has one release path, including cancellation and failure. Convert recoverable failures to typed errors with safe context. Never unwind across the FFI or include raw payloads in diagnostics.
- Cancellation closes the relevant request gate before asking workers to stop. Follow [session cutoffs](session-lifecycle.md#stop-and-finalization) and [delivery uncertainty](disclosure.md#cancellation-and-delivery). Repeated Stop is safe. A late successful device open must close the device, not start a new recording.
- On termination, stop admitting work, finalize active capture, detach subscriptions and drain or invalidate callbacks before releasing their targets and the core. On lost state or a broken bridge, hide suggestions immediately, prevent new capture and close active inputs safely. Never fabricate Saved. A process crash requires recovery from committed data on relaunch.

## Audio data path

Use a separate bounded stream for each selected input. The native capture callback hands off batches with source identity, session generation, frame offset and format. Use preallocated buffers with explicit ownership transfer or a bounded copy into owned storage. Do not retain borrowed OS memory, serialize samples into control messages, wait on consumers or run inference on the callback thread.

Rust accepts frames only within each source cutoff, maps offsets to the session clock and routes accepted data to local ASR and, only with retention, the media writer. Return buffers once after all consumers finish. Account for overflow as a visible gap, not silence. Reserve an independent Stop path even if the stream is full. The ASR adapter reports normalized partials, revisions, final segments and faults regardless of engine. Rust controls ordering and publication.

## Capability differences

Report actual availability, OS permission and later loss separately. Unknown is not success. Native access never grants data disclosure.

| Native responsibility | Core response to absence or failure |
| --- | --- |
| Mic, system audio and local acceleration | Block invalid selected inputs before Start. During capture follow the [loss rules](session-lifecycle.md#ordering-and-failure-rules). Never silently change device or use remote inference. |
| Overlay, display, Live visibility and sharing signals | Use [presentation precedence](../lld.md#persistence-and-placement). Report unavailable surfaces. Preserve manual Hide and Stop. Never promise reliable sharing detection. |
| Global shortcut, calendar and notifications | Expose conflicts or unavailable automation. Keep menu controls and manual entry. |
| File picker, authorized locations and change notifications | Keep platform handles native. Enforce [source scope](project-sources.md#source-scope) on every read. Report lost access and reconcile missed changes. |
| Private app directory and credential store | Supply approved storage locations and scoped credential access. A missing key disables affected remote work, not local review. Do not fall back to plaintext. |

## Binding decision and delivery

In S00 compare a generated binding candidate such as UniFFI with a thin C ABI against the same preference round trip. Record conversion cost, async cancellation, callback teardown, errors, memory ownership, build reproducibility and signed packaging. Consider future clients without building them. Choose the smallest boundary that passes the [verification matrix](../verification.md#portable-core-and-native-evidence). Record the choice and rejected alternative. No binding library is selected here.

Document the actual toolchain versions, clean core build and test commands, bridge generation or linking, signed app build and launch from an isolated profile only after reproducing them. Never publish signing credentials. A successful build alone does not verify audio transport or device behavior.
