# Turnlilt delivery plan

**Status:** Pre-implementation plan. Do not start this plan's engineering phases until review accepts the docs and this gate. A checked documentation link is not evidence that a native spike or benchmark passed.

## Inputs

[Product and UX](../../docs/product-design.md) · [HLA](../../docs/hla.md) · [ADRs](../../docs/decisions/README.md) · [LLD](../../docs/lld.md) · [Agent design and evaluation](../../docs/agent-evaluation.md) · [References](../../docs/references.md)

## Engineering milestones

| ID | Depends on | Deliverable | Gate and stop condition |
| --- | --- | --- | --- |
| [M1](phase-01-signed-spikes.md) | Design review | Signed macOS harness for capture, panel, and a summary runtime spike. Pin requirements and toolchain only after testing. | Start and Stop with real mic/system audio, no focus theft across fullscreen and display reconnect, local summary survives cancellation. If capture or summary parity requires replacing an engine, record the evidence and revisit the stack before proceeding. |
| [M2](phase-02-session-core.md) | M1 | Session coordinator, scoped Space/Folder context, timestamp and audio store, local capture and ASR with scoped hotwords. | Deterministic tests for state, revisions, device loss, crash recovery, Stop flush, EN/VI terms and session isolation. Real recording has a stable timeline; no Sufflor writes. |
| [M3](phase-03-live-recommendations.md) | M2 | Live recommendations and replay comparison A/B. Assess any OMP research adapter independently. | Compare latency, interruptions, misses, usefulness and cost against baseline. Exercise stale completion, opt-out, disabled provider, scope and untrusted input. No default Clef or OMP until the evidence supports it. |
| [M4](phase-04-meeting-review.md) | M2 | Whole Library/History flow with summary and playback. | Reopen two known sessions and check correct audio seeks, missing audio, summary language, failed regeneration, and context isolation. Verify playback on the real macOS surface. |
| [M5](phase-05-signed-rehearsal.md) | M3 and M4 | Integrated signed rehearsal on two displays and a consented real meeting. | Exercise UX-01 through UX-06; record known runtime limits and document actual setup. Keep Sufflor installed and data untouched for fallback. No remote promotion or migration is implied. |

## Verification and rollback

For each milestone use the narrowest test that exercises the changed contract, plus the real app for permission, hardware and window claims. Capture evidence with synthetic or consented recordings; do not commit call audio, private transcript, provider credentials or repo contents. Keep file formats explicitly versioned when implementation creates them. If an incremental change cannot satisfy a gate, leave the previous passing signed build usable and disable the affected new path without deleting data. For a failed storage migration, restore a pre-change backup before retrying. No old-suite test proves new Swift code.

## Ready for implementation

- The repository contains the PRD/UX, HLA, ADRs, LLD, agent evaluation and pinned sources above with working internal links.
- The first engineering milestone names the signed device tests that can invalidate the design. Later milestones name dependencies, observable acceptance and failure behavior.
- Turnlilt has no feature code. Sufflor is deprecated without archiving, migration, or edits to its working tree.
- Review accepts this package before an implementation workflow starts. The engineering gates are intentionally not marked passed.

## Handoff

Objective: build the approved macOS-native meeting prompter, starting with M1. Do not implement M2 until M1 proves capture, overlay and summary viability. Stop and ask only when a failure invalidates the chosen stack, a change needs to disclose additional data, or the work would migrate/delete existing data or change an approved scope boundary.
