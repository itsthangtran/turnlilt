# M2: First contextual suggestion

**Record, not a current rule.** This is milestone M2 with S04, the captions, and their measurements. The current rules are in the [contracts](../../docs/lld.md#showing-captions).

**Entry:** M1 accepted. Apply the [session lifecycle](../../docs/architecture/session-lifecycle.md) and [admission rules](261231-1932-draft-live-replies.md#timing-and-publication). No remote requests without destination, purpose and text-field approval.

- [ ] **S04 · Follow the call and say my own words.** Approved by the owner on 2026-12-28 with a new scope, [ADR-013](../../docs/decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies). See the [S04 plan](#s04-plan).
- [ ] **S05 · Use the right vocabulary.** Pin Space and optional Folder at Start. Separate [recognition hints from corrections](../../docs/references.md#yogurt-capture-and-vocabulary). Run two EN/VI meetings with conflicting labels, case duplicates and an ordinary word resembling a hotword. Mid-call edits affect only the next session. Compare the same question with and without approved excerpts. Conflicting dates require clarification or silence. Show a corrected identifier without disclosing adjacent or out-of-scope text (UX-03, UX-06, UX-12).

**S05 demo:** Edit one Folder’s description, hotwords and optional style. Show a merged list only if shared Space terms get an editing surface. A missing Folder shows No Folder. A missing Space blocks Start. Check an ambiguous alias. Preview all [speaking styles](261231-1932-history-product-design.md#speaking-preferences) on the same statement. Change one Folder’s style and return it to Settings without changing another. Instructions cannot override privacy, facts or uncertainty. Keep partial matches local. Only finalized text can leave under a grant (UX-13, UX-14).

Switch the active Folder in one Space using the [session lifecycle](../../docs/architecture/session-lifecycle.md#session-lifecycle). Verify a fresh session in the same note, cancellation of old work and no inherited grant. Switching Space requires a new note. A Library move must not affect live context.

- [ ] **CAL · Start from an optional calendar.** After S05, test the one-minute prompt, event title, recurring series, first occurrence and removed mappings against the [entry rules](261231-1932-history-product-design.md#before-the-meeting). A valid click starts once with the visible scope. Ignoring the prompt never records or joins. Denying calendar access preserves menu Start. Verify no cross-Space fallback or automatic remote grant.

- [ ] **S06 · Recover an interrupted meeting.** Exercise setup failure, interrupted writes, drain timeout and restart with retention on and off. Use [Meetily's recovery cases](../../docs/references.md#meetily-finalization-and-review) to test the last committed prefix. Show gaps, no automatic restart, no raw file without retention and no cross-session reads. Fix the session and card read contracts for History.

**CAL and S06:** In CAL, compare notification and menu setup for the same occurrence (UX-19). Show Open Note for the active occurrence and Switch Meeting for another, including a later occurrence of the same series. Test Keep Recording, dismissal and an unavailable destination. In S06, inject partial saves, Stop during finalization and permission loss after save using the S02 transition. Require explicit recovery and no automatic restart. Combine CAL and recovery evidence for UX-20 at milestone exit.

- [ ] **K01 · Attach local sources.** After S05, implement [offline preparation](261231-1932-draft-project-sources.md#add-source) for multiple files, folders and repositories. Demonstrate automatic exclusions, usable partial results, incremental updates, permission loss and removal. Start must not wait. Record UX-21 evidence including zero network traffic and no writes to the selected source. Compare existing local parsers with optional Graphify code-only extraction using the [offline gate](261231-1932-draft-reply-evaluation.md#retrieval-candidate-checks). Compare references on the same inputs, not graph size.

**Exit:** Review K01 evidence. Demo a speakable response, deliberate silence and safe recovery in distinct contexts. Block further evaluation if an input remains open, a gap disappears or session isolation fails.

## S04 plan

**Goal:** during a call, the participant reads each finished English sentence in Vietnamese and can turn a short thought into an English sentence, all on this Mac.

| Part | Work | Done when |
| --- | --- | --- |
| A | Cut long speech at a quiet moment ([#34](https://github.com/itsthangtran/turnlilt/issues/34)) | No cut inside a word where a pause exists nearby, no word lost or doubled |
| B | Helper `turnlilt-caption-engine`, its worker, packaging and licences | The held-out lines give the same text as in the trial. Crash, hang, missing model, Stop and a full queue leave speech and saving untouched |
| C | Caption panel: whole sentences, scroll back, size, opacity, Show Vietnamese | UX-28 and UX-29 on the signed app with sample speech, including fullscreen, sharing, Hide and VoiceOver |
| D | Shortcut, input and sentence in the same panel | UX-30. Starts after the owner's own try and a rule for thoughts without a subject |

- **State on 2026-12-28:** A, B and C are built. C works in real meetings with the translator of B. The journeys of the panel passed on a signed app in a macOS guest with sample speech. Open: the owner's trial with real calls, and part D.
- **State on 2026-12-31:** The owner paused part D and chose [part 1 of S10](261231-1932-history-backlog-m3-to-m5.md#s10-part-1) first. Part D is not dropped.
- **Limits, fixed before measuring:** Vietnamese within 2.0 s after the end of the sentence for 95% of sentences, with speech from both sides and the app's other work running. Speech finals and saving no slower than their M1 limits. If memory pressure turns yellow with nothing else open, stop and decide again.
- **Reached on 2026-12-28: 85%. The limit of 95% is not met and stays.** The owner decides after using it. 114 sentences of fluent synthetic speech with a second speaker went through the real core, speech engine, translator and captions, without a window: `experiments/s04-captions/make-call.mjs` and the example `caption_times` of the app. Times are from the spoken end of a sentence to its published Vietnamese, one run each.

  | Engine gives a text every | Median / p95 / most | Within 2 s | Never |
  | --- | --- | --- | --- |
  | 1 s | 1.61 / 2.91 / 8.17 s | 75% | 1 |
  | 0.5 s, also before the first one of a segment | 1.51 / 2.78 / 6.41 s | 89% | 1 |
  | **0.5 s, but the first one of a segment after 1 s (built)** | 1.48 / 2.85 / 8.06 s | **85%** | 1 |

  The missing one had joined the sentence before it when a wrong word linked the two. In the built variant one sentence showed for less than 1 s, in the others none. The speech crate waits 1 s for the first text because less audio gives more wrong first words. One run each cannot tell 85% and 89% apart for certain. Of the late ones, many are sentences that the engine writes with a comma at the end or that a segment cuts in two.

  The first load of a new build took 45 to 47 s, the next 8 to 9 s and a warm one 2 s. The app therefore loads the model once after its launch and gives it back.

  The rule was chosen before that, by running each rule over the recorded texts of the engine with the times of the real translator:

  | A sentence is finished when | Engine gives a text every | Median / p95 | Within 2 s |
  | --- | --- | --- | --- |
  | the segment ends, as before | 1 s | 5.92 / 13.35 s | 27% |
  | two texts agree and words follow | 1 s | 1.81 / 4.19 s | 60% |
  | **words follow in one text (built)** | **1 s** | 1.55 / 3.11 s | **81%** |
  | words follow in one text | 0.5 s after 5 s of a segment | 1.52 / 2.87 s | 86% |
  | words follow in one text | 0.5 s | 1.48 / 2.87 s | 90% |

  The built rule translated 8 of 126 sentences from words that the final text did not keep in the same segment, against 8 of 122 when two texts must agree. Most are sentences that a segment cut in two. No number or negation changed its meaning. One common word was a wrong name at first.
- **Follow-up of the owner's trial ([#52](https://github.com/itsthangtran/turnlilt/issues/52)).** On a MacBook Air, sentences lost their beginning, were skipped or left before he had read them. Part C therefore changes: whole sentences, the one before stays above, every sentence is translated with the newest first, and the user can scroll back to the start of the meeting. The one-line display and the rule that skipped sentences are gone. The issue also covers streamed translation, sentences that a short pause cuts in two, and the delay and heat on the Air. Its limits there are 50% within 2 s and 95% within 3 s. The goal of 95% within 2 s stays recorded as not met.
- **Sentences cut by a pause: this item of #52 is not met (2026-12-28).** Its Done item says that a sentence with short pauses is not translated as separate fragments. Two rules joined the parts at first: a sure sign makes one sentence, and a word like “and” puts both into one paragraph, but only after a quiet of about 0.6 seconds. This is a replay of recorded calls. Each cell shows how often two real sentences stand in one line, and then the share of sentences that stay in pieces, in the calls with pauses only of those with a pause inside:

  | Rule | First text, plain | First text, pauses | Other text, plain | Other text, pauses |
  | --- | --- | --- | --- | --- |
  | No joining | 1 · 7% | 6 · 91% | 11 · 31% | 14 · 98% |
  | More words, also without a quiet | 17 · 4% | 22 · 20% | 23 · 30% | 29 · 84% |
  | Fewer words, “that” only after a quiet | 1 · 4% | 8 · 20% | 17 · 30% | 22 · 84% |
  | Fewer words, all only after a quiet (built first) | 1 · 7% | 8 · 27% | 14 · 31% | 16 · 86% |
  | **Only sure signs, and none after a comma (built)** | 1 · 7% | 8 · 64% | 13 · 31% | 16 · 95% |

  The low shares on the first text say little about real calls. The script that makes the calls places pauses preferably at commas and before joining words, where the rules look, and the first text has many such places: after a quiet inside a sentence, only 8 of 53 second parts began without any sign. On the other text, written for another trial, it was 37 of 52. With the fourth row, 86% stay in pieces there, against 98% without joining. The third row was chosen on the first text. The other text then showed that the fourth is better, so it is no longer an untouched check. All voices are synthetic. The calls with the first text were recorded on the Air, those with the other text on an M1 Max with estimated translation times. Real meetings then changed the rule once more, see the next entry.
- **Joining on real meetings (2026-12-29).** Three recordings of the public AMI Meeting Corpus that no rule was chosen on (ES2008b in two parts, TS3005a) went through the speech engine. Its transcripts say which of 280 pauses cut a sentence. Before, a first part that ended with a comma counted as a sure sign, and that caused most of the wrong joins:

  | Joined as one sentence | Cut sentences (right) | Same speaker goes on with a new one (wrong) | Another speaker (wrong) |
  | --- | --- | --- | --- |
  | Comma counts as a sign | 51 of 105, 49% | 31 of 109, 28% | 23 of 66, 35% |
  | **Comma joins nothing (built)** | 33 of 105, 31% | 7 of 109, 6% | 3 of 66, 5% |

  After a comma, even another sure sign was right once and wrong 5 times, so nothing is joined there. A word like “and” after a quiet put 5 cut sentences into one paragraph, but also 22 of the 175 others. That rule is removed, and with it the mark of the speech engine that a segment ended in quiet. Only the sure signs are left. The price is in the last row of the table above: more sentences with a pause stay in pieces, 95% on the other text. A sentence in two pieces can still be read, and two sentences that do not belong together mislead.

  **The second reading is dropped.** The engine read the end of one part and the start of the next again, and a missing mark between them was to mean one sentence. On synthetic voices it looked good. On these meetings it joined 46 of 105 cut sentences, but also 21 of the 175 others. With limits for the quiet and the pitch, frozen before this check, it was wrong for only 5 of 175, but joined just 21 of 105. That is less than the words alone find, and it costs a second run of the engine.
- **Early translations that were thrown away (2026-12-29).** On the MacBook Air, 31 of 97 late sentences had a translation in time and lost it for one word: 24 because the engine had begun the text with a “But” that nobody said, 7 because it wrote a small number in another form. Two ways to keep it were replayed over the recorded texts and translation times of the Air, 798 sentences:

  | Way | Within 2 s | Within 3 s | Requests | Translator time | Lines that change |
  | --- | --- | --- | --- | --- | --- |
  | Throw it away, as before | 60.3% | 89.6% | 1,048 | 1,131 s | 0 |
  | Keep it as it is | 63.4% | 93.4% | 1,011 | 1,082 s | 0 |
  | **Show it, then the right one (built)** | **63.2%** | **93.0%** | 1,047 | 1,130 s | 34 |

  The built way is nearly as fast, and corrects a “Nhưng” that nobody said about 1.4 s later, at most 1.6 s. A number is corrected too, because “no one” and “no 1” are not the same. In every replayed case the voice had not said the dropped word. On the other text, 346 sentences, the share within 3 s went only from 78.9% to 79.2%, with 7 changes. The 798 sentences are the same 114 seven times, all with synthetic voices. Times that a trace does not have are estimated. No new run on the Air was made, and the goal of 95% within 3 s is still not met.
- **Order:** A, B and C run in parallel, C against sample captions. D follows. A and B are high risk under the [verification guide](../../docs/verification.md).
- **Not in S04:** Folder terms, stored translations, translating the participant, spoken output, remote models.
- **Unverified until the owner tries it:** real voices, real calls, and whether reading helps him while he listens.

## Choice and memory of the translator

Moved out of [ADR-013](../../docs/decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies) on 2026-12-31.

**Translator: Gemma 4 E4B through llama.cpp, on this Mac.** Named before one run on 40 held-out lines, half with recognition mistakes, and scored by two blind judges:

| Engine | Meaning right | Terms right | Number, negation or name lost | Time, median / p95 | Peak memory |
| --- | --- | --- | --- | --- | --- |
| **Gemma 4 E4B** | 39 of 40 | 40 of 40 | 0 | 0.37 / 0.90 s | 5.8 GB |
| Gemma 4 12B, reference | 38 of 40 | 40 of 40 | 1 | 0.95 / 2.00 s | 8.6 GB |
| Apple Translation, reference | 15 of 40 | 12 of 40 | 3 | 0.08 / 0.13 s | not measured |

- The lines are synthetic and the judges are models. Real calls stay unverified.
- The peak memory in the table is the `footprint` of the trial's server, which copied the whole model into memory.
- **Memory in a meeting: 4.2 GB for the whole Mac**, since 2026-12-30. Before, it was 7.4 GB. The resident size of the helper went from 6.5 to 3.6 GB. Now it maps the model file, and macOS reads a table of 2.3 GB only where a word needs it. The number for the whole Mac is the growth of wired, anonymous and compressed memory in `vm_stat` from before the load to while captions run, on an M1 Max. It counts buffers of the GPU that the resident size leaves out, and 4.0 GB of it is wired, 0.3 GB less than before. The resident size is `ps -o rss` after 40 lines. `footprint` shows 0.7 GB, because it leaves out the pages of the file, which macOS can drop and read again. All 40 held-out lines and the longest requests gave the same bytes as before.
- The context stays at 8,192 tokens. Four lines of 4,000 bytes need 4,285 tokens with the instructions and room for the answer. At 4,096 that request is refused. A shorter cache for the sliding window (`swa_full = false`) would save another 0.27 GB, but some requests above 1,536 tokens got other words.
- A mapped file must not change under a running helper. A new file in its place is safe. A file that is cut off in place ends the helper, and one that is overwritten in place can spoil the translations until the next meeting. The recording is not touched.
