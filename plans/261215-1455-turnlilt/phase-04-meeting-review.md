---
phase: 4
title: "Meeting review"
status: pending
priority: P2
effort: ""
dependencies: [2]
---

# M4: Meeting review

**Entry:** M2 accepted, except for [part 1 of S10](#s10-part-1). S10 and S11 do not require a live provider. S12 also requires accepted S07 with persisted cards.

- [ ] **S10 · Find and replay a meeting.** Complete Library navigation and setup. Move a meeting across Folders, reopen two meetings and seek to labeled utterances on the real Mac. Confirm the original context and correct track. Disabled, deleted or missing audio must explain why seeking is unavailable without hiding the transcript (UX-03, UX-05).
- [ ] **S11 · Regenerate without losing a summary.** Apply [ADR-004](../../docs/decisions/README.md#adr-004-select-local-summary-independently-of-live-inference) and [Meetily's job identity pattern](../../docs/references.md#meetily-finalization-and-review). Agree memory and cancellation limits, expected decisions, names and technical terms before evaluating a local runtime on short and long EN/VI meetings. Record peak memory, cancellation time and packaging constraints. Present decisions and summary first. Change language, cancel, fail a write and finish an older job after a newer one. Only the active successful revision may replace the prior summary. Record the runtime decision or the blocking result.
- [ ] **S12 · Carry a decision into the next call.** Reopen real S07 cards after restart. Match feedback, evidence revisions and timestamps after a Folder move, even without audio. Confirm or edit a sourced proposal, then start a second call in the original project. Show the 10% decision when 100% is proposed, withdraw the question on explanation and require explicit confirmation before replacing 10%. Test dismissed, inaccessible, stale and superseded sources, failed replacement and a second Folder. No automatic promotion or cross-project transfer (UX-15).

**S10 entry:** Add Start Meeting to upcoming events on Library Home through the S02 coordinator. Compare all three entries using CAL (UX-19). Verify the same resolved setup, exception line, blocked states and single admission on concurrent activation. Browsing never changes recording scope. Use Open Note for the active event, Switch Meeting for another and Resume for a finished note once RES is available.

**Review flow:** In S10, use the native collapsible Library sidebar. Verify Open Note on demand, the 10-second Saved offer, interaction pauses and persistent errors. A hidden Stop stays hidden. In S11, compose authorized summary sections per session with original citations. Closing the note or regenerating it changes no project knowledge. S12 owns explicit confirmation and [supersession](../../docs/architecture/project-sources.md#project-decisions).

- [ ] **RES · Continue a finished note.** After S10, use the S05 session boundary for Resume on an older note. Repeat Resume, deny a permission and inject a failed transition. Verify fresh IDs, scope and retention, no inherited grants, visible gaps and correct per-session seeks. Recheck combined review with S11 before milestone exit.
- [ ] **ASK1 · Ask about one meeting.** After S10 and RES, exercise [Ask](../../docs/architecture/disclosure.md#ask-and-note-review) in Live and a saved note. Check shortcut conflicts before assigning ⌘J. Test citation revisions, missing evidence, denial, cancellation and revocation. Require independent consent for remote text. No live grant reuse, automatic fallback or knowledge writes.
- [ ] **ASK2 · Ask across meetings.** After ASK1 and S12, test Folder questions with moved notes, revoked sources and duplicate timestamps. Space and Library Home are [deferred](../../docs/product-design.md#deferred). Require original source checks before retrieval and accurate citations. Reject unauthorized sends, project leakage and cross-Space reads. Confirm proactive suggestions never search history.

- [ ] **K03 · Investigate a project question. Deferred.** After K02 and ASK1, use [explicit research](../../docs/architecture/project-sources.md#live-and-ask) to trace a document, related symbol and test in one authorized project. Demonstrate attributable evidence, unavailable versions, conflicts and no write back into Live or project decisions. Run UX-22 through UX-24 with ASK1 and repeat scope checks with ASK2. Compare direct answers with [bounded investigation](../../docs/agent-evaluation.md#project-evidence-comparison) under the same Ask permissions. Reject any tool that cannot enforce the scope independently of the model.

**K03 independence:** Test map-only investigation first. When K04 evidence is available, repeat with valid, excluded and stale Brief claims. Require original citations and separate Ask authorization in both runs. Combine the paths in S13 if K04 is not yet available.

## S10 part 1

Approved by the owner on 2026-12-31, before M2 is accepted, against the Library and MeetingNote artboards. [Issue 61](https://github.com/itsthangtran/turnlilt/issues/61) has the scope and the pass criteria: reopen every meeting with its [stored Vietnamese](../../docs/lld.md#keeping-the-vietnamese), folders, rename and delete, search, Copy and Export.

The rest of S10 stays open: Start Meeting and events on Library Home, setup, playback and seeking.

**Exit:** Review Ask cancellation evidence. Review UX-05, UX-15 and UX-16 with saved transcript, suggestions, summary, playback, Resume, both Ask scopes and an optional confirmed decision. Missing S07 evidence blocks completion even if the player and summary pass.
