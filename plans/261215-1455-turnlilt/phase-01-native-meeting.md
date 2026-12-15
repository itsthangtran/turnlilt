---
phase: 1
title: "Native meeting"
status: pending
priority: P2
effort: ""
dependencies: []
---

# M1: Native meeting

**Entry:** Design acceptance and explicit approval for S01 only. Follow the [sprint agreement](plan.md#sprint-working-agreement). Build the actual macOS app in an isolated profile. Use synthetic or consented inputs. No cloud, model comparison, summary or throwaway harness.

- [ ] **S01 · Keep the call focused.** Open the signed app and place one panel on a chosen display using [Luna's focus and display lessons](../../docs/references.md#luna-translator-one-panel-across-displays). Type in a fullscreen call while changing panel status, dragging, hiding and showing. Relaunch, unplug and reconnect while visible and hidden. Verify zero lost focus or keystrokes, one visible fallback when needed, restored preference and no surprise reveal. Record the tested build, toolchain and OS, not a support floor. Stop for review.
- [ ] **S02 · Record and stop a local meeting.** After S01 acceptance, connect explicit setup, a session ID, selected sources, retention and the menu-bar indicator and Stop. Use [Yogurt's track separation](../../docs/references.md#yogurt-capture-and-vocabulary) without automatic mic substitution. On Apple Silicon, compare labeled interleaved signals with saved tracks using a pre-agreed timing tolerance. Try denial, Stop during preparation, silence, unplugging one input, losing both and repeated Stop while hidden. Verify visible gaps, a final accepted frame per active source and no post-cutoff frames. With retention off, verify no media file is created even during capture.
- [ ] **S03 · Follow live speech locally.** After S02 acceptance, feed both sources to local ASR and inspect the evolving transcript in the main window, not the panel. Check revisions, out-of-order input and a last utterance across Stop. Require one final value per segment on the meeting clock. Set a drain deadline before the run; a slow engine must leave an explicit incomplete tail without keeping the mic open. Reopen the saved transcript with and without retained audio.

**S01–S03 checks:** Keep setup compact. In S01, test the reading layout with short and three-sentence sample text at the participant's normal display distance. This tests layout, not inference. In S02, show sources, retention and local processing before Start. Keep Stop outside the panel. In S03, compare Indian English, other English accents and EN/VI speech from consented speakers. Record recognition errors for names, numbers, negation and technical terms by sample. Separate ASR finalization time from later inference latency.

**Exit:** Demo one signed Start-to-review path with local transcript, accessible Stop and stable panel placement. Verify UX-02 and the capture portion of UX-08. Model quality and summary runtime are not entry conditions for M2.
