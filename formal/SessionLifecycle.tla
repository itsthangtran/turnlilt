-------------------------- MODULE SessionLifecycle --------------------------
(***************************************************************************)
(* Design model of the session coordinator described in                    *)
(* docs/architecture/session-lifecycle.md. A pass says that the documented *)
(* rules agree with each other within the bounds below. It says nothing    *)
(* about code. core/mutations/README.md maps the model to the Rust code.   *)
(*                                                                         *)
(* Run it with `node scripts/check-formal.mjs`. Action by action sources,  *)
(* bounds and assumptions are in                                           *)
(* .claude/skills/verify-session-model/SKILL.md.                           *)
(*                                                                         *)
(* Write one condition or effect per line inside actions. The --mutate     *)
(* option of the script edits them one at a time.                          *)
(***************************************************************************)
EXTENDS Integers, FiniteSets, TLC

CONSTANTS
  Inputs,        \* The selected inputs, for example {"mic", "system"}
  MaxSessions,   \* Sessions that one run may start
  MaxFrames,     \* Frames that one input may have accepted
  Fault          \* "none" is the design. Any other name breaks one rule.

VARIABLES
  n,         \* Number of the newest session. 0 before the first Start.
  st,        \* st[s]: lifecycle state
  kind,      \* kind[s]: the action that created the session
  sid,       \* sid[s]: stable session ID
  note,      \* note[s]: ID of the note that holds the session
  grant,     \* grant[s]: session whose review approved the text grant
  setup,     \* setup[s]: checks passed and the setup is committed
  dev,       \* dev[s][i]: the native input handle
  acc,       \* acc[s][i]: offset of the last accepted frame
  cut,       \* cut[s][i]: frozen offset, or NoCut while the gate is open
  com,       \* com[s][i]: offset of the last committed frame
  req,       \* req[s][i]: offset that the running commit covers, or com[s][i] when none runs
  save,      \* save[s]: what the store has really done
  bad,       \* bad[s]: preparation is aborted, or the audio is incomplete
  speech,    \* speech[s]: what is known of the words up to the cutoffs
  lamp,      \* The capture indicator that the core last asked for
  sw,        \* The pending Switch Meeting or Folder switch
  swKind,    \* Which of the two it is
  destOk,    \* The destination would pass its check at this moment
  stale,     \* A check reply from a cancelled switch is still on its way
  userStop   \* The user pressed Stop and has not started anything since

idVars     == <<n, kind, sid, note, grant>>
capVars    == <<setup, acc, cut, com, req, save, bad, speech>>
switchVars == <<sw, swKind, destOk, stale>>
vars       == <<idVars, st, dev, capVars, lamp, switchVars, userStop>>

\* No rule tells one input from another, so the checker may treat them as equal.
AnyInput == Permutations(Inputs)

Sessions == 1..MaxSessions
NoCut    == -1
Terminal == {"Cancelled", "Saved", "WordsMissing", "Recoverable", "Failed"}
Live     == {"Preparing", "Recording"}
Kept     == {"Saved", "WordsMissing", "Recoverable"}
Switched == {"folder", "meeting"}

(* Handle states:                                                          *)
(*   none         never requested                                          *)
(*   opening      requested, no result yet                                 *)
(*   opened       open in the OS, result not yet seen by the core          *)
(*   open         result accepted                                          *)
(*   closing      core asked the OS to close                               *)
(*   closed       released                                                 *)
(*   failed       the open failed                                          *)
(*   unanswered   the open deadline passed without a result                *)
(*   openedLate   opened after that deadline, result not yet seen          *)
(*   unconfirmed  the close deadline passed without a result               *)
HandleStates == {"none", "opening", "opened", "open", "closing", "closed", "failed",
                 "unanswered", "openedLate", "unconfirmed"}

TypeOK ==
  /\ n \in 0..MaxSessions
  /\ st \in [Sessions -> {"None", "Stopping"} \cup Live \cup Terminal]
  /\ kind \in [Sessions -> {"none", "start", "resume"} \cup Switched]
  /\ \A s \in Sessions : s <= n <=> st[s] # "None"
  /\ \A s \in Sessions : s <= n <=> kind[s] # "none"
  /\ sid \in [Sessions -> 0..MaxSessions]
  /\ note \in [Sessions -> 0..MaxSessions]
  /\ grant \in [Sessions -> 0..MaxSessions]
  /\ setup \in [Sessions -> BOOLEAN]
  /\ dev \in [Sessions -> [Inputs -> HandleStates]]
  /\ acc \in [Sessions -> [Inputs -> 0..MaxFrames]]
  /\ cut \in [Sessions -> [Inputs -> {NoCut} \cup 0..MaxFrames]]
  /\ req \in [Sessions -> [Inputs -> 0..MaxFrames]]
  /\ \A s \in Sessions, i \in Inputs : com[s][i] \in 0..req[s][i] /\ req[s][i] <= acc[s][i]
  /\ save \in [Sessions -> {"none", "pending", "expired", "writeFailed", "complete", "wordsMissing", "partial",
                           "failed"}]
  /\ bad \in [Sessions -> BOOLEAN]
  /\ speech \in [Sessions -> {"none", "running", "complete", "missing"}]
  /\ \A s \in Sessions : speech[s] = "none" <=> save[s] = "none"
  /\ lamp \in BOOLEAN
  /\ sw \in {"none", "preflight", "finish", "recheck"}
  /\ swKind \in {"none"} \cup Switched
  /\ destOk \in BOOLEAN
  /\ sw = "none" => swKind = "none" /\ destOk
  /\ sw # "none" => swKind # "none"
  /\ stale \in BOOLEAN
  /\ userStop \in BOOLEAN

Init ==
  /\ n = 0
  /\ st = [s \in Sessions |-> "None"]
  /\ kind = [s \in Sessions |-> "none"]
  /\ sid = [s \in Sessions |-> 0]
  /\ note = [s \in Sessions |-> 0]
  /\ grant = [s \in Sessions |-> 0]
  /\ setup = [s \in Sessions |-> FALSE]
  /\ dev = [s \in Sessions |-> [i \in Inputs |-> "none"]]
  /\ acc = [s \in Sessions |-> [i \in Inputs |-> 0]]
  /\ cut = [s \in Sessions |-> [i \in Inputs |-> NoCut]]
  /\ com = [s \in Sessions |-> [i \in Inputs |-> 0]]
  /\ req = [s \in Sessions |-> [i \in Inputs |-> 0]]
  /\ save = [s \in Sessions |-> "none"]
  /\ bad = [s \in Sessions |-> FALSE]
  /\ speech = [s \in Sessions |-> "none"]
  /\ lamp = FALSE
  /\ sw = "none"
  /\ swKind = "none"
  /\ destOk = TRUE
  /\ stale = FALSE
  /\ userStop = FALSE

---------------------------------------------------------------------------
Current == IF n = 0 THEN "None" ELSE st[n]

(* Helpers for the actions. The properties do not use them, except in      *)
(* reachability claims, so that a mistake here cannot hide itself.         *)

MaybeOpen  == {"unanswered", "openedLate", "unconfirmed"}
KnownOpen  == {"open", "closing"} \cup MaybeOpen
Unresolved == {"opening", "opened"} \cup KnownOpen

Active == Current \in Live \cup {"Stopping"}

\* Every input that the core uses is closed or has passed its close deadline.
InputsSettled(s) == \A i \in Inputs : dev[s][i] \notin {"open", "closing"}

\* The OS did not answer in time, so an input may be open. No new session may start.
PossiblyOpen == \E s \in Sessions, i \in Inputs : dev[s][i] \in MaybeOpen

\* No earlier session has an input that is open or could still open.
EarlierInputsResolved(s) ==
  \A t \in 1..(s - 1) : \A i \in Inputs : dev[t][i] \notin Unresolved

\* The core knows of an input, other than this one, that is or may be open.
OthersKnownOpen(s, i) ==
  \E t \in Sessions, j \in Inputs : <<t, j>> # <<s, i>> /\ dev[t][j] \in KnownOpen

\* Start and Resume go on without a failed input. A switch needs every selected input,
\* because the user confirmed the displayed setup.
NeedsEveryInput(s) ==
  \/ kind[s] \in Switched /\ Fault # "SwitchStartsPartly"
  \/ kind[s] \notin Switched /\ Fault = "StartGivesUpOnOneInput"

---------------------------------------------------------------------------
(* Actions *)

AfterClose(s) == [i \in Inputs |-> IF dev[s][i] = "open" THEN "closing" ELSE dev[s][i]]

CloseOpenInputs(s) ==
  /\ IF Fault = "CloseWaitsForSpeech" /\ speech[s] = "running"
     THEN UNCHANGED dev
     ELSE dev' = [dev EXCEPT ![s] = AfterClose(s)]

\* Close the gate: freeze the last accepted offset of each source. An offset that is already
\* frozen does not change, because the gate accepted nothing since.
FreezeOffsets(s) ==
  /\ cut' = [cut EXCEPT ![s] = acc[s]]

\* Forget the pending switch. If its check was running, a late reply can still arrive.
DropSwitch ==
  /\ sw' = "none"
  /\ swKind' = "none"
  /\ destOk' = TRUE
  /\ stale' = (stale \/ sw \in {"preflight", "recheck"})

SwitchAnswered ==
  /\ sw' = "none"
  /\ swKind' = "none"
  /\ destOk' = TRUE
  /\ UNCHANGED stale

\* Allocate a session in Preparing. noteId is the note that will hold it.
\* The user approves a text grant for every session, which is the case with most to leak.
Begin(k, noteId) ==
  /\ n < MaxSessions
  /\ n' = n + 1
  /\ st' = [st EXCEPT ![n + 1] = "Preparing"]
  /\ kind' = [kind EXCEPT ![n + 1] = k]
  /\ sid' = [sid EXCEPT ![n + 1] = IF Fault = "ResumeReusesSession" /\ k = "resume"
                                   THEN sid[n] ELSE n + 1]
  /\ note' = [note EXCEPT ![n + 1] = noteId]
  /\ grant' = [grant EXCEPT ![n + 1] = IF Fault = "GrantInherited" /\ k \in {"resume", "folder"}
                                       THEN grant[n] ELSE n + 1]
  /\ UNCHANGED <<dev, capVars, lamp>>

(* User actions. A repeated or competing Start, Resume or switch that the  *)
(* design ignores changes nothing, so it appears here as a guard.          *)

MayStart ==
  /\ sw = "none"
  /\ ~Active \/ (Fault = "CompetingStartAdmitted" /\ Current # "Preparing")
  /\ ~PossiblyOpen \/ Fault = "PossiblyOpenIgnored"

Start ==
  /\ MayStart
  /\ Begin("start", n + 1)
  /\ userStop' = FALSE
  /\ UNCHANGED switchVars

Resume ==
  /\ MayStart
  /\ \E t \in 1..n :
       /\ st[t] \in Kept
       /\ Begin("resume", note[t])
  /\ userStop' = FALSE
  /\ UNCHANGED switchVars

\* Switch Meeting or a Folder switch. DestinationLost can block it before the check.
RequestSwitch ==
  /\ Current = "Recording" \/ (Fault = "SwitchWhilePreparing" /\ Current = "Preparing")
  /\ sw = "none" \/ (Fault = "CompetingSwitchAdmitted" /\ sw = "preflight")
  /\ n < MaxSessions
  /\ sw' = "preflight"
  /\ swKind' \in Switched
  /\ destOk' = TRUE
  /\ UNCHANGED <<idVars, st, dev, capVars, lamp, stale, userStop>>

\* Keep Recording or dismissal while the destination is being checked.
CancelSwitch ==
  /\ sw = "preflight"
  /\ DropSwitch
  /\ UNCHANGED <<idVars, st, dev, capVars, lamp, userStop>>

\* Possible at any time. Repeating it changes nothing.
Stop ==
  /\ userStop' = TRUE
  /\ IF Fault = "StopIgnoredWhileSaving" /\ sw = "finish"
     THEN UNCHANGED switchVars
     ELSE DropSwitch
  /\ IF Current \in Live
     THEN /\ st' = [st EXCEPT ![n] = "Stopping"]
          /\ CloseOpenInputs(n)
          /\ IF Fault = "StopNeverCutsOff" THEN UNCHANGED cut ELSE FreezeOffsets(n)
          /\ bad' = IF Fault = "GapSpoilsMeetingAtStop" /\ st[n] = "Recording"
                    THEN [bad EXCEPT ![n] = @ \/ \E i \in Inputs : dev[n][i] # "open"] ELSE bad
     ELSE UNCHANGED <<st, dev, cut, bad>>
  /\ UNCHANGED <<idVars, speech, setup, acc, com, req, save, lamp>>

(* Preparation *)

\* All checks passed and the setup is committed.
SetupCommitted(s) ==
  /\ st[s] = "Preparing"
  /\ setup' = [setup EXCEPT ![s] = TRUE]
  /\ UNCHANGED <<idVars, speech, st, dev, acc, cut, com, req, save, bad, lamp, switchVars, userStop>>

\* Denied permission, missing Space or a failed setup write.
SetupBlocked(s) ==
  /\ st[s] = "Preparing"
  /\ ~setup[s]
  /\ st' = [st EXCEPT ![s] = "Failed"]
  /\ IF Fault = "InputsBeforeSetup" THEN CloseOpenInputs(s) ELSE UNCHANGED dev
  /\ UNCHANGED <<idVars, capVars, lamp, switchVars, userStop>>

\* Wait in Preparing until every earlier open is answered and its handle closed.
OpenInputs(s) ==
  /\ st[s] = "Preparing"
  /\ setup[s] \/ Fault = "InputsBeforeSetup"
  /\ \A i \in Inputs : dev[s][i] = "none"
  /\ \/ EarlierInputsResolved(s)
     \/ Fault = "LateOpenNotAwaited" /\ ~PossiblyOpen /\ \A t \in 1..(s - 1) : InputsSettled(t)
     \/ Fault = "UnconfirmedCloseIgnored" /\ \A t \in 1..(s - 1), i \in Inputs :
                                               dev[t][i] \in {"none", "failed", "closed", "unconfirmed"}
  /\ dev' = [dev EXCEPT ![s] = [i \in Inputs |-> "opening"]]
  /\ UNCHANGED <<idVars, st, capVars, lamp, switchVars, userStop>>

\* An earlier input may be open, so a session that waits for it ends.
WaitingStartBlocked(s) ==
  /\ st[s] = "Preparing"
  /\ PossiblyOpen
  /\ \A i \in Inputs : dev[s][i] = "none"
  /\ st' = [st EXCEPT ![s] = "Failed"]
  /\ UNCHANGED <<idVars, dev, capVars, lamp, switchVars, userStop>>

\* The OS answers an open request in time, late or never.
OsOpens(s, i) ==
  /\ dev[s][i] \in {"opening", "unanswered"}
  /\ dev' = [dev EXCEPT ![s][i] = IF @ = "opening" THEN "opened" ELSE "openedLate"]
  /\ UNCHANGED <<idVars, st, capVars, lamp, switchVars, userStop>>

OsOpenFails(s, i) ==
  /\ dev[s][i] \in {"opening", "unanswered"}
  /\ dev' = [dev EXCEPT ![s][i] = "failed"]
  /\ lamp' = OthersKnownOpen(s, i)
  /\ UNCHANGED <<idVars, st, capVars, switchVars, userStop>>

\* At its deadline an open counts as failed, and as possibly open until the OS answers.
OpenTimeout(s, i) ==
  /\ Fault # "NoOpenDeadline"
  /\ dev[s][i] = "opening"
  /\ dev' = [dev EXCEPT ![s][i] = "unanswered"]
  /\ lamp' = TRUE
  /\ UNCHANGED <<idVars, st, capVars, switchVars, userStop>>

\* The core sees a successful open. It accepts it only in time and only for the session
\* that is still preparing.
OpenResult(s, i) ==
  LET wanted == /\ dev[s][i] = "opened" \/ Fault = "LateAnswerAccepted"
                /\ st[s] = "Preparing"
                /\ ~bad[s]
  IN
  /\ dev[s][i] \in {"opened", "openedLate"}
  /\ wanted \/ Fault # "LateOpenLeaked"
  /\ dev' = [dev EXCEPT ![s][i] = IF wanted \/ (Fault = "LateOpenAccepted" /\ @ = "opened")
                                  THEN "open" ELSE "closing"]
  /\ lamp' = TRUE
  /\ bad' = IF Fault = "LateAnswerSpoilsMeeting" /\ st[s] = "Recording"
            THEN [bad EXCEPT ![s] = TRUE] ELSE bad
  /\ UNCHANGED <<idVars, speech, st, setup, acc, cut, com, req, save, switchVars, userStop>>

\* The second case never arises in the design. It lets the fault LateOpenAccepted clean up.
AwaitsClose(s, i) ==
  \/ dev[s][i] = "closing"
  \/ Fault = "LateOpenAccepted" /\ dev[s][i] = "open" /\ st[s] \notin Live

\* The OS confirms a close in time, late or never.
CloseDone(s, i) ==
  /\ AwaitsClose(s, i) \/ dev[s][i] = "unconfirmed"
  /\ dev' = [dev EXCEPT ![s][i] = "closed"]
  /\ lamp' = OthersKnownOpen(s, i)
  /\ bad' = IF Fault = "LateCloseSpoilsNote" /\ st[s] \in Terminal
            THEN [bad EXCEPT ![s] = TRUE] ELSE bad
  /\ UNCHANGED <<idVars, speech, st, setup, acc, cut, com, req, save, switchVars, userStop>>

CloseTimeout(s, i) ==
  /\ AwaitsClose(s, i)
  /\ dev' = [dev EXCEPT ![s][i] = "unconfirmed"]
  /\ lamp' = (lamp /\ Fault # "IndicatorOffAtDeadline")
  /\ bad' = IF Fault = "CloseTimeoutSpoilsMeeting" /\ st[s] = "Recording"
            THEN [bad EXCEPT ![s] = TRUE] ELSE bad
  /\ UNCHANGED <<idVars, speech, st, setup, acc, cut, com, req, save, switchVars, userStop>>

\* Every request is answered or has timed out, and enough inputs are open. An input that is
\* not open gets its cutoff now.
CaptureReady(s) ==
  /\ st[s] = "Preparing"
  /\ \A i \in Inputs : dev[s][i] \notin {"opening", "opened"} \/ Fault = "RecordingBeforeAnswers"
  /\ \E i \in Inputs : dev[s][i] = "open"
  /\ NeedsEveryInput(s) => \A i \in Inputs : dev[s][i] = "open"
  /\ st' = [st EXCEPT ![s] = "Recording"]
  /\ save' = [save EXCEPT ![s] = "pending"]
  /\ cut' = [cut EXCEPT ![s] = [i \in Inputs |-> IF dev[s][i] = "open" THEN NoCut ELSE 0]]
  /\ speech' = [speech EXCEPT ![s] = "running"]
  /\ UNCHANGED <<idVars, setup, dev, acc, com, req, bad, lamp, switchVars, userStop>>

\* No input is left, or a switch destination lost one.
AbortPreparation(s) ==
  LET lost == {i \in Inputs : dev[s][i] \notin {"none", "opening", "opened", "open"}} IN
  /\ st[s] = "Preparing"
  /\ \/ lost = Inputs /\ Fault # "NoInputHangs"
     \/ lost # {} /\ NeedsEveryInput(s)
  /\ bad' = [bad EXCEPT ![s] = TRUE]
  /\ CloseOpenInputs(s)
  /\ UNCHANGED <<idVars, speech, st, setup, acc, cut, com, req, save, lamp, switchVars, userStop>>

NotStarted(s) ==
  /\ st[s] = "Preparing"
  /\ bad[s]
  /\ InputsSettled(s) \/ Fault = "FailureReportedEarly"
  /\ st' = [st EXCEPT ![s] = "Failed"]
  /\ UNCHANGED <<idVars, dev, capVars, lamp, switchVars, userStop>>

(* Recording *)

\* A frame reaches the core, also from an input that should have closed. Frames that the
\* gate rejects change nothing.
AcceptFrame(s, i) ==
  /\ dev[s][i] \in {"open", "closing", "unconfirmed"}
  /\ save[s] = "pending"
  /\ acc[s][i] < MaxFrames
  /\ cut[s][i] = NoCut \/ Fault = "FrameAfterCutoff"
  /\ acc' = [acc EXCEPT ![s][i] = @ + 1]
  /\ UNCHANGED <<idVars, speech, st, setup, dev, cut, com, req, save, bad, lamp, switchVars, userStop>>

\* Leave Recording because of a fault. A switch that was still being checked is dropped.
EndCapture(s) ==
  /\ st' = [st EXCEPT ![s] = "Stopping"]
  /\ bad' = [bad EXCEPT ![s] = TRUE]
  /\ FreezeOffsets(s)
  /\ IF sw = "preflight" /\ Fault # "FaultKeepsSwitch"
     THEN DropSwitch
     ELSE UNCHANGED switchVars

\* An input ends by itself. Losing one leaves a gap and the meeting can still be Saved.
\* Losing the last one ends the capture as incomplete. A microphone that is away and may come back is
\* not lost: it stays "open" and accepts no frame.
LoseInput(s, i) ==
  /\ dev[s][i] = "open"
  /\ dev' = [dev EXCEPT ![s] = [j \in Inputs |->
       IF j = i \/ (Fault = "GapEndsRecording" /\ dev[s][j] = "open") THEN "closing" ELSE dev[s][j]]]
  /\ IF st[s] = "Preparing"
     THEN UNCHANGED <<st, cut, bad, switchVars>>
     ELSE IF Fault # "GapEndsRecording" /\ \E j \in Inputs \ {i} : dev[s][j] = "open"
          THEN /\ cut' = [cut EXCEPT ![s][i] = acc[s][i]]
               /\ bad' = IF Fault = "GapMarksIncomplete" THEN [bad EXCEPT ![s] = TRUE] ELSE bad
               /\ UNCHANGED <<st, switchVars>>
          ELSE EndCapture(s)
  /\ UNCHANGED <<idVars, speech, setup, acc, com, req, save, lamp, userStop>>

(* Saving *)

\* Start one transaction for the accepted frames of some inputs. Used while recording and in
\* the drain. The store runs one at a time.
BeginCommit(s, some) ==
  /\ save[s] = "pending" \/ (Fault = "CommitAfterDeadline" /\ save[s] = "expired")
  /\ req[s] = com[s]
  /\ req' = [req EXCEPT ![s] = [i \in Inputs |-> IF i \in some THEN acc[s][i] ELSE @[i]]]
  /\ UNCHANGED <<idVars, speech, st, setup, dev, acc, cut, com, save, bad, lamp, switchVars, userStop>>

\* The running commit ends well. It may have begun before the drain deadline and end after it.
CommitLands(s) ==
  /\ req[s] # com[s]
  /\ com' = [com EXCEPT ![s] = req[s]]
  /\ bad' = IF \/ Fault = "LateCommitCompletesMeeting" /\ save[s] = "expired" /\ req[s] = acc[s]
               \/ Fault = "CommitClearsIncomplete" /\ save[s] = "pending"
            THEN [bad EXCEPT ![s] = FALSE] ELSE bad
  /\ UNCHANGED <<idVars, speech, st, setup, dev, acc, cut, req, save, lamp, switchVars, userStop>>

\* The running commit fails after the drain deadline. The capture is already over.
LateCommitFails(s) ==
  /\ save[s] = "expired"
  /\ req[s] # com[s]
  /\ req' = [req EXCEPT ![s] = com[s]]
  /\ UNCHANGED <<idVars, speech, st, setup, dev, acc, cut, com, save, bad, lamp, switchVars, userStop>>

\* Only for the fault CloseWaitsForSpeech, which leaves the inputs open until speech has ended.
CloseAfterSpeech(s) ==
  dev' = IF Fault = "CloseWaitsForSpeech" THEN [dev EXCEPT ![s] = AfterClose(s)] ELSE dev

\* No further commit begins, so words that are not stored yet are missing too.
EndSpeech(s) ==
  /\ speech' = [speech EXCEPT ![s] = IF @ = "running" /\ Fault # "SpeechOutlivesCommits" THEN "missing" ELSE @]

\* Stops the capture if it is still running. A running commit is the write that failed.
WriteFails(s) ==
  /\ save[s] = "pending"
  /\ save' = [save EXCEPT ![s] = "writeFailed"]
  /\ req' = [req EXCEPT ![s] = com[s]]
  /\ EndSpeech(s)
  /\ IF Fault = "WriteFailureKeepsRecording"
     THEN UNCHANGED <<st, dev, cut, switchVars>> /\ bad' = [bad EXCEPT ![s] = TRUE]
     ELSE /\ dev' = [dev EXCEPT ![s] = AfterClose(s)]
          /\ EndCapture(s)
  /\ UNCHANGED <<idVars, setup, acc, com, lamp, userStop>>

\* No further commit begins. One that is already running can still land. If all audio is
\* committed, the deadline changes nothing and the last words can still be stored.
DrainTimeout(s) ==
  /\ Fault # "NoDrainDeadline"
  /\ st[s] = "Stopping"
  /\ save[s] = "pending"
  /\ com[s] # acc[s] \/ Fault = "DrainIgnoresSavedAudio"
  /\ EndSpeech(s)
  /\ save' = [save EXCEPT ![s] = "expired"]
  /\ bad' = [bad EXCEPT ![s] = TRUE]
  /\ CloseAfterSpeech(s)
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, req, lamp, switchVars, userStop>>

(* Speech. It runs beside the capture. Its words never hold up an input. While it runs, the *)
(* transcript takes words. That changes nothing else, so it has no action here.             *)

\* Speech has reached the cutoffs and says whether it has every word. Words or an answer that
\* come after speech has ended change nothing. With LateWordsAccepted they open the
\* transcript of an incomplete meeting again.
SpeechEnds(s, result) ==
  /\ st[s] = "Stopping"
  /\ \/ speech[s] = "running"
     \/ Fault = "LateSpeechEndAccepted" /\ speech[s] = "missing" /\ save[s] = "pending"
     \/ Fault = "LateWordsAccepted" /\ speech[s] = "complete" /\ save[s] = "partial"
  /\ speech' = [speech EXCEPT ![s] = IF Fault = "LateWordsAccepted" /\ @ # "running"
                                     THEN "running" ELSE result]
  /\ bad' = IF Fault = "SpeechClearsIncomplete" /\ result = "complete"
            THEN [bad EXCEPT ![s] = FALSE] ELSE bad
  /\ CloseAfterSpeech(s)
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, req, save, lamp, switchVars, userStop>>

\* The engine is stuck or too slow. The words that are not final by now are missing.
SpeechTimeout(s) ==
  /\ Fault # "NoSpeechDeadline"
  /\ st[s] = "Stopping" \/ (Fault = "SpeechTimeoutWhileRecording" /\ st[s] = "Recording")
  /\ speech[s] = "running"
  /\ speech' = [speech EXCEPT ![s] = "missing"]
  /\ bad' = IF Fault = "MissingWordsMarkIncomplete" THEN [bad EXCEPT ![s] = TRUE] ELSE bad
  /\ CloseAfterSpeech(s)
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, req, save, lamp, switchVars, userStop>>

(* The outcome *)

\* The store finishes the transcript and media status in one transaction, after a running
\* commit and speech have ended. An unconfirmed close does not hold it up.
Finalize(s) ==
  /\ st[s] = "Stopping"
  /\ InputsSettled(s)
  /\ Fault = "StopWaitsForClose" => \A i \in Inputs : dev[s][i] # "unconfirmed"
  /\ req[s] = com[s] \/ Fault = "LateCommitIgnored"
  /\ \/ save[s] \in {"expired", "writeFailed"}
     \/ save[s] = "pending" /\ com[s] = acc[s]
  /\ speech[s] # "running" \/ (Fault = "FinalizeBeforeSpeech" /\ bad[s])
  /\ save' = [save EXCEPT ![s] =
       IF (save[s] = "pending" \/ Fault = "LateCommitCompletesMeeting") /\ ~bad[s]
       THEN IF speech[s] = "missing" THEN "wordsMissing" ELSE "complete"
       ELSE IF (\E i \in Inputs : com[s][i] > 0) \/ Fault = "RecoveryPromisedWithoutData"
            THEN "partial" ELSE "failed"]
  /\ UNCHANGED <<idVars, speech, st, setup, dev, acc, cut, com, req, bad, lamp, switchVars, userStop>>

\* The session receives the outcome. A pending switch goes on only after all audio is saved
\* and every input is closed. Missing words alone do not stop it.
ShowOutcome(s) ==
  /\ st[s] = "Stopping"
  /\ save[s] \in {"complete", "wordsMissing", "partial", "failed"}
  /\ st' = [st EXCEPT ![s] =
       IF \/ save[s] = "complete"
          \/ Fault = "PartialShownAsSaved" /\ save[s] = "partial"
          \/ Fault = "MissingWordsShownAsSaved" /\ save[s] = "wordsMissing"
       THEN "Saved"
       ELSE IF \/ save[s] = "wordsMissing" /\ Fault # "MissingWordsShownAsIncomplete"
               \/ Fault = "IncompleteShownAsWordsMissing" /\ save[s] = "partial"
       THEN "WordsMissing"
       ELSE IF save[s] # "failed" /\ Fault # "RecoverableDataHidden" THEN "Recoverable" ELSE "Failed"]
  /\ IF sw = "finish"
     THEN IF /\ ~PossiblyOpen
             /\ \/ save[s] = "complete"
                \/ save[s] = "wordsMissing" /\ Fault # "MissingWordsBlockSwitch"
                \/ Fault = "SwitchAfterPartialSave" /\ save[s] = "partial"
             /\ Fault # "SwitchDroppedAfterSave"
          THEN /\ sw' = "recheck"
               /\ UNCHANGED <<swKind, destOk, stale>>
          ELSE DropSwitch
     ELSE UNCHANGED switchVars
  /\ UNCHANGED <<idVars, dev, capVars, lamp, userStop>>

\* Stopped before capture. Opens without an answer do not hold up the user.
AttemptCancelled(s) ==
  /\ st[s] = "Stopping"
  /\ save[s] = "none"
  /\ InputsSettled(s)
  /\ st' = [st EXCEPT ![s] = "Cancelled"]
  /\ UNCHANGED <<idVars, dev, capVars, lamp, switchVars, userStop>>

(* Switching *)

\* The destination changes, loses an input or loses a permission.
DestinationLost ==
  /\ sw # "none"
  /\ destOk' = FALSE
  /\ UNCHANGED <<idVars, st, dev, capVars, lamp, sw, swKind, stale, userStop>>

PreflightBlocked ==
  /\ sw = "preflight"
  /\ ~destOk \/ (PossiblyOpen /\ Fault # "OpenInputHangsCheck")
  /\ SwitchAnswered
  /\ UNCHANGED <<idVars, st, dev, capVars, lamp, userStop>>

\* The destination is ready: apply the normal Stop cutoff to the current session.
PreflightReady ==
  /\ sw = "preflight"
  /\ Current = "Recording"
  /\ \/ destOk /\ ~PossiblyOpen
     \/ Fault = "BlockedSwitchStops"
     \/ Fault = "StaleCheckAccepted" /\ stale
     \/ Fault = "FolderSwitchUnchecked" /\ swKind = "folder"
  /\ sw' = "finish"
  /\ st' = [st EXCEPT ![n] = "Stopping"]
  /\ CloseOpenInputs(n)
  /\ IF Fault = "SwitchNeverCutsOff" THEN UNCHANGED cut ELSE FreezeOffsets(n)
  /\ bad' = IF Fault = "GapSpoilsMeetingAtSwitch"
            THEN [bad EXCEPT ![n] = @ \/ \E i \in Inputs : dev[n][i] # "open"] ELSE bad
  /\ UNCHANGED <<idVars, speech, setup, acc, com, req, save, lamp, swKind, destOk, stale, userStop>>

\* A reply from a cancelled switch arrives and is rejected.
StaleCheckReply ==
  /\ stale
  /\ stale' = FALSE
  /\ UNCHANGED <<idVars, st, dev, capVars, lamp, sw, swKind, destOk, userStop>>

RecheckBlocked ==
  /\ sw = "recheck"
  /\ ~destOk
  /\ SwitchAnswered
  /\ UNCHANGED <<idVars, st, dev, capVars, lamp, userStop>>

RecheckReady ==
  /\ sw = "recheck" \/ (Fault = "SwitchBeforeSave" /\ sw = "finish" /\ InputsSettled(n))
  /\ destOk \/ Fault = "RecheckSkipped"
  /\ Begin(swKind, IF swKind = "folder" \/ Fault = "SwitchKeepsNote" THEN note[n] ELSE n + 1)
  /\ SwitchAnswered
  /\ UNCHANGED userStop

\* Steps that Turnlilt itself must take once they are possible.
Progress ==
  \E s \in Sessions :
    \/ SetupCommitted(s)
    \/ OpenInputs(s)
    \/ WaitingStartBlocked(s)
    \/ CaptureReady(s)
    \/ AbortPreparation(s)
    \/ NotStarted(s)
    \/ AttemptCancelled(s)
    \/ DrainTimeout(s)
    \/ CommitLands(s)
    \/ SpeechTimeout(s)
    \/ Finalize(s)
    \/ ShowOutcome(s)
    \/ \E i \in Inputs : OpenTimeout(s, i)
    \/ \E i \in Inputs : OpenResult(s, i)
    \/ \E i \in Inputs : CloseTimeout(s, i)

\* The local check of a destination always gives an answer.
CheckAnswers ==
  \/ PreflightBlocked
  \/ PreflightReady
  \/ RecheckBlocked
  \/ RecheckReady

---------------------------------------------------------------------------

Next ==
  \/ Start \/ Resume \/ RequestSwitch \/ CancelSwitch \/ Stop
  \/ DestinationLost \/ PreflightBlocked \/ PreflightReady
  \/ StaleCheckReply \/ RecheckBlocked \/ RecheckReady
  \/ \E s \in Sessions :
       \/ SetupCommitted(s) \/ SetupBlocked(s) \/ OpenInputs(s) \/ WaitingStartBlocked(s)
       \/ CaptureReady(s) \/ AbortPreparation(s) \/ NotStarted(s)
       \/ (\E some \in SUBSET Inputs : BeginCommit(s, some))
       \/ CommitLands(s) \/ LateCommitFails(s)
       \/ SpeechTimeout(s)
       \/ (\E result \in {"complete", "missing"} : SpeechEnds(s, result))
       \/ WriteFails(s) \/ DrainTimeout(s) \/ Finalize(s)
       \/ ShowOutcome(s) \/ AttemptCancelled(s)
       \/ \E i \in Inputs :
            \/ OsOpens(s, i) \/ OsOpenFails(s, i) \/ OpenTimeout(s, i) \/ OpenResult(s, i)
            \/ CloseDone(s, i) \/ CloseTimeout(s, i) \/ AcceptFrame(s, i) \/ LoseInput(s, i)

\* Not assumed: that the OS ever answers an open or confirms a close, that the drain ever
\* finishes, that speech ever ends, or that the user does anything. A commit that has begun
\* does end.
Spec == Init /\ [][Next]_vars /\ WF_vars(Progress) /\ WF_vars(CheckAnswers)

---------------------------------------------------------------------------
(* Definitions for the properties, separate from those of the actions *)

\* The OS missed a deadline, so the user is told that the input may be open.
Doubtful == {"unanswered", "openedLate", "unconfirmed"}

\* The core knows that the input is or may be open.
Held == {"open", "closing", "unanswered", "openedLate", "unconfirmed"}

InputInDoubt == \E s \in Sessions, i \in Inputs : dev[s][i] \in Doubtful

NothingInUse(s) == \A i \in Inputs : dev[s][i] # "open" /\ dev[s][i] # "closing"

---------------------------------------------------------------------------
(* Safety: which sessions may exist and hold inputs *)

\* At most one session has an input that is or may be open, late handles included.
OneCapture ==
  Cardinality({s \in Sessions : \E i \in Inputs : dev[s][i] \in Held \cup {"opened"}}) <= 1

\* Start and Resume are ignored until the current session ends and no switch is pending.
StartWaitsForCurrent ==
  [][ (n' # n /\ kind'[n'] \notin Switched)
        => (n = 0 \/ st[n] \in Terminal) /\ sw = "none" ]_vars

\* No new session of any kind while an earlier input may be open.
NewSessionNeedsClosedInputs ==
  [][ n' # n => ~InputInDoubt ]_vars

\* Every session has its own ID. Start and Switch Meeting use a new note. A Folder switch
\* keeps the note and Resume uses the note of an earlier kept session.
FreshIdentity ==
  \A s \in 1..n :
    /\ \A t \in 1..(s - 1) : sid[t] # sid[s]
    /\ kind[s] \in {"start", "meeting"} => \A t \in 1..(s - 1) : note[t] # note[s]
    /\ kind[s] = "folder" => note[s] = note[s - 1]
    /\ kind[s] = "resume" => \E t \in 1..(s - 1) : note[t] = note[s] /\ st[t] \in Kept

\* Every session in this model asks for a text grant, and each grant is its own.
NoInheritedGrant ==
  \A s \in 1..n : grant[s] = s

---------------------------------------------------------------------------
(* Safety: preparing *)

\* The setup is committed before any input is requested, and only for a session that is
\* still preparing.
SetupSavedFirst ==
  [][ \A s \in Sessions :
        /\ setup'[s] # setup[s] => st[s] = "Preparing"
        /\ (\E i \in Inputs : dev[s][i] = "none" /\ dev'[s][i] # "none")
             => setup[s] /\ st[s] = "Preparing" ]_vars

\* Each input is requested and released once. An open that missed its deadline is only ever
\* closed. Only the fault LateOpenAccepted takes the last two steps.
HandleUsedOnce ==
  [][ \A s \in Sessions, i \in Inputs :
        dev'[s][i] # dev[s][i] =>
          <<dev[s][i], dev'[s][i]>> \in
            { <<"none", "opening">>, <<"opening", "opened">>, <<"opening", "failed">>,
              <<"opening", "unanswered">>, <<"unanswered", "openedLate">>,
              <<"unanswered", "failed">>, <<"openedLate", "closing">>, <<"opened", "open">>,
              <<"opened", "closing">>, <<"open", "closing">>, <<"closing", "closed">>,
              <<"closing", "unconfirmed">>, <<"unconfirmed", "closed">>,
              <<"open", "closed">>, <<"open", "unconfirmed">> } ]_vars

\* The core holds an input as usable only for a session that is recording, or preparing and
\* not already given up.
LateOpenNeverRecords ==
  \A s \in Sessions, i \in Inputs :
    dev[s][i] = "open" => st[s] = "Recording" \/ (st[s] = "Preparing" /\ ~bad[s])

\* Recording starts with an open input and no request still waiting for its deadline.
RecordingStartsAnswered ==
  [][ \A s \in Sessions :
        (st[s] = "Preparing" /\ st'[s] = "Recording")
          => /\ \E i \in Inputs : dev[s][i] = "open"
             /\ \A i \in Inputs : dev[s][i] \notin {"none", "opening", "opened"} ]_vars

\* A switch destination records only if every selected input opened.
SwitchNeedsEveryInput ==
  [][ \A s \in Sessions :
        (kind[s] \in Switched /\ st[s] = "Preparing" /\ st'[s] = "Recording")
          => \A i \in Inputs : dev[s][i] = "open" ]_vars

\* Start and Resume give up only when no input is left.
StartUsesRemainingInput ==
  [][ \A s \in Sessions :
        (kind[s] \notin Switched /\ st[s] = "Preparing" /\ ~bad[s] /\ bad'[s])
          => \A i \in Inputs : dev[s][i] \notin {"none", "opening", "opened", "open"} ]_vars

---------------------------------------------------------------------------
(* Safety: recording and stopping *)

\* The state diagram. A session without capture ends only when the inputs it used are closed
\* or past their close deadline. StoreReportsTruth requires the same before a final save.
\* Preparing fails only for a blocked setup, an earlier input that may be open, or a missing
\* input.
LifecycleFollowsDiagram ==
  [][ \A s \in Sessions :
        st'[s] # st[s] =>
          /\ <<st[s], st'[s]>> \in
               { <<"None", "Preparing">>, <<"Preparing", "Recording">>,
                 <<"Preparing", "Stopping">>, <<"Preparing", "Failed">>,
                 <<"Recording", "Stopping">>, <<"Stopping", "Cancelled">>,
                 <<"Stopping", "Saved">>, <<"Stopping", "WordsMissing">>,
                 <<"Stopping", "Recoverable">>,
                 <<"Stopping", "Failed">> }
          /\ (st'[s] \in Terminal /\ save[s] = "none") => NothingInUse(s)
          /\ (st[s] = "Preparing" /\ st'[s] = "Stopping") => userStop'
          /\ (st[s] = "Preparing" /\ st'[s] = "Failed") =>
               \/ bad[s]
               \/ (\A i \in Inputs : dev[s][i] = "none") /\ (~setup[s] \/ InputInDoubt) ]_vars

\* No source accepts a frame before Recording or past its frozen offset.
NoFrameAfterCutoff ==
  [][ \A s \in Sessions, i \in Inputs :
        acc'[s][i] # acc[s][i] => /\ cut[s][i] = NoCut
                                  /\ save[s] = "pending"
                                  /\ dev[s][i] \in {"open", "closing", "unconfirmed"} ]_vars

\* Once capture began, only an open input of a recording session is without a cutoff. The
\* cutoff is the last accepted offset and never moves.
CutoffIsFrozen ==
  [][ \A s \in Sessions, i \in Inputs :
        /\ (save'[s] # "none" /\ ~(st'[s] = "Recording" /\ dev'[s][i] = "open"))
             => cut'[s][i] # NoCut
        /\ cut'[s][i] # cut[s][i] => cut[s][i] = NoCut /\ cut'[s][i] = acc[s][i] ]_vars

\* After a user Stop nothing is pending, preparing or recording until a new user action.
StopCancelsPendingStart ==
  userStop => sw = "none" /\ Current \notin Live

\* A recording session can still save. A failed write ends it.
RecordingCanSave ==
  \A s \in Sessions : st[s] = "Recording" => save[s] = "pending"

\* Losing one of several inputs neither ends the meeting nor makes it incomplete. Missing
\* words do not either. Only a failed write, the loss of the last input, or a drain deadline
\* with audio that is not committed does.
GapIsNotIncomplete ==
  [][ \A s \in Sessions :
        (save[s] # "none" /\ ~bad[s] /\ bad'[s])
          => \/ save'[s] = "writeFailed"
             \/ save'[s] = "expired" /\ com[s] # acc[s]
             \/ /\ st[s] = "Recording" /\ ~userStop' /\ sw' # "finish"
                /\ \E i \in Inputs :
                     /\ dev[s][i] = "open" /\ dev'[s][i] = "closing"
                     /\ \A j \in Inputs \ {i} : dev[s][j] # "open" /\ dev'[s][j] = dev[s][j] ]_vars

\* Once the audio of a meeting is marked incomplete, nothing clears the mark.
IncompleteStaysIncomplete ==
  [][ \A s \in Sessions : (save[s] # "none" /\ bad[s]) => bad'[s] ]_vars

\* The indicator is on exactly while the core knows of an input that is or may be open.
IndicatorIsHonest ==
  lamp <=> \E s \in Sessions, i \in Inputs : dev[s][i] \in Held

---------------------------------------------------------------------------
(* Safety: saving *)

\* The store reports only what it holds. One commit runs at a time and none begins after a
\* failure or timeout. After a timeout only the commit that was already running can land, and
\* the final save comes after it. After a failed write nothing lands. A save that failed or
\* timed out is never complete, even if a late commit saved everything.
StoreReportsTruth ==
  [][ \A s \in Sessions :
        /\ com'[s] # com[s] => save[s] \in {"pending", "expired"} /\ com'[s] = req[s]
        /\ req'[s] # req[s] => \/ save[s] = "pending" /\ req[s] = com[s]
                               \/ req'[s] = com[s] /\ save'[s] \in {"expired", "writeFailed"}
        /\ save'[s] # save[s] =>
             \/ save[s] = "none" /\ save'[s] = "pending" /\ st'[s] = "Recording"
             \/ save[s] = "pending" /\ save'[s] = "expired" /\ bad'[s] /\ st[s] = "Stopping"
             \/ save[s] = "pending" /\ save'[s] = "writeFailed" /\ bad'[s] /\ req'[s] = com'[s]
             \/ /\ save[s] \in {"pending", "expired", "writeFailed"}
                /\ req[s] = com[s]
                /\ st[s] = "Stopping"
                /\ NothingInUse(s)
                /\ save'[s] = (IF save[s] = "pending" /\ ~bad[s]
                               THEN IF speech[s] = "missing" THEN "wordsMissing" ELSE "complete"
                               ELSE IF \E i \in Inputs : com[s][i] > 0 THEN "partial" ELSE "failed")
                /\ save[s] = "pending" => com[s] = acc[s] ]_vars

\* Saved means that the store finished and holds every accepted frame and every word.
SavedIsComplete ==
  \A s \in Sessions :
    st[s] = "Saved" => save[s] = "complete" /\ com[s] = acc[s] /\ speech[s] = "complete"

\* WordsMissing means that every accepted frame is saved and only words are missing. NothingTranscribed
\* is only another name for this end, when no word and no audio were kept, so the model has no state for it.
ResultsStayApart ==
  \A s \in Sessions :
    st[s] = "WordsMissing" =>
      save[s] = "wordsMissing" /\ com[s] = acc[s] /\ ~bad[s] /\ speech[s] = "missing"

\* The speech deadline starts at the cutoffs. A long meeting never runs into it.
SpeechRunsWhileRecording ==
  \A s \in Sessions : st[s] = "Recording" => speech[s] = "running"

\* Once no commit can begin, no word can be saved and nothing waits for speech.
SpeechEndsWithCommits ==
  \A s \in Sessions : save[s] \in {"expired", "writeFailed"} => speech[s] # "running"

\* The final save comes after speech has ended or missed its deadline.
SaveWaitsForSpeech ==
  [][ \A s \in Sessions :
        (save'[s] # save[s] /\ save'[s] \notin {"pending", "expired", "writeFailed"})
          => speech[s] \in {"complete", "missing"} ]_vars

\* Once speech has ended, the transcript never takes words again.
LateWordsIgnored ==
  [][ \A s \in Sessions : speech[s] \in {"complete", "missing"} => speech'[s] # "running" ]_vars

\* Once words are missing, no later answer makes the transcript complete.
MissingWordsStayMissing ==
  [][ \A s \in Sessions : speech[s] = "missing" => speech'[s] # "complete" ]_vars

\* The other outcomes match the store too. Recoverable data is never reported as lost, even
\* if it landed after the drain deadline.
OutcomeMatchesStore ==
  \A s \in Sessions :
    /\ st[s] = "Recoverable" => save[s] = "partial" /\ \E i \in Inputs : com[s][i] > 0
    /\ st[s] = "Cancelled" => save[s] = "none"
    /\ st[s] = "Failed" => save[s] \in {"none", "failed"} /\ \A i \in Inputs : com[s][i] = 0

\* Nothing that arrives later changes a finished session.
FinishedSessionIsFinal ==
  [][ \A s \in Sessions :
        st[s] \in Terminal =>
          UNCHANGED <<st[s], kind[s], sid[s], note[s], grant[s], setup[s], acc[s], cut[s],
                      com[s], req[s], save[s], bad[s], speech[s]>> ]_vars

---------------------------------------------------------------------------
(* Safety: switching *)

\* A switch is checked, finishes the current session, is rechecked and starts, in this order.
\* While it is pending, no other switch replaces it.
SwitchKeepsItsOrder ==
  [][ /\ sw' # sw =>
           \/ sw' = "none"
           \/ <<sw, sw'>> \in { <<"none", "preflight">>, <<"preflight", "finish">>,
                                <<"finish", "recheck">> }
      /\ (sw # "none" /\ sw' # "none") => swKind' = swKind /\ (destOk' => destOk) ]_vars

\* A destination is checked only while the current meeting records. A switch is ignored
\* while Preparing and a capture fault cancels it.
CheckOnlyWhileRecording ==
  sw = "preflight" => Current = "Recording"

\* A switch ends a recording only when its destination is ready. A Folder switch is no
\* exception. Without a user Stop or a switch, only a fault ends a recording.
BlockedSwitchKeepsRecording ==
  [][ (Current = "Recording" /\ st'[n] = "Stopping" /\ ~userStop')
        => \/ bad'[n]
           \/ sw = "preflight" /\ sw' = "finish" /\ destOk /\ ~InputInDoubt ]_vars

\* Once the current session was ended for it, a switch is given up only for a reason. Missing
\* words are none.
SwitchDroppedForAReason ==
  [][ (sw \in {"finish", "recheck"} /\ sw' = "none" /\ n' = n)
        => \/ userStop'
           \/ sw = "finish" /\ (save[n] \notin {"complete", "wordsMissing"} \/ InputInDoubt)
           \/ sw = "recheck" /\ ~destOk ]_vars

\* A switch destination requests no input until the previous session's inputs are closed
\* and the store holds all its audio.
DestinationWaitsForSave ==
  \A s \in 2..MaxSessions :
    (kind[s] \in Switched /\ \E i \in Inputs : dev[s][i] # "none")
      => /\ save[s - 1] \in {"complete", "wordsMissing"} /\ ~bad[s - 1] /\ com[s - 1] = acc[s - 1]
         /\ \A i \in Inputs : dev[s - 1][i] \in {"closed", "failed"}

\* A switch creates its session only while the destination is still valid.
DestinationRechecked ==
  [][ (n' # n /\ kind'[n'] \in Switched) => destOk ]_vars

---------------------------------------------------------------------------
(* Liveness, under the fairness in Spec *)

\* Preparing ends in Recording, Failed or Stopping, even if the OS never answers.
PreparingEnds ==
  \A s \in Sessions : (st[s] = "Preparing") ~> (st[s] # "Preparing")

StopTerminates ==
  \A s \in Sessions : (st[s] = "Stopping") ~> (st[s] \in Terminal)

\* A pending switch starts its destination or is given up.
SwitchEnds ==
  (sw # "none") ~> (sw = "none")

\* The OS answers every request, even if it is late. Only the next property uses this.
OsAnswers ==
  WF_vars(\E s \in Sessions, i \in Inputs : OsOpens(s, i) \/ OsOpenFails(s, i) \/ CloseDone(s, i))

\* Once its session no longer prepares or records, every input that opened is closed. If the
\* OS never answers, the input ends as possibly open.
InputsEventuallyClose ==
  /\ \A s \in Sessions, i \in Inputs :
       (dev[s][i] # "none" /\ st[s] \notin Live)
          ~> (dev[s][i] \in {"closed", "failed", "unconfirmed", "unanswered"})
  /\ OsAnswers =>
       \A s \in Sessions, i \in Inputs :
         (dev[s][i] # "none" /\ st[s] \notin Live) ~> (dev[s][i] \in {"closed", "failed"})

---------------------------------------------------------------------------
(* Reachability. Each claim says that a situation never happens. The       *)
(* checker must refute every one, or the passes above would mean little.   *)

NeverStartBlockedBySetup ==
  ~ (st[1] = "Failed" /\ ~setup[1])
NeverOpenFailsInTime ==
  [][ ~ \E s \in Sessions, i \in Inputs : dev[s][i] = "opening" /\ dev'[s][i] = "failed" ]_vars
NeverOpenFailsLate ==
  [][ ~ \E s \in Sessions, i \in Inputs : dev[s][i] = "unanswered" /\ dev'[s][i] = "failed" ]_vars
NeverLateOpenAfterCancel ==
  ~ \E s \in Sessions, i \in Inputs : st[s] = "Cancelled" /\ dev[s][i] = "opened"
NeverStartWaitsForLateOpen ==
  ~ (n > 1 /\ st[n] = "Preparing" /\ setup[n] /\ ~EarlierInputsResolved(n))
NeverRecordingAfterMeetingSwitch ==
  ~ (n > 1 /\ kind[n] = "meeting" /\ st[n] = "Recording" /\ st[n - 1] = "Saved")
NeverRecordingAfterFolderSwitch ==
  ~ (n > 1 /\ kind[n] = "folder" /\ st[n] = "Recording" /\ st[n - 1] = "Saved")
NeverRecordingAfterSwitchWithoutWords ==
  ~ (n > 1 /\ kind[n] = "meeting" /\ st[n] = "Recording" /\ st[n - 1] = "WordsMissing")
NeverRecordingAfterResume ==
  ~ (n > 1 /\ kind[n] = "resume" /\ st[n] = "Recording")
NeverRecordingAfterLostInput ==
  [][ ~ \E s \in Sessions, i \in Inputs :
          st[s] = "Recording" /\ st'[s] = "Recording" /\ dev[s][i] = "open" /\ dev'[s][i] # "open" ]_vars
NeverRecordingWithFailedInput ==
  ~ (n > 0 /\ st[n] = "Recording" /\ \E i \in Inputs : dev[n][i] = "failed")
NeverRecordingWithUnansweredInput ==
  ~ (n > 0 /\ st[n] = "Recording" /\ \E i \in Inputs : dev[n][i] = "unanswered")
NeverLateAnswerWhileRecording ==
  ~ (n > 0 /\ st[n] = "Recording" /\ \E i \in Inputs : dev[n][i] = "openedLate")
NeverPartialDestinationClosed ==
  ~ \E s \in Sessions : /\ kind[s] = "meeting" /\ st[s] = "Failed"
                        /\ \E i, j \in Inputs : dev[s][i] = "closed" /\ dev[s][j] = "failed"
NeverSavedWithGap ==
  [][ ~ \E s \in Sessions, i \in Inputs :
          /\ st[s] = "Stopping" /\ st'[s] = "Saved"
          /\ dev[s][i] = "failed" ]_vars
NeverSavedWithInputPossiblyOpen ==
  ~ \E s \in Sessions, i \in Inputs : st[s] = "Saved" /\ dev[s][i] = "unconfirmed"
NeverLateAnswerFreesStart ==
  [][ ~(PossiblyOpen /\ ~PossiblyOpen' /\ ~Active /\ n > 0 /\ n < MaxSessions) ]_vars
NeverWaitingStartBlocked ==
  ~ (n > 1 /\ st[n] = "Failed" /\ setup[n] /\ PossiblyOpen /\ \A i \in Inputs : dev[n][i] = "none")
NeverStopWhileWaitingForLateOpen ==
  [][ ~(n > 1 /\ st[n] = "Preparing" /\ setup[n] /\ ~EarlierInputsResolved(n)
        /\ ~userStop /\ userStop') ]_vars
NeverFaultDuringCheck ==
  [][ ~(sw = "preflight" /\ sw' = "none" /\ Current = "Recording" /\ bad'[n]) ]_vars
NeverRecoverable ==
  ~ \E s \in Sessions : st[s] = "Recoverable"
NeverWordsMissing ==
  ~ \E s \in Sessions : st[s] = "WordsMissing"
NeverIncompleteAndWordsMissing ==
  ~ \E s \in Sessions : st[s] = "Recoverable" /\ speech[s] = "missing"
NeverOnlySpeechIsAwaited ==
  ~ \E s \in Sessions : /\ st[s] = "Stopping" /\ save[s] = "pending" /\ com[s] = acc[s]
                        /\ NothingInUse(s) /\ speech[s] = "running"
NeverCommitSkipsAnInput ==
  [][ ~ \E s \in Sessions, i \in Inputs :
          save'[s] = "pending" /\ req'[s] # req[s] /\ req'[s][i] < acc[s][i] ]_vars
NeverOnlyLateCommitIsKept ==
  [][ ~ \E s \in Sessions :
          /\ save[s] = "expired" /\ \A i \in Inputs : com[s][i] = 0
          /\ com'[s] # com[s] ]_vars
NeverLateCommitFails ==
  [][ ~ \E s \in Sessions : save[s] = "expired" /\ req'[s] # req[s] ]_vars
NeverFailedAfterCapture ==
  ~ \E s \in Sessions : st[s] = "Failed" /\ save[s] = "failed"
NeverSavedWithFrames ==
  ~ \E s \in Sessions : st[s] = "Saved" /\ \A i \in Inputs : com[s][i] > 0
NeverStopWhileSwitchSaves ==
  [][ ~(sw = "finish" /\ ~userStop /\ userStop') ]_vars
NeverStopWhileRechecking ==
  [][ ~(sw = "recheck" /\ ~userStop /\ userStop') ]_vars
NeverStopWhileDestinationPrepares ==
  [][ ~(n > 1 /\ kind[n] = "meeting" /\ st[n] = "Preparing" /\ ~userStop /\ userStop') ]_vars
NeverPreflightBlocked ==
  [][ ~(sw = "preflight" /\ ~destOk /\ sw' = "none" /\ stale' = stale) ]_vars
NeverPreflightBlockedByOpenInput ==
  [][ ~(sw = "preflight" /\ destOk /\ PossiblyOpen /\ sw' = "none" /\ stale' = stale) ]_vars
NeverRecheckBlocked ==
  [][ ~(sw = "recheck" /\ sw' = "none" /\ ~userStop' /\ n' = n) ]_vars
NeverSwitchDroppedAfterBadSave ==
  [][ ~(sw = "finish" /\ sw' = "none" /\ ~userStop' /\ save[n] \notin {"complete", "wordsMissing"}) ]_vars
NeverSwitchDroppedForOpenInput ==
  [][ ~(sw = "finish" /\ sw' = "none" /\ ~userStop' /\ save[n] = "complete") ]_vars
=============================================================================
