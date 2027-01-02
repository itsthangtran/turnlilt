# Verification guide

## What a change needs

GitHub merges a pull request only when its hosted checks are green and it is up to date with `main`. A [review](#the-review) comes before every merge. The rest is judgment:

| Change | Before the merge |
| --- | --- |
| Any | The hosted checks and the review. For documents only, everything but the repository rules ends at once, and the app does not run. |
| What the user sees or does | Also the journeys that show it. If the user operates the app differently, send pictures to the owner and wait for his answer. |
| Recording, storing, deleting, permissions, or when the panel is visible | Also the 15 core journeys on the final commit. |
| The harness in `apps/macos/Verify`, a journey or a planted fault | Also `verify.sh self-test`, the journeys that changed, and the planted faults: all of them for the harness, its own for a journey. |
| A build for the owner | The 15 core journeys on the commit that is handed over, whatever changed. |

The third row is about what a change can break, not about folders. Examples are `apps/macos/capture`, the session, store and visibility code of the core, the speech worker, the entitlements, `platform/panel*`, and deleting in the Library. A change that weakens a check of one of these counts too. When unsure, it counts.

**The journeys:** `apps/macos/scripts/verify.sh run core-journeys`. They need an unlocked screen that nobody touches, on a Mac or in a macOS guest, with VoiceOver off: with it on, macOS brings Finder to the front when the call of `focus` goes fullscreen, before Turnlilt starts. They are `launch`, `quit`, `hide-and-show`, `shortcut-restored`, `no-surprise-reveal`, `focus`, `cut-off-meeting`, `transcript-kept`, `transcript-gap`, `read-the-note`, `library-delete`, `migration`, `migration-failure`, `profile-unreadable` and `profile-in-use`. A change of how a helper process starts or ends also needs `quit-during-load`. The other journeys are for work on the interface: run those that show what you changed. For a quick look while you work, `verify.sh try hide-and-show` builds only what changed, and it is never a proof. The [skill](../.claude/skills/verify-turnlilt/SKILL.md) explains the harness.

Never weaken a check or repeat a failed run to get a pass.

**On `main`** a push runs only the repository rules: the branch was up to date, so the pull request already checked the same files. A push that changes `Cargo.lock`, `rust-toolchain.toml` or `apps/turnlilt/scripts/build.sh` also builds and tests, to fill the cache for later pull requests.

**At night**, and at the start of each month, `main` runs everything: the lints, the core also on Windows, the Mac app, and the session model with its planted faults. A pull request runs the model check only when it changes `formal/` or its script, and the planted faults only when it changes the coordinator, the model, the faults or their script. A red night holds back no merge. Fix it, or open an issue. To run it by hand: `gh workflow run ci.yml`.

**No Mac at GitHub:** after about 15 minutes GitHub cancels a Mac job that got no runner. Start it again with `gh run rerun <run> --failed`. The merge waits: no local run replaces it.

## The review

The author never does it. The reviewer is a separate session, on another model of the same provider if there is one, so that the text goes nowhere new. It gets the issue and the change, not the author's reasoning.

1. Compare the change with "Done when" in the issue.
2. Name what could go wrong and try it, usually with a small test aimed at that risk.
3. **Block only on a fault that was reproduced**, or on an item of "Done when" that is not met. For a document, that is a wrong statement, a lost rule or a contradiction, shown with its source. Everything else is a remark, and the author decides.

There are two rounds at most. The second one reads only the fix. If a real fault or an unmet result is still there after it, the pull request waits for the owner and other work goes on.

The result is a comment in the pull request:

> Commit `<sha>`. Risks tried: … Blocking: none (or what, and how to reproduce it). Remarks: … Journeys: … on a Mac (or in a guest). Not run: …

After a later commit, someone other than its author reads the difference, and the journeys of its row run again. All sessions use one GitHub account, so GitHub cannot show who reviewed. The comment must be true.

## What a run does not prove

Journeys use made-up sound. A guest has no Apple signature, and System Integrity Protection is off there. Neither proves anything about:

- a real microphone, a headset or the capture of system audio
- permissions under the Apple signature
- real displays, a built-in camera or a real keyboard
- the speed of speech recognition and translation
- sleep and wake, or a real call

Report each as **not run** until someone checks it on a real Mac. A missing device, permission or provider is never a pass.

## Portable core and native evidence

The core has no code for one system: its tests and its dependency gate run on Linux and macOS for every change, and on Windows at night. A skipped or missing test fails the job. Building for another system is not a test run, and a green Mac app does not replace the core alone. The [platform contract](architecture/platform-boundary.md) has the boundary.

## Meeting journey checks

The [acceptance scenarios](product-design.md#acceptance-scenarios) say what a meeting must do. Check each one with the item that builds it, on a signed build. For sending, check that nothing goes while answers are off in Settings, or without a click, and that nothing but [answers from a project](architecture/disclosure.md#answers-from-a-project) goes at all. The journeys use made-up answers and send nothing.

## Evidence

Record the item, commit, machine, fixture, expected and observed result. Give measurements with units and the limit that was set before. Keep replay, hardware and provider runs apart: a passing replay does not show that a window keeps the focus.

Use synthetic inputs or explicit consent. Raw recordings, transcripts, repository excerpts, secrets and identifying screenshots stay out of reports. A failed privacy or integrity check blocks acceptance: disable the path, keep the data that can be recovered, and repeat the failed case before review.
