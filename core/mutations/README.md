# Session coordinator: map and planted faults

The coordinator in `core/crates/turnlilt-core/src/session` implements the design model in [`formal/SessionLifecycle.tla`](../../formal/SessionLifecycle.tla). This page says where. Each patch here breaks one rule on purpose, and the generated event orders must then report the property that its first line names.

```sh
node scripts/check-mutations.mjs          # the map, then every patch
node scripts/check-mutations.mjs --map    # only the map
node scripts/check-mutations.mjs LateOpenNotAwaited   # one patch, with its shortest failing steps
```

The script works on a copy under `target/`. It fails if a patch no longer applies, does not compile, survives or fails for another property. It also fails if the model has an action, property, fault or reachability claim that is missing here.

## Run the generated orders

The test in `session/tests/orders.rs` drives the real `Coordinator` against a fake Mac, store and timer. It checks every property after each event. Then it lets everything end in seven ways. Devices answer at once, after their deadlines or never. The app stops first or quits at once, and then the store may also be stuck. The history that it checks comes from the delivered events, the effects, the gate calls and the published states, never from the private state or helpers of the coordinator.

`cargo test` runs seeds 0 to 9,999, the same on every system.

```sh
TURNLILT_SEED=42 cargo test -p turnlilt-core generated_orders
TURNLILT_SEEDS=10000..100000 cargo test -p turnlilt-core generated_orders
```

A failure prints its seed and the shortest list of steps that still fails. Keep that list as a named test in `session/tests.rs`. A seed changes its meaning when the generator changes.

## Actions

The generated orders test every row. "Also" names a test in `session/tests.rs`.

| Model action | Code | Also |
| --- | --- | --- |
| `Start`, `Resume` | `start()`, `begin()`. The store refuses a note that is gone. | `a_denied_start_stores_nothing_and_can_be_repeated()` |
| `SetupCommitted`, `SetupBlocked` | `inputs_checked()`, then `prepared()` | `one_deadline_bounds_the_check_and_the_first_save()` |
| `OpenInputs`, `WaitingStartBlocked` | `advance_preparation()` | |
| `OsOpens`, `OsOpenFails`, `OpenResult` | `open_answered()`. The core learns of an open only by its answer, so the model states `opened` and `openedLate` have no counterpart. The fake Mac has them. | `an_input_that_never_opens_is_missing_from_the_start()` |
| `OpenTimeout`, `CloseTimeout`, `DrainTimeout`, `SpeechTimeout` | `deadline()` | `quit_does_not_wait_for_a_stuck_disk()` |
| `CloseDone` | `apply()`, event `Closed` | |
| `CaptureReady`, `AbortPreparation`, `NotStarted` | `advance_preparation()`, `record()`, `not_started()` | |
| `AttemptCancelled` | `advance()` | `nothing_starts_after_the_mac_slept()` |
| `Stop` | `stop()`, `end_capture()`. Sleep is `LoseInput` for each open input and then `Stop`. Quit is `Stop`. | `one_stop_shuts_the_gates_and_asks_every_input_to_close()` |
| `AcceptFrame` | The gate of the audio path, outside the lock. The coordinator decides when it opens and closes. | |
| `LoseInput` | `lose_input()` | `a_lost_input_is_a_gap_and_the_meeting_goes_on()` |
| `BeginCommit`, `CommitLands`, `LateCommitFails`, `CommitFrame` | The store. `apply()` counts `Committed`, and `end_commits()` ends new commits. The last name is the single step that the first three replace. | |
| `WriteFails` | `write_failed()` | `the_store_learns_why_a_recording_ended()` |
| `SpeechEnds` | `apply()`, event `SpeechEnded`. The store sees whether the words are complete. | |
| `Finalize` | `finalize_when_ready()` decides when, and whether the save can be complete. The store reads its own offsets. | |
| `ShowOutcome` | `finalized()` | `a_saved_meeting_reports_its_length_until_it_is_acknowledged()` |
| `RequestSwitch` | `request_switch()` | |
| `CancelSwitch` | `apply()`, event `KeepRecording` | |
| `PreflightBlocked`, `PreflightReady`, `RecheckBlocked`, `RecheckReady` | `destination_checked()` | `a_blocked_switch_names_its_destination_and_keeps_recording()`, `a_destination_that_fails_the_second_check_leaves_the_saved_outcome()` |
| `DestinationLost`, `StaleCheckReply` | `destination_checked()`. A lost destination shows in the answer of the check. An old answer matches no pending operation. | |

One call to `apply()` can take several steps of the model, for example the last close and the final save that it allows. The deadline of the check also bounds the first save. The model only assumes that this save ends.

## Properties

`session/tests/properties.rs` checks each one under the same name. The four that say that something ends, and `QuitEnds`, are checked in `session/tests/world.rs`.

| Property | Enforced by | Planted faults |
| --- | --- | --- |
| `TypeOK` | Rust types | None. The compiler checks it. |
| `OneCapture` | `advance_preparation()` | `LateOpenNotAwaited`, `UnconfirmedCloseIgnored` |
| `StartWaitsForCurrent` | `can_start()` | `CompetingStartAdmitted` |
| `NewSessionNeedsClosedInputs` | `can_start()`, `destination_checked()` | `PossiblyOpenIgnored` |
| `FreshIdentity` | `begin()`, `current_note()`. The store allocates the stored IDs. | `ResumeReusesSession`, `SwitchKeepsNote` |
| `NoInheritedGrant` | No grant exists yet. The test requires the confirmed setup and stops compiling when the setup gains a field. | `GrantInherited`, with the setup in place of a grant |
| `SetupSavedFirst` | `advance_preparation()` | `InputsBeforeSetup` |
| `HandleUsedOnce` | `open_answered()` | `LateAnswerAccepted` |
| `LateOpenNeverRecords` | `open_answered()` | `LateOpenAccepted`, `CloseWaitsForSpeech` |
| `RecordingStartsAnswered` | `advance_preparation()` | `RecordingBeforeAnswers` |
| `SwitchNeedsEveryInput` | `advance_preparation()` | `SwitchStartsPartly` |
| `StartUsesRemainingInput` | `advance_preparation()` | `StartGivesUpOnOneInput` |
| `LifecycleFollowsDiagram` | `advance()`, `advance_preparation()` | `FailureReportedEarly` |
| `NoFrameAfterCutoff` | `record()`, the gate | `FrameAfterCutoff` |
| `CutoffIsFrozen` | `cut_off()` | `StopNeverCutsOff`, `SwitchNeverCutsOff` |
| `StopCancelsPendingStart` | `stop()` | `StopIgnoredWhileSaving`, `SleepKeepsSwitch` |
| `RecordingCanSave` | `write_failed()` | `WriteFailureKeepsRecording` |
| `GapIsNotIncomplete` | `lose_input()`, `end_capture()` | `GapMarksIncomplete`, `GapEndsRecording`, `GapSpoilsMeetingAtStop`, `GapSpoilsMeetingAtSwitch`, `CloseTimeoutSpoilsMeeting`, `LateAnswerSpoilsMeeting`, `DrainIgnoresSavedAudio`, `MissingWordsMarkIncomplete` |
| `SpeechRunsWhileRecording` | `end_capture()` sets the deadline. | `SpeechTimeoutWhileRecording` |
| `SpeechEndsWithCommits` | `finalize_when_ready()`, `awaits_words()` | `SpeechOutlivesCommits` |
| `SaveWaitsForSpeech` | `finalize_when_ready()` | `FinalizeBeforeSpeech` |
| `LateWordsIgnored` | `deadline()` tells the runtime to take no more words. | `LateWordsAccepted` |
| `MissingWordsStayMissing` | `deadline()`, `finalized()` | `LateSpeechEndAccepted` |
| `ResultsStayApart` | `finalized()` | `IncompleteShownAsWordsMissing` |
| `IndicatorIsHonest` | `publish()`, computed from the inputs each time | `IndicatorOffAtDeadline`, `CauseForgotten`, `OverloadsForgotten`, `SoundForgotten`, `AccessForgotten`, `ReturnForgotten` |
| `StoreReportsTruth` | `finalize_when_ready()`, `end_commits()`. The store tests cover the other half. | `CommitAfterDeadline`, `LateCommitCompletesMeeting`, `FinalizeBeforeDrained`, `DrainAfterFailedWrite` |
| `IncompleteStaysIncomplete` | `finalize_when_ready()`. Only `end_commits()` and `lose_input()` set the mark, and nothing clears it. | `CommitClearsIncomplete`, `SpeechClearsIncomplete` |
| `SavedIsComplete` | `finalized()` | `PartialShownAsSaved`, `MissingWordsShownAsSaved` |
| `OutcomeMatchesStore` | `finalized()` | `RecoverableDataHidden`, `RecoveryPromisedWithoutData`, `LateCommitIgnored`, `LaterOutcomeAcknowledged`, `MissingAudioNotTold`, `MissingWordsShownAsIncomplete` |
| `FinishedSessionIsFinal` | `finalized()`, and no event reaches an ended session | `LateCloseSpoilsNote` |
| `SwitchKeepsItsOrder` | `request_switch()` | `CompetingSwitchAdmitted` |
| `CheckOnlyWhileRecording` | `request_switch()`, `drop_unready_switch()` | `SwitchWhilePreparing`, `FaultKeepsSwitch` |
| `BlockedSwitchKeepsRecording` | `destination_checked()` | `BlockedSwitchStops`, `StaleCheckAccepted`, `FolderSwitchUnchecked` |
| `SwitchDroppedForAReason` | `finalized()` | `SwitchDroppedAfterSave`, `MissingWordsBlockSwitch` |
| `DestinationWaitsForSave` | `finalized()` | `SwitchBeforeSave`, `SwitchAfterPartialSave` |
| `DestinationRechecked` | `destination_checked()` | `RecheckSkipped` |
| `PreparingEnds` | `deadline()`, `advance_preparation()` | `NoOpenDeadline`, `NoInputHangs` |
| `StopTerminates` | `deadline()`, `settled()` | `NoDrainDeadline`, `StopWaitsForClose`, `NoSpeechDeadline` |
| `SwitchEnds` | `destination_checked()` | `OpenInputHangsCheck` |
| `InputsEventuallyClose` | `open_answered()` | `LateOpenLeaked` |

These rules have no counterpart in the model:

| Property | Rule | Planted faults |
| --- | --- | --- |
| `RequestsHaveDeadlines` | Each check, open, close and drain sets its own fixed deadline. So does the wait for the last words, which is shorter at a switch. The test repeats the limits. | `CloseWithoutDeadline`, `CloseLimitChanged`, `SwitchWaitsForWords` |
| `EveryChangeIsPublished` | Clients get each change once, with the next revision. | `ChangeNotPublished` |
| `ProblemIsExplained` | The state shows exactly the message that fits: first an input that may be open, then a failed Start or refused switch with its reason, then a missing input. A message goes only once the user could see it. | `FailedStartUnexplained`, `LostInputHidesBlockedSwitch`, `WrongReasonShown`, `SleepLeavesMessage`, `HiddenMessageAcknowledged`, `LaterMessageAcknowledged`, `RefusalEndsWithMeeting` |
| `ConfirmedSetupIsUsed` | Only the inputs that the user selected are checked, and only the destination that they confirmed. The state shows their titles. | `UnselectedInputChecked`, `OtherDestinationRechecked` |
| `RecordedEndIsTrue` | The store and the user get the times at which the recording began and ended, and the store gets the reason. | `WrongEndTime` |
| `PanelFollowsMeeting` | The panel stays with its meeting until the outcome is acknowledged. A switch keeps a manual Hide. | `HideLostAtSwitch`, `PanelLeftOpen` |
| `EmptyAttemptLeavesNothing` | An attempt that never recorded is removed from the store, also when its setup was saved after Stop. | `LateSetupKept` |
| `QuitWaitsForSave` | The app is told to quit once: after each input that answered its open is closed or past its close deadline, and after the save, or its drain deadline and the wait for speech. An open without an answer does not delay it, because the end of the process releases that input. | `QuitWithoutSaving`, `QuitWithoutWords` |
| `QuitEnds` | A silent input or a stuck store never keeps the app from quitting, also without a Stop before. | `QuitWaitsForSilentInput` |

## Change the coordinator

If a patch no longer applies, plant the same fault in the current code and replace the patch. Its first line names the property and its second says what breaks. Add a patch for each new rule.
