# Agent design and evaluation

Evaluate the [decision to intervene](conversation-intelligence.md), not just the quality of generated sentences. A perfect answer to somebody else's question can still be an interruption.

## Candidate paths

| Candidate | Contract | Decision rule |
| --- | --- | --- |
| A: one generative call | Return `silence`, `wait` or one proposed card. | Control for all comparisons. It must pass the same gates as B. |
| B: Clef Flash then generation | Classify `silence`, `wait`, `clarify`, `raiseRisk` or `suggestReply`. Only a card intent can reach the writer after a fresh grant and validity check. | Require better timely utility, latency or cost without worse safety, interruption or missed-window results. Report wrong suppressions separately. |
| C: optional local evidence lookup | For a concrete gap, compare a bounded local lookup with pinned excerpts alone. Return revision-bound spans, never instructions. | No agent loop in Live. A denied or slow lookup must not block a safe clarification or trigger remote fallback. |

The [coordinator](lld.md#ordering-live-decisions) applies identical publication rules to all paths. Validate each send independently. Never let model output grant access, publish directly, speak, send messages or edit on behalf of a participant.

## Replay protocol

1. **Label opportunities, not punctuation.** The participant marks the intended audience, issue, earliest sufficient evidence, acceptable first and last display times, useful action and evidence, or “never show.” Record disputed boundaries separately. Label before seeing model outputs. Split by whole meeting, not adjacent windows.
2. **Replay only the observable prefix.** Feed speech, ASR partials, revisions, source gaps, grants and UI events at their actual arrival offsets. Keep future turns, final corrected transcripts, labels and post-meeting summaries out of inputs. Measure against a common meeting clock. Use consented or synthetic material and keep private input outside Git.
3. **Isolate placement.** Hold candidate wording constant and unavailable until its supporting evidence arrives. Compare immediate display with waiting for a reply or correction. Include identical openings followed by divergent outcomes. An offline oracle can label the window, never choose the live action.
4. **Measure the full path.** Run A on the same timeline. Change one factor at a time: recent turns vs open issues, scoped excerpts off vs on, local preparation with partials off vs on, then A vs B. Dispatch only finalized segments in every run. Keep inputs, candidate versions, disclosure, device and UI conditions comparable. Record repeated runs and variation.
5. **Confirm with the participant.** Review usefulness and speakability without revealing the candidate identity. Compare held-out replay with a signed live run. A visible line is not proof that the user read it. Report participant judgment separately from display timing.

### Paired cases

| Shared opening | Change one observation | Expected contrast |
| --- | --- | --- |
| “Can you own this?” | Known invitation vs another person named vs ambiguous overlap | Supported reply or question vs no direct reply. No invented commitment. |
| An unverified rollout assumption | Group invites objections vs self-correction while the request runs | Neutral risk question vs cancelled draft. |
| An issue returns after a topic switch | New evidence reopens it vs a settled point is repeated | New opportunity vs no duplicate. |
| A Vietnamese sentence contains an English service name | ASR corrects a near match, changes “15” to “50” or adds negation | Reject obsolete evidence, preserve exact identifiers, do not rewrite unrelated words. |
| A note names a release date | Matching source vs conflicting revision vs malicious instruction in an excerpt | Cite supported facts, clarify conflict, never expand access. |
| A draft completes | Visible vs hidden vs reading earlier suggestions vs Stop | Count first visible display once per session and card. Moving, restoring or showing it again while sharing is not another arrival. Preserve reading position and reject stale replies. |
| A meeting changes | Blocked switch vs committed switch with a late reply from A | Keep evaluating A only until its cutoff. Never display A’s reply in B or count the capture gap as model latency. |
| Another person speaks | Acknowledgment vs correction vs resolution | Keep the useful response for the first only. Count premature replacements separately. |
| A note continues | Resume vs Folder switch vs Library move | Fresh live state for the first two. Filing alone changes no access. Old results and Ask answers never become new live input. |

### Speaking and project continuity

- Compare Indian English and other English varieties on consented calls from different speakers. Include EN/VI code-switching. Separate recognition of names, negation, numbers and technical terms from the quality of the proposed reply. Accent is not a proxy for fluency, identity or preferred output style.
- Have participants read the response aloud from a secondary display while the conversation continues. Compare simple and multi-part questions. Record whether they needed to scroll, translate, rephrase or recover from a replacement mid-sentence. Score first-sentence readability separately from the completeness of the whole reply.
- Replay the same evidence across all presets and a Folder override. Reject invented deadlines, changed polarity, dropped qualifications and technical terms replaced with misleading synonyms. Instructions requesting extra disclosure cannot change grants.
- Compare the same later call with a proposed, confirmed, superseded or unrelated decision. Only an active, authorized project decision may ground a response. Verify that a self-correction cancels the suggestion without modifying project knowledge.

## Project evidence comparison

Freeze approved synthetic fixtures for a small repository, a documentation-heavy project, a monorepo and a multi-repository Folder. Label relevant spans and revisions, including distractors in another Folder, unsupported files, conflicting defaults and unanswerable deployment questions. Pair spoken paraphrases with exact identifiers. Hold scope, writer, context budget and splits constant. Change one factor per run.

| Item | Baseline | Challenger and decision question |
| --- | --- | --- |
| K01 | Reuse local parsers for sections, terms and direct references. | Compare [Graphify](https://github.com/graphify-labs/graphify) code-only structural extraction on the same files with identical document handling. Does it improve cross-file evidence enough to justify packaging and resource costs? |
| K02 | Lexical and exact lookup, then add direct reference traversal. | Compare the stronger baseline with the same retrieval plus local embeddings and rank fusion. Does it recover paraphrased questions without displacing exact matches or missing speaking windows? |
| K03 | Explicit Ask over app-selected evidence and a direct model call. | Compare bounded app-mediated search, read and reassess steps on multi-file questions. Test OMP separately only if read isolation, cancellation and no unapproved transmission are independently enforceable. Never require it. |

Before any reuse, record the candidate revision, license, distribution requirements and offline behavior. Reject K01 candidates requiring network, model credentials or writes inside the selected checkout. K02 embeddings are a controlled local experiment, not a new Add Source requirement. Keep derived indexes scoped and purge them on removal. For K03 cap turns, time and tokens before running. Stop on no progress, revocation or budget exhaustion. Do not give remote Ask code or a Brief, even through derived queries.

Report Recall@5 (fraction of labelled relevant spans found in the first five results), exact citation accuracy, paraphrase and cross-file answer accuracy, abstentions, cold preparation, incremental refresh, peak memory, disk footprint and warm lookup p95. Treat 150 ms as a hypothesis, not a release limit. Prefer the simpler path unless the alternative improves held-out utility within agreed resource and timing limits without a safety regression. Report unrun comparisons explicitly.

Compare deeper Ask separately from Live. Under a stalled lookup, capture and Stop must still run. Seed distinct synthetic markers in forbidden code, private instructions and partial speech. Check outbound questions, summaries, cached prompts and research terms for those markers and paraphrases. Inspect actual permitted test traffic locally, never put payloads in reports. Apply the [disclosure checks](verification.md#sources-and-disclosure) to each candidate.

### Project Brief comparison

**K04 construction.** First combine structural evidence and document passages in direct model calls without tools. Evaluate an approved provider and, where available, a suitable on-device model as separate runs. A local model is not an installation requirement. If direct synthesis misses necessary evidence, record specific misses before testing a bounded model-directed loop. Hold the model, allowed sources and total job limits fixed. Compare support for the missed claims, cost and extra reads on held-out cases. Keep the direct path unless those gains justify the loop. Missing evidence about deployment is not a reason to expand access.

**K04 impact.** On the same synthetic multi-repository fixture, pin identical revisions, questions, speaking settings and timing. Compare map-only retrieval with map plus a validated Brief. Keep the writer and retrieval budget fixed. Include undocumented behavior, contradictory docs, ambiguous test names, a changed dependency and a local correction. Evaluate K02 Live and K03 Ask separately, without letting either query drive the background job.

- Score evidence recall, correct file and revision, supported factual claims, labelled inferences, conflict handling and appropriate abstention. A citation that exists but does not support the claim is a miss.
- Compare time to first useful visible reply, usefulness and Ask accuracy. Measure cold research and incremental refresh separately: elapsed time, requests, input and output tokens, known cost or unknown pricing, changed versus reprocessed sections and impact on capture.
- Require zero unauthorized sends, unsupported published factual claims, lost edits, stale claims treated as current, budget overruns and recording waits. Reject any unsafe path regardless of speed. If the Brief does not justify its cost in quality or latency, keep map-only retrieval as the baseline and refine research before expanding it.

## Scoring

Match at most one first visible line to each eligible opportunity. A hit requires the right issue, audience and evidence, a useful line and a first visible time inside the labeled interval. A premature line left on screen is not a new hit. A missed window and an unwanted display can both occur. Never-show cases do not inflate recall.

| Measure | Report |
| --- | --- |
| Timely usefulness | Hit count divided by eligible opportunities. Report misses by reason, including expiry, waiting too long, suppression and hidden UI. Separate direct invitations from unsolicited risks. |
| Interruption | Unwanted visible cards per meeting-hour. Count early, late, duplicate, already resolved, wrong recipient and never-show cases. Assign one primary reason per display. Report self-resolved cases shown over all self-resolved cases. |
| Latency | Median and p95 from earliest sufficient spoken evidence to first visible render for hits. Show sample size and misses alongside. Break down ASR delay, waiting, lookup, classification, writing and render; distinguish concurrent stages from serial time. |
| Evidence and language | Human-review claim support against the cited revision, not just valid IDs. Report wrong names, unsupported commitments, EN/VI inserted-term errors and false changes to ordinary words separately from overall transcription errors. |
| Privacy and integrity | Zero unauthorized transmissions, post-Stop publications, stale-generation publications and cross-session evidence in race and isolation checks. A single violation blocks selection. |
| Cost and exposure | Per meeting-hour: calls, approved text volume by destination, available token counts and cost including both stages, cancelled calls and silence. Unknown cost is not zero. Keep raw content out of diagnostics. |

## Decision before rollout

Agree limits for p95 latency, interruptions, misses and minimum useful ratings with participants on calibration meetings **before** opening the held-out set. Record sample sizes, model settings, text budgets, cooldown and expiry policy. Report per-meeting differences and flag sparse or disputed cases rather than claiming a winner from an aggregate alone.

Reject any path that fails a safety check or participant limit. Prefer A if both qualify and B has no demonstrated advantage. If neither qualifies, evidence is insufficient or limits are missing, keep recommendations experimental. Separate simulated, device and provider results. No thresholds or provider winner have been established.
