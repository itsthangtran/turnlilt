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

A `MeetingNote` has a stable ID, one Space, a mutable filing location and an ordered list of session IDs. Each session has its own clock, pinned Folder or No Folder, retention, grants and terminal state. Keep gaps explicit. A note ID alone authorizes no reads.

- **Resume:** Accept any finished note. Resolve the proposed scope again and require explicit Start through Resume. Never infer permission from the note’s location. A missing Space blocks capture. Reject a different Space and require a new note.
- **Switch active Folder:** Confirm the target within the same Space. Close the old session through Stop, discard live memory and cancel pending work. Start the next session only after successful close and fresh checks. Never carry transcript, recommendations or grants into the new live context. If the transition fails, show the interruption and preserve prior data. Never silently restart.
- **Duplicate action:** Serialize Start, Resume and switches. Ignore repeated activation while preparing or recording the requested session. A move in Library never triggers a switch.

### Switch Meeting

Use one serialized transition for all [entry points](product-design.md#before-the-meeting). Match the active event by occurrence, not title or recurring series. The same occurrence opens its note. Ignore duplicate or competing activations while a switch is pending. An explicit user Stop cancels pending starts, including during finalization. Reject late callbacks from cancelled transitions.

1. **Check B while A records.** Bind the explicit switch to A and the displayed destination B. Validate Space, Folder, inputs, permissions, retention and processing choice locally. Do not open B’s inputs, send text or change A. Cancellation or a blocked check leaves A recording with Stop available. Require a fresh action after a blocked attempt.
2. **Finish A.** Apply the normal Stop cutoff, close inputs, drain within the deadline and commit locally. Do not wait for inference, summary or provider responses. Never admit B on timeout, partial save or failure. Preserve committed data and offer recovery only when possible. A separate Start requires an informed action after protecting recoverable data.
3. **Recheck B.** After a successful save, validate the displayed setup and any fresh authorization again. A changed destination, lost input or invalid grant blocks admission. Show the change for explicit review rather than substituting a source or project. A stays saved. Never restart it automatically.
4. **Start B.** Use ordinary preparation with a new note and session, including across Spaces. Resolve vocabulary and project overrides afresh. Do not reuse A’s memory, transcript, suggestions, Ask results or grants. Only personal preferences and a pending manual Hide carry over. Reassess sharing before rendering. If opening B fails, close partial inputs and report B as not started.

### Ordering and failure rules

- Allow one active capture. Persist setup before opening inputs. Check all selected permissions first. Denial or a failed setup write ends preparation without recording. Stop during preparation invalidates pending opens. Close late handles and discard an empty attempt rather than creating a meeting.
- Serialize Stop, revocation, send and publication decisions. At Stop, freeze the last accepted frame offset per source. Reject later frames, even if their timestamps are earlier. Keep the capture indicator until all inputs close. Bound the drain by a deadline fixed before the run. On timeout mark the missing tail incomplete. Never wait for a provider.
- Start sets the maximum text grant. Show each destination, purpose and allowed fields, including excerpts, before opt-in. Default to local only. Revocation narrows the grant immediately, advances the generation and cancels outstanding work. Already transmitted text cannot be recalled. A new destination or broader scope requires a new session. Check each classifier, writer and research send separately.
- Accept only newer revisions of the same segment. If a supporting revision changes, invalidate pending results and retire the affected live card. Keep its original evidence revision in history. Do not resolve a saved citation through the latest Folder contents.
- With retention off, keep raw frames in memory only. On a write failure, stop capture, preserve the last committed prefix and report any missing tail. If nothing was committed, report a failed save rather than promising recovery.
- Resolve Keep Audio per session from the explicit override or app default (initially Off). For 7, 30 or 90 days, expire media relative to capture end. Until Deleted has no automatic expiry. Block expired playback, remove expired media including on restart, and preserve transcript timestamps. Surface deletion failures. Never change earlier sessions when a preference changes.

## Context resolution

Apply the [entry rules](product-design.md#before-the-meeting) equally to notification, menu and Library. Scope series associations and last-used Folder IDs to the resolved Space. Recheck membership at activation. If a remembered Folder disappeared, show No Folder before starting. Never substitute a different project. Require selection if the Space is unavailable.

Resolve locally at Start. Snapshot effective values and permitted source versions, not copies of every document. The current grant can narrow access at any time. Configuration edits take effect on the next Start. A move never reassigns the original scope.

| Input | Resolution rule |
| --- | --- |
| Personal speaking preferences | Default to simple, natural spoken English. Apply Folder overrides per setting. Resetting an override restores the personal value. No global identity is required. |
| Space | Optional display name, aliases, role, shared context and glossary. Match names locally as audience hints, not proof. Never infer identity from a device or import a roster. |
| Folder | Project description, responsibilities, instructions, approved references, glossary and active decisions. A specific project role takes precedence over the shared role. Without a Folder, omit all project-only data. |
| Vocabulary | Merge relevant names and aliases with Space and Folder terms. Deduplicate normalized spellings, preferring Folder labels. Keep identity hints separate from the words used to bias recognition. |
| Meeting | Optional objective, selected inputs, retention and current disclosure grant. An objective can focus attention but cannot change facts or broaden permissions. |

## Project decisions

A proposal belongs to its source session. Only explicit confirmation creates an active project decision. Store the original Folder, decision ID, reviewed wording, note and session IDs, evidence revision, session offset, status and predecessor. Preserve the original source separately from edits. A No Folder session cannot publish project knowledge.

On confirmation, check the original project and expected active predecessor. Atomically save the new decision and supersede the old one. A failed write or stale confirmation leaves the previous decision intact. Dismissal, closing a note, regenerating a summary and moving a meeting never promote or transfer decisions.

Use only the active revisions pinned for this project at Start. Recheck authorization and validity before use. If a source becomes inaccessible or the decision is superseded during a call, invalidate dependent suggestions. Do not silently introduce the replacement into that session. Keep past citations tied to their original versions. A later call may use the replacement. Never search previous transcripts to fill a gap.

## Ask and note review

Compose the note locally from authorized session sections. Summarize each session independently. Keep source IDs, revision and offset on every citation, even when two sessions share a timestamp. Never merge evidence across contexts into a single claim. Recheck access when displaying saved results. A move, rename or Resume grants no new access.

Ask is read-only and user-initiated. Bind a question to its selected [scope](product-design.md#ask), permitted session IDs, source revisions and a request ID. In Live, restrict retrieval to the active session. Filter by original scope and current authorization before retrieval. A Folder query excludes sessions filed there from other projects. A wider explicit query stays inside one Space and attributes each answer to its permitted sources.

Remote Ask needs a separate, request-specific grant for destination, purpose, question and allowed text excerpts from each source session. Never inherit live consent or transmit audio, partials or hidden context. Check again at each send and before display. Cancel on revocation, scope change or invalid evidence. Stop also cancels live questions. Drop late results. If sources cannot support a claim, report insufficient evidence. No answer becomes live memory or a confirmed decision.

## Records and contracts

| Record or boundary | Minimum data and invariant |
| --- | --- |
| `Space`, `Folder` | Stable IDs. A project Folder belongs to one Space. Use the pinned scope, never the current Library selection, for live reads. |
| `MeetingSession` | ID, parent note ID, ordinal, lifecycle state, pinned context and reference versions, retention, text grants, clock origin and source faults. |
| Capture event | Session ID, `mic` or `system`, selected device, monotonic frame offset, format and payload or state. Map both sources to one session clock. Preserve gaps across device changes. A source is not a speaker identity. |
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

Only the store writes meetings. Put SQLite and audio under the new app identity. Foreign keys and session-scoped queries prevent accidental cross-session joins. Use transactions for session state with related persisted rows. Close or safely finalize media before marking it playable. Reconcile interrupted writes at restart. An audio-free session must not leave retained raw audio behind. Preserve stable session and evidence IDs across summary regeneration.

Use the [first placement rule](product-design.md#during-the-meeting) only without a user preference. Store the chosen display and relative bounds per display on explicit drag. Recompute visible bounds on display changes. Return from temporary fallback on reconnect. Keep status and Stop independent of both surfaces.

For an active meeting, evaluate the first matching rule on every change, before rendering:

| Condition | Presentation |
| --- | --- |
| Manual Hide | Hidden, including earlier suggestions in Live. Only explicit Show clears this state. |
| Detected sharing without a confirmed exception for this share and meeting | Hidden. Show alone cannot bypass the warning. |
| Keep Suggestions Floating or no visible active Live view | Floating only. |
| Otherwise | Docked only. |

Persist Keep Suggestions Floating as a personal preference, initially off. Keep manual Hide in memory across direct switches. Never persist Show Anyway. Bind its confirmation to the current meeting and sharing event. Invalidate it on manual Hide, share end or replacement, meeting end or switch. Ignore stale confirmations. Recheck reply validity before restoring visibility. Verify focus and fullscreen on a signed build, including clicks on controls.
