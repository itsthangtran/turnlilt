# Project sources

## Source scope

Resolve the [effective Folder](../lld.md#context-resolution) before looking up a reference. Pin the authorized versions at Start. Keep the original source and span on each [evidence reference](../lld.md#records-and-contracts). A later edit to a Folder or note location cannot expand a live read.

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

## Live and Ask

| Consumer | Evidence budget | When evidence runs out |
| --- | --- | --- |
| Live | Search the ready, pinned subset for the active project. Limit spans and time to the current opportunity. No checkout scan or past transcript search. | Ask a timely clarification or stay silent. A late lookup cannot revive a reply. |
| Explicit Ask | On user request, follow more references and read additional permitted spans within the selected project. Check identity, scope and revision again. Live Ask uses pinned versions. A separate current-project query may use newer revisions, labelled as such. | Cite what is known, flag disagreement or explain missing evidence. Never populate Live memory automatically. |

Filter before matching, ranking and following links. Keep each source attributable. Apply [disclosure checks](disclosure.md#permitted-fields) independently. Documentation describes intent, tests describe expectations and code shows a local implementation. None proves deployment. If docs allow three retries but the local default is off, ask which configuration is deployed. Do not infer the answer from either source. See [source checks](../verification.md#sources-and-disclosure).

## Project decisions

A proposal belongs to its source session. Only explicit confirmation creates an active project decision. Store the original Folder, decision ID, reviewed wording, note and session IDs, evidence revision, session offset, status and predecessor. Preserve the original source separately from edits. A No Folder session cannot publish project knowledge.

On confirmation, check the original project and expected active predecessor. Atomically save the new decision and supersede the old one. A failed write or stale confirmation leaves the previous decision intact. Dismissal, closing a note, regenerating a summary and moving a meeting never promote or transfer decisions.

Use only the active revisions pinned for this project at Start. Recheck authorization and validity before use. If a source becomes inaccessible or the decision is superseded during a call, invalidate dependent suggestions. Do not silently introduce the replacement into that session. Keep past citations tied to their original versions. A later call may use the replacement. Never search previous transcripts to fill a gap.
