# Recording

**Built.** How the sound of the microphone and of the Mac gets into the core, and the limits it must keep. The limits were met with made-up sound on one M1 Max ([record](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-recording.md)). Real devices are unverified: permission prompts, a real output, sleep, and everything that needs a microphone. When a recording starts and ends is in the [lifecycle](session-lifecycle.md).

## Capture

| Input | Choice | Reason |
| --- | --- | --- |
| System audio | A Core Audio process tap: private, unmuted, global, without Turnlilt's own process, in a private aggregate device | It asks for system audio only. ScreenCaptureKit also asks for the picture. One callback then serves both inputs. |
| Microphone | A HAL callback on the default input at Start, pinned by device UID | It never follows a later change of default. When it is lost, the same device is opened again, and no other. It shares the tap's code. |

- The two inputs stay on separate devices. Rust places each batch on the session clock by its host time.
- Do not set `kAudioAggregateDeviceTapAutoStartKey`. With it, start waits for the first sound, so a quiet Mac would look like a failed open.
- Mono: the mean of one or two channels, otherwise channel 0. Kept audio has no echo cancellation. [Speech](speech.md#the-others-over-loudspeakers) removes the echo only for the words.
- macOS has no known public call that tells whether system audio is allowed. Before a recording, a check taps only Turnlilt, muted, plays a signal far below hearing and looks for it. Zeros count only while the output and that tap both call back. If they do not within 5 s, the check answers that it could not test, and Start proceeds. **Drop the check if it misjudges once in 20 allowed or 20 denied runs.**
- A recording tests nothing, because a test could wake or take over a wireless output and could end a good recording. Silence never ends it. After 60 s of exact zeros the app says “No sound from this Mac since 14:05”, with the time at which they began and without naming a cause, until the next sound. So permission withdrawn during a recording shows only as this hint, and what the other people say after that is missing from the recording.
- *Unproven on a real Mac:* whether a device with only a tap keeps a running clock in silence and survives a change of output. A rebuild shows as a gap and is given up after 3 s.
- When the prompts are tested, start the app so that macOS asks for Turnlilt, not for the terminal, and confirm that in the permission log. Never grant the terminal anything instead.

## Audio path limits

The audio callback, written in Rust, pushes each batch into a single-producer, single-consumer ring in `turnlilt-core`, which stays free of `unsafe`. The `unsafe` code that talks to macOS stays in the app.

A timed measurement needs a quiet Mac with no other Turnlilt command running: each round records system CPU use just before it starts and just after it ends, and a round started above 15% busy or disturbed by other load counts as not run, never as a pass or a rejection. Report the number of discarded rounds.

**Workload:** release build, three rounds, two sources at 48 kHz mono. Every sample carries its source and index. Run one round with `cargo test --release -p turnlilt-capture-macos --features measurement --lib -- --nocapture --exact acceptance::acceptance`, and the row under Address Sanitizer with `RUSTC_BOOTSTRAP=1 RUSTFLAGS=-Zsanitizer=address cargo test --release --target aarch64-apple-darwin -p turnlilt-capture-macos --lib -- --skip never_uses_the_heap --skip the_ring_is_in_memory`, which leaves out the tests that count the heap and page faults.

1. Steady: 512 frames (10.67 ms) for 30 s, drained every 20 ms. Then the same with 128 frames (2.67 ms).
2. Slow consumer: sleeps 1 s between drains for 30 s. Then one 12 s stall against a 10 s ring, and recovery.
3. Concurrent Stop: 200 Stops at seeded points, 100 of them with a full ring.
4. Teardown: 1,000 cycles of open, push and close, with a push in flight at close.

| Metric | Pass | Fail |
| --- | --- | --- |
| Heap allocations on the callback thread, counted by an interposed `malloc` | 0 | 1 or more |
| Locks, waits or dispatch on the callback path, by reading the code | None | Any |
| Push duration, 512 frames | p99.9 ≤ 50 µs and max ≤ 1 ms | Above either in 2 of 3 rounds |
| Frames unaccounted for: pushed − accepted − reported lost | 0 | Any |
| Loss with a 1 s consumer sleep | 0 | Any |
| Gap after the 12 s stall | One per source, exact start and length | Wrong, missing or shown as silence |
| Frames accepted after the cutoff | 0 in 200 Stops | Any |
| Stop call returns | ≤ 10 ms, also with a full ring | Above |
| Live buffers after teardown, and use after free under Address Sanitizer | 0 | Any |

Also report copies per sample and the deepest queue.

**A change of the callback, the ring or the capture code must pass every row.** If one fails, fix the path and run the whole workload again. Do not change a limit to fit a result.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Track alignment | ≤ 20 ms between matching marks, anywhere in 10 min, with source clocks 100 ppm apart | Too short to reorder turns. Counting frames without host time would be 60 ms off, so the test catches that. |
| Permission check | 120 s | A person must read a system prompt. After it the attempt ends as blocked. |
| Open deadline | 5 s per input | Allows a slow wireless device (*unproven*). |
| Close deadline | 2 s per input | Many times a normal buffer period. After it the user is told. |
| Drain deadline | 5 s after the cutoff | Only a stuck disk needs longer. Speech has [its own](speech.md#drain-deadline). |
| Ring size | 10 s per source at the device rate, allocated at open | Outlasts an ordinary disk stall. About 4 MB at 96 kHz. |
| Overflow | Drop the whole newest batch, count it and show a gap | Never block, never fill with silence. |
| Commit interval | 1 s | A crash loses at most about 2 s. |
| Microphone loss without a signal | No usable batch for 5 s after the start, then for 2 s between batches. A wireless microphone may start at once and deliver later, so the first wait equals the open deadline. | A quiet Mac may stop the callbacks of system audio. There, 2 s without one count only while another app plays: the device is rebuilt once and the input ends after 2 s more. That a tap calls back while an app plays silence is unproven. |
| Return of a lost microphone | Only the device with the same UID, without a question to the user. While it is absent, it is looked for twice a second and nothing is opened. When it is there, at most 12 attempts, with pauses that double from 250 ms to 8 s. The count starts again after 60 s of sound. The input ends after 10 min away, when the attempts are used up or when the permission is withdrawn. The user is told once no sound has come for 1 s. A Stop before that stores no gap for this last second. | A Bluetooth headset can change its rate or leave when a call begins (*not observed here yet*), and a call taken on a phone lasts minutes. One end at the first signal would leave the user's side empty for the rest of the meeting. A longer wait would let a meeting with only a microphone seem to record for hours. |
| New rate of a returned microphone | The device keeps it. Its sound goes through a ring of its own and is converted every 20 ms to the rate at which the recording began, before the recording's ring. | Setting the rate back would disturb the call app. The file, the count of frames and the clock keep one rate, and the callback does not change. Stop loses at most the last 20 ms. |
| Stop to inputs closed | ≤ 500 ms in 19 of 20 runs, and never past 2 s without the warning | The system's microphone sign should go out while the user is still looking. |
| Stop to visible Saving | ≤ 100 ms, measured inside the app | Feels immediate. |
| Switch check | 2 s | Local checks only. |

UI journeys do not check speed. Measure these in Rust tests and in one recorded signed run.
