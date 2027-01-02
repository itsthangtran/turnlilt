# Speech

**Built.** How sound becomes text on this Mac. The engine is Cohere Transcribe 2.0 Nano, chosen in a [comparison](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-speech-engine-comparison.md) with made-up voices. It could detect the language of each piece, but the app always asks for English ([ADR-015](../decisions/README.md#adr-015-english-meetings-and-answers-from-a-project-on-request)). It takes no list of names. Real voices, accents and mixed speech, a slower Mac and meetings over 85 seconds were not tested there.

```text
audio callback ─> ring ─> pump thread ─┬─> media writer (Keep Audio only)
                                       └─> speech queue, one per source
                                                 └─> speech thread: echo ─> segments ─> events ─> core ─> store and window
                                                          └─ pipes ─ helper process: voice detector and model
```

## Where it runs

- **`turnlilt-core`** has only the contract, [`speech.rs`](../../core/crates/turnlilt-core/src/speech.rs): the `Speech` trait that the runtime calls and the events it gets back. No `unsafe`, no native code.
- **`turnlilt-speech`** implements the trait. `SpeechWorker` has one thread for all sources, because a model computes one thing at a time. It converts each source to 16 kHz, finds the segments and asks the engine.
- **The model runs in a helper process, `turnlilt-speech-engine`.** Native code can end its whole process, which no Rust code can catch, and the runtime cannot stop its encoder. As a process of its own, it can crash without harm to the app, and a stuck engine can be killed at any moment. The helper talks over pipes and opens no device or connection. It writes no meeting content to a file; only Metal keeps its cache of compiled shaders in the user's cache folder. It gets no environment variables, because one of them makes the runtime write audio features and text scores into files. It starts when a meeting is prepared or begins, and ends after it, which also returns its memory.
- **No helper outlives the app.** [`turnlilt-helper`](../../core/crates/turnlilt-helper/src/lib.rs) starts, limits and ends this process and the one of the captions. At Quit the app kills a helper in any state, also while it loads, and waits until it is gone, but at most 1 s for each. If the app crashes or is killed, the pipe to the helper closes. Each helper watches for that on a thread of its own and ends at once, also while it loads or computes.
- **Runtime:** [`transcribe-cpp` 0.6.0](https://crates.io/crates/transcribe-cpp), pinned exactly, with checksums in `Cargo.lock`. The published crate was made from the commit that the comparison used. It is compiled from source with CMake, for macOS only.
- **Models are a build input.** [`models.json`](../../core/crates/turnlilt-speech/models.json) pins Cohere Nano and the voice detector by revision and SHA-256. `node scripts/fetch-models.mjs` puts them into `.tools/speech/`. The program finds two fixed file names, so another engine is a change of this file, of the licence texts and of nothing else. Nothing is stored in Git or downloaded by the app.
- **Packaging:** [`build.sh`](../../apps/turnlilt/scripts/build.sh) puts the helper into `Contents/Helpers`, and both model files and the [licence texts](../../core/crates/turnlilt-speech/licenses) of the runtime, the detector and the model into `Contents/Resources/speech`. It checks the SHA-256 of each copy, signs the helper first and then the app. Only the app gets the microphone entitlement. The hosted Mac job builds the same bundle and caches the models by the hash of `models.json`.

## The others over loudspeakers

With loudspeakers the microphone hears the others again, and their words would show a second time under **You**. So the speech thread takes the sound of the Mac out of the microphone before it looks for words. This runs only while a meeting has both inputs. Kept audio stays as it was recorded, and system audio, from which the captions come, is not changed and waits for nothing.

- **Library:** [`sonora-aec3` 0.3.0](https://crates.io/crates/sonora-aec3), a port of the echo canceller of WebRTC to Rust, pinned exactly. It has no model and needs less than 1% of one core of an M1 Max.
- **Two outputs.** One removes all echo but also takes parts of the user's voice while both speak. Only the voice detector hears it, and it decides when the user speaks. The other keeps the whole voice with a little of the echo, and the engine reads that one.
- **Timing.** Both sources share the clock of the session, so each batch comes with its start. The canceller follows clocks that drift apart and finds the delay of the room, up to about 400 ms. The microphone waits for the sound of the Mac, but at most 250 ms, because a quiet Mac may report nothing.
- **Headphones.** After 2 s of sound from the Mac without any sign of an echo, the microphone passes unchanged, until an echo appears. After headphones are put on during a meeting it may stay on, which costs a few words when both speak.
- **What is left.** In the first seconds of a call the canceller does not know the room yet, so the first sentence of the others can still show under You. An echo that comes more than about 450 ms after its sound stays too, as some wireless loudspeakers may cause.

Measured with made-up voices in simulated rooms, on rooms that were not used to choose the settings: 0.7% of the words of the others were left under You, where 99.6% were before. While both speak, 2.0 points more of the user's words are wrong than without any echo, and with headphones 0.3. **Real loudspeakers and a real microphone are not tested.**

## Events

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
- **Speech without such a pause is cut when it reaches 15 s,** in the middle of the quietest 200 ms of its last 7 s. The next segment begins at exactly that frame, so no word is lost or doubled. `Heard` comes at each cut, so the text before it is stored while the person still speaks. The text after the cut moves into the new segment. The engine comparison still cut at 20 s, wherever that fell ([#34](https://github.com/itsthangtran/turnlilt/issues/34)). In 30 minutes of made-up speech by five voices, half of it with short pauses and noise, the old rule ended 9 of 76 cuts at the end of a sentence and 60 inside a clause. The new rule ended 101 of 126 at the end of a sentence and 4 inside a clause. A window of 2 s, as in some other apps, still left 53 of 108 inside a clause.
- The first partial of a segment comes after one second, because with less audio its first words are wrong more often. Later ones come about every half second. **Finals go first:** a partial waits until no audio does and stops at Stop. The next one of the same segment begins at the earliest after four times as long as the last one took, counted from its start. So while both sources speak without a pause, partials take at most half of the time, and a slow Mac shows text less often and usually finishes it no later. The first partial of a new segment does not wait for the last one of the segment before, so with many short turns on a slow Mac partials can take more than half.
- The queue holds 10 s per source, and 40 s while the engine loads. When it is full, the newest audio is left out and reported. The pump never waits.
- **A gap covers only what may have had words:** the speech of a segment that was not recognized, without the quiet around it, or audio that nobody judged. During an outage one gap per source grows and is sent when it ends. Less than 32 ms before a cutoff or a jump can stay unjudged without a gap, because no word fits.

## Loading and a broken engine

- **`prepare`** loads the engine before Start and answers whether it works. It stays loaded for the next meeting, also if another one still runs. `release` gives the memory back when no meeting follows. Without `prepare`, the engine loads when the meeting begins, and the audio waits.
- **Loading may take 30 s.** The slowest load seen took 6.5 s, on a very busy M1 Max. This leaves a slower Mac more than four times that. The 9 s of a call do not count here. Stop ends a load in time.
- **The user learns of a broken engine while the meeting runs.** `Engine` says so at once if the engine cannot start, after two failed calls in a row, and after one call that hung for 9 s. Finding speech and recognizing it count apart.
- An engine that cannot start or keeps crashing is started again every 10 s. Only work that succeeds ends the report, not a retry.
- **A load or a call that fails at once gets a second try.** Words are lost only if two loads in a row fail, or the same call fails twice, or it runs into its limit. Each of these gives a gap.
- A session waits until the one before has ended, so its work cannot make that end late.

## Stop and a slow engine

1. Stop freezes each cutoff and closes the inputs at once. The speech thread only learns the cutoffs.
2. The pump feeds what the ring still holds. The speech thread settles everything up to each cutoff.
3. If that works, `Ended` is complete.
4. The core gives the time limit with Stop: 10 s, or 5 s at a switch. The worker ends 0.5 s earlier, so its answer arrives in time. A call that already runs is cut off too, and a late answer is dropped. Before Stop, no single call may take longer than 9 s, and no load longer than 30 s.
5. Then `Ended` is not complete, and an open segment stays open. Its last partial was shown and is not stored. For each source the store writes one **incomplete tail**, from the last finished frame to the cutoff. The meeting becomes WordsMissing if all audio is saved, and Recoverable if audio is missing too. It is never Saved.
6. The core keeps its own 10 s deadline too. If `Ended` never arrives, it does the same.

A segment that failed twice is a gap in the transcript. If the gaps of one source add up to one second or more, the meeting is WordsMissing, also without any engine and also if the audio was kept. A smaller total stays Saved, and the note [marks each gap that can cost a word](../lld.md#showing-a-transcript). Audio in which the voice detector heard no speech is no gap. If nobody knows, it counts. The audio of a gap is there if Keep Audio is on, and the result says so in the same line.

## What is stored

For each session: final segments with source, stable ID, start and end on the meeting clock, text and optional language. Gaps with source, start, end and reason. For each source, the frame up to which speech is finished. Partials are never stored. The unconfirmed end shows while the meeting runs. Afterwards the tail says that the end is missing. Finals and the finished frame go into the same transaction. A crash then loses no stored final, and recovery writes the tail from the finished frame alone.

## Drain deadline

**10 s from the cutoff, for speech only.** The store and media keep their [5 s](recording.md#limits).

An engine that passes is at most 2 s behind and needs at most 2 s for a final, so a normal Stop ends within about 4 s. The capture ring holds 10 s per source. After a stall that filled both rings, an engine that needs half of real time for two sources clears them in 5 s and then finishes the last segment, which fits. If more time would be needed, the engine is not keeping up and waiting would not save the meeting. Inputs close at once in every case and never wait for this deadline. When it passes, every segment without a final becomes an explicit incomplete tail.
