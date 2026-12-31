---
title: "Turnlilt delivery plan"
description: "Deliver a macOS meeting prompter one independently reviewed product increment at a time."
status: in-progress
priority: P2
effort: ""
branch: main
tags: [macos, design]
created: 2026-12-15
---

# Turnlilt delivery plan

**M1 closed: [accepted by the owner on 2026-12-27](phase-01-native-meeting.md#m1-acceptance), before any trial with a real microphone.** [S00](phase-01-native-meeting.md#s00-review) was accepted earlier. S01, S02 and S03 are implemented and merged under the [approved M1 run](#approved-m1-run): [#11](https://github.com/itsthangtran/turnlilt/pull/11), [#19](https://github.com/itsthangtran/turnlilt/pull/19), [#21](https://github.com/itsthangtran/turnlilt/pull/21) and [#22](https://github.com/itsthangtran/turnlilt/pull/22). The audio callback [passed its timing limits](phase-01-s02-recording.md#audio-path-limits). The device checklist has run in a macOS guest with virtual audio and synthetic voices, which is not device evidence. Both hosted macOS jobs were green on `7da9189`, the last commit that changed more than documents. M2 has not started and requires separate approval.

[Design guide](../../docs/README.md) · [Acceptance scenarios](../../docs/product-design.md#acceptance-scenarios) · [Evidence rules](../../docs/verification.md)

**Design review before engineering:** Walk through the [paired examples](../../docs/agent-evaluation.md#paired-cases) and [proposed policy](../../docs/conversation-intelligence.md). The [research report](../reports/261215-1539-research-conversation-intelligence.md) explains the trade-offs and open questions. Agreement on the design does not authorize a sprint or a provider.

**Shared foundation:** Use the [Rust core and native boundary](../../docs/architecture/platform-boundary.md) in one repository. From S00 onward, the [three-OS core matrix](../../docs/verification.md#portable-core-and-native-evidence) is required at review. Only macOS has an application deliverable. A bridge or hardware result cannot substitute for core portability or vice versa.

## Product backlog

| Milestone | Entry | Proposed sprints | Decision at review |
| --- | --- | --- | --- |
| [M1: native meeting](phase-01-native-meeting.md) | [M1 run](#approved-m1-run) approved | S00, Sprint 0, S01–S03 | Can I keep the call focused, record, stop and reopen a local transcript? |
| [M2: first contextual suggestion](phase-02-session-core.md) | M1 accepted | S04–S06, CAL, K01 | Can I follow a call in Vietnamese, say my own thought in English, and start in the right context? |
| [M3: live help](phase-03-live-recommendations.md) | M2 accepted | S07–S09, K02 | Does a safe candidate meet participant limits on replay and live input? |
| [M4: review](phase-04-meeting-review.md) | M2 accepted. S12 needs S07 | S10–S12, RES, ASK1, ASK2 | Can I review a call as notes and reuse only confirmed decisions in the same project? |
| [M5: rehearsal](phase-05-signed-rehearsal.md) | M3 and M4 accepted | S13–S14 | Does the integrated experience pass UX-01 through UX-24 on a signed build? |

### Project evidence track

**Deferred until after the first release:** K04 with [Project Brief](../../docs/product-design.md#deferred), and K03, which builds on the same research. Their text stays in the phase files. The order below applies when they return.

Each K item needs its own approval and review. K01 follows S05. K02 follows K01 and S07. K03 follows K02 and ASK1. K04 follows K01 and the S08 authorization checks. It is a separate M3 review, not a prerequisite for K02 or K03. Compare each with and without the Brief once available. M4 review work independent of K02 can proceed under its own entry rules. S13 covers all [source and disclosure cases](../../docs/verification.md#sources-and-disclosure). See the [domain guide](../../docs/README.md) for contract owners.

Use the [candidate checks](../../docs/verification.md#retrieval-candidate-checks) at each K review. Accept capabilities on evidence, not adoption of a named tool. No new sprint, user setting or installation requirement follows from an experiment.

## Validation log

**2026-12-31:** The owner chose [part 1 of S10](phase-04-meeting-review.md#s10-part-1), the library with stored Vietnamese, before M2 is accepted, instead of more trials. He paused part D of [S04](phase-02-session-core.md#s04-plan), the thought box. It is not dropped. This does not accept M2 and authorizes no other sprint or a release.
**2026-12-28:** The owner approved S04 with a new scope: [translated captions and his own words](../../docs/decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies) instead of unrequested replies. Evidence: the [suggestion trial](../reports/261227-2355-research-suggestion-trial-decision.md) and the [research](../reports/261227-2348-research-live-help-directions.md) after it. He also raised the minimum to macOS 26. This does not authorize S05 or a release.

**2026-12-25:** The owner decided to replace the Swift interface with Rune within M1, in [ADR-012](../../docs/decisions/README.md#adr-012-replace-the-swift-interface-with-rune). S01 is repeated for the Rune app and M1 ends later. S01's evidence for the Swift app stays valid for that app only. The audio transport comparison is cancelled and its limits stay as [acceptance limits](phase-01-s02-recording.md#audio-path-limits).

**2026-12-24:** The user approved Sprint 0 and S01–S03 as [one run](#approved-m1-run), made the repository public and accepted starting without a microphone. This does not authorize a release or M2.

**2026-12-24:** Adopt the [v1.2 decisions](../../docs/design/README.md#v12-decisions) from the [accepted proposal](../reports/261224-1246-proposal-docs-design-v1-2.md). Remove docking, Keep Suggestions Floating, the per-meeting Keep Audio choice and the meeting objective. Defer K03, K04, remote screens and questions across a Space or from Library Home. S00 stays accepted: its evidence concerns the core, binding and signed build, not the setting used to prove them. Entries below that mention the removed behavior are history. This decision authorizes no sprint.

**2026-12-18:** The user tested and accepted [S00](phase-01-native-meeting.md#s00-review) and authorized the merge to `main`. This does not authorize a release or another sprint.

**2026-12-18:** The [TablePro checkout review](../../docs/references.md#tablepro-shared-core-and-native-clients) refines ADR-010 and ADR-011. S00 checks dependency direction, one root owner and reproducible Swift integration. S02 measures audio transport separately. No binding is selected and neither item is authorized.

**2026-12-18:** [ADR-010 and ADR-011](../../docs/decisions/README.md#adr-010-shared-rust-core-with-native-applications) put the shared core foundation before panel work. S00 requires a separate decision to start. S01 retains its focus and placement rehearsal after S00 review.

**2026-12-18:** Evaluate app-selected evidence and direct inference before model-directed investigation. Compare structural extraction in K01, optional local semantic retrieval in K02, bounded deep Ask in K03 and direct Brief synthesis in K04. Keep [ADR-009](../../docs/decisions/README.md#adr-009-separate-offline-preparation-from-optional-remote-research) and independent grant boundaries intact.

**2026-12-17:** Adopt [D22–D24](../../docs/product-design.md#project-brief) and [ADR-009](../../docs/decisions/README.md#adr-009-separate-offline-preparation-from-optional-remote-research). Amend D21 only for explicitly authorized background research. No production provider, model, spend or sprint is approved by this decision.

**2026-12-17:** Adopt [D20 and D21](../../docs/product-design.md#remote-review) and [ADR-007 and ADR-008](../../docs/decisions/README.md#adr-007-prepare-selected-sources-locally). Review the [remaining design changes](../../docs/design/README.md#open-differences) against the next export. No provider or implementation is authorized.

**2026-12-17: [Interaction decisions D16–D19](../../docs/design/README.md#interaction-decisions).** S01 and S07 cover sharing and placement. S02 owns shared Start and switch ordering. CAL adds scheduled entry and S06 checks recovery. S10 adds Library entry. S13 verifies [UX-17 through UX-20](../../docs/verification.md#interaction-checks) together. These are acceptance criteria for existing items, not new sprints or authorization.

**2026-12-17:** Adopt the [meeting journey](../../docs/product-design.md) and [session boundaries](../../docs/decisions/README.md#adr-005-separate-note-identity-from-capture-authority). CAL (optional calendar entry), RES (Resume), ASK1 (one meeting) and ASK2 (scoped Library) are separate proposals, not automatic additions to another sprint. The phase files give prerequisites. Keep sign-in outside core scope. Track [artifact changes](../../docs/design/README.md#main-flow-decisions) independently of implementation and never edit the exported copies.

The design review selected [personal speaking preferences](../../docs/product-design.md#speaking-preferences), project overrides and an optional confirmation step for [project decisions](../../docs/architecture/project-sources.md#project-decisions). S04 must work with defaults before settings exist. S05 uses approved references, not prior meeting transcripts. S12 adds confirmed decisions to the same evidence path. No gate depends on a new provider or on access to earlier calls.

**Decided on 2026-12-28:** “Phrase my thought”, until now a separate product decision, is part D of [S04](phase-02-session-core.md#s04-plan).

Timing limits, acceptable interruptions and misses remain calibration decisions before held-out evaluation. Design agreement and plan validation do not authorize implementation.

## Approved M1 run

Approved 2026-12-24. [Sprint 0](phase-00-self-verification.md) builds the self-verification environment. After it, S01, S02 and S03 run in parallel lanes wherever one does not need another's code (owner decision, 2026-12-25). This section overrides the per-sprint approval, acceptance and device-readiness rules below for these items only.

- **Lanes.** Give each lane its own worktree and list of files. Code may start on unmerged work, but it merges only after what it depends on. An unlocked UI run needs a screen that nobody touches and no other Turnlilt command running. A timed measurement also needs a quiet Mac: each round records system CPU use just before it starts and just after it ends, and a round started above 15% busy or disturbed by other load counts as not run, never as a pass or a rejection. Record limits and rejection criteria here or in the phase files before the first measurement.
- **Advance.** A sprint closes when CI is green and an independent verifier passes the exact commit to be merged. A hosted macOS job that got no runner may be replaced by [local proof](../../docs/verification.md#hosted-macos-jobs). A failed one never may. The agent then merges it without asking, and the next one can start. Leave its checkbox open until the user accepts M1.
- **Interface.** The Rune app replaces the Swift app in one change, which must pass every S01 journey.
- **Sprint 0 gate.** Do not start S01 until the verifier drives the real app reliably and catches every planted fault.
- **Missing devices.** Build and verify with synthetic input first, and record each remaining device check as unverified. Display and consented-speaker checks move to the M1 exit checklist. S02 was built and merged with its real-microphone checks still open. They stay open until a microphone is connected. Settle consent and measurement limits before the affected check runs.
- **Stop at the M1 exit.** Both hosted macOS jobs must be green on the final commit. M1 cannot close until a separate session has seen each planted S01 fault caught. The [S01 review](phase-01-native-meeting.md#s01-review) names the 19 that were open on 2026-12-25. The checklist runs in a macOS guest. The trial of one real meeting with a headset, agreed on 2026-12-27, was left out by the owner the same day because he had no headset. It stays unverified. Synthetic input is never evidence for real voices or devices.
- **Approved tools.** Rune at one pinned commit, without network features. Adapted pstack skills for verification, formal verification and correction, pinned to a revision with the MIT notice. A repository-local, pinned TLA+ checker. Local ASR candidates for the S03 comparison.
- **Ask first.** Raising the minimum macOS version above 26.0, an irreversible action, spending money, or work outside this scope.

## Sprint working agreement

Start with the [upstream review](../../docs/references.md). Integrate into the product and test Turnlilt's requirements. Propose a separate experiment only for an unresolved question that could change a decision. State the alternatives, time limit and deciding observation before asking for approval. Summary selection belongs to S11, not the live path.

- **Refine.** The user owns priority and acceptance. Sprint IDs identify proposals, not dates. S10 or S11 may move ahead of model evaluation once their prerequisites hold. Keep one sprint active. Split an oversized item before committing to it.
- **Ready.** Record the selected ID, goal, owner, timebox, exclusions, dependencies, approved inputs and pass criteria in the phase. Resolve missing device access, consent or measurement limits before starting the affected work. An unchecked box is backlog, not permission.
- **Execute.** The implementer works on that increment only. At a session boundary record what changed, evidence, blockers and the next safe action in the phase. Resume from that record, not from an old handoff or an agent's task list.
- **Verify once.** Open one pull request for each part that works on its own. A separate session reviews its risks before the last commit. Fix all findings together, then verify the final commit once. After a later fix, repeat only the review of the difference, the [faults it touches](../../docs/verification.md#which-faults-a-change-needs) and the complete run.
- **Review.** Demo the stated outcome and failure case. Link sanitized evidence. The user accepts, requests changes or stops. Leave rejected or blocked items unchecked. A negative spike result is useful evidence, not a passing milestone.
- **Done.** Check the item only after acceptance, reconcile phase status and affected docs, and record one lesson or backlog change if needed. Stop. Approval never rolls forward to another sprint. Review the milestone exit separately when all its items pass.

If a gate fails, preserve the last working build and valid data. Back up before schema changes and restore the backup on failed migration. Reopen the relevant decision for a stack change or broader disclosure. No sprint authorizes release, data migration or provider enrollment.
