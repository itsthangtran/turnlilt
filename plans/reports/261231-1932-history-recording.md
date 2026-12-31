# S02: Record and stop a local meeting

**Record, not a current rule.** This is how recording was built and measured. The current rules are in [recording](../../docs/architecture/recording.md).

Limits and choices for the S02 item in [M1](261231-1932-history-native-meeting.md), recorded 2026-12-25 before any measurement. After the first measurement, a limit changes only with a dated note that gives the reason. Statements marked *unproven* need the named check.

**2026-12-25, after [ADR-012](../../docs/decisions/README.md#adr-012-replace-the-swift-interface-with-rune):** capture is written in Rust and lives in the Rune app, never in `turnlilt-core`. No audio crosses between Swift and Rust, so the comparison of UniFFI with a C ABI is cancelled. Its limits stay, with the same values, as [acceptance limits](#audio-path-limits).

**Done means:** in the signed app, one click on Start Meeting creates a note and a session and records the selected inputs. Stop works from the menu and the panel. Every active source has a final accepted frame, nothing after it is kept, and gaps are visible. With Keep Audio off, no media file ever exists.

**Status: accepted with [M1](261231-1932-history-native-meeting.md#m1-acceptance) on 2026-12-27, device checks unverified.** The recording runtime came with [#19](https://github.com/itsthangtran/turnlilt/pull/19), and the app records since [#22](https://github.com/itsthangtran/turnlilt/pull/22). The audio path [passed its limits](#audio-path-limits). Still unverified: the checks on real devices, which are permission prompts, system audio on a real output, sleep, and everything that needs a microphone.

## Owner decisions

Accepted 2026-12-25.

| | Decision |
| --- | --- |
| Q1 | The minimum is macOS 26.0 (owner decision, 2026-12-28). It was 15.0 from 2026-12-27 and 14.0 before. |
| Q2 | With Keep Audio off, Saved covers times and gaps only until S03 adds the transcript. The README will say so. |
| Q3 | No Open Note or Recover Note until S03 has a window for them. |
| Q4 | Start is blocked while a selected input is missing. This Mac has no microphone, so tests use synthetic input. |
| Q5 | Sleep ends the recording and shows “Stopped at …”. It also cancels a preparation or pending switch. Waking never starts a recording. |
| Q6 | Quit while recording does not ask. It stops, saves and quits. |
| Q7 | Kept audio is uncompressed in M1, about 690 MB per hour for both tracks. It is off by default. |

## Audio path limits

The limits are in [recording](../../docs/architecture/recording.md#audio-path-limits).

**Result, 2026-12-26, three quiet rounds of commit `52042de`: failed.** The p99.9 of a push with 512 frames was 115, 107 and 107 µs against 50 µs. Every other row that a round measures passed, and the longest push took 132 µs. No round was discarded.

The push was slow, not the test. The ring was filled with zeros, and the optimized build turned that into memory whose pages macOS supplies at their first use. So during the first ten seconds of a recording the callback itself waited for each new page of 16 KB, once in eight batches. On a quiet Mac the slowest of these took about 100 µs, on a busy one much less, which hid the fault. In a diagnosis the slowest ones ran on processors 0 and 1. That these are the efficiency cores is an assumption. The ring is now filled with other values, and a test counts the page faults of the callback, which does not depend on the load. Only an optimized build can fail it, and among other tests it can pass by mistake, so the CI also runs it optimized and on its own. The test thread already had the scheduling of an audio thread, and a round now fails if macOS refuses it. A review could not repeat the 100 µs for one page in a fast loop, so three new quiet rounds on the finished S03 branch had to decide. They passed, as recorded below. S02 at commit `d219a5c` has the old ring and stays as it is, so this row counts as failed there. The fix is in commit `1e93391`.

**Result, 2026-12-26, three new quiet rounds of commit `a646d5e`: passed.** Every row that a round measures held in all three, and no round was discarded. The capture code, the audio code of the core and their packages are the same in `07dd972`.

| 512 frames | Round 1 | Round 2 | Round 3 | Limit |
| --- | --- | --- | --- | --- |
| Push, p99.9 | 7.3 µs | 7.0 µs | 12.7 µs | 50 µs |
| Push, longest | 10.4 µs | 7.8 µs | 18.3 µs | 1 ms |

The slowest Stop took 2.9 µs. Each sample is copied once into the ring and once out of it. The most frames read in one drain were 480,256: a full ring of 480,000, and a batch that arrived meanwhile. Address Sanitizer reported nothing in 69 tests of `07dd972`, teardown included. It leaves out the two tests that count heap calls and page faults, because it changes both.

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
