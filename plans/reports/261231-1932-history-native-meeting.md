# M1: Native meeting

**Record, not a current rule.** This is S00, S01 and the acceptance of M1. Much of it is about the Swift app, which is gone.

**Entry:** Sprint 0 and S01–S03 are approved as [one run](261231-1932-history-plan-and-log.md#approved-m1-run). S01, S02 and S03 run in parallel lanes. Each merges once it meets that section’s merge rule and an independent verifier passes it at the commit being merged. “After … is verified” below limits merging, not when code starts. Stop at the M1 exit for user acceptance. Build the actual macOS app in an isolated profile. Use synthetic or consented inputs. The verification app is maintained project tooling, not a throwaway harness. The only approved model comparison is local ASR in S03, with rejection criteria recorded here before the first run. No cloud, calendar dependency, live-suggestion model or summary.

- [x] **Sprint 0 · Let the agent prove its work.** Provide one command that starts the app in a temporary profile, drives its real menu, captures evidence and cleans up. Turn existing written rules into checks that run locally and in CI, and show each one failing. Bind the verifier's verdict to the commit and require it before merge. Model Start, Stop and Switch from the [session lifecycle](../../docs/architecture/session-lifecycle.md).

- [x] **S00 · Prove the shared core foundation.** Build only the [two Rust crates and native Mac app](../../docs/architecture/platform-boundary.md#monorepo-layout). Change Keep Suggestions Floating in the actual menu. Persist the explicit value in Rust, render the returned revision and restore it on relaunch. Do not maintain a second Swift preference. Show failure without a false checkmark. Evaluate UniFFI first against a thin C ABI for control messages. Use the [TablePro reference](../../docs/references.md#tablepro-shared-core-and-native-clients) to frame the comparison, not as Turnlilt evidence. Require [three-OS headless results and signed Mac integration](../../docs/verification.md#portable-core-and-native-evidence), safe cancellation and teardown, and reproducible build instructions. No panel, audio, inference, indexing, provider setup or other platform shells. Stop for review.
- [x] **S01 · Keep the call focused.** After the Sprint 0 gate, open the signed app and place one panel on a chosen display using [Luna's focus and display lessons](../../docs/references.md#luna-translator-one-panel-across-displays). Type in a fullscreen call while changing panel status, dragging, hiding and showing. Relaunch, unplug and reconnect while visible and hidden. Verify zero lost focus or keystrokes, one visible fallback when needed, restored preference and no surprise reveal. Record the tested build, toolchain and OS, not a support floor.
- [x] **S02 · Record and stop a local meeting.** Follow the [limits, choices and slices](261231-1932-history-recording.md). After S01 is verified, connect explicit Start, a session ID, selected sources, retention and the menu-bar indicator and Stop. Use [Yogurt's track separation](../../docs/references.md#yogurt-capture-and-vocabulary) without automatic mic substitution. On Apple Silicon, compare labeled interleaved signals with saved tracks using a pre-agreed timing tolerance. Try denial, Stop during preparation, silence, unplugging one input, losing both and repeated Stop while hidden. Verify visible gaps, a final accepted frame per active source and no post-cutoff frames. With retention off, verify no media file is created even during capture.
- [x] **S03 · Follow live speech locally.** After S02 is verified, feed both sources to local ASR and inspect the evolving transcript in the main window, not the panel. Check revisions, out-of-order input and a last utterance across Stop. Require one final value per segment on the meeting clock. Set a drain deadline before the run. A slow engine must leave an explicit incomplete tail without keeping the mic open. Reopen the saved transcript with and without retained audio.

**S00 integration:** Prove one root instance across observers and stable typed errors, including an unknown code. Enforce the GUI-free core dependency rule in CI. Evaluate a generated Swift package with a matching XCFramework. Demonstrate a clean, signed build without manual library copies and record the binding decision. Identify the separate audio experiment for S02 without implementing capture in S00.

**S01 cleanup:** S00 used Keep Suggestions Floating, which [v1.2](../../docs/design/README.md#v12-decisions) removed. In S01, replace that menu item with a real preference, such as the panel position, on the same Rust path. Update the [build guide](../../README.md) in the same change.

**S01:** Check first placement with and without an identifiable camera display. Drag overrides automatic placement. Show Hide and Stop on hover and keyboard focus without taking focus from the call, and reach both with VoiceOver. Test true Hide, global shortcut conflicts and manual recovery before sharing. Read short and three-sentence samples at normal distance. This checks layout, not inference.

**S02:** Exercise the [bounded audio path](../../docs/architecture/platform-boundary.md#audio-data-path) under consumer delay. Meet the [audio path limits](261231-1932-history-recording.md#audio-path-limits) and record the result against the [audio gate](../../docs/verification.md#portable-core-and-native-evidence). The Mac adapter closes inputs and Rust enforces per-source cutoffs. Use one-click menu Start without a setup window. Show the meeting name and Folder, one line when kept audio is on, and one blocking problem with its fix. Take retention from Settings only. Persist separate note and session IDs from the first capture. Test the [retention cases](../../docs/verification.md#meeting-journey-checks), real mic levels and status independent of the mark. Stop must work without a panel.

**S03:** Keep recognition local and deliver normalized revisions to Rust regardless of the engine. Verify Saving and Saved without opening a note or revealing a hidden panel. Compare Indian English, other English accents and EN/VI speech from consented speakers. Record recognition errors for names, numbers, negation and technical terms by sample. Separate ASR finalization time from later inference latency.

**Interaction boundaries:** In S01, use synthetic replies for UX-17 and UX-18. Verify manual Hide outranks a confirmed sharing exception and that the panel position persists. Check warning cancellation and a second share. Leave live inference to S07. In S02, use manual entry to exercise the [shared admission and switch rules](../../docs/architecture/session-lifecycle.md#switch-meeting) for UX-19 and UX-20. Repeated Start must not duplicate capture. A blocked destination leaves the current recording controllable. No calendar or Library UI is required here.

**Exit:** Demo one signed Start-to-review path with local transcript, accessible Stop and stable panel placement. Verify UX-02 and the capture portion of UX-08. Require one green run of both [hosted macOS jobs](../../docs/verification.md) on the final commit. Local results do not replace it. Model quality and summary runtime are not entry conditions for M2.

## S00 review

**2026-12-18: accepted.** The user tested the preference round trip, accepted S00 and authorized the merge to `main`. The [S00 checks](../../docs/verification.md#portable-core-and-native-evidence) used empty temporary profiles, synthetic failures and the approved local development identity. No capture, inference, migration, release or S01 work.

[CI run 50251750639](https://github.com/itsthangtran/turnlilt/actions/runs/50251750639) tested `35476405db` with Rust 1.100.1 and `cargo test --locked --no-fail-fast -p turnlilt-core`. All five jobs passed, including the standalone core builds, dependency checks, lint and ad hoc Mac build.

| Runner | Architecture | Passed | Failed | Skipped |
| --- | --- | ---: | ---: | ---: |
| macOS 15 | ARM64 | 10 | 0 | 0 |
| Ubuntu 24.04 | x64 | 10 | 0 | 0 |
| Windows Server 2025 | x64 | 10 | 0 | 0 |

The [core suite](../../core/crates/turnlilt-core/tests/preferences.rs) covers default, reopen, repeat, rollback, invalid requests, exclusive ownership, incompatible or unavailable stores, observer isolation, ordered drain and cancellation during delivery. The dependency gate also rejected the bindings graph. All three [Swift tests](https://github.com/itsthangtran/turnlilt/blob/c250db2/apps/macos/Tests/TurnliltTests/PreferencesMenuTests.swift) passed:

- `testTwoMenusAndDetachedObserver` checked that a click alone did not set the checkmark. Two menus observed one root. Closing the first left the second functional. Revision 1 could not overwrite revision 2.
- `testCloseWhilePendingInvalidatesQueuedCallback` closed the menu with a request pending and a callback queued. The task was cancelled, the weak target was released and the detached item stayed disabled and unchecked.
- `testWriteFailureAndUnknownCodeDoNotCheckItem` preserved the request ID and error code across a real failed write. A synthetic unknown code survived the generated buffer conversion and showed a generic failure. Neither error changed the checkmark or revision.

**Signed Mac demo.** macOS 27.2.1 ARM64, Xcode 27.3 (27C47), Swift 6.4.4. In a fresh clone with an empty Cargo output directory, the [documented build](../../README.md#build-the-menu-app) generated UniFFI Swift sources and a static XCFramework. SwiftPM linked the app. Apple Development signing and `codesign --verify --strict` passed locally. The actual menu started unchecked, checked after selection and stayed checked after quit and relaunch. A SQLite trigger aborted a later update. The menu showed “Couldn’t save this preference. Try again.” and stayed checked. The stored value remained on at revision 1. An unusable profile disabled the action.

**Pairing check.** In the disposable clone, add a UniFFI export and rebuild only the Rust library. Deliberately link the new archive with the previous Swift sources and sign the test bundle. This launch reported a mismatch, disabled the action and created no profile. Running the normal build script again regenerated the pair and restored the checked, enabled item without a manual copy.

**Control comparison.** Run `apps/macos/Comparison/run.sh 10000 1000 30` after the app build. Both candidates passed the same persistence and error checks. The table shows median nanoseconds per operation across five rounds on the eight-core Mac. Echo isolates record conversion, not the full call. These timings are not a service target.

| Boundary | Echo | Read | Committed write |
| --- | ---: | ---: | ---: |
| UniFFI 0.33.0 | 1079 | 1916 | 120772 |
| Thin C ABI | 2 | 1352 | 121422 |

[Decision](../../docs/architecture/platform-boundary.md#binding-decision-and-delivery): use UniFFI for control messages. Keep the audio decision separate for S02.

## M1 acceptance

**2026-12-27: accepted by the owner, without a trial on real devices.** He had no headset and chose to accept M1 and close it. The accepted app is the one of `7da9189`.

- **Shown:** a complete run in a macOS 27.3 guest passed all 32 journeys and caught all 88 planted faults on the same tree. The device checklist ran in guests on macOS 27.3 and, in a shorter form, 15.7.7. All of it used virtual audio and synthetic voices, and some parts ran on earlier builds. Both hosted macOS jobs were green.
- **Not shown:** a real microphone or headset, a real call, real displays, sleep, and real voices or accents. The [S01](#s01-review), [S02](261231-1932-history-recording.md) and [S03](261231-1932-history-speech-engine-comparison.md#unverified) device checks below stay unverified. Acceptance does not turn them into passes.
- **Main risk:** a synthetic Vietnamese voice reading English had more than 80% word errors. How well the owner's own speech is recognized is unknown.

## S01 review

**Status: accepted with [M1](#m1-acceptance) on 2026-12-27, device checks unverified.** The panel came with [#11](https://github.com/itsthangtran/turnlilt/pull/11), for the Swift app. [#21](https://github.com/itsthangtran/turnlilt/pull/21) replaced that app with the Rust app. Each passed its verdict before the merge, with the journeys on an unlocked screen: `394d393` (manifest `8654bd7621d367d1`) and `8552d68` (manifest `2096d2f51c6b82f5`). Still unverified: the device checks listed below. The records that follow name the commit they are about.

**2026-12-25: author's record, not accepted.** The unlocked journeys now pass, and a fullscreen test call kept the keyboard throughout. The letters in it were synthetic, and the call kept the menu bar visible, which is not the usual setup. With the bar hidden nothing is proven. S01 stays open until the device checks pass and an independent verifier confirms the commit. All replies, meetings and sharing signals were made up. Nothing was recorded or sent.

An independent review of `71d1632` failed the locked scope on two points: a display change after Quit had begun could bring the panel back, and `shortcut-change` would have failed on a correct app. Both are fixed, and so are its smaller findings, listed below. A second review, of `606c113`, found that closing Settings could bring the wrong app in front of the call when the user had switched apps meanwhile. That is fixed too. A third review, of `4ad2d81`, found the titles of Hide and Stop cut off, two manifest hashes swapped in this record, and the condition on the menu bar left out. All three are corrected.

Runs at the named commits, on macOS 27.3 (26C62), Xcode 27.3 (27C47), Swift 6.4.4, Rust 1.100.1, arm64, one external 1920 × 1080 display:

| Check | Outcome | Run and manifest SHA-256 (first 16) |
| --- | --- | --- |
| `verify.sh run` at `237551f` | Pass, 26 journeys with 328 checks | `20261225T033053Z-518b91`, `6dfbbc87c560f05f` |
| `verify.sh faults panel-controls focus focus-returns` at `237551f` | 7 of 7 planted faults caught, each at its named check | `20261225T033450Z-34b962`, `d1ed0cc16414aad3` |
| `verify.sh faults @unlocked` at `4ad2d81` | 18 of 18 caught, each at its named check | `20261225T024102Z-b79143`, `00d0c7c753f572ab` |
| `verify.sh faults @any-screen` at `4ad2d81` | 30 of 30 caught, each at its named check | `20261225T025444Z-b37ced`, `5814138d3dc5ff77` |
| Core and Swift tests | 55 and 27 passed | |

**Independent run of the faults.** The `@any-screen` run above was the author's. When PR #14 merged, 24 of its faults had not been seen caught by a separate session. On 2026-12-25 a separate session caught all 24 at `17be7a1`, each in its own run and at its named check. This closes the item:

| Fault | Failed check | Run and manifest SHA-256 (first 16) |
| --- | --- | --- |
| `left-out-of-shares` | `no-false-promise` | `20261225T081717Z-e638a6`, `cb1208494be2b81c` |
| `cut-off-reply` | `light-heights` | `20261225T082204Z-5e860b`, `e06eb66166bec0e6` |
| `grows-upward` | `light-corner-stays` | `20261225T085247Z-bceea7`, `6d7989a42ba10d0b` |
| `always-dark` | `light-background` | `20261225T085414Z-fdb526`, `3d712cd5a2f56dfe` |
| `ignored-hide` | `hidden` | `20261225T085623Z-cc0e14`, `637e62315e74393b` |
| `reply-reveals` | `stays-hidden` | `20261225T100408Z-2d872a`, `fcaf6b062d8b7946` |
| `brief-reveal` | `stays-hidden` | `20261225T111938Z-1fd41f`, `7275503a5099e619` |
| `unprotected-share` | `hidden-by-sharing` | `20261225T112052Z-c86bd5`, `554844c4988b0ecf` |
| `show-without-asking` | `show-asks` | `20261225T112605Z-558733`, `dd3b9af852b43990` |
| `stale-warning` | `stale-warning-closes` | `20261225T112915Z-1cde85`, `7c6d1f9a28924674` |
| `one-share-ends-all` | `one-share-left-hides` | `20261225T113043Z-2242a9`, `5c25854c5514f605` |
| `faded-share` | `hidden-at-once` | `20261225T113240Z-efd73a`, `a819689cce2bdc7f` |
| `saved-stand-in` | `choice-kept` | `20261225T113346Z-f67ac6`, `b111fbfe916652b3` |
| `ignored-saved-shortcut` | `saved-held` | `20261225T113756Z-371178`, `7ab2eda4d4ece178` |
| `silent-conflict` | `conflict-shown` | `20261225T115626Z-618843`, `07170ab9b2555270` |
| `conflict-never-retried` | `conflict-cleared` | `20261225T115948Z-00cd13`, `bf76def1d73fced4` |
| `no-backup` | `backup-kept` | `20261225T120329Z-5d40ce`, `711ab4bbb583a384` |
| `revision-starts-over` | `store-updated` | `20261225T123359Z-1bf1cc`, `5d30a692fbb37bba` |
| `ignored-backup-failure` | `error-shown` | `20261225T125515Z-ebac9f`, `e17e777f32e473a7` |
| `usable-after-failed-open` | `error-disables-action` | `20261225T131706Z-92898f`, `75d49618927893cf` |
| `dim-problem` | `error-readable` | `20261225T191509Z-8c7644`, `626879819a2468f5` |
| `damaged-store-replaced` | `error-shown` | `20261225T191706Z-201152`, `d6bc9084e1e93431` |
| `shared-profile` | `in-use-shown` | `20261225T192050Z-4fc089`, `71737ddbd291969a` |
| `ignored-quit` | `01-process-ended` | `20261225T192428Z-bd1341`, `321eae9748d30a82` |

These runs are about the Swift app and prove nothing about the Rust app. For that one, a separate session caught all 80 faults of the current harness, spread over the commits of [#22](https://github.com/itsthangtran/turnlilt/pull/22). The app code on `main` is the same as in the last of them, `9aa5e58`.

**Open question, does not block M1.** In run `20261225T101158Z-46d89a` of the unchanged Swift app at `17be7a1`, the journey `no-surprise-reveal` failed at `01-act-driven`, because the Turnlilt menu read as empty. This happened once and the cause is unknown. On the Rust app at `8552d68` the journey then passed 5 of 5 extra runs on an unlocked screen.

| Finding | Change | Fails without it |
| --- | --- | --- |
| Panel can return after Quit begins | The closed panel ignores every later report | `testNothingReturnsAfterClose` |
| A sample could reach the user's profile | Names are compared without case, then files by identity after creation, the store file included | `testLaunchOptions`, `testASampleNeverReachesTheUsersProfile` |
| An existing backup was replaced | It is kept, and the new one gets a number. A repeated identical backup is not copied again. | Three core tests, which also cover the version and integrity checks |
| The panel faded when sharing began | It leaves without animation | `testSharingHidesWithoutAFade`, fault `faded-share` |
| Problems in the menu were hard to read | Drawn as ordinary text with the warning icon. Contrast went from 2.7 to 12 in the picture of the menu. | Fault `dim-problem` |
| Cancel as the default was not checked | Escape did not cancel in the new test, and now does | `testReturnAndEscapeCancelTheWarning`, fault `show-is-default` |
| Drag, shortcut, Quit and close were not checked | Tests only | Rust tests in `apps/turnlilt/tests/panel.rs` and `apps/turnlilt/src/app_tests.rs`, seen to fail on planted changes |
| No fault for the waiting state on retry | Restored | Fault `retry-looks-idle` |
| Settings showed a new shortcut for a moment before it was saved, found by the first unlocked run | The controls show, and tell VoiceOver, only the saved value | `testSettingsShowOnlyTheCommittedShortcut`, fault `early-shortcut` |
| Settings pulled the user out of a fullscreen call when it was open in another Space, and closing it left the keyboard there | It comes to the Space the user is in | Fault `settings-stay-behind` |
| The titles of Hide and Stop were cut off | Their frames include the margin that AppKit keeps around a button | `testTitlesOfTheButtonsAreNotCut` |
| No check closed Settings while the panel was hidden | Tests only. The app was correct. | Fault `closing-reveals` |

Settings hides the app when it closes, so macOS gives the keyboard to the app that the user was in last. The panel and the sharing warning cannot be hidden this way, which `testClosingSettingsHidesTheAppButNeverThePanel` checks. `focus-returns` opens Settings from one app, moves to the call, returns and closes, and the call gets the keyboard. The journey activates Turnlilt itself, because macOS does not bring Settings to the front for an accessibility press. That a real click does so is a device check.

Behind the lock macOS shows the verification app the menu and the size of each window, but not what is in a window. That is why buttons in the panel, reading by VoiceOver, moves, answers to the warning and changes in Settings are in the unlocked group. The app's own tests cover the same code inside the app's process, which is weaker evidence.

**Device checks, not run:**

- Real typing in a fullscreen call while the panel changes, with real clicks and a mouse drag. The `focus` journey uses synthetic letters and accessibility actions.
- A fullscreen call with the menu bar hidden, which is the usual setup: the call keeps the keyboard while the panel changes and after Settings closes.
- Choosing Settings… with a real click during a fullscreen call: the window comes to the front in the same Space.
- Pressing the Hide shortcut in another app, and Return and Escape in the warning.
- Unplugging and reconnecting a second display while the panel is visible and hidden, and a Mac with a camera display. Display choice is tested with made-up display lists only.
- VoiceOver and Full Keyboard Access, and Increase Contrast, Reduce Motion and Reduce Transparency switched on in the system.
- What a participant sees in a real screen share. Turnlilt does not detect sharing yet.
- Reading the samples at normal distance.

**Limits found:**

- macOS reports a shortcut conflict only when both apps claim the shortcut exclusively. Turnlilt cannot see an app that does not, and takes the shortcut from it.
- An external camera cannot be matched to a display without opening the camera. Only a built-in display counts as a camera display.

**Settled readings:** Cancel in the sharing warning keeps an earlier manual Hide. A panel that only sharing had hidden returns when sharing ends, as the [contracts](../../docs/lld.md#persistence-and-placement) describe.

## Probe of the Rune panel and menu

Moved out of [ADR-012](../../docs/decisions/README.md#adr-012-replace-the-swift-interface-with-rune) on 2026-12-31.

**Panel.** The probe of a Rune panel failed in a [hosted run on macOS 15](https://github.com/itsthangtran/turnlilt/actions/runs/51756505691). It tried three variants:

| Variant | Passed | Failed |
| --- | --- | --- |
| Default, buttons fully transparent until hover | Window properties | Hide and Stop were missing from the accessibility tree, so no check that needs a button ran |
| `--faint`, buttons almost transparent | Buttons in the tree, press in 5.9 ms, hide, show and stop in at most 44.8 ms, idle CPU | Focus |
| `--faint --described`, also with a role description on every element | Buttons in the tree, press in 9.3 ms, hide, show and stop in at most 35.4 ms | Focus. Idle CPU was 1.03% while visible, against a limit of 1%. |

In the two faint variants the app stayed inactive without a key window. Two behaviors that S01 requires rule Rune out, because it cannot serve them in a window that is never key:

- It reports every element as not focused, so VoiceOver could not learn that Hide or Stop has focus. The source shows this, and focus failed in both variants that reached the check.
- It does not report a move made by assistive technology, so that position would not be saved. This comes from the source and was not measured.

The panel may move to Rune once the journeys that drive the app from outside show both behaviors.

**Menu.** At the pinned commit, Rune's tray cannot show a line that is readable and not an action. macOS dims a disabled line to a contrast of about 1.8:1 in Light and 2.2:1 in Dark, computed from the system colors and not measured. The line that explains a problem needs 7:1. An enabled line is readable, but Rune always gives it an action, so it closes the menu on a click and VoiceOver offers it as a choice. Placing our own view inside Rune's menu was rejected, because Rune may replace the item while the menu is open. The menu may move to Rune once its tray can show such a line.

**Global shortcut.** In the source of the pinned commit, Rune maps a letter to its position on a US keyboard, so on another layout the shortcut can sit on a different key than Settings shows. If macOS refuses an exclusive registration and lists the shortcut as switched off, Rune registers a shared one without telling the app, so another app can hold it too. Neither was tested in a run.

