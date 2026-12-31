# Decisions

One entry for each decision that still binds or that another one replaced. The newest, [ADR-014](#adr-014-three-equal-parts), says what the product is. ADR-006 to ADR-008 concern [deferred](../deferred.md) work. They bind when it returns.

## ADR-001: macOS native first

**Accepted. Swift and SwiftUI are superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** macOS first, the two-display call, checks in the signed app and the release order still hold.

Use Swift with SwiftUI for the main window and AppKit for the recommendation panel. Prioritize the two-display call experience over a cross-platform shell. Verify focus, fullscreen and device permissions in the signed app. Do not infer a supported OS floor from an upstream recorder.

ADR-010 assigns application logic to Rust. This decision still governs native UI and release order.

## ADR-002: Separate lifecycle ownership from model choice

**Accepted.** The session coordinator owns Stop, freshness, deduplication, data grants and card publication. A model may suggest what to do but cannot reveal its own permissions, publish a card directly, or start a new request after Stop. Keep a single-model baseline. Treat Clef as a classifier candidate and OMP as a research runtime candidate, not dependencies of the session core. The criteria are in the [draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-reply-evaluation.md).

## ADR-003: Local media and isolated storage

**Accepted.** Audio, ASR and persistent meeting storage remain on the machine. Remote inference is optional and text-only with explicit destination and context scope. Turnlilt gets its own app identity and data directory. No access to another app's data or migration without a separate decision.

## ADR-004: Try the bundled model first for the summary

**Accepted as the order of work on 2026-12-31. The trial is not approved, and no model is chosen.** Before, this decision left the local runtime open.

Try **Gemma 4 E4B** first. The app already ships it for the captions, so it needs no download and no second runtime. [Yogurt recommends the same file, but in a public test it found only 2 of 6 decisions](../references.md#summaries-with-evidence). If it fails, try **Qwen3.5 9B** once. A failed summary never harms the recording, the transcript or the captions.

**How it works in the trial.** The app numbers the sentences and gives them to the model in windows of about 3,500 tokens, whole segments with a small overlap. For each window the model lists decisions, actions and key points, each with 1 to 3 numbers and a short quote. Plain code checks the number, the quote (at least 70% of its words in the named sentences or next to them), and that names, numbers and dates occur there. The summary is written only from points that passed.

**The trial:** two hours at most, in a throwaway program. One made-up meeting is for tuning. The others are held back: two public AMI meetings, and three made-up ones (60 minutes in English, 30 minutes mixed, 10 minutes in which nothing is decided). The keys are written before the first run. Two judges score without knowing the variant. Compare naming the sentences while listing the points with asking for them in a second request.

| Held-back meetings | Pass |
| --- | --- |
| Invented decisions or actions | At most 1 in all, none in the meeting without decisions |
| Wrong number, date, “not” or owner in a decision or action | None |
| Missed decisions, made-up meetings | At most 20%, and at most a third in any third of a meeting |
| Missed actions, made-up meetings | At most 30% |
| Points that their sentences do not support | At most 5%, and no decision |
| Time for 60 minutes of talk | At most 5 minutes on an M2 with 16 GB. More than 8 fails, and the owner decides between. |
| Growth of the memory of the whole Mac | At most 4.5 GB |
| Vietnamese points with the right meaning | At least 90% |

Actions are part of the trial. Whether the note shows them is not decided. Report what is missed in the AMI meetings, but do not judge by it: their notes are incomplete. If there is no such M2, time and memory on it stay unverified.

**When it stops.** A variant that passes ends the trial. If both pass, take the one with fewer requests. If both fail, change the instructions once, with the tuning meeting only, and run again. If the content still fails, or more than half of the decisions of the tuning meeting are missed, run Qwen3.5 9B once. If that fails too, stop and ask the owner. Do not ship a text without evidence instead.

## ADR-005: Separate note identity from capture authority

**Accepted.** A MeetingNote groups ordered sessions within one Space. Stop remains terminal. Resume and a live Folder switch each create a session with fresh permissions. Reopening a session could revive stale requests. Creating a separate note for every interruption would fragment review. Grouping sessions instead requires session-relative playback, scoped summaries and [source checks](../architecture/disclosure.md#ask-and-note-review) on every read.

## ADR-006: Keep Ask separate from live assistance

**Accepted.** An explicit question can search authorized history within a selected scope. Proactive suggestions cannot. Reuse disclosure checks, never a live grant or working memory. This costs a separate consent step for remote Ask but prevents silent history searches. Calendar access remains optional and grants no disclosure rights. No Turnlilt account is required.

## ADR-007: Prepare selected sources locally

**Accepted.** A Folder can reference multiple local files, directories or checkouts. Choosing a source grants read access for [offline preparation](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md#add-source), not transmission. Avoid a mandatory account, external indexer, model download or setup wizard. Partial coverage must be visible. This trades automatic access to upstream changes for user control and leaves the original files untouched.

## ADR-008: Retrieve evidence by scope and revision

**Accepted.** Use a [local project map](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md#local-project-map) instead of passing a checkout to the model. Live gets a bounded lookup against pinned revisions. Explicit Ask can investigate further within its own scope. A missing revision costs an answer rather than silently substituting newer content. Evaluate more complex retrieval only against measured misses.

## ADR-009: Separate offline preparation from optional remote research

**Withdrawn on 2026-12-31 by [ADR-014](#adr-014-three-equal-parts).** It allowed a background job to research a project with a remote model. The text is in the [draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md#project-brief).

## ADR-010: Shared Rust core with native applications

**Accepted. The separate native interface is superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** The shared Rust core and its independence from any interface still hold. Since 2026-12-31 Windows no longer holds back a merge.

Implement the session coordinator and shared product logic once in Rust. Keep SwiftUI, AppKit and OS integrations in the macOS application. A Swift-only core would simplify the first build but make later clients duplicate or migrate recording and privacy rules. A shared UI would compromise the native experience in ADR-001.

[TablePro’s staged migration](../references.md#tablepro-shared-core-and-native-clients) illustrates the cost of replacing an existing client’s data ownership. Start with one application-owned Rust instance across views and keep its dependency graph free of native adapters. Rust clients can use the core directly.

The core is [tested without a Mac app](../verification.md#portable-core-and-native-evidence) too. Only macOS ships in the current plan. Core portability neither requires other app shells nor proves device support.

## ADR-011: Typed in-process native integration

**Accepted. The generated bindings and the audio transport comparison are superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** The in-process boundary, its typed messages, the bounded audio path and the ban on a local server still hold.

Use a [typed in-process boundary](../architecture/platform-boundary.md) for native commands, queries, events and platform effects. Keep raw audio on a bounded data path. Do not add a local HTTP server or daemon for app integration. An in-process fault can affect the whole app. Reconsider process isolation for a specific runtime only with evidence that it needs a separate failure boundary.

The [TablePro spike](../references.md#tablepro-shared-core-and-native-clients) motivates evaluating generated bindings for commands independently of a specialized C path for high-volume data. It does not prove audio safety. The choice must not move business rules into a bridge or export native framework types to the core.

## ADR-012: Replace the Swift interface with Rune

**Accepted by owner decision of 2026-12-25.** Write the Mac interface in Rust with [Rune](https://github.com/anomalyco/rune), a pre-release Rust interface framework. This supersedes the Swift and SwiftUI choice in ADR-001, the separate native interface in ADR-010, and the bindings and audio transport comparison in ADR-011.

The reasons are that agents can build and check the interface headlessly, that the product uses one language, that a path to Windows and Linux opens later, and the look. The costs are an API that can change without notice, custom-drawn controls that must earn accessibility and native behavior.

- Rune never enters `turnlilt-core`. The Rune app calls the core's public Rust API directly.
- Pin Rune to one commit with its network features off. Do not fork it.
- Where a window fails the focus, VoiceOver, menu bar or macOS 26 requirements, write that window with AppKit from Rust.
- Capture is written in Rust.
- There is no Windows or Linux app.

**The live panel and the menu bar item with its menu are AppKit written in Rust. The global shortcut is our own Carbon code, also in Rust.** Rune draws Settings, the sharing warning and the main window.

The reasons, from a [probe and the source of the pinned commit](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-native-meeting.md#probe-of-the-rune-panel-and-menu): in a window that is never key, Rune tells VoiceOver no focus and does not report a move by assistive technology. Its menu cannot show a readable line that is no action. Its shortcut can sit on another key than Settings shows. A part may move to Rune once Rune can do what it needs.

**Open.** Focus of controls in an ordinary Rune window is not measured yet. If VoiceOver cannot learn it there, reconsider this decision for Rune. Nothing beside a fullscreen call is proven yet either.

Known limits at the pinned commit:

- **Network framework.** Rune always links a monitor that reads whether a network exists, and has no feature to leave it out. The monitor opens no connection and starts only if the app asks for that status, which Turnlilt never does. `scripts/check-app-dependencies.mjs` allows only the 12 functions of this monitor and fails on any other network function, or if the app asks for the status.
- **macOS 26.** The minimum is 26.0 since the owner’s decision of 2026-12-28; before, it was 15.0. Nothing is kept for older systems. Hosted runs build and test on a later update of macOS 26, so 26.0 itself has static evidence only.
- **Accessibility.** Rune removes a control with an opacity of 0.01 or less from the accessibility tree. Never hide a control that VoiceOver must reach by making it transparent.
- **Size.** The program is many times larger than the Swift one.

## ADR-013: Translated captions instead of unrequested replies

**Accepted by owner decision of 2026-12-28.** The live panel shows [captions with a Vietnamese translation](../product-design.md#captions) and, on request, turns the participant's own short thought into an English sentence. Replies that nobody asked for are deferred.

The reasons are measured. On synthetic calls, the best on-device model wrote 3 of 14 replies that could be said as they were, and kept silent in 3 of 6 cases that needed it.

**Translator: Gemma 4 E4B through llama.cpp, on this Mac.** On 40 held-back lines it kept the meaning of 39, in 0.37 seconds at the median. The lines were made up and the judges were models. [Comparison and memory](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-captions.md#choice-and-memory-of-the-translator).

- **It takes 4.2 GB of the memory of the whole Mac in a meeting,** because the helper maps the model file instead of copying it. Never write into that file while a helper runs. A new file in its place is safe.
- The context is 8,192 tokens. With 4,096 the longest allowed request is refused.
- The model runs in a helper process of its own, `turnlilt-caption-engine`, for the same reasons as the [speech engine](../architecture/speech.md#where-it-runs): it may crash or hang without harm to the recording, opens no connection and writes no meeting text. Pipes only, no local server.
- The model is a build input pinned by revision and SHA-256. It makes the app about 5.7 GB. How to deliver it to other people is decided before a release.
- It loads when a meeting starts. Its memory is returned after Stop, once the sentences that still wait are translated, and at most 30 seconds later. The captions give it one finished sentence at a time.
- The unit is the sentence, not the segment of the speech engine. A segment ends at a finished sentence only if the engine gives usable word times, and otherwise at a pause or after 15 seconds. The note keeps segments.
- **The note stores the Vietnamese, only on this Mac.** Owner decision of 2026-12-31. Until then translations were only shown and were gone after Stop. The [store rules](../lld.md#keeping-the-vietnamese) keep a translation from standing under other words or holding up a save.
- [Luna Translator](../references.md#luna-translator-one-panel-across-displays) is the model for the caption behavior. It translates through a remote service, which Turnlilt does not do.

**Reconsider** if translated captions arrive later than 2 seconds after a sentence ends for more than 5% of sentences in a real call, or if the model and the speech engine do not fit beside the participant's other apps.

## ADR-014: Three equal parts

**Accepted by owner decision of 2026-12-31.** Turnlilt has three equal parts: understand the call, say what you mean, and keep hold of the meeting afterwards. Before, it was a prompter with a transcript at its side.

- **English first in the note, the quotes and the summary.** Vietnamese supports it there. The caption panel does not change: during a meeting Vietnamese stays the large line, with the English smaller below it.
- **After a meeting the summary comes first,** with the decisions. It is written on this Mac only.
- **Each point has evidence.** Pointing at it shows its sentences. A click opens the transcript at that line, marked.
- **No replay of sound for now.** Kept audio stays possible, without a player.
- **Two choices of language in Settings.** Meeting: Auto, English or Vietnamese. Summary: English by default, Vietnamese, or the same as the meeting.

The reasons: suggested replies failed their trial, captions work, and a summary that leads to the words is the owner’s first wish for the time after a call. Those words are already stored with stable places.

**It replaces**

- the product as a “meeting prompter”, in the README, the product document and the plan,
- the milestones M2 to M5 and their entry rules, among them that the summary waits for suggested replies. The [plan](../../plans/261215-1455-turnlilt/plan.md) now has one list of steps,
- the summary as one block of text with a revision of the transcript. The [contract](../lld.md#summary) now has points and evidence,
- the timestamp that starts the sound, and the player as part of the first release,
- ADR-009, together with the items K03 and K04.

It keeps ADR-003, and ADR-013 with its captions, its input for the user's own words and its stored Vietnamese.

**Reconsider** the order of the parts after the owner's first real calls, and the summary if no local model passes [its trial](#adr-004-try-the-bundled-model-first-for-the-summary).
