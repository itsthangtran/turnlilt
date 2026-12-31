# Session model

What [`SessionLifecycle.tla`](SessionLifecycle.tla) assumes, where its rules come from and which edits it cannot notice. How to run and change it is in the [guide](../.claude/skills/verify-session-model/SKILL.md). The [map](../core/mutations/README.md) has the rule, harm, code and faults of each property.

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

  The last four properties (`PreparingEnds`, `StopTerminates`, `SwitchEnds`, `InputsEventuallyClose`) say that something eventually happens. They are slow to check, so the larger
  bounds check them without frames. The normal check also does not notice a fault that breaks one of them without being
  listed for it. `--deep` checks both with frames, or one part of it: `pair`, `chain` or `faults`.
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
for Resume and a Folder switch, discarding live memory, and matching an event to its occurrence. `IndicatorIsHonest` covers what the core
asks for, not what the interface draws. The message that an input may still be open is not modeled either. A late setup commit after
Stop is not modeled as a separate reply. Nothing requires a recording or a drain to make progress.

## Where each action comes from

| Model action | Defined in |
| --- | --- |
| `Start`, `SetupCommitted`, `SetupBlocked` | [Start Meeting](../docs/architecture/session-lifecycle.md#start-meeting), [Ordering and failure rules](../docs/architecture/session-lifecycle.md#ordering-and-failure-rules) |
| `OpenInputs`, `CaptureReady` | [Start Meeting](../docs/architecture/session-lifecycle.md#start-meeting), [Ordering and failure rules](../docs/architecture/session-lifecycle.md#ordering-and-failure-rules) |
| `OpenTimeout`, `CloseTimeout`, `WaitingStartBlocked` | [Ordering and failure rules](../docs/architecture/session-lifecycle.md#ordering-and-failure-rules), open and close deadlines |
| `OsOpens`, `OsOpenFails` | [State and effects](../docs/architecture/platform-boundary.md#state-and-effects), platform effect and result |
| `OpenResult`, `CloseDone` | [Threading, ownership and shutdown](../docs/architecture/platform-boundary.md#threading-ownership-and-shutdown), [Ordering and failure rules](../docs/architecture/session-lifecycle.md#ordering-and-failure-rules) |
| `AbortPreparation`, `NotStarted` | [Switch Meeting](../docs/architecture/session-lifecycle.md#switch-meeting), step 4, [Start Meeting](../docs/architecture/session-lifecycle.md#start-meeting) |
| `Stop`, `AttemptCancelled` | [Stop and finalization](../docs/architecture/session-lifecycle.md#stop-and-finalization), [Ordering and failure rules](../docs/architecture/session-lifecycle.md#ordering-and-failure-rules) |
| `AcceptFrame` | [Audio data path](../docs/architecture/platform-boundary.md#audio-data-path) |
| `LoseInput` | [Start Meeting](../docs/architecture/session-lifecycle.md#start-meeting), UX-08 in [Acceptance scenarios](../docs/product-design.md#acceptance-scenarios) |
| `BeginCommit`, `CommitLands`, `Finalize`, `ShowOutcome` | [Stop and finalization](../docs/architecture/session-lifecycle.md#stop-and-finalization) |
| `SpeechEnds`, `SpeechTimeout`, and that `Finalize` waits for them | [Last words](../docs/architecture/session-lifecycle.md#last-words) |
| `DrainTimeout`, `LateCommitFails`, and `CommitLands` after the deadline | [Ordering and failure rules](../docs/architecture/session-lifecycle.md#ordering-and-failure-rules), drain deadline |
| `WriteFails` | [Ordering and failure rules](../docs/architecture/session-lifecycle.md#ordering-and-failure-rules), retention off |
| `Resume`, and when `Start` is ignored | [Continuation](../docs/architecture/session-lifecycle.md#continuation), UX-04 |
| `RequestSwitch`, `CancelSwitch`, `PreflightBlocked`, `PreflightReady` | [Switch Meeting](../docs/architecture/session-lifecycle.md#switch-meeting), steps 1 and 2, UX-19, UX-20. Folder switch: [Continuation](../docs/architecture/session-lifecycle.md#continuation), UX-13 |
| `DestinationLost`, `RecheckBlocked`, `RecheckReady` | [Switch Meeting](../docs/architecture/session-lifecycle.md#switch-meeting), steps 3 and 4 |
| `StaleCheckReply` | [Switch Meeting](../docs/architecture/session-lifecycle.md#switch-meeting), late callbacks |
| Session IDs, notes and grants | [Records and contracts](../docs/lld.md#records-and-contracts) |

## Edits that change nothing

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
