# Conversation intelligence

**Deferred since 2026-12-28.** The app no longer proposes replies on its own; see [ADR-013](decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies). These rules stay for a later return.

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

The Rust session coordinator maintains a small working view over versioned transcript events. This is not another service or a second transcript. It can be rebuilt from the authorized session prefix. Keep live state in memory and discard it at Stop. Persist only the records needed for review under the [session contracts](lld.md#records-and-contracts).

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

Apply the [speaking preferences](product-design.md#speaking-preferences) to wording only. Use short, complete sentences, not fragments the participant must translate. Lead with the point, then an optional reason or next step. Preserve uncertainty, technical terms and the participant's position. Do not turn a possible plan into a promise. When evidence runs out, ask a specific question or stay silent. The same rules apply to the single-call and classifier-plus-writer paths.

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

This describes one opportunity, not the recording. Stop closes every open opportunity. A new issue gets a new identity. Acceptance is not a visible render. The [native renderer](architecture/platform-boundary.md#state-and-effects) reports first visibility for the current card and generation. Only the core decides eligibility.

## Context and evidence

1. **Limit locally before ranking.** Use the [session snapshot](lld.md#context-resolution). Include relevant active decisions confirmed for this project, with source revision and timestamp. A 10% plan is grounds to ask whether the 100% proposal changes it, not to declare the proposal wrong. If the group explains the change, drop the question without updating project knowledge. No automatic search of meeting history, sibling Folders or a whole checkout. A permitted local read is not permission to transmit.
2. **Build the smallest useful window.** Reserve space for the triggering turn, its immediate replies and corrections. Add the relevant unresolved issue and matching approved excerpts by exact identifiers, names or terms. Prefer a specific matching passage over a broad description. Trim unrelated history first. If the budget would omit a material contradiction, ask or abstain.
3. **Preserve provenance.** Use segment ID and revision for speech. Use reference ID, pinned revision and span for excerpts. A statement in a meeting proves someone said it, not that it is true. A glossary proves spelling, not deployment status. A generated summary is not a primary source.
4. **Distinguish corrections from conflicts.** An explicit correction can supersede the earlier value. Mere recency cannot settle conflicting sources. Do not cite a name, owner, date, number or status without corresponding support. A valid ID proves existence, not meaning. Prefer a neutral question if support is uncertain.
5. **Apply the grant again before every send.** Apply the [field rules](architecture/disclosure.md#permitted-fields) to direct and derived text. If optional research cannot finish within the opportunity, continue without it or stay silent. A late lookup cannot revive a card.

A [Project Brief](architecture/project-sources.md#live-and-ask) can point to evidence, not replace it. Revalidate original passages and check current corrections and exclusions before display. Suppress disputed replies immediately. Never pass a code-derived claim to a remote writer or use an active conversation to drive background research. Missing research is not a reason to delay a response.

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

Skip lookup when speech alone suffices. [Live retrieval](architecture/project-sources.md#live-and-ask) never waits for deep Ask research. The [processing gate](architecture/disclosure.md) checks the input to each classifier or writer separately. A provider cannot publish directly.

## Timing and publication

A new speaker alone never replaces a visible reply. Reassess relevance on new evidence. Keep a useful line through acknowledgments and retire it immediately on correction or resolution. Earlier suggestions stay in the note window. The current reply appears only in the panel. Resume and Folder switches start with empty working memory. Neither Ask results nor other sessions in the same note supply live context.

- **Observe.** Use partial speech locally to match terms and aliases, prepare authorized lookups or invalidate stale drafts. Recheck matches on finalization. Dispatch only finalized segments, not necessarily a whole speaking turn. Never send partial text or derived hints from it remotely. Silence, duplicate windows and policy rejection incur no call.
- **Wait.** Keep a specific unresolved issue pending when the speaker is mid-thought, someone else has the floor to answer, or a self-correction is likely. Reconsider on new evidence or a locally detected turn boundary before expiry. Do not poll a model on a timer or repeatedly send unchanged text. A pause alone proves neither relevance nor intent.
- **Propose.** For an eligible opening, ask for one of `silence`, `wait`, `suggestReply`, `clarify` or `raiseRisk`. `wait` identifies what evidence is missing. `silence` ends this opportunity. Neither creates a card. A direct invitation can justify an earlier suggestion than an unsolicited risk. There is no fixed delay for all meetings.
- **Validate.** Before publication, check session, generation, topic and issue versions, evidence revisions, audience, expiry and current grant. Reject unsupported, duplicate or superseded proposals. Prioritize direct invitations when selecting work. Do not displace a still-relevant response mid-read. Never build a queue of responses to display later.
- **Retire.** Drop unseen drafts at expiry. Close an issue on resolution, topic change, dismissal, invalid evidence, revocation of the relevant grant or Stop. Do not cover an older card under manual review. A still-valid live card may appear on return, but no backlog is replayed. Preserve feedback against the original card. Distinguish publication from actual visibility in [evaluation](agent-evaluation.md).

A candidate's expiry is an admission deadline, not a reading timer. Already visible text remains readable while relevant. Remove it when its issue closes. Record why work was suppressed using reason codes, not meeting content. The app never sends a message, speaks or edits on behalf of the participant.
