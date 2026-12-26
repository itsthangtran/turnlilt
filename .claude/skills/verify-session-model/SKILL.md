---
name: verify-session-model
description: Check the TLA+ design model of the Turnlilt session coordinator (Start, Stop, Resume, Folder switch and Switch Meeting). Use before and after changing docs/architecture/session-lifecycle.md, the platform effect rules, UX-04, UX-08, UX-13, UX-19 or UX-20, or formal/, and when planning or reviewing changes to the session coordinator. Checks the documented design, not Rust code.
---

# verify-session-model

`formal/SessionLifecycle.tla` describes the session coordinator as the documents define it. TLC, the TLA+ checker, tries
every order of events within small bounds.

A pass means that the documented rules agree with each other within the bounds. It is not evidence that any code works. Never
cite it as such. The [map to the Rust coordinator](../../../core/mutations/README.md) names the code and tests for each action,
property and fault. A new name here needs a row there.

## Does your change touch it?

Yes if it changes a rule in the [coverage table](#coverage), a session state, when an input opens or closes, when speech may
end, or what lets a session start, save or switch. Changes to wording, layout, inference or disclosure content do not.

## Run it

Needs Node 22 and Java 17 or later. The first run downloads `tla2tools.jar` from the TLA+ release v1.7.4 into `.tools/` and
checks its SHA-256. The whole check takes about four minutes.

```sh
ak host gate -- node scripts/check-formal.mjs
node scripts/check-formal.mjs --trace LateOpenNotAwaited
```

The first command runs everything and prints one row per check with its state counts. Without `ak`, run the script directly.
The second prints the shortest event sequence for one fault or one `Never...` claim.

The run passes only if all of these hold:

1. The design satisfies every property at each bound in the table below, and every action in the model is taken.
2. Each fault is rejected for its own property. Some faults break other rules too. The script lists those, and every property
   that is not listed must still hold. For the last four properties below, only `--deep` checks that.
3. Each `Never...` claim is refuted, so the interesting situations are reachable.

If the checksum fails, the script deletes the jar and stops. Review the new file before changing the pin. Never skip the
check. Do not move the pin to v1.8.0: that project replaces the jar in place when it builds.

## What is checked

| Property | Rule | Harm if broken | Faults that must fail |
| --- | --- | --- | --- |
| `OneCapture` | At most one session has an input that is or may be open, late handles included. | Two meetings record at once. | `LateOpenNotAwaited`, `UnconfirmedCloseIgnored` |
| `StartWaitsForCurrent` | Start and Resume are ignored until the current session ends and no switch is pending. | A second session starts by accident. | `CompetingStartAdmitted` |
| `NewSessionNeedsClosedInputs` | No session starts while an earlier input may be open. | The user has no idea which meeting is heard. | `PossiblyOpenIgnored` |
| `FreshIdentity` | Each session has its own ID and the right note. | Old results land in a new session. | `ResumeReusesSession`, `SwitchKeepsNote` |
| `NoInheritedGrant` | A session never uses a text grant given to another. | Text leaves the Mac without consent. | `GrantInherited` |
| `SetupSavedFirst` | The setup is saved before any input is requested. | Audio is captured for a meeting that was never set up. | `InputsBeforeSetup` |
| `HandleUsedOnce` | Each input is requested and released once. An open past its deadline is only ever closed. | An input leaks or records late. | `LateAnswerAccepted` |
| `LateOpenNeverRecords` | An input is usable only while its session records or still prepares. Closing it never waits for speech. | A cancelled start records, or the microphone stays on after Stop. | `LateOpenAccepted`, `CloseWaitsForSpeech` |
| `RecordingStartsAnswered` | Recording starts once every open is answered or past its deadline, with an input open. | The app shows Recording and hears nothing. | `RecordingBeforeAnswers` |
| `SwitchNeedsEveryInput` | A switch destination records only if every selected input opened. | The app records with a setup the user did not confirm. | `SwitchStartsPartly` |
| `StartUsesRemainingInput` | Start and Resume give up only when no input is left. | One bad device loses the meeting. | `StartGivesUpOnOneInput` |
| `LifecycleFollowsDiagram` | States change only along the state diagram, for a documented reason. | The app reports an end that has not happened. | `FailureReportedEarly` |
| `NoFrameAfterCutoff` | A source accepts no frame before Recording or past its cutoff. | Speech after Stop is kept. | `FrameAfterCutoff` |
| `CutoffIsFrozen` | Stop, a switch or a lost input sets the cutoff at the last accepted frame, and it never moves. | Speech after Stop is kept. | `StopNeverCutsOff`, `SwitchNeverCutsOff` |
| `StopCancelsPendingStart` | After a user Stop, nothing starts until a new user action. | The app records after the user said stop. | `StopIgnoredWhileSaving` |
| `RecordingCanSave` | A failed write ends the recording. | The user talks while nothing is saved. | `WriteFailureKeepsRecording` |
| `GapIsNotIncomplete` | Only a failed write, a drain deadline with uncommitted audio or the loss of the last open input makes a meeting incomplete. One lost input never does, nor does a late answer from it or a missing word. | A good note looks damaged and blocks a switch. | `MissingWordsMarkIncomplete`, `DrainIgnoresSavedAudio`, `GapMarksIncomplete`, `GapEndsRecording`, `GapSpoilsMeetingAtStop`, `GapSpoilsMeetingAtSwitch`, `CloseTimeoutSpoilsMeeting`, `LateAnswerSpoilsMeeting` |
| `IncompleteStaysIncomplete` | Once a meeting is marked incomplete, nothing clears the mark. | A meeting that lost its end looks Saved. | `CommitClearsIncomplete`, `SpeechClearsIncomplete` |
| `IndicatorIsHonest` | The core asks for the indicator exactly while it knows of an input that is or may be open. | The user thinks the microphone is off. | `IndicatorOffAtDeadline` |
| `StoreReportsTruth` | The store reports complete, partial or failed by what it holds, after the inputs settle and a running commit ends. No commit begins after a failure or timeout, and no save is complete after one. | Recovery is promised without data, or a timed-out meeting looks Saved. | `RecoveryPromisedWithoutData`, `CommitAfterDeadline`, `LateCommitCompletesMeeting` |
| `SpeechRunsWhileRecording` | The speech deadline starts at the cutoffs. | A long meeting loses its words. | `SpeechTimeoutWhileRecording` |
| `SpeechEndsWithCommits` | After a failed write, or a drain deadline with uncommitted audio, nothing waits for speech. | Stop takes longer for words that cannot be saved. | `SpeechOutlivesCommits` |
| `SaveWaitsForSpeech` | The final save comes after speech has ended or missed its deadline. | The last words are lost although they were on their way. | `FinalizeBeforeSpeech` |
| `LateWordsIgnored` | Once speech has ended, the transcript never takes words again. | A saved transcript changes by itself. | `LateWordsAccepted` |
| `MissingWordsStayMissing` | Once words are missing, no later answer makes the transcript complete. | Missing words look saved. | `LateSpeechEndAccepted` |
| `SavedIsComplete` | Saved appears only when the store holds every accepted frame and speech was complete. | The user trusts an incomplete note. | `PartialShownAsSaved`, `MissingWordsShownAsSaved` |
| `ResultsStayApart` | WordsMissing appears only when all audio is saved and only words are missing. | Lost audio looks like a few missing words. | `IncompleteShownAsWordsMissing` |
| `OutcomeMatchesStore` | Recoverable, Failed and Cancelled match the store, including a commit that landed after the drain deadline. | Recoverable data is reported as lost. | `RecoverableDataHidden`, `LateCommitIgnored`, `MissingWordsShownAsIncomplete` |
| `FinishedSessionIsFinal` | Nothing that arrives later changes a finished session. | A saved note changes by itself. | `LateCloseSpoilsNote` |
| `SwitchKeepsItsOrder` | A switch is checked, finishes the meeting, is rechecked and starts. No other switch replaces it. | The app switches to the wrong meeting. | `CompetingSwitchAdmitted` |
| `CheckOnlyWhileRecording` | A switch is ignored while Preparing, and a capture fault cancels its check. | A switch acts on a meeting that is not recording. | `SwitchWhilePreparing`, `FaultKeepsSwitch` |
| `BlockedSwitchKeepsRecording` | Only a ready destination, a user Stop or a fault ends a recording. This includes a Folder switch. | A failed switch loses the meeting. | `BlockedSwitchStops`, `StaleCheckAccepted`, `FolderSwitchUnchecked` |
| `SwitchDroppedForAReason` | After the meeting ended for a switch, the switch is given up only for a documented reason. Missing words are none. | The next meeting silently does not start. | `SwitchDroppedAfterSave`, `MissingWordsBlockSwitch` |
| `DestinationWaitsForSave` | A switch opens no input until the previous inputs are closed and all audio is saved. | The old meeting is lost or mixed with the new one. | `SwitchBeforeSave`, `SwitchAfterPartialSave` |
| `DestinationRechecked` | A switch starts only a destination that is still valid. | The app records into the wrong place. | `RecheckSkipped` |
| `PreparingEnds` | Preparing always ends, even if a device never answers. | The app hangs with an input open. | `NoOpenDeadline`, `NoInputHangs` |
| `StopTerminates` | Stopping always reaches an outcome, even if a device or the speech engine never answers. | Saving never ends. | `NoDrainDeadline`, `NoSpeechDeadline`, `StopWaitsForClose` |
| `SwitchEnds` | A pending switch starts its destination or is given up. | The switch hangs. | `OpenInputHangsCheck` |
| `InputsEventuallyClose` | After its session, each input is closed, or reported as possibly open while the OS does not answer. | The microphone stays on without notice. | `LateOpenLeaked` |

`TypeOK` only guards against mistakes in the model. `IndicatorIsHonest` covers what the core asks for, not what the interface
draws. The message that an input may still be open is not modeled.

## Bounds and assumptions

- A pass says nothing about larger numbers than these. Each fault uses the smallest bound that shows it.

  | Bound | Inputs | Sessions | Frames per input | Checks |
  | --- | --- | --- | --- | --- |
  | `small` | 1 | 2 | 1 | All |
  | `single` | 2 | 1 | 1 | All |
  | `pair` | 2 | 2 | 1 | All except the last four |
  | `chain` | 1 | 3 | 1 | All except the last four |
  | `pairQuiet` | 2 | 2 | 0 | The last four |
  | `chainQuiet` | 1 | 3 | 0 | The last four |

  The last four properties in the table above say that something eventually happens. They are slow to check, so the larger
  bounds check them without frames. The normal check also does not notice a fault that breaks one of them without being
  listed for it. After you change an action, a deadline, a fault or one of these properties, check both with frames. This
  takes about 20 minutes and is not part of CI:

  ```sh
  ak host gate -- node scripts/check-formal.mjs --deep          # or one part: pair, chain or faults
  ```
- No rule tells one input from another. TLC therefore treats the two as equal where only safety is checked. A rule that
  names one input must remove `AnyInput`.
- One action in the model is one indivisible step of the coordinator, store or adapter. The code must keep these steps atomic
  or split them in the model.
- The last four properties need fairness: the core takes its next step and handles a result that has arrived, the setup,
  open, close, drain and speech deadlines or results come, the local destination check answers, a commit that has begun
  ends, and the store reports an outcome. On a disk that never answers, Saving can therefore last past the drain deadline.
  The model does not assume that the OS answers an open or confirms a close, that the drain or speech finishes or that the
  user acts.
  Only the second half of `InputsEventuallyClose` adds that the OS answers. It then requires every input to close.
- Repeated actions that the design ignores are guards, because they change nothing.
- These readings fill small gaps in the documents. If the documents settle one differently, change the model:
  - Cancelled does not wait for an open that the OS has not answered.
  - An input lost during preparation counts as one that failed to open.
  - A meeting can be Saved while an input may still be open, because Saved describes the committed data.
  - The destination check is blocked while an earlier input may still be open, so the current meeting keeps recording.
  - The core learns that an input opened late only when the answer arrives. Until then the input counts as possibly open.

The model has one speech deadline and not its values. Words that arrive in time change nothing else, so they have no action.
`SpeechEnds` comes only after the cutoffs: if the engine dies earlier, the code answers then. A gap in the transcript that
speech reports itself is not modeled, and neither is a commit of words that never ends.

Sleep and Quit have no action of their own. Sleep while recording is `LoseInput` for each input. Quit is `Stop`, and so is sleep
during a preparation or a pending switch. That the app then exits, or stays idle after waking, is not modeled.

**Not covered:** Rust or Swift code, the audio path and its buffers, timing, process crash and recovery, app exit or restart, grant
revocation, ASR revisions, live replies, summaries, retention, panel visibility, how setup is resolved, the same-Space check
for Resume and a Folder switch, discarding live memory, and matching an event to its occurrence. A late setup commit after
Stop is not modeled as a separate reply. Nothing requires a recording or a drain to make progress.

## Read a failure

`TLC exit ... without a result` is an error in the module or the setup, never a finding. Read the message and fix that first.

For a violated property, run the trace or read the one printed. Rewrite it as a short list in the documents' words, for
example "Start A, Stop before the microphone answers, Start B, A's microphone opens". Then open the section from the
[coverage table](#coverage) for each step:

- **Model error:** a step does something that its section forbids, or a guard from that section is missing. Fix the model and
  name the sentence that supports the fix.
- **Design problem:** every step is allowed by its section, or no section covers it. Report the sequence and the smallest
  document change that settles it. Do not weaken the property, add a guard without a source or change product documents
  unless asked.

A fault that is accepted means the check lost its power. A fault rejected for another property means that the fault or the
property changed meaning. Fix either before trusting a pass.

## Coverage

Confirmed against the documents at commit `ac6b32a` plus the lifecycle rules added together with the speech deadline: the last
words, the state WordsMissing and the switch that goes on without words. Expect only those in this output until the commit
moves:

```sh
git diff ac6b32a -- docs/architecture/session-lifecycle.md docs/architecture/platform-boundary.md docs/lld.md docs/product-design.md
```

Move this commit forward only after you compare each changed rule with its action.

| Model action | Defined in |
| --- | --- |
| `Start`, `SetupCommitted`, `SetupBlocked` | [Start Meeting](../../../docs/architecture/session-lifecycle.md#start-meeting), [Ordering and failure rules](../../../docs/architecture/session-lifecycle.md#ordering-and-failure-rules) |
| `OpenInputs`, `CaptureReady` | [Start Meeting](../../../docs/architecture/session-lifecycle.md#start-meeting), [Ordering and failure rules](../../../docs/architecture/session-lifecycle.md#ordering-and-failure-rules) |
| `OpenTimeout`, `CloseTimeout`, `WaitingStartBlocked` | [Ordering and failure rules](../../../docs/architecture/session-lifecycle.md#ordering-and-failure-rules), open and close deadlines |
| `OsOpens`, `OsOpenFails` | [State and effects](../../../docs/architecture/platform-boundary.md#state-and-effects), platform effect and result |
| `OpenResult`, `CloseDone` | [Threading, ownership and shutdown](../../../docs/architecture/platform-boundary.md#threading-ownership-and-shutdown), [Ordering and failure rules](../../../docs/architecture/session-lifecycle.md#ordering-and-failure-rules) |
| `AbortPreparation`, `NotStarted` | [Switch Meeting](../../../docs/architecture/session-lifecycle.md#switch-meeting), step 4, [Start Meeting](../../../docs/architecture/session-lifecycle.md#start-meeting) |
| `Stop`, `AttemptCancelled` | [Stop and finalization](../../../docs/architecture/session-lifecycle.md#stop-and-finalization), [Ordering and failure rules](../../../docs/architecture/session-lifecycle.md#ordering-and-failure-rules) |
| `AcceptFrame` | [Audio data path](../../../docs/architecture/platform-boundary.md#audio-data-path) |
| `LoseInput` | [Start Meeting](../../../docs/architecture/session-lifecycle.md#start-meeting), UX-08 in [Acceptance scenarios](../../../docs/product-design.md#acceptance-scenarios) |
| `BeginCommit`, `CommitLands`, `Finalize`, `ShowOutcome` | [Stop and finalization](../../../docs/architecture/session-lifecycle.md#stop-and-finalization) |
| `SpeechEnds`, `SpeechTimeout`, and that `Finalize` waits for them | [Last words](../../../docs/architecture/session-lifecycle.md#last-words) |
| `DrainTimeout`, `LateCommitFails`, and `CommitLands` after the deadline | [Ordering and failure rules](../../../docs/architecture/session-lifecycle.md#ordering-and-failure-rules), drain deadline |
| `WriteFails` | [Ordering and failure rules](../../../docs/architecture/session-lifecycle.md#ordering-and-failure-rules), retention off |
| `Resume`, and when `Start` is ignored | [Continuation](../../../docs/architecture/session-lifecycle.md#continuation), UX-04 |
| `RequestSwitch`, `CancelSwitch`, `PreflightBlocked`, `PreflightReady` | [Switch Meeting](../../../docs/architecture/session-lifecycle.md#switch-meeting), steps 1 and 2, UX-19, UX-20. Folder switch: [Continuation](../../../docs/architecture/session-lifecycle.md#continuation), UX-13 |
| `DestinationLost`, `RecheckBlocked`, `RecheckReady` | [Switch Meeting](../../../docs/architecture/session-lifecycle.md#switch-meeting), steps 3 and 4 |
| `StaleCheckReply` | [Switch Meeting](../../../docs/architecture/session-lifecycle.md#switch-meeting), late callbacks |
| Session IDs, notes and grants | [Records and contracts](../../../docs/lld.md#records-and-contracts) |

## Change the model

Keep document words in names. Add a fault for each new property and a `Never...` claim for each new situation. The script
fails if a property has no fault or if its fault table differs from the module. Run the whole check after the last edit.

Properties must not use the helpers of the actions. Otherwise a mistake in a helper hides itself.

After you change an action or a property, look for rules that nothing checks:

```sh
ak host gate -- node scripts/check-formal.mjs --mutate
node scripts/check-formal.mjs --mutate "Stop:"
```

This deletes or inverts each condition and effect in the actions, and removes each member of their state sets, one at a time.
It prints the edits that no check notices. The full run takes hours and is not part of CI. The second command
limits it to one action, which takes a few minutes. `INVALID` means that the edit did not parse and proves nothing: fix the script.

The run only deletes, inverts or narrows lines that exist. It cannot find a wrong effect that someone adds, such as an action
that also marks the meeting incomplete. For each variable that a new or changed action sets, ask which property limits that
change, and plant a wrong effect as a fault.

These 14 edits survive, because they change nothing that the design can do. Any other survivor is a rule without a check: add
a property and a fault for it.

| Edit | Why it changes nothing |
| --- | --- |
| `InputsSettled`: without `open` | The action that ends or gives up a session has already asked every open input to close. `LateOpenNeverRecords` checks that. |
| `RequestSwitch`: no reset of `destOk` | It is already true when no switch is pending. `TypeOK` checks that. |
| `AcceptFrame`: input condition deleted, or without `closing` or `unconfirmed` (3 edits) | The cutoff already rejects every frame from an input that is not open. `CutoffIsFrozen` checks that. The states stay in the model so that `FrameAfterCutoff` can deliver late frames. |
| `CommitLands`, `LateCommitFails`: without the running commit (2 edits) | With no commit running, both change nothing. |
| `Finalize`: without the Stopping condition | A recording session always has an open input, so its inputs are never settled. |
| `PreflightReady`: without the Recording condition | A check exists only while recording. `CheckOnlyWhileRecording` checks that. |
| `DropSwitch`: no late reply after a cancelled recheck | The design ignores every late reply. `StaleCheckAccepted` tests one from the first check. A late reply from a recheck is not tested separately. |
| `StaleCheckReply`: any change (4 edits) | The action only decides when an ignored reply disappears. |

## Source

Adapted from `create-formal-verification-skill` in [pstack](https://github.com/cursor/plugins/tree/3f7f415a493a0d5d42c8a178469f0146e8e7f6a1/pstack)
at revision `3f7f415a493a0d5d42c8a178469f0146e8e7f6a1`, under this license:

```text
MIT License

Copyright (c) 2026 Lauren Tan

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
