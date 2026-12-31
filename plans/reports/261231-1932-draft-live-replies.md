# Conversation intelligence

**Draft for [deferred](../../docs/deferred.md) work, not a current rule.** Moved out of `docs/` on 2026-12-31 without a change of content.

**Deferred since 2026-12-28.** The app no longer proposes replies on its own; see [ADR-013](../../docs/decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies). These rules stay for a later return.

**Proposed design.** Help the participant while there is still something useful to say. The unit of work is an unresolved opportunity, not an utterance. The panel suggests language. Only the participant decides whether to speak.

## One conversation, different outcomes

A teammate says, “Let's roll out everywhere Friday. Rollback should work.” The unfinished thought alone is not a reason to interrupt. What follows matters:

| Next observation | Decision | Participant experience |
| --- | --- | --- |
| “We already verified backward compatibility.” | Close the rollback concern. | No redundant question. Cancel an outstanding draft. |
| “Any objections?” and compatibility is still open | Offer a group clarification. | “Can we confirm the old version reads the new schema before Friday?” |
| “Lan, can you confirm?” clearly addresses another participant | Leave space for Lan. | No suggestion to answer on Lan's behalf. |
| The participant is explicitly invited to respond, but the approved notes disagree on readiness | Ask about the conflict. | “Which rollback test result should we use?” Never invent a pass. |
| The conversation moves to hiring while generation runs | Drop the stale result. | No rollout card, even if the text was accurate. |

## State owned by the session

The Rust session coordinator maintains a small working view over versioned transcript events. This is not another service or a second transcript. It can be rebuilt from the authorized session prefix. Keep live state in memory and discard it at Stop. Persist only the records needed for review under the [session contracts](../../docs/lld.md#records-and-contracts).

| State | Purpose | Update rule |
| --- | --- | --- |
| Recent turns | Preserve who may be speaking, what changed and when it arrived. | Keep source, optional speaker label, language, segment ID, revision and meeting offsets. Replace older revisions. Bound by age and text size. |
| Active topic | Distinguish a continuing discussion from a change of subject. | Track the focal decision and supporting turn IDs. Advance the topic version on a material switch, not each transcript edit. |
| Open issues | Remember a question, unsupported assumption or pending choice beyond the recent turns. | Link each to supporting revisions and intended audience. Mark resolved, contradicted or superseded when evidence changes. Evict resolved entries first. Never promote a draft into evidence. |
| Current opportunity | Tie one possible intervention to an issue, audience and useful interval. | Keep at most one active evaluation and one coalesced pending window. Remember dismissals and shown purposes to avoid repeating the same point. |

Use the current turn and adjacent replies first. The model may propose an issue, addressee or resolution in the same response as its recommendation. The coordinator accepts only changes grounded in current input IDs. A new relevant answer invalidates an outstanding draft before any new model decision. If relevance is uncertain, hold publication and reassess the newest window. Acknowledgments alone need not restart work. On a return to an old topic, require fresh evidence that the issue is still open. Never replay an old draft.

## Who should respond?

Keep three questions separate: which source carried the audio, who likely spoke, and whom they addressed. A system track can contain many people. A mic can pick up a room. Neither proves identity. Speaker labels, if available, are session-local hints, not verified names.

| Audience evidence | Allowed response |
| --- | --- |
| Explicit invitation to the participant, supported by session context | Prefer a direct answer if supported, otherwise a clarification. Do not commit to an action or invent a personal opinion. |
| Open invitation or a material unresolved group risk | Offer a neutral question or risk, even without a question mark. |
| Clear invitation to somebody else | Suppress a direct reply. Reconsider only if the issue opens to the group. |
| Ambiguous “you”, overlapping speech or missing audio | Wait for disambiguation. If a separate group risk is clear, use a neutral question. Otherwise stay silent. |

Do not infer participation from speaking time or ask for camera access. If the participant appears to be answering, avoid replacing a useful line mid-response. Reassess whether their reply resolved the issue before publishing another.

## Response policy

Prioritize an explicit invitation to the participant. For a subject within their responsibilities, consider a useful contribution even without a direct question. For an unsolicited risk, wait for the group to address it first. Routine chatter needs no intervention. These are internal judgments, not labels on the panel or hard quotas per hour.

Apply the [speaking preferences](261231-1932-history-product-design.md#speaking-preferences) to wording only. Use short, complete sentences, not fragments the participant must translate. Lead with the point, then an optional reason or next step. Preserve uncertainty, technical terms and the participant's position. Do not turn a possible plan into a promise. When evidence runs out, ask a specific question or stay silent. The same rules apply to the single-call and classifier-plus-writer paths.

## Opportunity lifecycle

```mermaid
stateDiagram-v2
  [*] --> Listening
  Listening --> Assessing: Relevant speech
  Assessing --> Waiting: Incomplete evidence
  Waiting --> Assessing: New observation
  Waiting --> Closed: Expired
  Assessing --> Drafting: Useful opening
  Assessing --> Closed: No intervention
  Drafting --> Accepted: Validated
  Drafting --> Closed: Late or invalid
  Accepted --> Closed: Resolved or corrected
  Closed --> [*]
```

This describes one opportunity, not the recording. Stop closes every open opportunity. A new issue gets a new identity. Acceptance is not a visible render. The [native renderer](../../docs/architecture/platform-boundary.md#state-and-effects) reports first visibility for the current card and generation. Only the core decides eligibility.

## Context and evidence

1. **Limit locally before ranking.** Use the [session snapshot](#context-resolution). Include relevant active decisions confirmed for this project, with source revision and timestamp. A 10% plan is grounds to ask whether the 100% proposal changes it, not to declare the proposal wrong. If the group explains the change, drop the question without updating project knowledge. No automatic search of meeting history, sibling Folders or a whole checkout. A permitted local read is not permission to transmit.
2. **Build the smallest useful window.** Reserve space for the triggering turn, its immediate replies and corrections. Add the relevant unresolved issue and matching approved excerpts by exact identifiers, names or terms. Prefer a specific matching passage over a broad description. Trim unrelated history first. If the budget would omit a material contradiction, ask or abstain.
3. **Preserve provenance.** Use segment ID and revision for speech. Use reference ID, pinned revision and span for excerpts. A statement in a meeting proves someone said it, not that it is true. A glossary proves spelling, not deployment status. A generated summary is not a primary source.
4. **Distinguish corrections from conflicts.** An explicit correction can supersede the earlier value. Mere recency cannot settle conflicting sources. Do not cite a name, owner, date, number or status without corresponding support. A valid ID proves existence, not meaning. Prefer a neutral question if support is uncertain.
5. **Apply the grant again before every send.** Apply the [field rules](261231-1932-draft-remote-processing.md#permitted-fields) to direct and derived text. If optional research cannot finish within the opportunity, continue without it or stay silent. A late lookup cannot revive a card.

A [Project Brief](261231-1932-draft-project-sources.md#live-and-ask) can point to evidence, not replace it. Revalidate original passages and check current corrections and exclusions before display. Suppress disputed replies immediately. Never pass a code-derived claim to a remote writer or use an active conversation to drive background research. Missing research is not a reason to delay a response.

## Live suggestion sequence

```mermaid
sequenceDiagram
  participant ASR
  participant Session
  participant Map as Project Map
  participant Policy as Processing gate
  participant View
  ASR->>Session: Final segment or revision
  Session->>Session: Check audience and unresolved issue
  opt Useful opportunity
    Session->>Map: Bounded lookup in pinned scope
    Map-->>Session: Evidence or unavailable
    Session->>Policy: Request permitted proposal
    Policy-->>Session: Proposal or no result
    Session->>Session: Validate sources, grant and deadline
    opt Still valid and visible
      Session->>View: Publish current reply
      View-->>Session: First visible render
    end
  end
```

Skip lookup when speech alone suffices. [Live retrieval](261231-1932-draft-project-sources.md#live-and-ask) never waits for deep Ask research. The [processing gate](261231-1932-draft-remote-processing.md) checks the input to each classifier or writer separately. A provider cannot publish directly.

## Timing and publication

A new speaker alone never replaces a visible reply. Reassess relevance on new evidence. Keep a useful line through acknowledgments and retire it immediately on correction or resolution. Earlier suggestions stay in the note window. The current reply appears only in the panel. Resume and Folder switches start with empty working memory. Neither Ask results nor other sessions in the same note supply live context.

- **Observe.** Use partial speech locally to match terms and aliases, prepare authorized lookups or invalidate stale drafts. Recheck matches on finalization. Dispatch only finalized segments, not necessarily a whole speaking turn. Never send partial text or derived hints from it remotely. Silence, duplicate windows and policy rejection incur no call.
- **Wait.** Keep a specific unresolved issue pending when the speaker is mid-thought, someone else has the floor to answer, or a self-correction is likely. Reconsider on new evidence or a locally detected turn boundary before expiry. Do not poll a model on a timer or repeatedly send unchanged text. A pause alone proves neither relevance nor intent.
- **Propose.** For an eligible opening, ask for one of `silence`, `wait`, `suggestReply`, `clarify` or `raiseRisk`. `wait` identifies what evidence is missing. `silence` ends this opportunity. Neither creates a card. A direct invitation can justify an earlier suggestion than an unsolicited risk. There is no fixed delay for all meetings.
- **Validate.** Before publication, check session, generation, topic and issue versions, evidence revisions, audience, expiry and current grant. Reject unsupported, duplicate or superseded proposals. Prioritize direct invitations when selecting work. Do not displace a still-relevant response mid-read. Never build a queue of responses to display later.
- **Retire.** Drop unseen drafts at expiry. Close an issue on resolution, topic change, dismissal, invalid evidence, revocation of the relevant grant or Stop. Do not cover an older card under manual review. A still-valid live card may appear on return, but no backlog is replayed. Preserve feedback against the original card. Distinguish publication from actual visibility in [evaluation](261231-1932-draft-reply-evaluation.md).

A candidate's expiry is an admission deadline, not a reading timer. Already visible text remains readable while relevant. Remove it when its issue closes. Record why work was suppressed using reason codes, not meeting content. The app never sends a message, speaks or edits on behalf of the participant.

## Contracts that waited for replies

Moved out of the contracts on 2026-12-31. Some rows name records that exist. The [contracts](../../docs/lld.md) are current for those.

### Context resolution

Apply the [entry rules](261231-1932-history-product-design.md#before-the-meeting) equally to notification, menu and Library. Scope series associations and last-used Folder IDs to the resolved Space. Recheck membership at activation. If a remembered Folder disappeared, show No Folder before starting. Never substitute a different project. Require selection if the Space is unavailable.

Resolve locally at Start. Snapshot effective values and permitted source versions, not copies of every document. The current grant can narrow access at any time. Configuration edits take effect on the next Start. A move never reassigns the original scope.

| Input | Resolution rule |
| --- | --- |
| Personal speaking preferences | Default to simple, natural spoken English. A Folder can replace the style only. Without one it follows the personal style. No global identity is required. |
| Space | Optional display name, aliases, shared context and glossary. Match names locally as audience hints, not proof. Never infer identity from a device or import a roster. |
| Folder | Project description, responsibilities, instructions, approved references, glossary and active decisions. Without a Folder, omit all project-only data. |
| Vocabulary | Merge relevant names and aliases with Space and Folder terms. Deduplicate normalized spellings, preferring Folder labels. Keep identity hints separate from the words used to bias recognition. |
| Meeting | Selected inputs, retention from the app setting and current disclosure grant. |

## Shared domain model

```mermaid
erDiagram
  SPACE ||--o{ FOLDER : contains
  SPACE ||--o{ MEETING_NOTE : owns
  FOLDER o|--o{ MEETING_NOTE : files
  FOLDER ||--o{ PROJECT_SOURCE : links
  PROJECT_SOURCE ||--o{ INDEXED_FILE : covers
  INDEXED_FILE ||--o{ INDEX_ENTRY : describes
  MEETING_NOTE ||--o{ SESSION : groups
  SESSION ||--o{ SEGMENT : records
  SESSION ||--o{ REPLY : produces
  REPLY ||--|{ EVIDENCE_REFERENCE : cites
  SESSION ||--o{ SUMMARY_REVISION : summarizes
```

Links describe identity, not access. An evidence reference may point to speech, a decision or a project source. An index entry is disposable. A citation never changes target when the index refreshes.

## Records and contracts

A `MeetingNote` has a stable ID, one Space, a mutable filing location and an ordered list of session IDs. Each session has its own clock, pinned Folder or No Folder, retention, grants and terminal state. Keep gaps explicit. A note ID alone authorizes no reads.

Compose the note locally from authorized session sections. Summarize each session independently. Keep source IDs, revision and offset on every citation, even when two sessions share a timestamp. Never merge evidence across contexts into a single claim. Recheck access when displaying saved results. A move, rename or Resume grants no new access. See [Ask scope](261231-1932-draft-remote-processing.md#ask-and-note-review).

| Record or boundary | Minimum data and invariant |
| --- | --- |
| `Space`, `Folder` | Stable IDs. A project Folder belongs to one Space. Use the pinned scope, never the current Library selection, for live reads. |
| `MeetingSession` | ID, parent note ID, ordinal, lifecycle state, pinned context and reference versions, retention, text grants, clock origin and source faults. |
| Project evidence | Folder and source IDs, file identity, content revision and span. Keep segment revision and session offset for speech. Distinguish direct evidence from inferred relationships. |
| Research job | Job ID, Folder, approved sources and versions, grant revision, model, affected sections, deadline and usage reservations. Keep job state independent of source readiness and recording state. |
| Brief claim | Stable claim identity, generated revision, observation or inference, source spans and dependency revisions, freshness and inherited disclosure restrictions. A claim is not a decision. |
| User correction or exclusion | Folder, claim identity and reviewed revision, user wording or exclusion, edit revision and review status. A generated update cannot overwrite the [user layer](261231-1932-draft-project-sources.md#brief-refresh-and-corrections). |
| Request state | Request ID, owner, purpose, destination, grant scope, source versions, cancellation and [transmission evidence](261231-1932-draft-remote-processing.md#cancellation-and-delivery). Separate Live, Ask and research request identities. |
| Capture event | Session ID, `mic` or `system`, selected device, monotonic frame offset, format and payload or state. Map both sources to one session clock. Preserve gaps across device changes. A source is not a speaker identity. |
| `TranscriptSegment` | Session ID, source, stable segment ID, ordered start/end offset, text, language when known, revision and final flag. A revision replaces an earlier value for that ID, never creates an unrelated segment. Keep uncertainty and gap metadata. |
| Live opportunity (memory only) | Session-scoped ID, issue and topic versions, audience hypothesis, supporting revisions, pending reason, opened offset and admission deadline. A resolved issue cannot accept an older result. |
| `LiveRequest` | Session ID, generation, opportunity ID and versions, segment IDs and revisions, permitted excerpt spans and revisions, purpose, allowed fields, expiry and destination. Compose only after a current disclosure check. No network request for empty, duplicate or disallowed input. |
| Model proposal | Request identity, action and supporting input IDs. Waiting needs a reason. A card needs one response of one to three complete spoken sentences, purpose, rationale and evidence. Keep rationale out of spoken text. Reject malformed output, unknown IDs and attempts to change scope. Revalidate against the current opportunity before committing a card. |
| `Recommendation` | Session ID, stable card ID, inferred purpose, speakable text, reason, evidence references, timestamps and feedback. For every update verify generation and source IDs. A supporting source must exist or the claim is marked unverified. |
| Audio and playback | Local media by session, with a track or timeline index and explicit retained, unavailable or deleted state. Seek by session-clock offset. The player must not substitute another meeting's recording on a missing file. |
| `SummaryRevision` | Session ID, job ID, source transcript revision, output language, text and completion state. Only the current uncancelled job for that session, revision and language may publish atomically. Keep the previous completed revision on failure or cancellation. |

### Ordering live decisions

Use arrival order to determine what was knowable and meeting offsets to place evidence. Never expose a future revision during replay. A request captures the [current opportunity](#state-owned-by-the-session). A new answer or correction changes the issue version even within the same topic. Reject a result from an obsolete version even if cancellation loses the race. Do not increment the session generation for unrelated speech.

On hide or manual review, distinguish an accepted card from its first visible render. Check validity again on return. Only render a previously unseen line before its deadline. A closed opportunity cannot reopen from a timeout, late lookup or reconnect. Stop clears working memory and pending timers before local drain.

