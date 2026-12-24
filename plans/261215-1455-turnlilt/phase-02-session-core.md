---
phase: 2
title: "First contextual suggestion"
status: pending
priority: P2
effort: ""
dependencies: [1]
---

# M2: First contextual suggestion

**Entry:** M1 accepted. Apply the [session lifecycle](../../docs/architecture/session-lifecycle.md) and [admission rules](../../docs/conversation-intelligence.md#timing-and-publication). No remote requests without destination, purpose and text-field approval.

- [ ] **S04 · Help me answer aloud.** Connect A to final segments without Folder context. Default to Simple & Natural. Demo one short reply and a multi-part response of up to three complete sentences without scrolling. Compare an unresolved risk, a self-correction and a question to somebody else. Show a neutral clarification only for the first. Record first readable sentence separately from model completion. Verify ordinary silence, opt-out, revocation, Stop races and recording without a provider. No unauthorized send, invented commitment or stale card (UX-14).
- [ ] **S05 · Use the right vocabulary.** Pin Space and optional Folder at Start. Separate [recognition hints from corrections](../../docs/references.md#yogurt-capture-and-vocabulary). Run two EN/VI meetings with conflicting labels, case duplicates and an ordinary word resembling a hotword. Mid-call edits affect only the next session. Compare the same question with and without approved excerpts. Conflicting dates require clarification or silence. Show a corrected identifier without disclosing adjacent or out-of-scope text (UX-03, UX-06, UX-12).

**S05 demo:** Edit one Folder’s description, hotwords and optional style. Show a merged list only if shared Space terms get an editing surface. A missing Folder shows No Folder. A missing Space blocks Start. Check an ambiguous alias. Preview all [speaking styles](../../docs/product-design.md#speaking-preferences) on the same statement. Change one Folder’s style and return it to Settings without changing another. Instructions cannot override privacy, facts or uncertainty. Keep partial matches local. Only finalized text can leave under a grant (UX-13, UX-14).

Switch the active Folder in one Space using the [session lifecycle](../../docs/architecture/session-lifecycle.md#session-lifecycle). Verify a fresh session in the same note, cancellation of old work and no inherited grant. Switching Space requires a new note. A Library move must not affect live context.

- [ ] **CAL · Start from an optional calendar.** After S05, test the one-minute prompt, event title, recurring series, first occurrence and removed mappings against the [entry rules](../../docs/product-design.md#before-the-meeting). A valid click starts once with the visible scope. Ignoring the prompt never records or joins. Denying calendar access preserves menu Start. Verify no cross-Space fallback or automatic remote grant.

- [ ] **S06 · Recover an interrupted meeting.** Exercise setup failure, interrupted writes, drain timeout and restart with retention on and off. Use [Meetily's recovery cases](../../docs/references.md#meetily-finalization-and-review) to test the last committed prefix. Show gaps, no automatic restart, no raw file without retention and no cross-session reads. Fix the session and card read contracts for History.

**CAL and S06:** In CAL, compare notification and menu setup for the same occurrence (UX-19). Show Open Note for the active occurrence and Switch Meeting for another, including a later occurrence of the same series. Test Keep Recording, dismissal and an unavailable destination. In S06, inject partial saves, Stop during finalization and permission loss after save using the S02 transition. Require explicit recovery and no automatic restart. Combine CAL and recovery evidence for UX-20 at milestone exit.

- [ ] **K01 · Attach local sources.** After S05, implement [offline preparation](../../docs/architecture/project-sources.md#add-source) for multiple files, folders and repositories. Demonstrate automatic exclusions, usable partial results, incremental updates, permission loss and removal. Start must not wait. Record UX-21 evidence including zero network traffic and no writes to the selected source. Compare existing local parsers with optional Graphify code-only extraction using the [offline gate](../../docs/verification.md#retrieval-candidate-checks). Compare references on the same inputs, not graph size.

**Exit:** Review K01 evidence. Demo a speakable response, deliberate silence and safe recovery in distinct contexts. Block further evaluation if an input remains open, a gap disappears or session isolation fails.
