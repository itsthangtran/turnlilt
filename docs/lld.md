# Low-level design

**Status:** Design contract. Type names describe intended semantics, not existing Swift APIs. Use the [HLA](hla.md) for ownership and the [milestones](../plans/261215-1455-turnlilt/plan.md) for implementation order.

## Session lifecycle

```mermaid
stateDiagram-v2
  [*] --> Preparing: Start
  Preparing --> Recording: capture ready
  Preparing --> Failed: cannot start
  Preparing --> Stopping: user stops
  Recording --> Stopping: Stop or unrecoverable capture fault
  Stopping --> Saved: local drain and final commit
  Stopping --> Recoverable: local drain or commit failed
```

`Start` allocates a session ID and persists the resolved Space/Folder, language preferences, disclosure policy and retention setting before recording. A per-session serial coordinator owns state transitions. Capture can report `available`, `silence`, `unavailable` or `ended` per source. Silence keeps the session alive. If one input fails, disclose the gap and continue on the remaining input only if that source was already granted. If both inputs are lost, finish with a visible incomplete-recording status. The panel is a projection of state and never becomes a second session owner.

`Stop` ends live work first: close the inference admission gate, cancel pending live work, and reject completions using session ID and generation. Request capture stop, drain only the bounded local frames already received, then persist final segments and audio status. Local drain may finish the transcript, but must not schedule inference or change the displayed card. Stop is idempotent. After a crash, reopen a recoverable saved prefix and mark the session incomplete. Never resume capture automatically or hide a gap. Post-meeting summary is a separate cancellable job over saved data.

## Records and contracts

| Record or boundary | Minimum data and invariant |
| --- | --- |
| `Space`, `Folder` | Stable IDs. Folder belongs to one Space. Resolve effective context for a new session in Space-then-Folder order. Merge hotwords by normalized spelling with Folder labels winning conflicts. Keep ASR bias separate from transcript spelling correction. |
| `MeetingSession` | ID, lifecycle state, pinned context/reference revision or resolved snapshot, retention grant, permitted destination, timebase origin, source faults. A mutable Library location is separate from the pinned snapshot. |
| Capture event | Session ID, `mic` or `system`, monotonic frame offset, format, and payload or source state. Preserve the existing helper handshake until verified. Normalize into a common timeline before ASR; do not put wall-clock timestamps on seek targets. |
| `TranscriptSegment` | Session ID, source, stable segment ID, ordered start/end offset, text, language when known, revision and final flag. A revision replaces an earlier value for that ID, never creates an unrelated segment. Keep uncertainty and gap metadata. |
| `LiveRequest` | Session ID, generation, eligible segment IDs, topic snapshot, allowed context subset, expiry and destination. Compose only after a current disclosure check. No network request for empty, duplicate or disallowed input. |
| `Recommendation` | Session ID, stable card ID, inferred purpose, speakable text, reason, evidence references, timestamps and feedback. For every update verify generation and source IDs; a supporting source must exist or the claim is marked unverified. |
| Audio and playback | Local media by session, with a track or timeline index and explicit retained, unavailable or deleted state. Seek by session-clock offset. The player must not substitute another meeting's recording on a missing file. |
| `SummaryRevision` | Session ID, source transcript revision, output language, text and completion state. Publish a completed revision atomically. Keep the previous completed revision on failure or cancellation. |

## Persistence and placement

Only the store writes meetings. Put SQLite and audio under the new app identity. Foreign keys and session-scoped queries prevent accidental cross-session joins. Use transactions for session state with related persisted rows. Close or safely finalize media before marking it playable; reconcile interrupted writes at restart. An audio-free session must not leave retained raw audio behind. Preserve stable session and evidence IDs across summary regeneration.

Store window placement as display identity and bounds within its work area. Revalidate bounds when opening the panel or when displays change. Use an available display if the preferred one is absent. Position changes must not acquire call focus or alter the live session. The signed hardware spike must test Full Screen and Focus behavior before treating the API choice as proven.
