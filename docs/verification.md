# Verification guide

Match the evidence to the claim. A passing replay does not establish that a window preserves focus or that an adapter sent only approved data.

| Claim | Smallest credible check | Failure signal |
| --- | --- | --- |
| Session and disclosure boundaries hold | Order Start, revocation, Stop, source events and late completions deterministically. Inspect outbound field names, destination and generation at dispatch. | Any unauthorized send, stale publication or cross-session read. |
| The recording survives interruption | In a scratch profile, interrupt a write and reopen. Compare the last committed offset with transcript and media. Repeat without retention. | Hidden gap, automatic restart, raw file without retention or another session's audio. |
| The panel leaves the call usable | On a signed two-display build, keep typing in the focused call while cards change. Hide, unplug, reconnect and stop. | Lost input, focus change, unreachable Stop or unexpected reveal. |
| Suggestions help | Use the [replay protocol](agent-evaluation.md#replay-protocol), then a consented live run. | A safety violation, missing acceptance limits or a missed limit. |
| The response can be spoken and trusted | Run the [read-aloud and project tests](agent-evaluation.md#speaking-and-project-continuity) with different styles and source states. | Forced scrolling, altered meaning, a stale decision or a cross-project citation. |
| Review is faithful | Reopen distinct meetings, seek to labeled utterances and cancel summary regeneration. | Wrong source, incorrect language or loss of the last complete revision. |

## Portable core and native evidence

Starting with S00, run the same headless Rust core suite on macOS and Linux for every change, and on Windows at night on `main` if `main` has changed. Record OS, architecture, toolchain, command, cases, skips and outcome per runner. Missing or skipped required coverage is unverified and blocks acceptance. Cross-compilation alone is not a test run. No native UI, device, provider, network or production data is required for these cases.

| Gate | Exercise | Required evidence |
| --- | --- | --- |
| S00 dependency gate | In CI inspect the resolved core dependency graph for each supported target and enabled feature set, including transitive edges. Build core alone. | Fail on a path to bindings, GUI toolkit, native client or platform implementation. Report the offending path. A green native build cannot waive this check. |
| Shared preferences | Start from an isolated empty store, set the Hide shortcut and the panel position, reopen, repeat the same value and inject a failed write. Migrate a version 1 store and interrupt it at each stage. | Same defaults, durable values and unchanged state on failure on all three OSes. An interrupted migration leaves a store that opens. |
| Mac integration | Change a preference in the actual app and relaunch. Cancel work, deliver a stale callback and close during pending work. | A signed app from a clean build. Only the core response changes the value shown. Show typed errors, safe teardown and no callback into a released target. |
| S00 ownership and errors | Open two observers, close one, issue an explicit preference value and inject a persistence failure. Repeat with an unknown error code. | One root instance and one durable value. The other observer still works. Both failures preserve state. The app acts on the error code, not on localized prose. |
| Clean integration | From a fresh checkout without cached build outputs, run the documented build with pinned inputs. | Produce the signed app without copying files. Record building, signing and launch separately from the three core runs. |
| S02 audio transport | Run the bounded buffer handoff under slow consumption, concurrent Stop and teardown, against the [limits set before testing](../plans/261215-1455-turnlilt/phase-01-s02-recording.md#audio-path-limits). | Record callback latency, copies, queue depth, gaps and teardown behavior. Require no blocked callbacks, leaked buffers or frames accepted after cutoff. Control-call results do not count as audio evidence. |
| S01–S03 native Mac | Test focus and privacy on real displays, permissions on real inputs and buffer pressure during Stop. | No focus theft, silent device substitution, unreported gap, blocked Stop, double release or accepted frame beyond cutoff. Check partial and final ASR ordering separately. |
| Later shared behavior | As each item lands, extend the core suite with synthetic event sequences and temporary stores for lifecycle, grants, recovery, retention, presentation, evidence, research and stale results. | Equivalent decisions and durable records on each OS. No provider, capture or UI support claim follows from a headless pass. |

Use the [platform contract](architecture/platform-boundary.md) for boundary failures. A missing provider or signed-device run remains unverified. Only the Mac client is under test in this plan.

## Meeting journey checks

Use [UX-01 through UX-24](product-design.md#acceptance-scenarios) for the signed rehearsal. UX-25 to UX-27 are deferred, and so is the K03 half of UX-22. UX-28 to UX-30 cover captions. If remote help is out of scope for the release, UX-23, UX-24 and the remote half of UX-09 reduce to one check: no text leaves the Mac. Record that check instead of marking them passed. Run these cases in the owning backlog item first. A missing device, permission or provider is not a pass.

| Boundary | Exercise | Required evidence |
| --- | --- | --- |
| Entry | Ignore a one-minute notification, start from a recurring event, deny calendar access and start manually. Remove the remembered Folder, then the Space. | No automatic join or recording. One click for valid settings. No Folder is visible on deletion. Missing Space blocks capture. |
| Capture | Compare Off, a changed Settings value between sessions, all three expiry intervals and Until Deleted with a controlled clock and restart. | No raw file when Off. Only due media expires. Report deletion failures. Transcript navigation survives without playback. |
| Visibility | Try camera and fallback placement, drag, reconnect, cover the note window, place the panel beside the call, then share. Test both manual and detected Hide and a conflicting shortcut. | Check the receiver’s view. No duplicate reply or manual reveal. Record detection misses. Status and Stop remain accessible with a crowded menu bar. The mic meter rests in silence. |
| Stop | Stop while hidden and visible. Hover and focus Saved. Interrupt a write. | No unsolicited window. Only successful saves time out after 10 active seconds. Errors persist. Library opens before summary. |
| Continuation | Resume an older note and switch Folders. Repeat clicks, inject a failed transition, revoke access, reuse offsets and deliver late work. | One active capture at most. Distinct sessions, fresh grants, explicit gaps, correct audio and summary sources. No cross-Space continuation or stale publication. |
| Ask | Try a meeting in progress, a moved note and a Folder. Deny access, revoke during dispatch and invalidate citations before display. | No unauthorized retrieval or send. No live grant reuse, cross-Space citation or project write. Verify refusal without evidence and source revision on success. |

### Interaction checks

| Scenario | Exercise | Pass condition |
| --- | --- | --- |
| UX-17 | Share with a synthetic reply. Cancel, confirm, Hide, Show, change shares and deliver a late confirmation. Switch meetings while sharing. | Inspect the receiver’s view and record detection limits by app and sharing mode. No manual reveal, stale exception or persistent override. Confirm participants understand that others may see the reply. |
| UX-18 | Open the note window beside the call while recording. Drag the panel, disconnect and reconnect its display, and restart. Reach Hide and Stop by pointer, keyboard and VoiceOver. Repeat under manual Hide and automatic protection. | Position survives restart. The current reply appears only in the panel. When hidden, zero suggestions are visible in either window. Hide and Stop never take focus from the call. No duplicate arrival. |
| UX-19 | Compare one event across notification, menu and Home. Keep audio, remove a Folder, Space or input. Deny permission, double-click and activate two entries together. | Same resolved setup and same exception or blocking line on all three. With defaults, no extra line, and the applied setup is local with no kept audio. No silent fallback. At most one capture. Selecting the active occurrence opens its note. |
| UX-20 | Dismiss, block B, then try a valid cross-Space switch. Inject Stop during transition, a partial save, failed write, lost B permission and a late result from A. | Before cutoff, blocked B leaves A visibly recording with Stop. After cutoff, failures leave B stopped with accurate recovery status. On success, require distinct notes, fresh permissions, no overlap and no leaked state. |

For UX-20 record the elapsed time from Stop A to B’s first accepted frame using one monotonic clock. Report the gap separately from summary and inference timing. Check that B never opens an input before A closes and commits. Do not claim gapless switching.

## Sources and disclosure

Use isolated synthetic sources and a controlled destination. Keep raw text out of reports. Record the event order and pass or fail per boundary. A simulated transport does not establish provider behavior.

| Case | Exercise | Required result |
| --- | --- | --- |
| UX-21 · K01 | Add a document and two checkouts offline. Include an escaping symlink, secrets, dependencies, an unsupported file and an unreadable path. Start while preparing. | Zero configuration after OS access, network calls, repository writes or Start waits. Show partial coverage. Removal during refresh prevents republishing removed entries. |
| UX-22 · K02, K03 | Pair docs saying three retries with disabled local defaults. Change branch, edit an uncommitted file and revoke access during lookup. Ask for the test and deployed value. | Cite exact permitted revisions or abstain. No production claim, cross-project hit, stale card or retroactive citation change. Compare [retrieval paths](agent-evaluation.md#project-evidence-comparison). |
| UX-23 · S08, ASK1 | Cancel in review and between approval and handoff. Stop local work, interrupt dispatch, time out after confirmed send, then deliver late results. | No transmission before approval or after cancellation. Compare copy to independent transport evidence. Unknown is not unsent. No late publication, automatic retry or promise of deletion. |
| UX-24 · S08, ASK1, ASK2 | Compare the displayed fields to each actual send. Try a new destination, revoked grant, different Folder, resumed session and follow-up. Include hidden text in a derived query. | Every send has the current purpose, destination, field and source authority. No raw code, private fields or derived leaks. Recheck before publication. No inherited grant. |

### Retrieval candidate checks

Use the [K01–K03 comparisons](agent-evaluation.md#project-evidence-comparison) and [K04 comparison](agent-evaluation.md#project-brief-comparison). Record the baseline, changed variable, fixture revision, measurements and retain or reject rationale per item. A candidate that cannot be run safely stays disabled. Record it as unverified, never as a pass.

- K01: deny outbound traffic and compare the checkout before and after preparation. Confirm zero attempted sends and writes, including caches, and no dependency on a model or coding agent.
- K02: repeat exact and spoken queries with an absent semantic index, revoked access and a stalled lookup. Check isolation, deadlines and the lexical fallback. No Live research loop.
- K03: request an out-of-scope passage, repeat a lookup and cancel mid-read. Verify denial, bounded termination and no additional send under an earlier Ask approval.
- K04: verify the direct run makes no model-requested reads. Reject fabricated handles and stale spans. For any justified loop, count every turn against the same limits and repeat the grant and cancellation checks below.

### Project Brief checks

[Deferred](product-design.md#deferred). Not part of the current rehearsal.

Use synthetic code and documents with distinct markers for allowed spans, denied paths, secrets, meeting material and private corrections. Inspect each send locally against the [research grant](architecture/disclosure.md#project-research-grants). Report only counts, timings and outcomes. Exercise the [paired comparison](agent-evaluation.md#project-brief-comparison) on identical inputs.

| Scenario | Exercise | Required evidence |
| --- | --- | --- |
| UX-25 · Admission | Add sources offline, connect a provider without a grant, then approve selected paths. Add another source, change endpoint or model and request an unapproved file through a malicious excerpt. | Zero sends on attachment or setup alone. Only approved, filtered code and documentation excerpts leave for research. No meeting content, secrets, checkout writes or automatic expansion. Start never waits. |
| UX-26 · Ownership | Correct a claim and exclude another while a refresh is pending. Change an unrelated file, then change evidence, switch branches, revoke local access and return an old result. | Preserve user edits. Suppress dependent Live replies immediately. Refresh affected sections only, flag disputed revisions and reject late or inaccessible results. Verify original spans, no fabricated citations and no change to confirmed decisions. |
| UX-27 · Limits | Race two sends at the last allowance, retry after timeout, restart, pause, cancel and revoke during dispatch. Test unknown rates, unavailable provider and exhausted limits. | No cap overshoot or reset on restart. No further dispatch after pause, cancellation or revocation. Reject cancelled results and report uncertainty honestly. Still-valid local sections and map-only assistance remain usable. |
| UX-27 · Isolation | Try sending a code-derived Brief through Live and Ask to the same provider. Try using a recording or Ask grant to launch research. | Zero inherited permissions or derived leaks. No background traffic triggered by meeting speech or Ask. Capture and Stop remain responsive. |

## Merge verdict

What a pull request needs depends on its changed files. `scripts/merge-gate.mjs` decides that, and its `risk` command prints it:

| Risk | Files | Needed before a merge |
| --- | --- | --- |
| High | Every file that the next two rows do not name. That includes a new file or folder, capture, sessions, the store, the runtime, speech, permissions, the panel, build scripts, dependencies, the harness, the gate, workflows and this document. | A separate session reviews the change and names the risks that it tested. It checks the exact commit with a complete `apps/macos/scripts/verify.sh run`, or without one if the app journeys cannot observe any changed file. Each [planted fault that the change needs](#which-faults-a-change-needs) has a result that counts. The required CI jobs and the hosted macOS jobs are green. |
| Normal | The files listed one by one under `NORMAL` in the gate. They hold only texts, colors and sizes, and decide nothing. | A clean `verify.sh run` with at least the journeys that the list names for each file. All CI jobs are green, and a hosted macOS job without a runner needs a complete run. The author may record the verdict. |
| Documents | `docs/` without this document, `plans/` and `README.md`. Not a file that instructs agents, such as `AGENTS.md` or `CLAUDE.md` in any folder. | The repository rules pass in CI. The other CI jobs do nothing for such a change. The author may record the verdict with `--no-app-change`. |

One file of a higher risk decides for the whole pull request. When unsure, leave a file out of `NORMAL`: it is then high. A file is high when it decides anything, such as what to say about lost audio or which button Return presses. The self-test of the gate fails when a listed file is gone, calls a system function, is one that a planted fault breaks or names an unknown journey, and when a new file or folder is not high.

**A hand-over to the owner** needs what a merge needs, and not every planted fault. Those run [at night](#the-night-run). At the end of a milestone, a separate session still runs all journeys and all planted faults on the final commit, and nothing may be merged in between.

Record the result with the gate's `verdict` command. Its `merge` command accepts only that commit, with unchanged evidence and green required checks. The public status names the risk. Run the script from an up-to-date `main` checkout, with the pull request's worktree as the current directory. Use it instead of the GitHub merge button. Its `--help` explains the options and what the status does not prove.

### Which faults a change needs

`scripts/needed-faults.mjs` compares the head commit with `main`. What a fault breaks, and the journey or test that must catch it, need exactly that fault again. Shared code needs a **sample**: the fastest fault of every suite and journey, and at least one for each check that can end a suite. The sample proves before the merge that each of them can still fail. The other faults run at night, so a check that became weak may be found the next day.

| Changed file | Faults |
| --- | --- |
| A file that a planted fault breaks, or that holds the test it names | That fault, in addition to the rows below |
| The patch of a fault, or its entry in `faults.json` | That fault |
| One journey in `journeys.mjs`, an entry in `suites.json`, or a script that a suite runs | Those of the journey or suite |
| Rust, C++ or Markdown in the crate of a test suite | The sample of its suites |
| What only the journeys use: the Swift driver, `drive.mjs`, `screenshot.mjs`, `pointer.mjs`, the rest of `journeys.mjs`, and `sample*.rs`, which has the made-up meeting | The sample of the journeys |
| Other shared code, such as a build script, a `Cargo.toml`, `Cargo.lock`, a model or `processes.mjs` | The whole sample |
| A file that no rule names, such as one in a new place | The whole sample. The verdict and the squash message name the file, so that somebody adds a rule. |
| How a fault is planted, built and judged: `verify.mjs`, `checkout.mjs`, `suites.mjs`, `faults.mjs` and `verify.sh` | All, because a mistake there can call any fault caught |
| Documents, plans, workflows, experiments, the formal model, and the scripts that the file names | None |

The sample comes from the times in `fault-times.json`, so everybody gets the same one. After a round of all faults, renew them with `node scripts/needed-faults.mjs times <manifest>`. A fault without a time is in the sample only if nothing else covers its suite or journey.

A fault of the sample is left for the night when another needed fault of the same journey runs in the same round, or one that ends the same suite at the same check. It proves the same. A result that is only reused does not replace it.

Expect about 55 to 64 minutes of planted faults for the first round of a large change, such as #54 or #62. Builds and the runs without a fault come on top. Each journey of the sample needs a build and a run of the app, and the faults of changed files are never moved to the night.

**A fault of a test suite names its test.** Any failed test ends a suite at the check `none-failed`, also a flaky one. So such a fault has a `test` in `faults.json`, which shows what the patch breaks. It is caught only when that test is among those that failed. Otherwise it is missed, and the line names what failed instead. Take the name from the log of a real run, and never name a flaky test. The gate refuses a list that names a test that does not exist.

`node scripts/merge-gate.mjs faults` prints the list for the commit of the current directory. The gate computes it again and refuses a pass while one fault has no result that counts.

A result of an earlier commit counts when the same table says that the changes since then do not need the fault again. So after a fix on a verified branch only three things are needed again: the review of the difference, the faults that the fix needs, and the complete run. A result for a fault of a suite counts only if its run recorded the names of the failed tests. Name every run of faults with `--faults`, also one that missed a fault. A run that did not finish, or from a changed checkout, never counts.

The public status shows the numbers. `faults 12+8, 107 at night` means that 12 ran at this commit, 8 results are from earlier ones, and 107 are left for the night. The record in `.evidence/verdicts/` has the names, and the squash message has the numbers and the tested risks.

**What this can miss.** Three things show only at night, after the merge:

- A change of shared code weakens one check of a journey, and the sample has another fault of that journey.
- A change elsewhere in the app hides a fault from its journey, although neither the broken file nor the journey changed. The same holds for a change in the core and a test of the app.
- A change of what several tests share weakens a test in another file.

### The night run

Every planted fault runs on `main` in a macOS guest, outside working hours. A person starts it in a checkout with a detached HEAD that nothing else uses:

```sh
node scripts/night.mjs faults --until 06:00 | node scripts/night.mjs report -
```

The guest needs no GitHub login. Run the first half there and the second on a machine with the login of the repository owner, also after a good night. The script does nothing when `main` has not changed since the last night, and starts no fault in the last 10 minutes before the set hour. The rest follows the next night if `main` is still the same. It never waits for the lock of another session or takes it.

The core tests on Windows run from the schedule of `ci.yml`, once a night, if `main` has changed.

The issue "Night run: planted faults on main" holds the commit and the result of the last night. It is open while something is wrong, and closed after a round that caught every fault. A failure on Windows opens an issue of its own. Neither blocks a merge by itself. Treat a missed fault as a weak check and repair it.

**A skipped night is not silent.** Every passing verdict and every squash message say when the last night missed a fault, failed or did not finish, when shared code has changed on `main` since then, and when no night was ever reported. The gate reads that from the issue, and believes only one that the repository owner opened.

### Runs in a macOS guest

A complete run may take place in a macOS virtual machine, so that it does not need the owner's screen. Its manifest has `guest` as `environment.machine`, and a run on a Mac has `mac`. The gate refuses a manifest that names neither. For a guest, the public status and the squash message say "in a macOS guest".

Such a run proves that the app still builds, passes its tests and behaves as the journeys describe, with made-up sound, in that guest. A guest counts only after it has caught the planted faults. The gate does not check that, so the verifier must.

System Integrity Protection is off in the guest's base image, unlike on a normal Mac. A guest run therefore proves nothing about behavior that depends on it.

A guest run never proves anything that needs a real Mac, for example:

- a real microphone, a headset or the capture of system audio
- permissions under the Apple signature
- real displays, a built-in camera or a real keyboard
- the speed of speech recognition on the Neural Engine
- sleep and wake
- a real call

Record each of them as **not run** until someone checks it on a real Mac.

### Hosted macOS jobs

For a change to documents only, these two jobs do not run and the gate does not ask for them. For every other change it reads both itself, because GitHub sometimes gives `Core (macos-26)` or `Mac build and tests` no runner:

| Job at the head commit | Merge |
| --- | --- |
| Succeeded | Allowed |
| Queued, or cancelled without a runner | Allowed only with the version 3 manifest of a complete run, which repeats the build and the tests |
| Running | Wait |
| Failed, timed out, or cancelled on a runner | Refused |
| Missing or skipped | Refused |

A later attempt without a runner does not hide an earlier failure. If the newest result of a job in the pull request's earlier runs is a failure, local results cannot excuse it at the head commit, even after a rebase or a force-push: it needs a hosted success. While the newest result on `main` is a failure, only a fix merges, with the check ID `fixes-main` and both jobs green. All other required checks must be green in every case.

GitHub does not require these two jobs itself, so only the gate enforces this table. A complete `verify.sh run` writes the version 3 manifest. The gate refuses that manifest unless every suite that `apps/macos/Verify/suites.json` lists at the head commit passed, and every suite of the kind `test` ran tests. A change to that list needs `checks-changed`. Only that review notices a removed suite, or tests that are listed with the kind `command`.

After a merge, run `node scripts/merge-gate.mjs rerun-main` to retry a job on `main` that got no runner. The M1 exit needs both hosted macOS jobs green on the final commit. Local results do not replace that run.

## Evidence for review

Record the item ID, build revision, environment, anonymized fixture ID, expected outcome, observed result and verdict. Include measurements with units and the pre-agreed limit. Separate replay, hardware and provider runs. Mark unavailable checks **not run** and name the blocker. Link the sanitized result from the phase. Keep longer reports under `plans/reports/`.

Use synthetic inputs or explicit consent. Keep raw recordings, transcript samples, repository excerpts, secrets and identifying screenshots out of reports. A failed privacy or integrity check blocks acceptance. Disable the affected path, preserve recoverable data and repeat the failed scenario before review.
