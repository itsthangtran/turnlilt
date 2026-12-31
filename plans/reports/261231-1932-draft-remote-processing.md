# Disclosure and request control

**Draft for [deferred](../../docs/deferred.md) work, not a current rule.** Moved out of `docs/` on 2026-12-31 without a change of content.

Local access is not consent to send. A notification, source attachment or provider setting grants nothing. Check the current purpose-specific authority for every send. The Rust core enforces these rules at dispatch and publication, outside the model and UI. The [native credential adapter](../../docs/architecture/platform-boundary.md#capability-differences) supplies access only for the authorized destination. Credential access is not permission to send.

```mermaid
flowchart TD
  A[Audio] --> B[Local recognition]
  B --> C[Scoped local evidence]
  D[Project Map] --> C
  C --> E[Local inference]
  C --> F[Select permitted text]
  F --> G{Current grant?}
  G -->|No| H[Block send]
  G -->|Yes| I[Approved destination]
```

## Permitted fields

**D21.** Default to on-device inference. Before approval, show the destination, purpose, duration and only the categories in the proposed request. Build from an empty request. Intersect source access, the table below and the explicit grant. Omit missing categories. A Folder name or file extension is never permission. The table covers meeting assistance. [Project Research](#project-research-grants) is a separate, optional purpose with a narrower input list and the only exception for selected code excerpts.

| Input | Live suggestions | Remote Ask |
| --- | --- | --- |
| Final transcript | Relevant finalized spans of this recording only | Reviewed spans from each named, authorized source session |
| Question and follow-ups | Not an Ask channel | The reviewed question only. A follow-up needs a new review. |
| Documentation and confirmed project decisions | Only relevant approved excerpts within the pinned project and disclosed scope | Only individually reviewed, permitted excerpts in the question’s scope |
| Language and speaking style preset | List effective values before opt-in | No inherited speaking settings |
| Profile fields, aliases, hotword lists and free-text instructions | Local only | Local only |
| Code, raw files, config, recordings, partial speech and index data | Never send | Never send |

Exclude credentials, unrelated projects and out-of-scope history entirely. Approved excerpts can themselves contain names. Do not promise anonymity. Enforce restrictions on derived prompts, summaries, search terms, embeddings and cached results as well as literal fields. If an answer needs private evidence, finish locally or abstain. Never send a model’s paraphrase of excluded code. No automatic remote fallback on a local failure. Logs contain timing, status, model and sizes, not request bodies, file contents, credentials or raw evidence.

## Project Research grants

[Deferred](261231-1932-history-product-design.md#deferred). These rules apply when that work starts.

**D24.** A user configures their provider, endpoint, model and API key in Settings. Keep keys in system credential storage, never in the project, index, application database, logs or prompts. A connection check uses no user content. A shared provider or model does not share grants. Disconnecting cancels dependent jobs and disables future sends without deleting local notes.

**Enable Project Research** in the Folder, not Add Source. Before opt-in, show the destination, model, selected sources and path boundaries, permitted excerpt types, purpose (build and maintain this Folder’s Brief), update policy, duration and hard limits. Offer **Keep Local Only**. Authorization lasts until revoked or its scope changes. Record a grant revision. New sources start excluded. Changing provider, endpoint, model, expanding paths, enabling automatic updates or raising limits requires explicit review before use. Never substitute a provider or more expensive model.

| Research input | Rule |
| --- | --- |
| Documentation and code | Only necessary, filtered text spans within explicitly approved sources, paths and categories. Apply [local exclusions](261231-1932-draft-project-sources.md#local-project-map) first. Attach only opaque evidence handles and essential structural context from permitted spans. |
| Everything else | Deny by default. No full files, checkout, index dump, configuration, secrets, absolute paths, meeting content, decisions derived from meetings, profile, private context, user corrections or notes. Exclude meeting material even inside an approved repo. If sensitivity is unclear, skip the passage. |
| Derived output | Retain source restrictions on every claim and intermediate result. Never forward a Brief or code-derived text to remote Live or Ask, even with the same provider. A separately authorized original document excerpt can qualify under its own purpose. |

**Cost and cancellation.** Estimate initial work and unusually large updates before starting. Show estimated cost when rates are available, otherwise label cost unknown. Require finite request, input/output token and elapsed-time limits per job and cumulative request/token limits per approved update period. Show remaining allowance and usage. If a monetary cap applies, require a defensible upper bound or block the send. Reserve worst-case usage atomically before dispatch, including concurrent jobs, retries and tool turns. Do not release uncertain charges or reset limits on restart. Stop before crossing a cap. No endless retries or unapproved full rebuilds.

Check the grant revision, source access, selected spans and budget at each send. Pause stops new dispatches until explicit resume and revalidation. Cancel stops the job. Revocation invalidates pending jobs and future updates immediately. Reject late results and recheck scope before publication. Apply [D20](#cancellation-and-delivery) to uncertain sends. Revoking remote access alone does not erase a previously validated local Brief. Losing local source access invalidates its [dependent claims](261231-1932-draft-project-sources.md#brief-refresh-and-corrections).

## Live grants

Start sets the maximum text grant. Show each destination, purpose and allowed fields, including excerpts, before opt-in. Default to local only. Revocation narrows the grant immediately, advances the generation and cancels outstanding work. Already transmitted text cannot be recalled. A new destination or broader scope requires a new session. Check each live classifier and writer send separately. A recording grant cannot authorize background Project Research.

## Ask and note review

```mermaid
sequenceDiagram
  actor User
  participant Ask
  participant Gate as App policy
  participant Service
  User->>Ask: Ask a question
  Ask->>Ask: Select authorized evidence locally
  Ask->>Gate: Propose one remote request
  Gate-->>User: Show destination, question and excerpts
  alt Cancel
    User->>Gate: Cancel review
    Gate-->>Ask: Not sent
  else Approve this question
    User->>Gate: Send once
    Gate->>Gate: Recheck access and revisions
    opt Still authorized
      Gate->>Service: Approved text only
      Service-->>Ask: Proposed answer
      Ask->>Gate: Recheck before display
      Gate-->>Ask: Allow or discard
    end
  end
```


Ask is read-only and user-initiated. Bind a question to its selected [scope](261231-1932-history-product-design.md#ask), permitted session IDs, source revisions and a request ID. In Live, restrict meeting retrieval to the active session. For explicit [project research](261231-1932-draft-project-sources.md#live-and-ask), also enforce the original Folder boundary. Filter by original scope and current authorization before retrieval. A Folder query excludes sessions filed there from other projects. A wider explicit query stays inside one Space and attributes each answer to its permitted sources.

Remote Ask needs a separate, request-specific grant for destination, purpose, question and allowed text excerpts from each source session. Never inherit live or Project Research consent or transmit audio, partials or hidden context. Check again at each send and before display. Cancel on revocation, scope change or invalid evidence. Stop also cancels live questions. Drop late results. If sources cannot support a claim, report insufficient evidence. No answer becomes live memory or a confirmed decision.

## Cancellation and delivery

**D20.** Keep two facts separate: whether the app still accepts results and what is known about transmission. Cancel closes review. Stop ends waiting, blocks follow-on sends and suppresses late results even if the provider cannot cancel. Serialize cancellation and dispatch. After approval but before handoff, cancellation still prevents sending. Scope changes, Stop and revocation invalidate pending work before any retry or publication. Do not retry an uncertain send automatically.

```mermaid
stateDiagram-v2
  [*] --> Reviewing
  Reviewing --> NotSent: Cancel
  Reviewing --> Approved: Allow
  Approved --> NotSent: Blocked before handoff
  Approved --> Uncertain: Handoff begins
  Uncertain --> NotSent: Proven no transmission
  Uncertain --> Sent: Transmission confirmed
  Uncertain --> UnknownAtStop: Stop or timeout
  Sent --> Stopped: Stop or failure
  Sent --> Answered: Valid answer accepted
```

| Evidence for this request at cancellation or failure | Message rule |
| --- | --- |
| Local work stopped | “Stopped.” |
| No text left the device, including Cancel in review | “This request wasn’t sent.” |
| Confirmed transmission | “Stopped waiting. Your request was sent to [service].” |
| Dispatch began but transmission is uncertain | “Stopped waiting. Your request may have been sent to [service].” |

On failure, replace “Stopped waiting” with “Couldn’t get an answer” and keep the evidence-based qualification. A timeout or missing response never proves non-delivery. Revocation prevents future sends under that grant, not previous transmission. Never claim deletion, absence of storage or that the provider stopped. Cancelling one follow-up says nothing about earlier requests. See [verification cases](261231-1932-draft-reply-evaluation.md#sources-and-disclosure).
