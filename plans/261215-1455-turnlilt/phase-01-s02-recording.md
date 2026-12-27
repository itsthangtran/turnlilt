# S02: Record and stop a local meeting

Limits and choices for the S02 item in [M1](phase-01-native-meeting.md), recorded 2026-12-25 before any measurement. After the first measurement, a limit changes only with a dated note that gives the reason. Statements marked *unproven* need the named check.

**2026-12-25, after [ADR-012](../../docs/decisions/README.md#adr-012-replace-the-swift-interface-with-rune):** capture is written in Rust and lives in the Rune app, never in `turnlilt-core`. No audio crosses between Swift and Rust, so the comparison of UniFFI with a C ABI is cancelled. Its limits stay, with the same values, as [acceptance limits](#audio-path-limits).

**Done means:** in the signed app, one click on Start Meeting creates a note and a session and records the selected inputs. Stop works from the menu and the panel. Every active source has a final accepted frame, nothing after it is kept, and gaps are visible. With Keep Audio off, no media file ever exists.

**Status: accepted with [M1](phase-01-native-meeting.md#m1-acceptance) on 2026-12-27, device checks unverified.** The recording runtime came with [#19](https://github.com/itsthangtran/turnlilt/pull/19), and the app records since [#22](https://github.com/itsthangtran/turnlilt/pull/22). The audio path [passed its limits](#audio-path-limits). Still unverified: the checks on real devices, which are permission prompts, system audio on a real output, sleep, and everything that needs a microphone.

## Owner decisions

Accepted 2026-12-25.

| | Decision |
| --- | --- |
| Q1 | The minimum is macOS 15.0 (owner decision, 2026-12-27). It was 14.0 before, and Start said that recording needs macOS 14.2. |
| Q2 | With Keep Audio off, Saved covers times and gaps only until S03 adds the transcript. The README will say so. |
| Q3 | No Open Note or Recover Note until S03 has a window for them. |
| Q4 | Start is blocked while a selected input is missing. This Mac has no microphone, so tests use synthetic input. |
| Q5 | Sleep ends the recording and shows “Stopped at …”. It also cancels a preparation or pending switch. Waking never starts a recording. |
| Q6 | Quit while recording does not ask. It stops, saves and quits. |
| Q7 | Kept audio is uncompressed in M1, about 690 MB per hour for both tracks. It is off by default. |

## Capture

| Input | Choice | Reason |
| --- | --- | --- |
| System audio | A Core Audio process tap: private, unmuted, global, without Turnlilt's own process, in a private aggregate device | It asks for system audio only. ScreenCaptureKit also asks for the picture. One callback then serves both inputs. |
| Microphone | A HAL callback on the default input at Start, pinned by device UID | It never follows a later change of default. When it is lost, the same device is opened again, and no other. It shares the tap's code. |

- The two inputs stay on separate devices. Rust places each batch on the session clock by its host time.
- Do not set `kAudioAggregateDeviceTapAutoStartKey`. With it, start waits for the first sound, so a quiet Mac would look like a failed open.
- Mono: the mean of one or two channels, otherwise channel 0. There is no echo cancellation in S02.
- macOS has no known public call that tells whether system audio is allowed. Before a recording, a check taps only Turnlilt, muted, plays a signal far below hearing and looks for it. Zeros count only while the output and that tap both call back. If they do not within 5 s, the check answers that it could not test, and Start proceeds. **Drop the check if it misjudges once in 20 allowed or 20 denied runs.**
- A recording tests nothing, because a test could wake or take over a wireless output and could end a good recording. Silence never ends it. After 60 s of exact zeros the app says “No sound from this Mac since 14:05”, with the time at which they began and without naming a cause, until the next sound. So permission withdrawn during a recording shows only as this hint, and what the other people say after that is missing from the recording.
- *Unproven, first task in P6:* whether a device with only a tap keeps a running clock in silence and survives a change of output. If it needs a rebuild, report a gap and give up after 3 s.
- *Unproven, before P6:* start the app under test so that macOS asks for Turnlilt, not for the terminal, and confirm that in the permission log. Never grant the terminal anything instead.

## Audio path limits

The audio callback, written in Rust, pushes each batch into a single-producer, single-consumer ring in `turnlilt-core`, which stays free of `unsafe`. The `unsafe` code that talks to macOS stays in the app.

A timed measurement needs a quiet Mac with no other Turnlilt command running: each round records system CPU use just before it starts and just after it ends, and a round started above 15% busy or disturbed by other load counts as not run, never as a pass or a rejection. Report the number of discarded rounds.

**Workload:** release build, three rounds, two sources at 48 kHz mono. Every sample carries its source and index.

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

**Decision.** Every row must pass before capture merges. If one fails, fix the path and run the whole workload again. Do not change a limit to fit a result. Record the result here.

**Result, 2026-12-26, three quiet rounds of commit `52042de`: failed.** The p99.9 of a push with 512 frames was 115, 107 and 107 µs against 50 µs. Every other row that a round measures passed, and the longest push took 132 µs. No round was discarded.

The push was slow, not the test. The ring was filled with zeros, and the optimized build turned that into memory whose pages macOS supplies at their first use. So during the first ten seconds of a recording the callback itself waited for each new page of 16 KB, once in eight batches. On a quiet Mac the slowest of these took about 100 µs, on a busy one much less, which hid the fault. In a diagnosis the slowest ones ran on processors 0 and 1. That these are the efficiency cores is an assumption. The ring is now filled with other values, and a test counts the page faults of the callback, which does not depend on the load. Only an optimized build can fail it, and among other tests it can pass by mistake, so the CI also runs it optimized and on its own. The test thread already had the scheduling of an audio thread, and a round now fails if macOS refuses it. A review could not repeat the 100 µs for one page in a fast loop, so three new quiet rounds on the finished S03 branch had to decide. They passed, as recorded below. S02 at commit `d219a5c` has the old ring and stays as it is, so this row counts as failed there. The fix is in commit `1e93391`.

**Result, 2026-12-26, three new quiet rounds of commit `a646d5e`: passed.** Every row that a round measures held in all three, and no round was discarded. The capture code, the audio code of the core and their packages are the same in `07dd972`.

| 512 frames | Round 1 | Round 2 | Round 3 | Limit |
| --- | --- | --- | --- | --- |
| Push, p99.9 | 7.3 µs | 7.0 µs | 12.7 µs | 50 µs |
| Push, longest | 10.4 µs | 7.8 µs | 18.3 µs | 1 ms |

The slowest Stop took 2.9 µs. Each sample is copied once into the ring and once out of it. The most frames read in one drain were 480,256: a full ring of 480,000, and a batch that arrived meanwhile. Address Sanitizer reported nothing in 69 tests of `07dd972`, teardown included. It leaves out the two tests that count heap calls and page faults, because it changes both.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Track alignment | ≤ 20 ms between matching marks, anywhere in 10 min, with source clocks 100 ppm apart | Too short to reorder turns. Counting frames without host time would be 60 ms off, so the test catches that. |
| Permission check | 120 s | A person must read a system prompt. After it the attempt ends as blocked. |
| Open deadline | 5 s per input | Allows a slow wireless device (*unproven*). |
| Close deadline | 2 s per input | Many times a normal buffer period. After it the user is told. |
| Drain deadline | 5 s after the cutoff | Only a stuck disk needs longer. S03 sets its own for ASR. |
| Ring size | 10 s per source at the device rate, allocated at open | Outlasts an ordinary disk stall. About 4 MB at 96 kHz. |
| Overflow | Drop the whole newest batch, count it and show a gap | Never block, never fill with silence. |
| Commit interval | 1 s | A crash loses at most about 2 s. |
| Microphone loss without a signal | No usable batch for 5 s after the start, then for 2 s between batches. A wireless microphone may start at once and deliver later, so the first wait equals the open deadline. | A quiet Mac may stop the callbacks of system audio. There, 2 s without one count only while another app plays: the device is rebuilt once and the input ends after 2 s more. P6 must confirm that a tap calls back while an app plays silence. |
| Return of a lost microphone | Only the device with the same UID, without a question to the user. While it is absent, it is looked for twice a second and nothing is opened. When it is there, at most 12 attempts, with pauses that double from 250 ms to 8 s. The count starts again after 60 s of sound. The input ends after 10 min away, when the attempts are used up or when the permission is withdrawn. The user is told once no sound has come for 1 s. A Stop before that stores no gap for this last second. | A Bluetooth headset can change its rate or leave when a call begins (*not observed here yet*), and a call taken on a phone lasts minutes. One end at the first signal would leave the user's side empty for the rest of the meeting. A longer wait would let a meeting with only a microphone seem to record for hours. |
| New rate of a returned microphone | The device keeps it. Its sound goes through a ring of its own and is converted every 20 ms to the rate at which the recording began, before the recording's ring. | Setting the rate back would disturb the call app. The file, the count of frames and the clock keep one rate, and the callback does not change. Stop loses at most the last 20 ms. |
| Stop to inputs closed | ≤ 500 ms in 19 of 20 runs, and never past 2 s without the warning | The system's microphone sign should go out while the user is still looking. |
| Stop to visible Saving | ≤ 100 ms, measured inside the app | Feels immediate. |
| Switch check | 2 s | Local checks only. |
| Microphone level | At most 15 updates a second, 4 with Reduce Motion | The second number is from the design. |

UI journeys do not check speed. Measure these in Rust tests and in one recorded signed run.

## Pull requests

| | Content | Files | Merges after |
| --- | --- | --- | --- |
| **P1** | These limits and decisions, and the late commit in the [session model](../../formal/SessionLifecycle.tla) | `docs/`, `plans/`, `formal/`, the model's skill, `check-formal.mjs` | S01 |
| **P2** | Coordinator, generated event orders, mutations | `turnlilt-core/src/session/`, `core/mutations/` and its script, `ci.yml` | P1 |
| **P3** | Store schema 3, backup, recovery, Keep Audio, expiry, media writer | `turnlilt-core/src/store.rs`, `store/`, `media.rs` | P1, P2 |
| **P4** | Ring and cutoff gate, the Rust callback, the [audio path limits](#audio-path-limits) | `turnlilt-core/src/audio/`, the Rune app's capture module | P1, P2 |
| **P5** | Start, Stop, indicator and panel on synthetic input. The sample's own Stop goes away. | `turnlilt-core/src/lib.rs`, `visibility.rs`, the Rune app, its journeys | P2, P3, P4, and the Rune app once it passes every S01 journey |
| **P6** | Real tap, probe, permissions and entitlement. The microphone code runs against the tap. | The Rune app's capture module, `Info.plist`, entitlements | P7 |
| **P7** | Switch, Keep Audio in Settings, all outcome messages | The Rune app's menu and Settings, its journeys | P5 |
| **P8** | Microphone evidence and fixes | As needed | P6, P7, a connected microphone |

- P2, P3 and P4 are written in parallel. Each adds a module line to `lib.rs` and codes to `error.rs`, so P2 merges first and the others rebase.
- P6 is the first build that can record. Until then Start Meeting appears in the sample launch only.
- After P3 reaches a real profile, an older app refuses the store. Going back needs the version 2 backup.

**Needs a microphone, unverified until P8:** its prompt and denial, UID pinning, unplugging during capture, losing both real inputs, a change of default input, real levels and their rest in silence, real close time and alignment of two devices. The owner accepted M1 on 2026-12-27 without them, so they stay unverified.
