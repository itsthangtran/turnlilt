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
  Stopping --> Cancelled: stopped before capture
  Stopping --> Saved: local drain and final commit
  Stopping --> Recoverable: interrupted with a committed prefix
  Stopping --> Failed: no recoverable data
```

`Start` allocates a session ID and persists the resolved Space/Folder, language preferences, disclosure policy and retention setting before recording. A per-session serial coordinator owns state transitions. Capture can report `available`, `silence`, `unavailable` or `ended` per source. Silence keeps the session alive. If one input fails, disclose the gap and continue on the remaining input only if that source was already granted. If both inputs are lost, finish with a visible incomplete-recording status. The panel is a projection of state and never becomes a second session owner.

`Stop` ends live work first: close the inference admission gate, cancel pending live work, and reject completions using session ID and generation. Request capture stop, drain only the bounded local frames already received, then persist final segments and audio status. Local drain may finish the transcript, but must not schedule inference or change the displayed card. Stop is idempotent. After a crash, reopen a recoverable saved prefix and mark the session incomplete. Never resume capture automatically or hide a gap. Post-meeting summary is a separate cancellable job over saved data.

### Ordering and failure rules

- Allow one active capture. Persist setup before opening inputs. Check all selected permissions first. Denial or a failed setup write ends preparation without recording. Stop during preparation invalidates pending opens; close late handles and discard an empty attempt rather than creating a meeting.
- Serialize Stop, revocation, send and publication decisions. At Stop, freeze the last accepted frame offset per source. Reject later frames, even if their timestamps are earlier. Keep the capture indicator until all inputs close. Bound the drain by a deadline fixed before the run; on timeout mark the missing tail incomplete. Never wait for a provider.
- Start sets the maximum text grant. Show each destination, purpose and allowed fields, including excerpts, before opt-in. Default to local only. Revocation narrows the grant immediately, advances the generation and cancels outstanding work. Already transmitted text cannot be recalled. A new destination or broader scope requires a new session. Check each classifier, writer and research send separately.
- Accept only newer revisions of the same segment. If a supporting revision changes, invalidate pending results and retire the affected live card. Keep its original evidence revision in history. Do not resolve a saved citation through today's Folder contents.
- With retention off, keep raw frames in memory only. On a write failure, stop capture, preserve the last committed prefix and report any missing tail. If nothing was committed, report a failed save rather than promising recovery.

## Context resolution

Resolve locally at Start. Snapshot effective values and permitted source versions, not copies of every document. The current grant can narrow access at any time. Configuration edits take effect on the next Start. A move never reassigns the original scope.

| Input | Resolution rule |
| --- | --- |
| Personal speaking preferences | Default to simple, natural spoken English. Apply Folder overrides per setting. Resetting an override restores the personal value. No global identity is required. |
| Space | Optional display name, aliases, role, shared context and glossary. Match names locally as audience hints, not proof. Never infer identity from a device or import a roster. |
| Folder | Project description, responsibilities, instructions, approved references, glossary and active decisions. A specific project role takes precedence over the shared role. Without a Folder, omit all project-only data. |
| Vocabulary | Merge relevant names and aliases with Space and Folder terms. Deduplicate normalized spellings, preferring Folder labels. Keep identity hints separate from the words used to bias recognition. |
| Meeting | Optional objective, selected inputs, retention and current disclosure grant. An objective can focus attention but cannot change facts or broaden permissions. |

## Project decisions

A proposal belongs to its source meeting. Only explicit confirmation creates an active project decision. Store the Folder ID, decision ID, reviewed wording, source meeting ID, evidence revision and offset, status and any predecessor ID. Preserve the original source separately from user edits. A meeting without a Folder cannot publish project knowledge.

On confirmation, check the original project and expected active predecessor. Atomically save the new decision and supersede the old one. A failed write or stale confirmation leaves the previous decision intact. Dismissal, closing a note, regenerating a summary and moving a meeting never promote or transfer decisions.

Use only the active revisions pinned for this project at Start. Recheck authorization and validity before use. If a source becomes inaccessible or the decision is superseded during a call, invalidate dependent suggestions; do not silently introduce the replacement into that session. Keep past citations tied to their original versions. A later call may use the replacement. Never search previous transcripts to fill a gap.

## Records and contracts

| Record or boundary | Minimum data and invariant |
| --- | --- |
| `Space`, `Folder` | Stable IDs. A project Folder belongs to one Space. Use the pinned scope, never the current Library selection, for live reads. |
| `MeetingSession` | ID, lifecycle state, pinned context/reference revision or resolved snapshot, retention grant, permitted destination, timebase origin, source faults. A mutable Library location is separate from the pinned snapshot. |
| Capture event | Session ID, `mic` or `system`, selected device identity, monotonic frame offset, format, and payload or source state. Map both sources to one meeting clock before ASR and storage. Preserve gap intervals across device changes. A source is not a speaker identity. |
| `TranscriptSegment` | Session ID, source, stable segment ID, ordered start/end offset, text, language when known, revision and final flag. A revision replaces an earlier value for that ID, never creates an unrelated segment. Keep uncertainty and gap metadata. |
| Live opportunity (memory only) | Session-scoped ID, issue and topic versions, audience hypothesis, supporting revisions, pending reason, opened offset and admission deadline. A resolved issue cannot accept an older result. |
| `LiveRequest` | Session ID, generation, opportunity ID and versions, segment IDs and revisions, permitted excerpt spans and revisions, purpose, allowed fields, expiry and destination. Compose only after a current disclosure check. No network request for empty, duplicate or disallowed input. |
| Model proposal | Request identity, action and supporting input IDs. Waiting needs a reason. A card needs one response of one to three complete spoken sentences, purpose, rationale and evidence. Keep rationale out of spoken text. Reject malformed output, unknown IDs and attempts to change scope. Revalidate against the current opportunity before committing a card. |
| `Recommendation` | Session ID, stable card ID, inferred purpose, speakable text, reason, evidence references, timestamps and feedback. For every update verify generation and source IDs; a supporting source must exist or the claim is marked unverified. |
| Audio and playback | Local media by session, with a track or timeline index and explicit retained, unavailable or deleted state. Seek by session-clock offset. The player must not substitute another meeting's recording on a missing file. |
| `SummaryRevision` | Session ID, job ID, source transcript revision, output language, text and completion state. Only the current uncancelled job for that session, revision and language may publish atomically. Keep the previous completed revision on failure or cancellation. |

### Ordering live decisions

Use arrival order to determine what was knowable and meeting offsets to place evidence. Never expose a future revision during replay. A request captures the [current opportunity](conversation-intelligence.md#state-owned-by-the-session). A new answer or correction changes the issue version even within the same topic. Reject a result from an obsolete version even if cancellation loses the race. Do not increment the session generation for unrelated speech.

On hide or manual review, distinguish an accepted card from its first visible render. Check validity again on return. Only render a previously unseen line before its deadline. A closed opportunity cannot reopen from a timeout, late lookup or reconnect. Stop clears working memory and pending timers before local drain.

## Persistence and placement

Only the store writes meetings. Put SQLite and audio under the new app identity. Foreign keys and session-scoped queries prevent accidental cross-session joins. Use transactions for session state with related persisted rows. Close or safely finalize media before marking it playable; reconcile interrupted writes at restart. An audio-free session must not leave retained raw audio behind. Preserve stable session and evidence IDs across summary regeneration.

Store preferred display identity and bounds relative to its work area. Only an explicit move updates that preference. Recompute visible bounds on open and display changes. Keep one panel, preserve hidden state and return from temporary fallback on reconnect. Separate drag and review targets from passive text. Verify focus and fullscreen on a signed build, including clicks on controls.
