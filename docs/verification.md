# Verification guide

## What a change needs

GitHub merges a pull request only when its hosted checks are green and it is up to date with `main`. The rest is judgment:

| Change | Before the merge |
| --- | --- |
| Any | The hosted checks. For documents only, everything but the repository rules ends at once. |
| Recording, storing, deleting, permissions, or when the panel is visible | Also a review by a separate session and the 14 core journeys, both on the final commit. |
| The harness in `apps/macos/Verify`, a journey or a planted fault | Also `verify.sh self-test`, the journeys that changed, and the planted faults: all of them for the harness, its own for a journey. |
| A build for the owner | The 14 core journeys on the commit that is handed over, whatever changed. |

The second row is about what a change can break, not about folders. Examples are `apps/macos/capture`, the session, store and visibility code of the core, the speech worker, the entitlements, `platform/panel*`, and deleting in the Library. A change that weakens a check of one of these counts too. When unsure, it counts.

**The journeys:** `apps/macos/scripts/verify.sh run core-journeys`. They need an unlocked screen that nobody touches, on a Mac or in a macOS guest. They are `launch`, `quit`, `hide-and-show`, `no-surprise-reveal`, `focus`, `cut-off-meeting`, `transcript-kept`, `transcript-gap`, `read-the-note`, `library-delete`, `migration`, `migration-failure`, `profile-unreadable` and `profile-in-use`. The other journeys are for work on the interface: run those that show what you changed. The [skill](../.claude/skills/verify-turnlilt/SKILL.md) explains the harness.

**The review:** the author never does it. The reviewer reads the change, names what could go wrong and tries it, usually with a small test aimed at that risk. The result is a comment in the pull request:

> Commit `<sha>`. Core journeys: 14 of 14 passed on a Mac (or in a guest). Risks tried: … Not run: …

After a later commit, the reviewer reads the difference and the journeys run again. Never weaken a check or repeat a failed run to get a pass.

**At night** `main` also runs the core on Windows and the session model with its planted faults. A pull request runs the session model only when it changes the coordinator, the model or those faults. A red night holds back no merge. Fix it, or open an issue. To run it by hand: `gh workflow run ci.yml`.

**No Mac at GitHub:** after about 15 minutes GitHub cancels a Mac job that got no runner. Start it again with `gh run rerun <run> --failed`. The merge waits: no local run replaces it.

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

The [acceptance scenarios](product-design.md#acceptance-scenarios) say what a meeting must do. Check each one with the item that builds it, on a signed build. Until text can leave the Mac, one check replaces those about sending: nothing leaves the Mac.

<a id="interaction-checks"></a><a id="sources-and-disclosure"></a><a id="retrieval-candidate-checks"></a><a id="project-brief-checks"></a><a id="hosted-macos-jobs"></a>

## Evidence

Record the item, commit, machine, fixture, expected and observed result. Give measurements with units and the limit that was set before. Keep replay, hardware and provider runs apart: a passing replay does not show that a window keeps the focus.

Use synthetic inputs or explicit consent. Raw recordings, transcripts, repository excerpts, secrets and identifying screenshots stay out of reports. A failed privacy or integrity check blocks acceptance: disable the path, keep the data that can be recovered, and repeat the failed case before review.
