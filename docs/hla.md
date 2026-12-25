# High-level architecture

[ADR-012](decisions/README.md#adr-012-replace-the-swift-interface-with-rune) replaces the Swift interface with Rune within M1. Until that app lands, this page describes the Swift one. The ownership rules hold for both.

The app is macOS-first: SwiftUI owns the Library and review windows, and an AppKit panel owns the floating recommendation surface. The shared Rust session coordinator owns live state and alone can publish cards. Swift renders authorized state and performs OS operations through the [typed platform boundary](architecture/platform-boundary.md). Do not put capture, inference calls or session state in view models.

The macOS host [opens one root core](architecture/platform-boundary.md#application-lifetime) for the app, not one per window. Swift calls Rust through the bindings. A Rust client can use the same public API directly. The core defines platform operations without importing their implementations. Runtime messages below do not reverse that dependency.

## System context

```mermaid
flowchart LR
  Person[Participant] --> App[Turnlilt on Mac]
  Call[Call audio and mic] --> App
  Calendar[Optional calendar] --> App
  Files[Chosen local sources] -->|Read only| App
  App --> Data[(Private local store)]
  App --> Local[Local models]
  App -->|Approved text only| Remote[Optional external provider]
```

## Logical components

These are responsibilities inside the app, not separately deployed services. The worker boundary isolates optional processing from capture. The arrows show requests and results, not permission to share data.

```mermaid
flowchart TD
  Native[Mac UI and OS adapters] -->|Commands and observations| Bridge[Typed bindings]
  Bridge --> Session[Rust session coordinator]
  Inputs[Native capture] -->|Bounded frames| Pipeline[Rust routing and local ASR coordination]
  Pipeline --> Session
  Session -->|State and effects| Bridge
  Bridge --> Native
  Session --> Store[(Local store)]
  Store --> Review[Rust review services]
  Review --> Summary[Local summary job]
  Review --> Ask[Ask coordinator]
  Map[Local Project Map] --> Session
  Map --> Ask
  Session --> Gate[Purpose and access checks]
  Ask --> Gate
  Gate --> Model[Local or approved remote inference]
  Model --> Result[Proposal to requesting coordinator]
  Result --> Session
  Result --> Ask
```

## Ownership

| Owner | Contract | Failure boundary |
| --- | --- | --- |
| Notification, menu and Library | Send intent through the bridge to one Rust resolver for display and admission. The coordinator serializes Start, Resume and [meeting switches](architecture/session-lifecycle.md#switch-meeting). | Calendar denial leaves manual Start available. Browsing never mutates capture. A proposed destination cannot open inputs or inherit authority. |
| Reply presentation | One coordinator decision combines manual Hide and sharing protection. The panel alone renders the current reply. | No second copy of a reply and no permission change on hide or show. Keep recording status and Stop independent. |
| MeetingNote | The store groups sessions in one Space. Resume and active Folder changes go through the coordinator’s Start boundary. | Filing never changes evidence access. A failed continuation preserves the earlier sessions. |
| [Project sources](architecture/project-sources.md) | Prepare a read-only map locally and return attributable spans, not instructions. | Missing or slow sources reduce evidence, never block capture. |
| [Project Research](architecture/project-sources.md#project-brief), [deferred](product-design.md#deferred) | The app owns an optional background job per Folder. Turnlilt selects local evidence, calls the model directly through the disclosure gate and validates cited claims before saving. No remote agent owns the job. | No meeting inputs, recording dependency or authority to publish cards or decisions. A missing provider leaves local retrieval available. |
| Ask | Accept an explicit question from a note, during or after the meeting, or a Folder. Filter sources before retrieval and check again before dispatch and display. | No live grant reuse, automatic remote fallback or writes to project knowledge. |
| Capture | Emits source frames, source-specific status and an end signal. The session routes accepted frames to ASR and, only with retention, to the media writer. | Mic and system audio can fail independently. Silence is not disconnection. Do not switch to an unselected device. |
| ASR | Consumes local frames and emits time-stamped revisions and final segments. Recognition hints and spelling corrections have separate rules. | Engine delay or failure must not block Stop or allow a final segment to masquerade as live. |
| Session | Pins the Space and Folder context, owns the session ID and Stop boundary, selects the current card and persists events. | A failed provider must not stop recording or change the selected provider. |
| Persistence | The Rust store owns a Turnlilt-specific SQLite database and meeting audio directory. | Retain a recoverable local session when data already written is valid. Never substitute another meeting's files. |
| Inference | Accepts purpose-specific input through the disclosure check. Live judgment and post-meeting summary are separate lifecycles. | Local transcript and review still run without a live provider. A failed summary leaves the saved transcript intact. |
| App summary job | Reads a saved transcript through the store, invokes the local worker and submits a completed result to the store. | Ignore cancelled or superseded jobs. The worker cannot open the meeting database or publish a revision. |
| Panel and Library | Consume state and issue explicit user actions. | Window placement and input focus must not change capture state. No network or model call originates here. |

[Conversation intelligence](conversation-intelligence.md) is part of the coordinator, not a separate agent with storage or tool privileges. The app updates working memory locally even when inference is unavailable. It sends a bounded window only for an eligible decision. The model may infer intent and propose text. The coordinator compares that proposal with current evidence and the open issue before exposing it to the panel. The panel reports when a card actually becomes visible.

The store separates session history from [confirmed project decisions](architecture/project-sources.md#project-decisions). Summary generation can propose a decision but cannot publish project knowledge. Review sends explicit confirmations to the store. The session resolves context locally and selects relevant evidence per opportunity. No separate memory agent or automatic indexing of past calls is needed.

## Privacy and process model

The [store](lld.md#records-and-contracts) composes notes. [Ask authorization](architecture/disclosure.md#ask-and-note-review) governs questions across sessions. Live and Ask share permission checks but have independent request identities and cancellation. Neither needs an account. A note is a reading surface, not an authorization boundary.

Prefer local meeting inference and keep summary local. Optional project research uses the user-configured provider, outside the recording lifecycle. Apply the [field policy](architecture/disclosure.md#permitted-fields) before any remote processing. Keep credentials outside the database and docs. Do not create a cloud relay, always-running daemon or plugin registry for the initial design.

The Rust coordinator owns admission, not signal processing. Native adapters own OS resource lifetimes, not session policy. Keep disk and model work off the capture path. The product boundary is a session-scoped event, not an upstream process protocol. Local summary runs only on saved data. Its runtime does not block live recommendations. See [source trade-offs](references.md), [decisions](decisions/README.md) and [contracts](lld.md).
