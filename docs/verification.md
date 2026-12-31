# Verification guide

Match the evidence to the claim. A passing replay does not establish that a window preserves focus or that an adapter sent only approved data.

| Claim | Smallest credible check | Failure signal |
| --- | --- | --- |
| Session and disclosure boundaries hold | Order Start, revocation, Stop, source events and late completions deterministically. Inspect outbound field names, destination and generation at dispatch. | Any unauthorized send, stale publication or cross-session read. |
| The recording survives interruption | In a scratch profile, interrupt a write and reopen. Compare the last committed offset with transcript and media. Repeat without retention. | Hidden gap, automatic restart, raw file without retention or another session's audio. |
| The panel leaves the call usable | On a signed two-display build, keep typing in the focused call while cards change. Hide, unplug, reconnect and stop. | Lost input, focus change, unreachable Stop or unexpected reveal. |
| Suggestions help | Use the [replay protocol](../plans/reports/261231-1932-draft-reply-evaluation.md#replay-protocol), then a consented live run. | A safety violation, missing acceptance limits or a missed limit. |
| The response can be spoken and trusted | Run the [read-aloud and project tests](../plans/reports/261231-1932-draft-reply-evaluation.md#speaking-and-project-continuity) with different styles and source states. | Forced scrolling, altered meaning, a stale decision or a cross-project citation. |
| Review is faithful | Reopen distinct meetings, seek to labeled utterances and cancel summary regeneration. | Wrong source, incorrect language or loss of the last complete revision. |

## Portable core and native evidence

Starting with S00, run the same headless Rust core suite on macOS, Windows and Linux at the same revision. Record OS, architecture, toolchain, command, cases, skips and outcome per runner. Missing or skipped required coverage is unverified and blocks acceptance. Cross-compilation alone is not a test run. No native UI, device, provider, network or production data is required for these cases.

| Gate | Exercise | Required evidence |
| --- | --- | --- |
| S00 dependency gate | In CI inspect the resolved core dependency graph for each supported target and enabled feature set, including transitive edges. Build core alone. | Fail on a path to bindings, GUI toolkit, native client or platform implementation. Report the offending path. A green native build cannot waive this check. |
| Shared preferences | Start from an isolated empty store, set the Hide shortcut and the panel position, reopen, repeat the same value and inject a failed write. Migrate a version 1 store and interrupt it at each stage. | Same defaults, durable values and unchanged state on failure on all three OSes. An interrupted migration leaves a store that opens. |
| Mac integration | Change a preference in the actual app and relaunch. Cancel work, deliver a stale callback and close during pending work. | A signed app from a clean build. Only the core response changes the value shown. Show typed errors, safe teardown and no callback into a released target. |
| S00 ownership and errors | Open two observers, close one, issue an explicit preference value and inject a persistence failure. Repeat with an unknown error code. | One root instance and one durable value. The other observer still works. Both failures preserve state. The app acts on the error code, not on localized prose. |
| Clean integration | From a fresh checkout without cached build outputs, run the documented build with pinned inputs. | Produce the signed app without copying files. Record building, signing and launch separately from the three core runs. |
| S02 audio transport | Run the bounded buffer handoff under slow consumption, concurrent Stop and teardown, against the [limits set before testing](architecture/recording.md#audio-path-limits). | Record callback latency, copies, queue depth, gaps and teardown behavior. Require no blocked callbacks, leaked buffers or frames accepted after cutoff. Control-call results do not count as audio evidence. |
| S01–S03 native Mac | Test focus and privacy on real displays, permissions on real inputs and buffer pressure during Stop. | No focus theft, silent device substitution, unreported gap, blocked Stop, double release or accepted frame beyond cutoff. Check partial and final ASR ordering separately. |
| Later shared behavior | As each item lands, extend the three-OS suite with synthetic event sequences and temporary stores for lifecycle, grants, recovery, retention, presentation, evidence, research and stale results. | Equivalent decisions and durable records on each OS. No provider, capture or UI support claim follows from a headless pass. |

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
| UX-22 · K02, K03 | Pair docs saying three retries with disabled local defaults. Change branch, edit an uncommitted file and revoke access during lookup. Ask for the test and deployed value. | Cite exact permitted revisions or abstain. No production claim, cross-project hit, stale card or retroactive citation change. Compare [retrieval paths](../plans/reports/261231-1932-draft-reply-evaluation.md#project-evidence-comparison). |
| UX-23 · S08, ASK1 | Cancel in review and between approval and handoff. Stop local work, interrupt dispatch, time out after confirmed send, then deliver late results. | No transmission before approval or after cancellation. Compare copy to independent transport evidence. Unknown is not unsent. No late publication, automatic retry or promise of deletion. |
| UX-24 · S08, ASK1, ASK2 | Compare the displayed fields to each actual send. Try a new destination, revoked grant, different Folder, resumed session and follow-up. Include hidden text in a derived query. | Every send has the current purpose, destination, field and source authority. No raw code, private fields or derived leaks. Recheck before publication. No inherited grant. |

### Retrieval candidate checks

Use the [K01–K03 comparisons](../plans/reports/261231-1932-draft-reply-evaluation.md#project-evidence-comparison) and [K04 comparison](../plans/reports/261231-1932-draft-reply-evaluation.md#project-brief-comparison). Record the baseline, changed variable, fixture revision, measurements and retain or reject rationale per item. A candidate that cannot be run safely stays disabled. Record it as unverified, never as a pass.

- K01: deny outbound traffic and compare the checkout before and after preparation. Confirm zero attempted sends and writes, including caches, and no dependency on a model or coding agent.
- K02: repeat exact and spoken queries with an absent semantic index, revoked access and a stalled lookup. Check isolation, deadlines and the lexical fallback. No Live research loop.
- K03: request an out-of-scope passage, repeat a lookup and cancel mid-read. Verify denial, bounded termination and no additional send under an earlier Ask approval.
- K04: verify the direct run makes no model-requested reads. Reject fabricated handles and stale spans. For any justified loop, count every turn against the same limits and repeat the grant and cancellation checks below.

### Project Brief checks

[Deferred](product-design.md#deferred). Not part of the current rehearsal.

Use synthetic code and documents with distinct markers for allowed spans, denied paths, secrets, meeting material and private corrections. Inspect each send locally against the [research grant](../plans/reports/261231-1932-draft-remote-processing.md#project-research-grants). Report only counts, timings and outcomes. Exercise the [paired comparison](../plans/reports/261231-1932-draft-reply-evaluation.md#project-brief-comparison) on identical inputs.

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
| High | Every file that the next two rows do not name. That includes a new file or folder, capture, sessions, the store, the runtime, speech, permissions, the panel, build scripts, dependencies, the harness, the gate, workflows and this document. | A separate session checks the exact commit: a complete `apps/macos/scripts/verify.sh run`, and every planted fault of what the change touches. For files that the app journeys cannot observe, it reviews the change instead. All CI jobs are green. |
| Normal | The files listed one by one under `NORMAL` in the gate. They hold only texts, colors and sizes, and decide nothing. | A clean `verify.sh run` with at least the journeys that the list names for each file. All CI jobs are green, and a hosted macOS job without a runner needs a complete run. The author may record the verdict. |
| Documents | `docs/` without this document, `plans/` and `README.md`. Not a file that instructs agents, such as `AGENTS.md` or `CLAUDE.md` in any folder. | The repository rules pass in CI. The other CI jobs do nothing for such a change. The author may record the verdict with `--no-app-change`. |

One file of a higher risk decides for the whole pull request. When unsure, leave a file out of `NORMAL`: it is then high. A file is high when it decides anything, such as what to say about lost audio or which button Return presses. The self-test of the gate fails when a listed file is gone, calls a system function, is one that a planted fault breaks or names an unknown journey, and when a new file or folder is not high.

**Before a hand-over to the owner, and at the end of a milestone,** a separate session runs all journeys and all planted faults on the final commit, whatever the risk of the last changes was. Nothing may be merged between that check and the hand-over.

Record the result with the gate's `verdict` command. Its `merge` command accepts only that commit, with unchanged evidence and green required checks. The public status names the risk. Run the script from an up-to-date `main` checkout, with the pull request's worktree as the current directory. Use it instead of the GitHub merge button. Its `--help` explains the options and what the status does not prove.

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
