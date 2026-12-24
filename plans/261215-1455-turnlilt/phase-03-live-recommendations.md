---
phase: 3
title: "Live recommendations"
status: pending
priority: P2
effort: ""
dependencies: [2]
---

# M3: Live recommendations

**Entry:** M2 accepted. Use the [evaluation protocol](../../docs/agent-evaluation.md). A test session never implies permission for a remote call.

- [ ] **S07 · Follow a changing conversation.** Extend S04 with [bounded working memory](../../docs/conversation-intelligence.md#state-owned-by-the-session). Coalesce speech and suppress repeats. Compare immediate placement with waiting on identical prefixes. Exercise another addressee, group invitation, overlap, a corrected premise and a reopened topic. Invalidate obsolete drafts within a topic. Keep call focus, review older cards, return to live without a backlog and save feedback for S12 (UX-01, UX-07, UX-10, UX-11).

**S07 surfaces:** Compare acknowledgment with resolution, not just speaker changes. Test [visibility precedence](../../docs/lld.md#persistence-and-placement) with real replies (UX-17, UX-18). Verify the current reply never appears in the note window. Preserve the reading position there. Confirm showing suggestions while sharing, then manually hide, switch meetings and start another share. Never revive an expired reply or record a second arrival. Verify local Useful / Incorrect marks under Why This.

**S08 design:** v1.2 has no remote screens. If remote stays in scope after M3 evidence on-device, draw the review and its states before S08 starts. Otherwise run S08 on local paths only.

**S08 consent:** Review destination, purpose and fields before remote opt-in. Verify a local-only alternative and menu revocation. Provider setup never grants access. Test stale results across the S05 session boundary.

- [ ] **S08 · Withdraw permission mid-request.** Exercise revocation between classifier and writer, expired input, Stop, late responses, untrusted instructions, invented citations, wrong destination and provider loss. Require zero unauthorized sends, stale cards or cross-session evidence. Local recording must continue during provider loss (UX-04, UX-08, UX-09). Keep agent research out of Live. K03 owns the optional scoped research comparison.
- [ ] **S09 · Decide whether a second call helps.** Freeze participant limits and meeting splits before scoring. Run the [replay comparisons](../../docs/agent-evaluation.md#replay-protocol) one factor at a time, then compare A with Clef Flash plus generation on held-out meetings and a signed live run. Report [scores](../../docs/agent-evaluation.md#scoring) by opportunity type, including wrong suppressions, first visible latency, exposure and both calls. Apply the same safety checks to both paths.

**Reading and timing checks:** In S07, prioritize a direct invitation over a speculative risk. Do not replace an answer mid-read with a routine update. Remove it on correction or resolution. In S08, test untrusted project instructions and partial-derived text at each outbound boundary. In S09, run the [read-aloud protocol](../../docs/agent-evaluation.md#speaking-and-project-continuity) for both paths. Separate recognition mistakes from wording failures. Report rephrasing, premature replacements and misses by audience and input variety. Run cross-meeting cases only after S12, not as an M3 dependency.

- [ ] **K02 · Ground live replies in a project.** After K01 and S07, retrieve bounded pinned passages by text, identifiers and supported references. Demonstrate [UX-22](../../docs/verification.md#sources-and-disclosure) with conflicting evidence and stale revisions. Show citations in Why This. Compare misses and latency before adding retrieval complexity. Run the [local semantic comparison](../../docs/agent-evaluation.md#project-evidence-comparison) separately from the Live model comparison. Keep embedding support optional.

- [ ] **K04 · Review a project before a call. Deferred.** After K01 and S08, show [Project Brief](../../docs/architecture/project-sources.md#project-brief) in the Folder. Separate provider setup and source consent from Add Source. Demonstrate bounded read-only research, incremental refresh, cost accounting, cancellation and revocation. Show citations, uncertain claims and durable user corrections, including exclusion during refresh. Exercise [UX-25 through UX-27](../../docs/verification.md#project-brief-checks) and [compare against map-only retrieval](../../docs/agent-evaluation.md#project-brief-comparison). K02 remains usable without K04. Record provider checks separately from controlled fixtures. Start with [direct synthesis](../../docs/agent-evaluation.md#project-brief-comparison) using evidence selected by Turnlilt. Document specific retrieval misses before evaluating a bounded loop. No remote agent is required.

**S08 and S09:** Exercise UX-23 and UX-24 for each live send. Evaluate K02 against the same opportunity limits as S09. Never count late research as timely help.

**Exit:** Review K02 and disclosure evidence. Record the qualified path and trade-offs. If neither qualifies or the comparison lacks evidence, return to refinement. Do not promote the baseline by default.
