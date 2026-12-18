---
phase: 1
title: "Native meeting"
status: pending
priority: P2
effort: ""
dependencies: []
---

# M1: Native meeting

**Entry:** Explicit approval for S00 only. Each later sprint requires separate approval after review. Follow the [sprint agreement](plan.md#sprint-working-agreement). Build the actual macOS app in an isolated profile. Use synthetic or consented inputs. No cloud, calendar dependency, model comparison, summary or throwaway harness.

- [ ] **S00 · Prove the shared core foundation.** Build only the [two Rust crates and native Mac app](../../docs/architecture/platform-boundary.md#monorepo-layout). Change Keep Suggestions Floating in the actual menu. Persist the explicit value in Rust, render the returned revision and restore it on relaunch. Do not maintain a second Swift preference. Show failure without a false checkmark. Evaluate UniFFI first against a thin C ABI for control messages. Use the [TablePro reference](../../docs/references.md#tablepro-shared-core-and-native-clients) to frame the comparison, not as Turnlilt evidence. Require [three-OS headless results and signed Mac integration](../../docs/verification.md#portable-core-and-native-evidence), safe cancellation and teardown, and reproducible build instructions. No panel, audio, inference, indexing, provider setup or other platform shells. Stop for review.
- [ ] **S01 · Keep the call focused.** After S00 acceptance and explicit S01 approval, open the signed app and place one panel on a chosen display using [Luna's focus and display lessons](../../docs/references.md#luna-translator-one-panel-across-displays). Type in a fullscreen call while changing panel status, dragging, hiding and showing. Relaunch, unplug and reconnect while visible and hidden. Verify zero lost focus or keystrokes, one visible fallback when needed, restored preference and no surprise reveal. Record the tested build, toolchain and OS, not a support floor. Stop for review.
- [ ] **S02 · Record and stop a local meeting.** After S01 acceptance, connect explicit setup, a session ID, selected sources, retention and the menu-bar indicator and Stop. Use [Yogurt's track separation](../../docs/references.md#yogurt-capture-and-vocabulary) without automatic mic substitution. On Apple Silicon, compare labeled interleaved signals with saved tracks using a pre-agreed timing tolerance. Try denial, Stop during preparation, silence, unplugging one input, losing both and repeated Stop while hidden. Verify visible gaps, a final accepted frame per active source and no post-cutoff frames. With retention off, verify no media file is created even during capture.
- [ ] **S03 · Follow live speech locally.** After S02 acceptance, feed both sources to local ASR and inspect the evolving transcript in the main window, not the panel. Check revisions, out-of-order input and a last utterance across Stop. Require one final value per segment on the meeting clock. Set a drain deadline before the run. A slow engine must leave an explicit incomplete tail without keeping the mic open. Reopen the saved transcript with and without retained audio.

**S00 integration:** Prove one root instance across observers and stable typed errors, including an unknown code. Enforce the GUI-free core dependency rule in CI. Evaluate a generated Swift package with a matching XCFramework. Demonstrate a clean, signed build without manual library copies and record the binding decision. Identify the separate audio experiment for S02 without implementing capture in S00.

**S01:** Check first placement with and without an identifiable camera display. Drag overrides automatic placement. Test true Hide, global shortcut conflicts and manual recovery before sharing. Read short and three-sentence samples at normal distance. This checks layout, not inference.

**S02:** Exercise the [bounded audio path](../../docs/architecture/platform-boundary.md#audio-data-path) under consumer delay. Measure a dedicated C ABI candidate separately from the S00 control bridge. Record the transport choice against the [audio gate](../../docs/verification.md#portable-core-and-native-evidence). The Mac adapter closes inputs and Rust enforces per-source cutoffs. Use one-click menu Start without a setup window. Show scope, sources, retention and local processing before activation. Persist separate note and session IDs from the first capture. Test the [retention cases](../../docs/verification.md#meeting-journey-checks), real mic levels and status independent of the mark. Stop must work without a panel.

**S03:** Keep recognition local and deliver normalized revisions to Rust regardless of the engine. Verify Saving and Saved without opening a note or revealing a hidden panel. Compare Indian English, other English accents and EN/VI speech from consented speakers. Record recognition errors for names, numbers, negation and technical terms by sample. Separate ASR finalization time from later inference latency.

**Interaction boundaries:** In S01, use synthetic replies for UX-17 and UX-18. Verify manual Hide outranks Show Anyway and the persistent floating preference. Check warning cancellation and a second share. Leave live inference to S07. In S02, use manual entry to exercise the [shared admission and switch rules](../../docs/architecture/session-lifecycle.md#switch-meeting) for UX-19 and UX-20. Repeated Start must not duplicate capture. A blocked destination leaves the current recording controllable. No calendar or Library UI is required here.

**Exit:** Demo one signed Start-to-review path with local transcript, accessible Stop and stable panel placement. Verify UX-02 and the capture portion of UX-08. Model quality and summary runtime are not entry conditions for M2.
