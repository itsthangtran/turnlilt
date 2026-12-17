# High-level architecture

The app is macOS-first: SwiftUI owns the Library and review windows, and an AppKit panel owns the floating recommendation surface. A Swift session coordinator owns live state and is the only component that can publish cards. Do not put capture, inference calls or session state in view models.

```mermaid
flowchart LR
  Calendar[Optional calendar] --> Setup[Local preferences and proposed context]
  Entry[Notification, menu or Library] --> Setup
  Setup -->|Explicit Start or Switch| Session[Session coordinator]
  Store -->|Scoped decisions at Start| Session
  Review -->|Explicit confirmation| Store
  Session -->|Start and Stop| Capture[Native capture]
  Capture -->|Frames and source status| Session
  Session -->|Accepted frames| ASR[Local ASR]
  ASR --> Session
  Session --> Placement[Visibility and placement]
  Placement --> Panel[Hidden, floating or docked]
  Session --> Store[(SQLite and local audio)]
  Session --> Window[Session working memory and scoped selection]
  Window --> Gate[Disclosure check]
  Gate --> Decision[Live inference adapter]
  Decision -->|Proposal only| Session
  Store --> Review[SwiftUI Library and note review]
  Review -->|Explicit question| Ask[Scoped Ask]
  Store -->|Authorized evidence| Ask
  Ask --> AskGate[Independent disclosure check]
  AskGate --> Answer[Cited answer or insufficient evidence]
  Review --> Job[App summary job]
  Store --> Job
  Job --> Summary[Local summary worker]
  Summary --> Job
  Job --> Store
```

| Owner | Contract | Failure boundary |
| --- | --- | --- |
| Notification, menu and Library | Use one local resolver for display and admission. The coordinator serializes Start, Resume and [meeting switches](lld.md#switch-meeting). | Calendar denial leaves manual Start available. Browsing never mutates capture. A proposed destination cannot open inputs or inherit authority. |
| Reply presentation | One coordinator decision combines manual Hide, sharing protection, personal placement and Live visibility. The views render only that result. | No duplicate reply or permission change on a surface transition. Keep recording status and Stop independent. |
| MeetingNote | The store groups sessions in one Space. Resume and active Folder changes go through the coordinator’s Start boundary. | Filing never changes evidence access. A failed continuation preserves the earlier sessions. |
| Ask | Accept an explicit question from Live, a note or Library. Filter sources before retrieval and check again before dispatch and display. | No live grant reuse, automatic remote fallback or writes to project knowledge. |
| Capture | Emits source frames, source-specific status and an end signal. The session routes accepted frames to ASR and, only with retention, to the media writer. | Mic and system audio can fail independently. Silence is not disconnection. Do not switch to an unselected device. |
| ASR | Consumes local frames and emits time-stamped revisions and final segments. Recognition hints and spelling corrections have separate rules. | Engine delay or failure must not block Stop or allow a final segment to masquerade as live. |
| Session | Pins the Space and Folder context, owns the session ID and Stop boundary, selects the current card and persists events. | A failed provider must not stop recording or change the selected provider. |
| Persistence | Owns a Turnlilt-specific SQLite database and meeting audio directory. | Retain a recoverable local session when data already written is valid. Never substitute another meeting's files. |
| Inference | Accepts purpose-specific input through the disclosure check. Live judgment and post-meeting summary are separate lifecycles. | Local transcript and review still run without a live provider. A failed summary leaves the saved transcript intact. |
| App summary job | Reads a saved transcript through the store, invokes the local worker and submits a completed result to the store. | Ignore cancelled or superseded jobs. The worker cannot open the meeting database or publish a revision. |
| Panel and Library | Consume state and issue explicit user actions. | Window placement and input focus must not change capture state. No network or model call originates here. |

[Conversation intelligence](conversation-intelligence.md) is part of the coordinator, not a separate agent with storage or tool privileges. The app updates working memory locally even when inference is unavailable. It sends a bounded window only for an eligible decision. The model may infer intent and propose text. The coordinator compares that proposal with current evidence and the open issue before exposing it to the panel. The panel reports when a card actually becomes visible.

The store separates session history from [confirmed project decisions](lld.md#project-decisions). Summary generation can propose a decision but cannot publish project knowledge. Review sends explicit confirmations to the store. The session resolves context locally and selects relevant evidence per opportunity. No separate memory agent or automatic indexing of past calls is needed.

## Privacy and process model

The [note and Ask contracts](lld.md#ask-and-note-review) govern review across sessions. Live and Ask share permission checks but have independent request identities and cancellation. Neither needs an account. A note is a reading surface, not an authorization boundary.

Capture and ASR remain local. A remote live request can include only the approved recent text and the selected context subset. Check the destination, data scope and active session before creating each request. Logs record timing, status, model and sizes, not transcript bodies, context, provider secrets or raw evidence. Keep credentials outside the database and docs. Do not create a cloud relay, always-running daemon or plugin registry for the initial design.

The coordinator owns admission, not signal processing. Keep disk and model work off the capture path. The product boundary is a session-scoped event, not an upstream process protocol. Local summary runs only on saved data. Its runtime does not block live recommendations. See [source trade-offs](references.md), [decisions](decisions/README.md) and [contracts](lld.md).
