---
phase: 4
title: "Meeting review"
status: pending
priority: P2
effort: ""
dependencies: [2]
---

# M4: Meeting review

**Entry:** M2 accepted. S10 and S11 do not require a live provider. S12 also requires accepted S07 with persisted cards.

- [ ] **S10 · Find and replay a meeting.** Complete Library navigation and setup. Move a meeting across Folders, reopen two meetings and seek to labeled utterances on the real Mac. Confirm the original context and correct track. Disabled, deleted or missing audio must explain why seeking is unavailable without hiding the transcript (UX-03, UX-05).
- [ ] **S11 · Regenerate without losing a summary.** Apply [ADR-004](../../docs/decisions/README.md#adr-004-select-local-summary-independently-of-live-inference) and [Meetily's job identity pattern](../../docs/references.md#meetily-finalization-and-review). Agree memory and cancellation limits, expected decisions, names and technical terms before evaluating a local runtime on short and long EN/VI meetings. Record peak memory, cancellation time and packaging constraints. Present decisions and summary first. Change language, cancel, fail a write and finish an older job after a newer one. Only the active successful revision may replace the prior summary. Record the runtime decision or the blocking result.
- [ ] **S12 · Carry a decision into the next call.** Reopen real S07 cards after restart. Match feedback, evidence revisions and timestamps after a Folder move, even without audio. Confirm or edit a sourced proposal, then start a second call in the original project. Show the 10% decision when 100% is proposed, withdraw the question on explanation and require explicit confirmation before replacing 10%. Test dismissed, inaccessible, stale and superseded sources, failed replacement and a second Folder. No automatic promotion or cross-project transfer (UX-15).

**Review flow:** In S10, make project context, knowledge and history reachable without a permanent sidebar or required tabs. Open a note at Stop even while summary is pending. In S11, present proposed decisions inline with their sources. Closing the note or regenerating it changes no project knowledge. S12 owns explicit confirmation and [supersession](../../docs/lld.md#project-decisions).

**Exit:** Review UX-05, UX-15 and UX-16 end to end with saved transcript, suggestions, summary, playback and an optional pin. Missing S07 evidence blocks completion even if the player and summary pass.
