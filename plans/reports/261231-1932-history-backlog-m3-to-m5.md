# M3: Live recommendations

**Record, not a current rule.** This is the old milestones M3 to M5. The [plan](../261215-1455-turnlilt/plan.md) replaced them.

**Entry:** M2 accepted. Use the [evaluation protocol](261231-1932-draft-reply-evaluation.md). A test session never implies permission for a remote call.

- [ ] **S07 · Follow a changing conversation.** Extend S04 with [bounded working memory](261231-1932-draft-live-replies.md#state-owned-by-the-session). Coalesce speech and suppress repeats. Compare immediate placement with waiting on identical prefixes. Exercise another addressee, group invitation, overlap, a corrected premise and a reopened topic. Invalidate obsolete drafts within a topic. Keep call focus, review older cards, return to live without a backlog and save feedback for S12 (UX-01, UX-07, UX-10, UX-11).

**S07 surfaces:** Compare acknowledgment with resolution, not just speaker changes. Test [visibility precedence](../../docs/lld.md#persistence-and-placement) with real replies (UX-17, UX-18). Verify the current reply never appears in the note window. Preserve the reading position there. Confirm showing suggestions while sharing, then manually hide, switch meetings and start another share. Never revive an expired reply or record a second arrival. Verify local Useful / Incorrect marks under Why This.

**S08 design:** v1.2 has no remote screens. If remote stays in scope after M3 evidence on-device, draw the review and its states before S08 starts. Otherwise run S08 on local paths only.

**S08 consent:** Review destination, purpose and fields before remote opt-in. Verify a local-only alternative and menu revocation. Provider setup never grants access. Test stale results across the S05 session boundary.

- [ ] **S08 · Withdraw permission mid-request.** Exercise revocation between classifier and writer, expired input, Stop, late responses, untrusted instructions, invented citations, wrong destination and provider loss. Require zero unauthorized sends, stale cards or cross-session evidence. Local recording must continue during provider loss (UX-04, UX-08, UX-09). Keep agent research out of Live. K03 owns the optional scoped research comparison.
- [ ] **S09 · Decide whether a second call helps.** Freeze participant limits and meeting splits before scoring. Run the [replay comparisons](261231-1932-draft-reply-evaluation.md#replay-protocol) one factor at a time, then compare A with Clef Flash plus generation on held-out meetings and a signed live run. Report [scores](261231-1932-draft-reply-evaluation.md#scoring) by opportunity type, including wrong suppressions, first visible latency, exposure and both calls. Apply the same safety checks to both paths.

**Reading and timing checks:** In S07, prioritize a direct invitation over a speculative risk. Do not replace an answer mid-read with a routine update. Remove it on correction or resolution. In S08, test untrusted project instructions and partial-derived text at each outbound boundary. In S09, run the [read-aloud protocol](261231-1932-draft-reply-evaluation.md#speaking-and-project-continuity) for both paths. Separate recognition mistakes from wording failures. Report rephrasing, premature replacements and misses by audience and input variety. Run cross-meeting cases only after S12, not as an M3 dependency.

- [ ] **K02 · Ground live replies in a project.** After K01 and S07, retrieve bounded pinned passages by text, identifiers and supported references. Demonstrate [UX-22](261231-1932-draft-reply-evaluation.md#sources-and-disclosure) with conflicting evidence and stale revisions. Show citations in Why This. Compare misses and latency before adding retrieval complexity. Run the [local semantic comparison](261231-1932-draft-reply-evaluation.md#project-evidence-comparison) separately from the Live model comparison. Keep embedding support optional.

- [ ] **K04 · Review a project before a call. Deferred.** After K01 and S08, show [Project Brief](261231-1932-draft-project-sources.md#project-brief) in the Folder. Separate provider setup and source consent from Add Source. Demonstrate bounded read-only research, incremental refresh, cost accounting, cancellation and revocation. Show citations, uncertain claims and durable user corrections, including exclusion during refresh. Exercise [UX-25 through UX-27](261231-1932-draft-reply-evaluation.md#project-brief-checks) and [compare against map-only retrieval](261231-1932-draft-reply-evaluation.md#project-brief-comparison). K02 remains usable without K04. Record provider checks separately from controlled fixtures. Start with [direct synthesis](261231-1932-draft-reply-evaluation.md#project-brief-comparison) using evidence selected by Turnlilt. Document specific retrieval misses before evaluating a bounded loop. No remote agent is required.

**S08 and S09:** Exercise UX-23 and UX-24 for each live send. Evaluate K02 against the same opportunity limits as S09. Never count late research as timely help.

**Exit:** Review K02 and disclosure evidence. Record the qualified path and trade-offs. If neither qualifies or the comparison lacks evidence, return to refinement. Do not promote the baseline by default.

## M4: Meeting review

**Entry:** M2 accepted, except for [part 1 of S10](#s10-part-1). S10 and S11 do not require a live provider. S12 also requires accepted S07 with persisted cards.

- [ ] **S10 · Find and replay a meeting.** Complete Library navigation and setup. Move a meeting across Folders, reopen two meetings and seek to labeled utterances on the real Mac. Confirm the original context and correct track. Disabled, deleted or missing audio must explain why seeking is unavailable without hiding the transcript (UX-03, UX-05).
- [ ] **S11 · Regenerate without losing a summary.** Apply [ADR-004](../../docs/decisions/README.md#adr-004-try-the-bundled-model-first-for-the-summary) and [Meetily's job identity pattern](../../docs/references.md#meetily-finalization-and-review). Agree memory and cancellation limits, expected decisions, names and technical terms before evaluating a local runtime on short and long EN/VI meetings. Record peak memory, cancellation time and packaging constraints. Present decisions and summary first. Change language, cancel, fail a write and finish an older job after a newer one. Only the active successful revision may replace the prior summary. Record the runtime decision or the blocking result.
- [ ] **S12 · Carry a decision into the next call.** Reopen real S07 cards after restart. Match feedback, evidence revisions and timestamps after a Folder move, even without audio. Confirm or edit a sourced proposal, then start a second call in the original project. Show the 10% decision when 100% is proposed, withdraw the question on explanation and require explicit confirmation before replacing 10%. Test dismissed, inaccessible, stale and superseded sources, failed replacement and a second Folder. No automatic promotion or cross-project transfer (UX-15).

**S10 entry:** Add Start Meeting to upcoming events on Library Home through the S02 coordinator. Compare all three entries using CAL (UX-19). Verify the same resolved setup, exception line, blocked states and single admission on concurrent activation. Browsing never changes recording scope. Use Open Note for the active event, Switch Meeting for another and Resume for a finished note once RES is available.

**Review flow:** In S10, use the native collapsible Library sidebar. Verify Open Note on demand, the 10-second Saved offer, interaction pauses and persistent errors. A hidden Stop stays hidden. In S11, compose authorized summary sections per session with original citations. Closing the note or regenerating it changes no project knowledge. S12 owns explicit confirmation and [supersession](261231-1932-draft-project-sources.md#project-decisions).

- [ ] **RES · Continue a finished note.** After S10, use the S05 session boundary for Resume on an older note. Repeat Resume, deny a permission and inject a failed transition. Verify fresh IDs, scope and retention, no inherited grants, visible gaps and correct per-session seeks. Recheck combined review with S11 before milestone exit.
- [ ] **ASK1 · Ask about one meeting.** After S10 and RES, exercise [Ask](261231-1932-draft-remote-processing.md#ask-and-note-review) in Live and a saved note. Check shortcut conflicts before assigning ⌘J. Test citation revisions, missing evidence, denial, cancellation and revocation. Require independent consent for remote text. No live grant reuse, automatic fallback or knowledge writes.
- [ ] **ASK2 · Ask across meetings.** After ASK1 and S12, test Folder questions with moved notes, revoked sources and duplicate timestamps. Space and Library Home are [deferred](261231-1932-history-product-design.md#deferred). Require original source checks before retrieval and accurate citations. Reject unauthorized sends, project leakage and cross-Space reads. Confirm proactive suggestions never search history.

- [ ] **K03 · Investigate a project question. Deferred.** After K02 and ASK1, use [explicit research](261231-1932-draft-project-sources.md#live-and-ask) to trace a document, related symbol and test in one authorized project. Demonstrate attributable evidence, unavailable versions, conflicts and no write back into Live or project decisions. Run UX-22 through UX-24 with ASK1 and repeat scope checks with ASK2. Compare direct answers with [bounded investigation](261231-1932-draft-reply-evaluation.md#project-evidence-comparison) under the same Ask permissions. Reject any tool that cannot enforce the scope independently of the model.

**K03 independence:** Test map-only investigation first. When K04 evidence is available, repeat with valid, excluded and stale Brief claims. Require original citations and separate Ask authorization in both runs. Combine the paths in S13 if K04 is not yet available.

### S10 part 1

Approved by the owner on 2026-12-31, before M2 is accepted, against the Library and MeetingNote artboards. [Issue 61](https://github.com/itsthangtran/turnlilt/issues/61) has the scope and the pass criteria: reopen every meeting with its [stored Vietnamese](../../docs/lld.md#keeping-the-vietnamese), folders, rename and delete, search, Copy and Export.

The rest of S10 stays open: Start Meeting and events on Library Home, setup, playback and seeking.

**Exit:** Review Ask cancellation evidence. Review UX-05, UX-15 and UX-16 with saved transcript, suggestions, summary, playback, Resume, both Ask scopes and an optional confirmed decision. Missing S07 evidence blocks completion even if the player and summary pass.

## M5: Signed rehearsal

**Entry:** M3 and M4 accepted. Use the [scenario list](261231-1932-history-product-design.md#acceptance-scenarios) and [verification guide](../../docs/verification.md).

- [ ] **S13 · Rehearse on two displays.** Run UX-01 through UX-24, as [scoped for the release](../../docs/verification.md#meeting-journey-checks), on a signed build with controlled input. Include permission denial, source and provider loss, revocation, restart, stale work and display changes. Repeat the same opening with a different addressee, a self-correction and conflicting EN/VI evidence. Run the [speaking and project continuity cases](261231-1932-draft-reply-evaluation.md#speaking-and-project-continuity) across two calls and an unrelated project. With synthetic cards, inspect the receiver's view before and after Hide during screen sharing. Verify no reappearance while hidden. Record a verdict per scenario. Any failure blocks a real meeting.
- [ ] **S14 · Review a consented meeting.** After S13 acceptance, confirm participants, retention and text destination before Start. Compare observed timing, interruptions and feedback with replay limits. Reopen the session and verify the retained or audio-free review path. Document tested setup, permissions and known limits without private content.

**Rehearsal coverage:** In S13 repeat the [meeting journey checks](../../docs/verification.md#meeting-journey-checks) across CAL, RES, ASK1 and ASK2. Include a crowded menu bar, conflicting shortcuts, sharing detection misses and mixed retention. Check whether participants notice Saved and understand playback when Off. Distinguish measured limits from defaults. In S14 obtain separate authorization for each remote purpose or mark that path not run.

**S13 combined case:** Start from Library, open the note window beside the panel, share, confirm showing suggestions and switch to another Space while sharing. Repeat with manual Hide. Run the [interaction checks](261231-1932-draft-reply-evaluation.md#interaction-checks). Record the capture gap and confirm no inherited exception, grant or project context. Missing evidence blocks acceptance.

**Sources and permissions:** Repeat [UX-21 through UX-24](261231-1932-draft-reply-evaluation.md#sources-and-disclosure) under recording load, including revocation during an index refresh and during remote dispatch. Separate device and provider evidence. No unapproved sends to obtain a passing result.

**Project Brief, deferred:** When K04 returns, run [UX-25 through UX-27](261231-1932-draft-reply-evaluation.md#project-brief-checks) during a call. Compare K02 and K03 with and without the Brief. Exercise cancellation and a correction during refresh. Never use a real repository, API key or paid request without specific authorization. Report missing provider evidence as unverified.

**Exit:** Review the scenario results, observed differences and unresolved risks. Stop on privacy or integrity failure. A passed rehearsal does not authorize release or migration.
