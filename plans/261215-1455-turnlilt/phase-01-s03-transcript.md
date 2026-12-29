# S03: choose a local speech engine

Part of [M1](phase-01-native-meeting.md). S03 must turn both live sources into text on this Mac, revise it while people speak, and settle one final value per segment. This file fixes how the engine is chosen, then records the result and the plan to connect it.

**Status: accepted with [M1](phase-01-native-meeting.md#m1-acceptance) on 2026-12-27, device checks unverified.** Live speech and the transcript came with [#22](https://github.com/itsthangtran/turnlilt/pull/22). The journeys pass on an unlocked screen. Still unverified on a real Mac: permission prompts, a real recording and how much VoiceOver speaks, and what is under [Unverified](#unverified).

## Criteria

**Fixed on 2026-12-25, before the first scored run.** A change after a run needs a dated note with the reason. The harness is [`experiments/s03-asr`](../../experiments/s03-asr/compare-engines.mjs). It is not part of the app.

### Candidates

| Engine | Revision | Why |
| --- | --- | --- |
| `apple` | macOS 27.3 assets | `SpeechTranscriber` for English, `DictationTranscriber` for Vietnamese and mixed speech, because the first does not list Vietnamese |
| `apple-dictation` | macOS 27.3 assets | `DictationTranscriber` for everything. It is the module that takes custom vocabulary. |
| `nemotron` | Nemotron 3.5 ASR Streaming 0.6B, Q8 | Streams by design and lists Vietnamese |
| `qwen-1.7b`, `qwen-0.6b` | Qwen3-ASR, Q8 | Strong published Vietnamese results. No streaming. |
| `cohere-nano` | Cohere Transcribe 2.0 Nano, Q8 | Newest and smallest, with word times. No streaming. |
| `whisper-turbo` | Whisper large-v3-turbo, Q8 | The familiar baseline. No streaming. |

[`engines.json`](../../experiments/s03-asr/engines.json) pins the revision and SHA-256 of each model. All open models run in one runtime, transcribe.cpp 0.6.0. Every engine gets the same voice detector and the same end of segment: about 600 ms of quiet, or 20 s. A model without streaming recognizes the growing segment again for each partial.

The language is told to the engine for the three groups with one language, as a meeting setting would. For mixed speech, open models detect it and Apple gets Vietnamese.

### Samples

[`samples.txt`](../../experiments/s03-asr/samples.txt) holds the made-up sentences, with names, numbers, negations and technical terms marked. `say` reads them into files and nothing is played.

| Group | Content | Voices |
| --- | --- | --- |
| `en` | 24 sentences, two readings | Samantha, Daniel, Karen, Moira, Tessa |
| `en-in` | The same 24, two readings | Rishi, Aman, Tara |
| `vi` | 24 sentences, two speeds | Linh, the only Vietnamese voice |
| `mixed` | 12 Vietnamese sentences with English terms, and 8 where two voices take turns | Linh, and the Indian English voices |
| `cut` | 8 sentences whose last word Stop cuts | Linh, and the Indian English voices |
| `silence` | 60 s of zeros and 60 s of quiet noise per language setting | None |
| `live` | Two overlapping sources of about 90 s, English and Vietnamese, both cut by Stop | Rishi, Aman, Tara and Linh |

The first four groups also run with pink noise at 10 dB below the speech, because clean synthetic speech is too easy.

**This is weak evidence.** Synthetic voices are clear, evenly paced and few. They do not hesitate, interrupt or sound like a real accent, and Linh reads English terms by Vietnamese spelling. The result can reject an engine and rank the rest, but not prove how it does with real people. The choice is [final for M1](#decision), and T6 tests it again with consented speakers.

### Measures

- **Final word errors.** Word edits divided by spoken words, after removing case and punctuation. A marked part may match any notation written in the sample, such as `3:30` for “three thirty”.
- **Meaning error, the ranking number.** The share of marked parts that are not exactly right, averaged over the four categories, then over the four groups, with clean and noisy clips together.
- **Time to first text.** From the start of speech to the first partial.
- **Time to final.** From the end of speech to the final that covers it. This includes the 600 ms of quiet.
- **Lag and drain.** How far finished work falls behind arriving audio, and the time from Stop to the last final.
- **Memory.** The larger of peak footprint and peak resident size, with two live sources. For Apple also the growth of other processes.

Accuracy runs go as fast as possible. Timing needs the Mac to itself: three rounds of the `live` pair, under the measurement rule in the [plan](plan.md). A round that starts or ends above 15% CPU use counts as not run.

### Reject an engine for any of these

| Limit | Value | Reason |
| --- | --- | --- |
| Local | Any audio or text leaves the Mac, or it needs the speech recognition permission for Apple's servers | Product promise |
| Licence | Forbids commercial use or redistribution, or is unclear | The app ships it or downloads it for the user |
| Languages | No English or no Vietnamese | Both are in scope. A documented pair counts as one engine. |
| Word errors without noise | Above 10% in `en`, 15% in `en-in` or 15% in `vi` | Real speech will be worse than this |
| Negation | More than 5% wrong in `en`, `en-in` or `vi`, clean and noisy together | A lost “not” reverses the meaning |
| Silence | Any word in 60 s of zeros, or more than two in 60 s of noise | Invented speech is worse than missing speech |
| Finals | A segment that becomes final twice or changes after it is final | The [transcript contract](../../docs/lld.md#records-and-contracts) |
| First text | p95 above 2.0 s | Later than this, live text no longer follows the speaker |
| Final | p95 above 2.0 s | Suggestions may start only from final text |
| Two live sources | Lag above 2.0 s at any time, or a segment without a final | It must keep up with a meeting without a growing queue |
| Drain | Above the deadline below in any counted round | Stop must end |
| Memory | Above 2.5 GB | Leaves room on a Mac with 8 GB for the call itself |

`mixed` counts for the ranking but does not reject, because the synthetic mixed speech is the least realistic part.

### Choose

1. The lowest meaning error among the engines that are left wins.
2. It is a tie when the difference is under 2 points, or when the 95% interval of the difference includes zero. The interval draws sentences again, 2,000 times, with all their readings.
3. In a tie, prefer in this order: runs on macOS 14, then fewer engines and models to maintain, then less memory, then a smaller download.

A notation may be added to a sample after a run only if it is the same spoken words written another way. Then every engine is scored again and the addition is listed here.

### Drain deadline

**10 s from the cutoff, for speech only.** The store and media keep the 5 s from S02.

An engine that passes is at most 2 s behind and needs at most 2 s for a final, so a normal Stop ends within about 4 s. The capture ring holds 10 s per source. After a stall that filled both rings, an engine that needs half of real time for two sources clears them in 5 s and then finishes the last segment, which fits. If more time would be needed, the engine is not keeping up and waiting would not save the meeting. Inputs close at once in every case and never wait for this deadline. When it passes, every segment without a final becomes an explicit incomplete tail.

### Added on 2026-12-25, before any timed round counted

The first five timed rounds were discarded for load, and this Mac has other work with priority, so no quiet window can be arranged. No limit above changes.

- **Waiting for quiet.** A background command starts one round after the whole Mac has stayed at or below 15% CPU use for two minutes. It ends the round early when other programs use more than 15%, or when the Mac slept. Such a round counts as not run, like any other above the limit. It gives up after 24 hours.
- **Memory on its own.** Memory does not depend on the load, so three separate rounds of the same `live` pair measure it now. Their timing is never used.
- **Fallback for timing.** If an engine still lacks three quiet rounds after 24 hours, the tied engines run in nine blocks under the load at hand, each engine once per block, with the order reversed in every second block and the load recorded. The engine that the tie rules put first keeps its place, unless it breaks a timing limit in at least six blocks where the next engine keeps that limit. This can only order the engines. It never proves a timing limit. Those limits then stay unverified and go to the M1 checklist.

Details of the fallback, fixed on the same day while still no timed round had counted:

- It starts by itself when the 24 hours end at 08:32 UTC on 2026-12-26, if one of the tied engines lacks three quiet rounds. The order of the tie is `cohere-nano`, `whisper-turbo`, `qwen-1.7b`.
- The six blocks must break the same limit. Limits do not add up. An engine that loses its place is replaced by the next one, which is then compared with the one after it.
- An engine that crashes or does not end within five minutes breaks every limit in that block. A round during which the Mac slept is repeated.
- Other Turnlilt builds and tests wait during a round, so the recorded load is the owner's other work.
- One trial block before that shows that the command works. Its numbers never count.
- From 20:00 to 22:00 UTC on 2026-12-25 both locks stay with the waiter, so all other Turnlilt commands wait. It starts no round before that. The rules for a quiet round are the same.

## Result

**Final for M1, 2026-12-25: Cohere Transcribe 2.0 Nano.** Accuracy, memory and timing are measured on one M1 Max with scripted voices, and it passes every limit there. If it has to be replaced, Qwen3-ASR 1.7B is next. The scripted voices prove little about real people, so T6 tests it again with consented speakers, including Indian English, other accents and real mixed English and Vietnamese.

**Apple's engine can no longer win unless every open model fails.** Its meaning error is about twice that of the leader, well outside a tie, and it needs macOS 26, so macOS 14 and 15 would need a second engine anyway. The app therefore needs no Swift layer for speech.

### Accuracy

macOS 27.3 (26C62), M1 Max, 32 GB. 344 recordings, 38 minutes, SHA-256 over all audio `04e1d556d9cf9ca6`… (first 16). Making them twice gave the same hash. Word error rate in percent, without noise / with noise:

| Engine | `en` | `en-in` | `vi` | `mixed` | `cut` | Outcome |
| --- | --- | --- | --- | --- | --- | --- |
| `cohere-nano` | 4.1 / 4.5 | 5.0 / 5.4 | 4.1 / 5.9 | 20.7 / 21.2 | 2.4 | Leads |
| `whisper-turbo` | 2.6 / 6.1 | 5.4 / 5.4 | 6.2 / 7.8 | 23.3 / 38.3 | 3.7 | Tie with the leader |
| `qwen-1.7b` | 4.1 / 6.7 | 4.5 / 6.7 | 4.6 / 8.2 | 26.9 / 29.0 | 1.2 | Tie with the leader, barely |
| `qwen-0.6b` | 6.1 / 7.8 | 3.9 / 6.3 | 5.3 / 8.3 | 26.9 / 34.2 | 1.2 | Behind |
| `nemotron` | 8.7 / 14.1 | 8.7 / 10.2 | 6.6 / 12.2 | 27.5 / 29.5 | 6.1 | Behind |
| `apple` | 8.9 / 15.4 | 9.7 / 11.9 | 6.2 / 5.0 | 36.8 / 38.9 | 4.9 | Behind |
| `apple-dictation` | 13.0 / 23.4 | 14.1 / 20.8 | 6.2 / 5.0 | 36.8 / 38.9 | 7.3 | Rejected: English word errors, and 5.8% of negations wrong in `en` |

Marked parts that are wrong, in percent, as `en` / `en-in` / `vi` / `mixed`:

| Engine | Names | Numbers | Negation | Terms | Meaning error | Difference from the leader, 95% interval |
| --- | --- | --- | --- | --- | --- | --- |
| `cohere-nano` | 35.9 / 28.1 / 10.9 / 13.6 | 0.0 / 2.5 / 4.8 / 7.1 | 0.0 / 0.0 / 0.0 / 7.1 | 8.7 / 7.6 / 17.9 / 58.3 | **12.7** | |
| `whisper-turbo` | 31.3 / 28.1 / 10.9 / 13.6 | 0.0 / 1.3 / 4.8 / 14.3 | 0.0 / 0.0 / 0.0 / 10.7 | 8.7 / 8.7 / 25.0 / 71.7 | **14.3** | −0.4 to 3.8 |
| `qwen-1.7b` | 48.4 / 26.6 / 9.4 / 18.2 | 0.0 / 1.3 / 9.5 / 14.3 | 1.9 / 0.0 / 1.9 / 3.6 | 8.7 / 13.0 / 21.4 / 65.0 | **15.2** | −0.02 to 5.0 |
| `qwen-0.6b` | 56.3 / 40.6 / 17.2 / 18.2 | 0.0 / 0.0 / 16.7 / 7.1 | 0.0 / 0.0 / 0.0 / 14.3 | 12.0 / 6.5 / 23.8 / 71.7 | **17.8** | 2.1 to 8.2 |
| `nemotron` | 64.1 / 53.1 / 25.0 / 36.4 | 2.5 / 1.3 / 19.0 / 25.0 | 3.8 / 0.0 / 1.9 / 7.1 | 16.3 / 19.6 / 25.0 / 70.0 | **23.1** | 7.2 to 13.8 |
| `apple` | 50.0 / 32.8 / 18.8 / 40.9 | 3.8 / 11.3 / 14.3 / 25.0 | 3.8 / 0.0 / 0.0 / 21.4 | 35.9 / 28.3 / 14.3 / 80.0 | **23.8** | 6.4 to 15.6 |
| `apple-dictation` | 53.1 / 26.6 / 18.8 / 40.9 | 5.0 / 10.0 / 14.3 / 25.0 | 5.8 / 0.0 / 0.0 / 21.4 | 46.7 / 46.7 / 14.3 / 80.0 | **25.5** | 8.1 to 17.3 |

- No engine produced a word in silence or noise, or changed a final. The shared voice detector deserves much of that credit, because it kept silence away from every open model.
- Apple's Vietnamese module gave up with an error on one mixed recording. It also wrote “ba giờ rưỡi” (half past three) as “03.”.
- With language detection, Nemotron wrote Indian English in Hindi script, and Whisper translated some English into Vietnamese.
- The mixed group is poor for every engine. Part of that is the voice, which reads English terms by Vietnamese spelling.

### The tie

`cohere-nano`, `whisper-turbo` and `qwen-1.7b` are a tie. The first three steps of the tie rule:

1. **macOS 14:** all three are built for it, so this does not separate them.
2. **Engines and models to maintain:** one of each, so this does not either.
3. **Memory with two live sources:** decides for `cohere-nano`. The smaller download would point the same way.

The timing below keeps this order for `cohere-nano`. It rejects `whisper-turbo`, so **`qwen-1.7b` is the next choice.**

### Memory

Three rounds of the `live` pair per engine, with other work on the Mac. The largest value in MiB:

| Engine | Peak footprint | Peak resident size | Counts | Model file |
| --- | ---: | ---: | ---: | ---: |
| `cohere-nano` | 160 | 201 | **201** | 503 |
| `whisper-turbo` | 194 | 239 | **239** | 845 |
| `qwen-1.7b` | 594 | 625 | **625** | 2,084 |

All are far below the limit of 2.5 GB. The GPU reads the model from the mapped file, which these numbers mostly leave out. Adding the whole file gives the same order. The other engines are not part of the tie.

### Timing

Measured on 2026-12-25 from 20:12 to 21:12 UTC: three rounds per engine with two live sources, on an M1 Max with macOS 27.3. The whole Mac was 4% to 13% busy before and after the rounds. The values cover all three rounds, in seconds:

| Engine | First text, p50 / p95 | Final, p50 / p95 | Most lag | Longest drain | No final | Result |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `cohere-nano` | 0.82 / 0.88 | 0.81 / 0.87 | 0.19 | 0.24 | 0 | **Passes, chosen** |
| `qwen-1.7b` | 0.91 / 1.04 | 1.02 / 1.21 | 0.54 | 0.58 | 0 | Passes |
| `whisper-turbo` | 2.01 / **2.65** | 2.24 / **2.89** | 1.32 | 1.64 | 0 | **Rejected:** first text and final above 2.0 s |
| `nemotron` | 0.92 / 0.99 | 0.78 / 0.83 | 0.17 | 0.19 | 0 | Passes, not in the tie |
| `apple` | 0.98 / 1.52 | 0.82 / 0.94 | 0.05 | 0.23 | 0 | Passes, not in the tie |

- **Discarded rounds: 5.** They are the first five, from earlier that day, when other builds kept the Mac 26% to 65% busy. All 15 rounds in the reserved time counted.
- The fallback under load was not needed. Its one trial block is not used here.
- `qwen-0.6b` has no timing, because it could not win.
- These numbers are for the comparison program. The Rust worker has the same segment rule and runtime, but its timing is not measured.

### Decision

**Cohere Nano is final for M1,** accepted on 2026-12-25. It has the lowest meaning error, passes every limit and needs the least memory of the tied engines. Qwen 1.7B is the next choice. What the comparison could not show is under [Unverified](#unverified).

### Changes after the first scored run

- **Notation.** Clock times also match with a dot (`3.30`, `9.15`), “bốn trăm” also as `4 trăm`, and `06h` as “6 giờ”. These are the same spoken words. All engines were scored again. No limit and no rule changed.
- **Harness.** An engine that gives up on a recording is now recorded as a failure instead of ending the run. Only the Apple runs had stopped, and both were repeated in full.

### Outside the ranking: what a glossary changes

The criteria missed one product need: [Folder vocabulary biases recognition](../../docs/lld.md#context-resolution). Names are the weakest category, so the models that accept a word list ran again with every name and term of the samples in it. This is the best case, since a real glossary is never complete. It does not change the ranking.

| Engine | Takes a word list | Meaning error without | With |
| --- | --- | ---: | ---: |
| `whisper-turbo` | Yes | 14.3 | 6.2 |
| `qwen-1.7b` | Yes | 15.2 | 7.5 |
| `qwen-0.6b` | Yes | 17.8 | 10.4 |
| `cohere-nano` | [No](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano#strengths-and-limitations) | 12.7 | 12.7 |

**This is the weakest point of the choice.** M1 has no Folders and no glossary, so `cohere-nano` serves M1. Compare again, with this as a criterion, before S05 adds the glossary. Expect `qwen-1.7b` to lead then, because `whisper-turbo` failed the timing limits. Both run in the same runtime, so the change is a model file and its settings.

Also likely to change the choice: real accents, real mixed speech, or a failed timing limit on a slower Mac. Cohere itself reports [more than twice the errors of its 2B model](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano#strengths-and-limitations) when speakers switch languages.

## Engines compared on paper

Read from primary sources on 2026-12-25. Published word error rates are for the Q8 files on FLEURS, from the runtime's own model pages, and do not come from this comparison.

| Engine | Vietnamese, English (FLEURS) | Mixed EN/VI | Streaming | Times | Licence | Download | Oldest macOS |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [Cohere Transcribe 2.0 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) | 6.7%, 4.1% | Detects one language per piece and does not name it | No | Words. Accuracy tested in English, French and Dutch only. | Apache-2.0 | 528 MB | 14.0, built |
| [Whisper large-v3-turbo](https://huggingface.co/openai/whisper-large-v3-turbo) | 9.5%, 4.4% | Detects one language per piece | No | Segments | MIT | 886 MB | 14.0, built |
| [Qwen3-ASR 1.7B](https://huggingface.co/Qwen/Qwen3-ASR-1.7B) | 6.2%, 3.2% | Detects | Not in this runtime | None in this runtime | Apache-2.0 | 2,185 MB | 14.0, built |
| [Qwen3-ASR 0.6B](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) | 9.3%, 4.2% | Detects | Not in this runtime | None in this runtime | Apache-2.0 | 850 MB | 14.0, built |
| [Nemotron 3.5 ASR Streaming](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b) | 14.0%, 7.9% | Detects and tags | Yes, 80 ms to 1.12 s | Tokens | OpenMDW-1.1, commercial use allowed | 751 MB | 14.0, built |
| [Apple SpeechTranscriber](https://developer.apple.com/documentation/speech/speechtranscriber) | No Vietnamese, not published | One locale per module | Yes | Words | Part of macOS | Managed by macOS | 26 |
| [Apple DictationTranscriber](https://developer.apple.com/documentation/speech/dictationtranscriber) | Lists `vi-VN`, not published | One locale per module | Yes | Words | Part of macOS | Managed by macOS | 26 |

- **Indian English:** only Apple lists it as a locale of its own. The open models take plain English.
- **Not run:** [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) and [Voxtral Realtime](https://huggingface.co/mistralai/Voxtral-Mini-4B-Realtime-2602) do not list Vietnamese. NVIDIA's separate Vietnamese Parakeet would mean two models. [Cohere Transcribe 2.0](https://huggingface.co/CohereLabs/cohere-transcribe-2.0), the 2B sibling, needs 2.35 GB and is the first thing to try if mixed speech stays poor.
- **macOS 15** gets the same open model as macOS 26. The comparison ran on 27.3 only, so older systems are **unverified**. Apple's engine offers nothing local that Turnlilt may use there, since the older recognizer may send audio to a server.
- **Permission:** Apple's documentation limits the speech recognition permission to the older recognizer, and no prompt appeared here.
- **Maintenance:** the runtime, [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) (MIT), began in April 2026. It released 0.6.0 in December, still changes its interface between versions, and has mainly one author. Pin it. `whisper.cpp` is the older fallback for Whisper only.

## Live integration

T2 to T5 implement this part.

```text
audio callback ─> ring ─> pump thread ─┬─> media writer (Keep Audio only)
                                       └─> speech queue, one per source
                                                 └─> speech thread: segments ─> events ─> core ─> store and window
                                                          └─ pipes ─ helper process: voice detector and model
```

### Where it runs

- **`turnlilt-core`** has only the contract, [`speech.rs`](../../core/crates/turnlilt-core/src/speech.rs): the `Speech` trait that the runtime calls and the events it gets back. No `unsafe`, no native code.
- **`turnlilt-speech`** implements the trait. `SpeechWorker` has one thread for all sources, because a model computes one thing at a time. It converts each source to 16 kHz, finds the segments and asks the engine.
- **The model runs in a helper process, `turnlilt-speech-engine`.** Native code can end its whole process, which no Rust code can catch, and the runtime cannot stop its encoder. As a process of its own, it can crash without harm to the app, and a stuck engine can be killed at any moment. The helper talks over pipes and opens no device or connection. It writes no meeting content to a file; only Metal keeps its cache of compiled shaders in the user's cache folder. It gets no environment variables, because one of them makes the runtime write audio features and text scores into files. It starts when a meeting is prepared or begins, and ends after it, which also returns its memory.
- **Runtime:** [`transcribe-cpp` 0.6.0](https://crates.io/crates/transcribe-cpp), pinned exactly, with checksums in `Cargo.lock`. The published crate was made from the commit that the comparison used. It is compiled from source with CMake, for macOS only.
- **Models are a build input.** [`models.json`](../../core/crates/turnlilt-speech/models.json) pins Cohere Nano and the voice detector by revision and SHA-256. `node scripts/fetch-speech-model.mjs` puts them into `.tools/speech/`. The program finds two fixed file names, so another engine is a change of this file, of the licence texts and of nothing else. Nothing is stored in Git or downloaded by the app.
- **Packaging:** [`build.sh`](../../apps/turnlilt/scripts/build.sh) puts the helper into `Contents/Helpers`, and both model files and the [licence texts](../../core/crates/turnlilt-speech/licenses) of the runtime, the detector and the model into `Contents/Resources/speech`. It checks the SHA-256 of each copy, signs the helper first and then the app. Only the app gets the microphone entitlement. The bundle is 558 MB. The hosted Mac job builds the same bundle and caches the models by the hash of `models.json`.

### Events

| Event | Meaning |
| --- | --- |
| `Engine` | Whether the engine works. Once at the start, as soon as that is known, and then on each change. |
| `Opened` | A segment begins. At most one per source is open. Segments count from 0 per source. |
| `Revised` | The whole text of the open segment. The revision rises by one. Exactly one final closes the segment, and it is empty if there were no words. |
| `Heard` | Nothing before this frame is still to come. |
| `Gap` | Words may be missing here: the queue was full, the engine failed or it could not start. Gaps of one source never overlap. |
| `Ended` | The last event. `complete` is false when the deadline passed. |

- Positions count the accepted frames of the source, like the cutoffs, the store and the kept audio. The pump says how much audio capture dropped. No segment spans a loss of 100 ms or more, also when several within a second add up to that. In place of a shorter one the engine hears silence, which counts as no frame. The core maps them to the meeting clock, with the same marks as the media, and gives each segment its stored ID.
- A segment closes after about 600 ms of quiet, at the end of a finished sentence, at missing audio or at the cutoff.
- **A finished sentence closes the segment while the speaker goes on.** It is finished once a word follows it, by the same rule as [the captions](../../core/crates/turnlilt-core/src/captions/sentences.rs). The engine gives the time of each word, and the cut is between the last word and the next one. The text of that answer is the final, so nothing is recognized again, and the words after the cut open the next segment at once. Later calls then hear only the sentence that goes on. Without usable times the segment stays open until a pause.
- **After about 200 ms of quiet the open segment is read at once,** and that text says so (`at_pause`). The sentence may be over then, so the captions can translate it before a later word or the final confirms it. The engine ends most hesitations with a full stop too, so the mark alone confirms nothing. If only quiet follows, this text is also the final, and nothing is recognized again. If this read fails, the final tries once more, and only that counts as a failure of the engine.
- **Speech without such a pause is cut when it reaches 15 s,** in the middle of the quietest 200 ms of its last 7 s. The next segment begins at exactly that frame, so no word is lost or doubled. `Heard` comes at each cut, so the text before it is stored while the person still speaks. The text after the cut moves into the new segment. The engine comparison above still cut at 20 s, wherever that fell ([#34](https://github.com/itsthangtran/turnlilt/issues/34)). In 30 minutes of made-up speech by five voices, half of it with short pauses and noise, the old rule ended 9 of 76 cuts at the end of a sentence and 60 inside a clause. The new rule ended 101 of 126 at the end of a sentence and 4 inside a clause. A window of 2 s, as in some other apps, still left 53 of 108 inside a clause.
- The first partial of a segment comes after one second, because with less audio its first words are wrong more often. Later ones come about every half second. **Finals go first:** a partial waits until no audio does and stops at Stop. The next one of the same segment begins at the earliest after four times as long as the last one took, counted from its start. So while both sources speak without a pause, partials take at most half of the time, and a slow Mac shows text less often and usually finishes it no later. The first partial of a new segment does not wait for the last one of the segment before, so with many short turns on a slow Mac partials can take more than half.
- The queue holds 10 s per source, and 40 s while the engine loads. When it is full, the newest audio is left out and reported. The pump never waits.
- **A gap covers only what may have had words:** the speech of a segment that was not recognized, without the quiet around it, or audio that nobody judged. During an outage one gap per source grows and is sent when it ends. Less than 32 ms before a cutoff or a jump can stay unjudged without a gap, because no word fits.

### Loading and a broken engine

- **`prepare`** loads the engine before Start and answers whether it works. It stays loaded for the next meeting, also if another one still runs. `release` gives the memory back when no meeting follows. Without `prepare`, the engine loads when the meeting begins, and the audio waits.
- **Loading may take 30 s.** The slowest load seen took 6.5 s, on a very busy M1 Max. This leaves a slower Mac more than four times that. The 9 s of a call do not count here. Stop ends a load in time.
- **The user learns of a broken engine while the meeting runs.** `Engine` says so at once if the engine cannot start, after two failed calls in a row, and after one call that hung for 9 s. Finding speech and recognizing it count apart.
- An engine that cannot start or keeps crashing is started again every 10 s. Only work that succeeds ends the report, not a retry.
- **A load or a call that fails at once gets a second try.** Words are lost only if two loads in a row fail, or the same call fails twice, or it runs into its limit. Each of these gives a gap.
- A session waits until the one before has ended, so its work cannot make that end late.

### Stop and a slow engine

1. Stop freezes each cutoff and closes the inputs at once. The speech thread only learns the cutoffs.
2. The pump feeds what the ring still holds. The speech thread settles everything up to each cutoff.
3. If that works, `Ended` is complete.
4. The core gives the time limit with Stop: 10 s, or 5 s at a switch. The worker ends 0.5 s earlier, so its answer arrives in time. A call that already runs is cut off too, and a late answer is dropped. Before Stop, no single call may take longer than 9 s, and no load longer than 30 s.
5. Then `Ended` is not complete, and an open segment stays open. Its last partial was shown and is not stored. For each source the store writes one **incomplete tail**, from the last finished frame to the cutoff. The meeting becomes WordsMissing if all audio is saved, and Recoverable if audio is missing too. It is never Saved.
6. The core keeps its own 10 s deadline too. If `Ended` never arrives, it does the same.

A segment that failed twice is a gap in the transcript. If the gaps of one source add up to one second or more, the meeting is WordsMissing, also without any engine and also if the audio was kept. A smaller total stays Saved, and the note [marks each gap that can cost a word](../../docs/lld.md#showing-a-transcript). Audio in which the voice detector heard no speech is no gap. If nobody knows, it counts. The audio of a gap is there if Keep Audio is on, and the result says so in the same line.

### What the store needs (T2, a later schema version)

For each session: final segments with source, stable ID, start and end on the meeting clock, text and optional language. Gaps with source, start, end and reason. For each source, the frame up to which speech is finished. Partials are never stored. The unconfirmed end shows while the meeting runs. Afterwards the tail says that the end is missing. Finals and the finished frame go into the same transaction. A crash then loses no stored final, and recovery writes the tail from the finished frame alone.

### What T4 has shown

On macOS 27.3, with the synthetic recordings. None of this is a timing result.

- **Same text as the comparison.** Through the Rust worker and its helper, Cohere Nano gives the same finals for all 336 recordings with speech. Whisper did so for 335 before it was dropped. So the accuracy result also holds for this code.
- **Detecting the language costs nothing here.** Without being told the language, Cohere Nano gives the same scores, and 5 of 336 texts differ slightly. M1 needs no language setting for it.
- **Input at 48 kHz** gives the same text for 39 of 40 recordings.
- **Crashes lose nothing here.** With the helper killed every 5 s in an 85 s meeting, there was no gap and all 35 segments became final, as many as without crashes.
- **A damaged model** is reported at once and gives one gap for the whole meeting. Nothing stops. If the app is killed, the helper ends too.

### What T5 has shown

Behind the lock screen, on the signed app. No journey records a real person or opens a microphone.

- The packaged engine and model load from the bundle when the menu opens, in a process of their own that ends with the app.
- With a made-up engine, the words of both sides reach the store and the note opens again after a restart. After a crash the stored words are still there.
- A failed engine shows while the meeting goes on. The end says that words are missing.
- App tests cover the look of open text, the reading position, long transcripts and the first focus, without a screen.
- The title of a meeting without a calendar is “Meeting”. The note shows its date and time below. No design gives a name for it.

On an unlocked screen, a separate session ran all 32 journeys at `9aa5e58` and all passed (run `20261226T074356Z-005fb8`, manifest `e440e2daea121210`). They include `read-the-note`, which reads the text of the note through accessibility.

Still to do with the owner: how much VoiceOver speaks during a meeting, permission prompts, and a real recording.

No test covers two small paths, because both need the real menu bar: the line about silence appearing on time without another change, and the menu telling the core that it closed. Without the second, the engine would stay in memory.

## Pull requests

| | Content | Waits for |
| --- | --- | --- |
| **T1** | These criteria, the harness and the result | Nothing |
| **T2** | Segments, revisions and gaps in the core, and store schema 4 with backup | P2, P3 |
| **T3** | The runtime feeds speech, applies the 10 s deadline and stores the events | P2, P4, T2, T4 |
| **T4** | `Speech` and its events in the core, `turnlilt-speech` with its helper process, pinned models, network check | T1 |
| **T5** | The transcript in the main window, live and reopened, with and without kept audio | P5, T3, T4, and the Rune app past its S01 journeys |
| **T6** | Consented voices, real accents and macOS 26, then the final choice | T5, speakers, devices |

P2 to P5 are the pull requests of [S02](phase-01-native-meeting.md). T3 also needs the second deadline in the session model, because the model has one drain deadline today.

## Unverified

- Every timing limit on any Mac other than one M1 Max, and with a call and other apps running.
- Real voices, real accents, real mixed speech, overlapping speakers in one source, and echo of the call in the microphone.
- macOS 26, and a Mac with 8 GB.
- Meetings longer than 85 s, heat and battery use.
- The timing of the Rust worker, and a load that takes longer than 6.5 s.
