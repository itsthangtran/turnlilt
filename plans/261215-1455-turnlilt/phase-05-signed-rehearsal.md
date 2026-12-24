---
phase: 5
title: "Signed rehearsal"
status: pending
priority: P2
effort: ""
dependencies: [3, 4]
---

# M5: Signed rehearsal

**Entry:** M3 and M4 accepted. Use the [scenario list](../../docs/product-design.md#acceptance-scenarios) and [verification guide](../../docs/verification.md).

- [ ] **S13 · Rehearse on two displays.** Run UX-01 through UX-24, as [scoped for the release](../../docs/verification.md#meeting-journey-checks), on a signed build with controlled input. Include permission denial, source and provider loss, revocation, restart, stale work and display changes. Repeat the same opening with a different addressee, a self-correction and conflicting EN/VI evidence. Run the [speaking and project continuity cases](../../docs/agent-evaluation.md#speaking-and-project-continuity) across two calls and an unrelated project. With synthetic cards, inspect the receiver's view before and after Hide during screen sharing. Verify no reappearance while hidden. Record a verdict per scenario. Any failure blocks a real meeting.
- [ ] **S14 · Review a consented meeting.** After S13 acceptance, confirm participants, retention and text destination before Start. Compare observed timing, interruptions and feedback with replay limits. Reopen the session and verify the retained or audio-free review path. Document tested setup, permissions and known limits without private content.

**Rehearsal coverage:** In S13 repeat the [meeting journey checks](../../docs/verification.md#meeting-journey-checks) across CAL, RES, ASK1 and ASK2. Include a crowded menu bar, conflicting shortcuts, sharing detection misses and mixed retention. Check whether participants notice Saved and understand playback when Off. Distinguish measured limits from defaults. In S14 obtain separate authorization for each remote purpose or mark that path not run.

**S13 combined case:** Start from Library, open the note window beside the panel, share, confirm showing suggestions and switch to another Space while sharing. Repeat with manual Hide. Run the [interaction checks](../../docs/verification.md#interaction-checks). Record the capture gap and confirm no inherited exception, grant or project context. Missing evidence blocks acceptance.

**Sources and permissions:** Repeat [UX-21 through UX-24](../../docs/verification.md#sources-and-disclosure) under recording load, including revocation during an index refresh and during remote dispatch. Separate device and provider evidence. No unapproved sends to obtain a passing result.

**Project Brief, deferred:** When K04 returns, run [UX-25 through UX-27](../../docs/verification.md#project-brief-checks) during a call. Compare K02 and K03 with and without the Brief. Exercise cancellation and a correction during refresh. Never use a real repository, API key or paid request without specific authorization. Report missing provider evidence as unverified.

**Exit:** Review the scenario results, observed differences and unresolved risks. Stop on privacy or integrity failure. A passed rehearsal does not authorize release or migration.
