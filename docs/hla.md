# High-level architecture

The app is macOS-first: SwiftUI owns the Library and review windows, and an AppKit panel owns the floating recommendation surface. A Swift session coordinator owns live state and is the only component that can publish cards. Do not put capture, inference calls or session state in view models.

```mermaid
flowchart LR
  Setup[Space and Folder setup] --> Session[Session coordinator]
  Capture[Native capture helper] --> ASR[Local ASR engines]
  ASR --> Session
  Session --> Panel[AppKit recommendation panel]
  Session --> Store[(SQLite and local audio)]
  Session --> Gate[Disclosure check]
  Gate --> Decision[Live inference adapter]
  Decision --> Session
  Store --> Review[SwiftUI History and playback]
  Store --> Summary[Local summary worker]
  Summary --> Store
```

| Owner | Contract | Failure boundary |
| --- | --- | --- |
| Capture | Emits source frames, source-specific status and an end signal. Prefer the existing Swift helper protocol until a signed spike disproves that choice. | Mic and system audio can fail independently. Silence is not disconnection. |
| ASR | Consumes local frames and emits time-stamped revisions and final segments. Reuse compatible engine binaries. Port the orchestration, not the model. | Engine delay or failure must not block Stop or allow a final segment to masquerade as live. |
| Session | Pins the Space and Folder context, owns the session ID and Stop boundary, selects the current card and persists events. | A failed provider must not stop recording or change the selected provider. |
| Persistence | Owns a Turnlilt-specific SQLite database and meeting audio directory, separate from Sufflor. | Retain a recoverable local session when data already written is valid. Never substitute another meeting's files. |
| Inference | Accepts purpose-specific input through the disclosure check. Live judgment and post-meeting summary are separate lifecycles. | Local transcript and review still run without a live provider. A failed summary leaves the saved transcript intact. |
| Panel and Library | Consume state and issue explicit user actions. | Window placement and input focus must not change capture state. No network or model call originates here. |

## Privacy and process model

Capture and ASR remain local. A remote live request can include only the approved recent text and the selected context subset. Check the destination, data scope and active session before creating each request. Logs record timing, status, model and sizes, not transcript bodies, context, provider secrets or raw evidence. Keep credentials outside the database and docs. Do not create a cloud relay, always-running daemon or plugin registry for the initial design.

Use one app-owned coordinator and the capture/ASR helpers justified by their current contracts. Keep the local summary worker behind one interface. Compare reuse of the existing Node worker against a native inference adapter before selecting its runtime. If the worker stays, it owns inference only, not session state or storage. [Decisions](decisions/README.md) and [LLD](lld.md) define the verification gates.
