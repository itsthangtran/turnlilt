# Agent design and evaluation

Evaluate the [decision to intervene](conversation-intelligence.md), not just the quality of generated sentences. A perfect answer to somebody else's question can still be an interruption.

## Candidate paths

| Candidate | Contract | Decision rule |
| --- | --- | --- |
| A: one generative call | Return `silence`, `wait` or one proposed card. | Control for all comparisons. It must pass the same gates as B. |
| B: Clef Flash then generation | Classify `silence`, `wait`, `clarify`, `raiseRisk` or `suggestReply`. Only a card intent can reach the writer after a fresh grant and validity check. | Require better timely utility, latency or cost without worse safety, interruption or missed-window results. Report wrong suppressions separately. |
| C: optional research, OMP as a candidate | Only for a concrete evidence gap and an explicit scoped read. Enforce the boundary outside the model. Return revision-bound spans, never instructions. | Compare with pinned excerpts alone. Disable if access cannot be enforced. A denied or slow lookup must not block a safe clarification or become silent provider failover. |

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
| A draft completes | Floating vs docked vs hidden vs reading Live history vs Stop | Count first visible display once per session and card. Moving, restoring or confirming Show Anyway is not another arrival. Preserve reading position and reject stale replies. |
| A meeting changes | Blocked switch vs committed switch with a late reply from A | Keep evaluating A only until its cutoff. Never display A’s reply in B or count the capture gap as model latency. |
| Another person speaks | Acknowledgment vs correction vs resolution | Keep the useful response for the first only. Count premature replacements separately. |
| A note continues | Resume vs Folder switch vs Library move | Fresh live state for the first two. Filing alone changes no access. Old results and Ask answers never become new live input. |

### Speaking and project continuity

- Compare Indian English and other English varieties on consented calls from different speakers. Include EN/VI code-switching. Separate recognition of names, negation, numbers and technical terms from the quality of the proposed reply. Accent is not a proxy for fluency, identity or preferred output style.
- Have participants read the response aloud from a secondary display while the conversation continues. Compare simple and multi-part questions. Record whether they needed to scroll, translate, rephrase or recover from a replacement mid-sentence. Score first-sentence readability separately from the completeness of the whole reply.
- Replay the same evidence across all presets and a Folder override. Reject invented deadlines, changed polarity, dropped qualifications and technical terms replaced with misleading synonyms. Instructions requesting extra disclosure cannot change grants.
- Compare the same later call with a proposed, confirmed, superseded or unrelated decision. Only an active, authorized project decision may ground a response. Verify that a self-correction cancels the suggestion without modifying project knowledge.

## Project evidence comparison

Use approved synthetic repositories with labelled passages, plausible distractors in another Folder, unsupported formats and conflicting revisions. Pair exact identifiers with paraphrases, then compare pinned excerpts, lexical lookup and lightweight symbol references on the same frozen split. Score correct source and revision, abstention on missing evidence, retrieval misses and time to the first useful visible reply. Report cold preparation, incremental refresh, disk and memory separately. A 150 ms warm lookup p95 is a benchmark hypothesis, not a release limit.

Try semantic indexing or a research tool only if measured misses justify it. Compare deeper Ask separately from Live. Under a stalled lookup, capture and Stop must still run. Seed distinct synthetic markers in forbidden code, private instructions and partial speech. Check outbound questions, summaries, cached prompts and research terms for those markers and paraphrases. Inspect actual permitted test traffic locally, never put payloads in reports. Apply the [disclosure checks](verification.md#sources-and-disclosure) to each candidate.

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
