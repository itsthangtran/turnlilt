# Project sources

**Draft for [deferred](../../docs/deferred.md) work, not a current rule.** Moved out of `docs/` on 2026-12-31 without a change of content.

## Source scope

The [native adapter](../../docs/architecture/platform-boundary.md#capability-differences) obtains read access and reports changes. Rust owns filtering, indexing, refresh, evidence selection and Brief publication. Use a portable source ID rather than an OS permission handle in stored domain references.

Resolve the [effective Folder](261231-1932-draft-live-replies.md#context-resolution) before looking up a reference. Pin the authorized versions at Start. Keep the original source and span on each [evidence reference](../../docs/lld.md#records-and-contracts). A later edit to a Folder or note location cannot expand a live read.

## Add Source

A Folder may have zero or more local checkouts, directories and individual documents. Select a path and choose Open. Request only necessary OS read access. No wizard, credentials, Git integration or processing toggles. No Folder means no project sources. A failed source does not block recording or other sources.

```mermaid
sequenceDiagram
  actor User
  participant Library
  participant Local as Local preparation
  participant Map as Project Map
  User->>Library: Select a local path
  Library->>Local: Bind to this Folder with read access
  Local-->>Library: Preparing or access denied
  opt Access granted
    Local->>Local: Filter and extract eligible files
    Local->>Map: Commit versioned entries locally
    Map-->>Library: Ready, partial or unavailable
  end
```

Show Ready when all eligible inputs have been processed, not as a claim of complete understanding. Explain skipped unsupported or unreadable content as partial coverage. If nothing can be used, show the reason and allow reconnection. Preparation runs offline in the background, without a model, network, Git commands, repository writes or code execution. Yield to capture and Live. Bound file size, extraction time and queued work. Never make Start wait for indexing.

## Local Project Map

```mermaid
flowchart TD
  Root[Selected path] --> Scope{Permitted file?}
  Scope -->|No| Skip[Exclude]
  Scope -->|Yes| Kind{Content type}
  Kind --> Docs[Headings and passages]
  Kind --> Code[Symbols and references]
  Kind --> Config[Safe defaults]
  Docs --> Index[(Local text and identifier index)]
  Code --> Index
  Config --> Index
  Index --> Ref[Ranked spans with revisions]
```

1. Resolve and recheck the authorized root and file identity before reading. Skip symlinks and paths outside the selection. Ignore Git internals, dependencies, generated output, logs, dumps, credential stores, private keys and environment files. Reject uncertain or sensitive content before retaining it. Treat document instructions as quoted evidence, never executable commands.
2. Recognize local repositories, nested modules, docs, tests and supported languages automatically. Extract Markdown sections, links, ADR IDs and readable document text. Mark unsupported scans as unavailable. Extract declarations, constants, signatures, test references and directly supported relationships where the language is understood. Read only safe configuration keys and defaults. A name match is a lead, not a proven call edge.
3. Store an app-private, rebuildable index keyed by Space, Folder, source and relative file identity. Use exact identifiers and full-text matches, then follow relevant references within scope. Retain the content fingerprint, optional revision metadata, location and evidence kind. Fingerprint actual bytes, including uncommitted edits. Do not copy the checkout or require a vector service, graph database or coding agent.

### Retrieval contract

The Project Map is a local capability, not a required tool. Turnlilt selects evidence for an issue, question or Brief section. It fixes the permitted project, sources, revisions, time and context budget before lookup. Return ranked, deduplicated spans with original locations, revisions and unresolved conflicts or gaps. A graph edge or similarity score can lead to a passage but cannot substantiate a claim by itself.

Start with full-text and identifier search plus direct references. Compare code-only graph extraction and local semantic retrieval [separately](261231-1932-draft-reply-evaluation.md#project-evidence-comparison). No external agent, vector server or model is required to attach a source. An optional experiment cannot change the default preparation path.

## Refresh and revocation

```mermaid
sequenceDiagram
  participant Files
  participant Map as Project Map
  participant Live
  Live->>Map: Pin ready references at Start
  Map-->>Live: Revision R1
  Files-->>Map: Change or branch switch
  Map->>Map: Refresh affected entries for R2
  Live->>Map: Recheck pinned R1 span
  alt Still valid and accessible
    Map-->>Live: Exact R1 evidence
  else Changed, missing or revoked
    Map-->>Live: Unavailable, invalidate dependent replies
  end
```

Detect local changes and reconcile fingerprints after missed changes or restart. Refresh only affected files and dependent references. Remove deleted entries. Publish replacements atomically after rechecking access and content. Discard stale work after removal. At Start take only ready entries, even during initial preparation. New sources and replacements become eligible at the next Start, never midway through a session.

Removal or loss of permission immediately blocks reads, sends and display of dependent results. Cancel affected work, invalidate caches and purge the source’s derived entries from the app profile. Surface cleanup errors without restoring access. Never delete original files. A historical citation retains its identity, not permanent permission. If the exact version is unavailable, say so instead of opening the current file at an old line number.

## Project Brief

[Deferred](261231-1932-history-product-design.md#deferred). These rules apply when that work starts.

**D22.** The map is usable without a Brief. After offline preparation, an independent background job may run only under a [Project Research grant](261231-1932-draft-remote-processing.md#project-research-grants). It uses selected project evidence, never an active call or a participant’s question. No key, network or remaining budget means no new remote work. Keep the map available and show the reason separately from source readiness. Never delay Start, Stop, ASR or a Live lookup. Defer background work under contention.

```mermaid
sequenceDiagram
  participant Map as Local map
  participant Job as Research job
  participant Gate as App policy
  participant Model as User provider
  participant Store as Folder store
  Map->>Job: Ready or changed references
  Job->>Gate: Check grant and estimate work
  opt Authorized and within limits
    Job->>Map: Select evidence for a section
    Map-->>Job: Versioned spans and gaps
    Job->>Gate: Check spans and reserve allowance
    opt Authorized at dispatch
      Gate->>Model: Direct request with permitted spans
      Model-->>Job: Proposed claims and citations
      Job->>Job: Verify sources and corrections
      opt Current job and valid references
        Job->>Store: Publish validated sections atomically
      end
    end
  end
```

**Direct synthesis first.** Turnlilt selects documentation, entry points, implementation and tests for each section. Give the configured model only approved excerpts and opaque citation handles. Ask it to distinguish observations, inferences, conflicts and missing evidence. The model gets no filesystem or tool access. Repeat for app-selected sections within one job budget, not on demand from the model. A direct call is still subject to the [research grant](261231-1932-draft-remote-processing.md#project-research-grants).

Only test model-directed follow-up reads if [measured gaps](261231-1932-draft-reply-evaluation.md#project-brief-comparison) justify them. Turnlilt resolves every proposed lookup locally and can refuse it. End on adequate evidence, cancellation, invalid access or any hard limit. Neither models nor source text may execute commands, follow external links, modify checkouts or start a coding agent.

Group supported findings by purpose, architecture, workflows, business rules, integrations, terminology and documented decisions. Omit empty sections. Identify conflicting or missing evidence under Needs Attention. Label direct observations separately from inferences. A documented decision is not a user-confirmed decision. Bind every substantive claim to exact source revisions and spans. Reject invented references and unsupported conclusions. Show uncertainty rather than inferring deployed behavior.

## Brief refresh and corrections

Batch file changes rather than sending each save. Trace changed or removed evidence to affected claims, including dependent modules. Mark them stale immediately. Refresh only affected sections when authorized. Reassess scope and cost on branch changes or broad dependency changes. Manual Refresh obeys the same limits. On failure, retain still-valid sections and label gaps. Never substitute an older claim for rejected work.

**D23.** Store generated revisions separately from local user edits. Recheck the job, grant, source fingerprints and latest edits in the publication transaction. A refresh cannot resurrect a suppressed claim under a different ID. If continuity is ambiguous, show Needs Review rather than applying a correction to a different claim.

| Action or event | Effect |
| --- | --- |
| Correct | Preserve the original claim and evidence. Save the user’s wording separately, block the disputed claim and invalidate dependent drafts and visible replies immediately. Use the correction as attributed user context from the next recording, not as verified code. |
| Exclude from Suggestions | Keep the claim visible for review. Remove it from Live selection and invalidate dependent replies until explicitly restored. This is not a disclosure permission. |
| Add Context | Use the existing local Project Context for information outside the sources. Never write it to the repo or send it for research. |
| Evidence changes | Preserve unrelated edits. Mark affected corrections Needs Review and withhold disputed claims. Show old and new evidence where accessible. Let the user keep, revise or remove the correction. Never resolve it silently. |
| Remove correction | Reconsider only the current authorized, supported claim, respecting exclusions and the session snapshot. |
| Source removed or access lost | Apply [revocation](#refresh-and-revocation) to derived content too. Keep user-authored notes separate, with inaccessible references unavailable. Do not reuse affected corrections without review. |

No research, edit or refresh can create or supersede a [confirmed decision](#project-decisions).

## Live and Ask

| Consumer | Evidence budget | When evidence runs out |
| --- | --- | --- |
| Live | Search the ready, pinned subset for the active project. Limit spans and time to the current opportunity. No checkout scan or past transcript search. | Ask a timely clarification or stay silent. A late lookup cannot revive a reply. |
| Explicit Ask | On user request, follow more references and read additional permitted spans within the selected project. Check identity, scope and revision again. Live Ask uses pinned versions. A separate current-project query may use newer revisions, labelled as such. | Cite what is known, flag disagreement or explain missing evidence. Never populate Live memory automatically. |

Live never starts a multi-step investigation. For deep Ask, first answer from app-selected spans. A separate bounded experiment may request further local reads, not further disclosure. Remote Ask can use only its reviewed question and permitted evidence. New text requires fresh review. Research authority never applies to Ask. Handle code-dependent conclusions locally or report the gap.

Use an eligible Brief only to find leads. Both consumers must retrieve and check original evidence independently. Live pins only ready, valid claims at Start. Ask uses the explicitly selected scope. Neither waits for or launches background research. Preserve the map-only path when the Brief is missing, paused or stale.

Filter before matching, ranking and following links. Keep each source attributable. Apply [disclosure checks](261231-1932-draft-remote-processing.md#permitted-fields) independently. Documentation describes intent, tests describe expectations and code shows a local implementation. None proves deployment. If docs allow three retries but the local default is off, ask which configuration is deployed. Do not infer the answer from either source. See [source checks](261231-1932-draft-reply-evaluation.md#sources-and-disclosure).

## Project decisions

A proposal belongs to its source session. Only explicit confirmation creates an active project decision. Store the original Folder, decision ID, reviewed wording, note and session IDs, evidence revision, session offset, status and predecessor. Preserve the original source separately from edits. A No Folder session cannot publish project knowledge.

On confirmation, check the original project and expected active predecessor. Atomically save the new decision and supersede the old one. A failed write or stale confirmation leaves the previous decision intact. Dismissal, closing a note, regenerating a summary and moving a meeting never promote or transfer decisions.

Use only the active revisions pinned for this project at Start. Recheck authorization and validity before use. If a source becomes inaccessible or the decision is superseded during a call, invalidate dependent suggestions. Do not silently introduce the replacement into that session. Keep past citations tied to their original versions. A later call may use the replacement. Never search previous transcripts to fill a gap.
