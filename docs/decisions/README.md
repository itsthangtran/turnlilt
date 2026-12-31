# Architecture decisions

## ADR-001: macOS native first

**Accepted. Swift and SwiftUI are superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** macOS first, the two-display call, checks in the signed app and the release order still hold.

Use Swift with SwiftUI for the main window and AppKit for the recommendation panel. Prioritize the two-display call experience over a cross-platform shell. Verify focus, fullscreen and device permissions in the signed app. Do not infer a supported OS floor from an upstream recorder.

ADR-010 assigns application logic to Rust. This decision still governs native UI and release order.

## ADR-002: Separate lifecycle ownership from model choice

**Accepted.** The session coordinator owns Stop, freshness, deduplication, data grants and card publication. A model may suggest what to do but cannot reveal its own permissions, publish a card directly, or start a new request after Stop. Keep a single-model baseline. Treat Clef as a classifier candidate and OMP as a research runtime candidate, not dependencies of the session core. Selection criteria are in [Agent evaluation](../agent-evaluation.md).

## ADR-003: Local media and isolated storage

**Accepted.** Audio, ASR and persistent meeting storage remain on the machine. Remote inference is optional and text-only with explicit destination and context scope. Turnlilt gets its own app identity and data directory. No access to another app's data or migration without a separate decision.

## ADR-005: Separate note identity from capture authority

**Accepted.** A MeetingNote groups ordered sessions within one Space. Stop remains terminal. Resume and a live Folder switch each create a session with fresh permissions. Reopening a session could revive stale requests. Creating a separate note for every interruption would fragment review. Grouping sessions instead requires session-relative playback, scoped summaries and [source checks](../architecture/disclosure.md#ask-and-note-review) on every read.

## ADR-006: Keep Ask separate from live assistance

**Accepted.** An explicit question can search authorized history within a selected scope. Proactive suggestions cannot. Reuse disclosure checks, never a live grant or working memory. This costs a separate consent step for remote Ask but prevents silent history searches. Calendar access remains optional and grants no disclosure rights. No Turnlilt account is required.

## ADR-004: Select local summary independently of live inference

**Proposed.** Choose a local runtime when building meeting review. Evaluate one viable path against requested language, factual accuracy, cancellation, memory and packaging on the target Mac. Compare another only if a requirement fails or a concrete trade-off remains. [Meetily's generation handling](../references.md#meetily-finalization-and-review) informs the job contract, not runtime selection. A failed summary must not invalidate capture, transcript or live help.

## ADR-007: Prepare selected sources locally

**Accepted.** A Folder can reference multiple local files, directories or checkouts. Choosing a source grants read access for [offline preparation](../architecture/project-sources.md#add-source), not transmission. Avoid a mandatory account, external indexer, model download or setup wizard. Partial coverage must be visible. This trades automatic access to upstream changes for user control and leaves the original files untouched.

## ADR-008: Retrieve evidence by scope and revision

**Accepted.** Use a [local project map](../architecture/project-sources.md#local-project-map) instead of passing a checkout to the model. Live gets a bounded lookup against pinned revisions. Explicit Ask can investigate further within its own scope. A missing revision costs an answer rather than silently substituting newer content. Evaluate more complex retrieval only against measured misses.

## ADR-009: Separate offline preparation from optional remote research

**Accepted.** Keep ADR-007 unchanged. A local map locates passages without a provider. An independently authorized [background job](../architecture/project-sources.md#project-brief) may use selected documentation and code excerpts to investigate relationships across files. Connecting a provider does not opt a project in. Use [direct synthesis](../architecture/project-sources.md#project-brief) first. Turnlilt selects the evidence, not an autonomous agent. Additional bounded reads are an evaluation candidate only if the direct path misses necessary evidence.

This adds cost controls, cancellation and [separate disclosure](../architecture/disclosure.md#project-research-grants). In exchange, the user can inspect and correct generated claims without changing the checkout or losing edits on refresh. Live and Ask retain independent permissions and can run without the Brief. Measure improvement over map-only retrieval before expanding research.

## ADR-010: Shared Rust core with native applications

**Accepted. The separate native interface is superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** The shared Rust core, its independence from any interface and the three-OS core matrix still hold.

Implement the session coordinator and shared product logic once in Rust. Keep SwiftUI, AppKit and OS integrations in the macOS application. A Swift-only core would simplify the first build but make later clients duplicate or migrate recording and privacy rules. A shared UI would compromise the native experience in ADR-001.

[TablePro’s staged migration](../references.md#tablepro-shared-core-and-native-clients) illustrates the cost of replacing an existing client’s data ownership. Start with one application-owned Rust instance across views and keep its dependency graph free of native adapters. Rust clients can use the core directly.

Accept the cost of two toolchains and a [three-OS core matrix](../verification.md#portable-core-and-native-evidence) from S00. Only macOS ships in the current plan. Core portability neither requires other app shells nor proves device support.

## ADR-011: Typed in-process native integration

**Accepted. The generated bindings and the audio transport comparison are superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** The in-process boundary, its typed messages, the bounded audio path and the ban on a local server still hold.

Use a [typed in-process boundary](../architecture/platform-boundary.md) for native commands, queries, events and platform effects. Keep raw audio on a bounded data path. Do not add a local HTTP server or daemon for app integration. An in-process fault can affect the whole app. Reconsider process isolation for a specific runtime only with evidence that it needs a separate failure boundary.

The [TablePro spike](../references.md#tablepro-shared-core-and-native-clients) motivates evaluating generated bindings for commands independently of a specialized C path for high-volume data. It does not prove audio safety. Choose control bindings only after the S00 lifecycle and packaging comparison. Evaluate audio transport separately in S02. The choice must not move business rules into a bridge or export native framework types to the core.

## ADR-012: Replace the Swift interface with Rune

**Accepted by owner decision of 2026-12-25.** Within M1, write the Mac interface in Rust with [Rune](https://github.com/anomalyco/rune), a pre-release Rust interface framework. This supersedes the Swift and SwiftUI choice in ADR-001, the separate native interface in ADR-010, and the bindings and audio transport comparison in ADR-011.

The reasons are that agents can build and check the interface headlessly, that the product uses one language, that a path to Windows and Linux opens later, and the look. The costs are an API that can change without notice, custom-drawn controls that must earn accessibility and native behavior, repeating S01, and a later M1.

- Rune never enters `turnlilt-core`. The Rune app calls the core's public Rust API directly.
- Pin Rune to one commit with its network features off. Do not fork it.
- Where a window fails the focus, VoiceOver, menu bar or macOS 26 requirements, write that window with AppKit from Rust.
- The Rune app replaces the Swift app and `turnlilt-bindings` in one change, which must pass every S01 journey.
- Capture is written in Rust. Keep a thin Swift layer only if Apple's speech engine wins the S03 comparison.
- M1 has no Windows or Linux app.

**The live panel and the menu bar item with its menu are AppKit written in Rust. The global shortcut is our own Carbon code, also in Rust.** Rune draws Settings, the sharing warning and the main window.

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

**Open.** Focus of controls in an ordinary Rune window is not measured yet. If VoiceOver cannot learn it there, reconsider this decision for Rune. Nothing beside a fullscreen call is proven yet either.

Known limits at the pinned commit:

- **Network framework.** Rune always links a monitor that reads whether a network exists, and has no feature to leave it out. The monitor opens no connection and starts only if the app asks for that status, which Turnlilt never does. `scripts/check-app-dependencies.mjs` allows only the 12 functions of this monitor and fails on any other network function, or if the app asks for the status.
- **macOS 26.** The minimum is 26.0 since the owner’s decision of 2026-12-28; before, it was 15.0. Nothing is kept for older systems. Hosted runs build and test on a later update of macOS 26, so 26.0 itself has static evidence only.
- **Accessibility.** Rune removes a control with an opacity of 0.01 or less from the accessibility tree. Never hide a control that VoiceOver must reach by making it transparent.
- **Size.** The program is many times larger than the Swift one.

## ADR-013: Translated captions instead of unrequested replies

**Accepted by owner decision of 2026-12-28.** The live panel shows [captions with a Vietnamese translation](../product-design.md#captions-and-your-own-words) and, on request, turns the participant's own short thought into an English sentence. Replies that nobody asked for are deferred.

The reasons are measured. On synthetic calls, the best on-device model wrote 3 of 14 replies that could be said as they were, and kept silent in 3 of 6 cases that needed it.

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
- The model runs in a helper process of its own, `turnlilt-caption-engine`, for the same reasons as the [speech engine](../../plans/261215-1455-turnlilt/phase-01-s03-transcript.md#where-it-runs): it may crash or hang without harm to the recording, opens no connection and writes no meeting text. Pipes only, no local server.
- The model is a build input pinned by revision and SHA-256. It makes the app about 5.7 GB. How to deliver it to other people is decided before a release.
- It loads when a meeting starts. Its memory is returned after Stop, once the sentences that still wait are translated, and at most 30 seconds later. The captions give it one finished sentence at a time.
- The unit is the sentence, not the segment of the speech engine. A segment ends at a finished sentence only if the engine gives usable word times, and otherwise at a pause or after 15 seconds. The note keeps segments.
- **The note stores the Vietnamese, only on this Mac.** Owner decision of 2026-12-31. Until then translations were only shown and were gone after Stop. The [store rules](../lld.md#keeping-the-vietnamese) keep a translation from standing under other words or holding up a save.
- [Luna Translator](../references.md#luna-translator-one-panel-across-displays) is the model for the caption behavior. It translates through a remote service, which Turnlilt does not do.

**Reconsider** if translated captions arrive later than 2 seconds after a sentence ends for more than 5% of sentences in a real call, or if the model and the speech engine do not fit beside the participant's other apps.
