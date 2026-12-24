-------------------------- MODULE SessionLifecycle --------------------------
(***************************************************************************)
(* Design model of the session coordinator described in                    *)
(* docs/architecture/session-lifecycle.md. The coordinator does not exist  *)
(* in Rust yet. A pass says that the documented rules agree with each      *)
(* other within the bounds below. It says nothing about code.              *)
(*                                                                         *)
(* Run it with `node scripts/check-formal.mjs`. Action by action sources,  *)
(* bounds and assumptions are in                                           *)
(* .claude/skills/verify-session-model/SKILL.md.                           *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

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
  grant,     \* grant[s]: session whose review approved the text grant. 0 is no grant.
  setup,     \* setup[s]: checks passed and the setup is committed
  dev,       \* dev[s][i]: the native input handle
  acc,       \* acc[s][i]: offset of the last accepted frame
  cut,       \* cut[s][i]: frozen offset, or NoCut while the gate is open
  com,       \* com[s][i]: offset of the last committed frame
  save,      \* save[s]: what the store has really done
  bad,       \* bad[s]: preparation is aborted, or the capture is incomplete
  sw,        \* The pending Switch Meeting or Folder switch
  swKind,    \* Which of the two it is
  destOk,    \* The destination would pass its check at this moment
  stale,     \* A check reply from a cancelled switch is still on its way
  userStop   \* The user pressed Stop and has not started anything since

vars == <<n, st, kind, sid, note, grant, setup, dev, acc, cut, com, save, bad,
          sw, swKind, destOk, stale, userStop>>

Sessions == 1..MaxSessions
NoCut    == -1
Terminal == {"Cancelled", "Saved", "Recoverable", "Failed"}
Live     == {"Preparing", "Recording"}
Kept     == {"Saved", "Recoverable"}
Switched == {"folder", "meeting"}

(* Handle states:                                                          *)
(*   none     never requested       opening  requested, no result yet      *)
(*   opened   open in the OS, result not yet seen by the core              *)
(*   open     result accepted       closing  core asked the OS to close    *)
(*   closed   released              failed   the open failed               *)
(*   unconfirmed  the close deadline passed, so the input may still be open *)
HandleStates == {"none", "opening", "opened", "open", "closing", "unconfirmed", "closed",
                 "failed"}
OsOpen       == {"opened", "open", "closing", "unconfirmed"}
Unresolved   == OsOpen \cup {"opening"}

TypeOK ==
  /\ n \in 0..MaxSessions
  /\ st \in [Sessions -> {"None", "Stopping"} \cup Live \cup Terminal]
  /\ kind \in [Sessions -> {"none", "start", "resume", "folder", "meeting"}]
  /\ sid \in [Sessions -> 0..MaxSessions]
  /\ note \in [Sessions -> 0..MaxSessions]
  /\ grant \in [Sessions -> 0..MaxSessions]
  /\ setup \in [Sessions -> BOOLEAN]
  /\ dev \in [Sessions -> [Inputs -> HandleStates]]
  /\ acc \in [Sessions -> [Inputs -> 0..MaxFrames]]
  /\ cut \in [Sessions -> [Inputs -> {NoCut} \cup 0..MaxFrames]]
  /\ com \in [Sessions -> [Inputs -> 0..MaxFrames]]
  /\ save \in [Sessions -> {"none", "pending", "expired", "complete", "partial", "failed"}]
  /\ bad \in [Sessions -> BOOLEAN]
  /\ sw \in {"none", "preflight", "finish", "recheck"}
  /\ swKind \in {"none"} \cup Switched
  /\ destOk \in BOOLEAN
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
  /\ save = [s \in Sessions |-> "none"]
  /\ bad = [s \in Sessions |-> FALSE]
  /\ sw = "none"
  /\ swKind = "none"
  /\ destOk = TRUE
  /\ stale = FALSE
  /\ userStop = FALSE

switchVars == <<sw, swKind, destOk, stale>>
idVars     == <<n, kind, sid, note, grant>>

---------------------------------------------------------------------------
(* Helpers *)

Active == n > 0 /\ st[n] \notin Terminal

\* Every input that the core knows about is closed or has passed its close deadline.
InputsSettled(s) == \A i \in Inputs : dev[s][i] \notin {"open", "closing"}

\* An input may still be open after its close deadline. No new session may start.
MayStillBeOpen == \E s \in Sessions, i \in Inputs : dev[s][i] = "unconfirmed"

\* What the capture indicator shows.
IndicatorOn ==
  \E s \in Sessions, i \in Inputs :
    dev[s][i] \in {"open", "closing"}
      \cup (IF Fault = "IndicatorOffAtDeadline" THEN {} ELSE {"unconfirmed"})

\* No earlier session has an input that is open or could still open.
EarlierInputsResolved(s) ==
  \A t \in 1..(s - 1) : \A i \in Inputs : dev[t][i] \notin Unresolved

CloseOpenInputs(s) ==
  dev' = [dev EXCEPT ![s] = [i \in Inputs |-> IF dev[s][i] = "open" THEN "closing"
                                                                    ELSE dev[s][i]]]

\* Close the gate: freeze the last accepted offset of each source that has no cutoff yet.
FreezeOffsets(s) ==
  cut' = [cut EXCEPT ![s] = [i \in Inputs |-> IF cut[s][i] = NoCut THEN acc[s][i]
                                                                   ELSE cut[s][i]]]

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
Begin(k, noteId) ==
  LET s == n + 1 IN
  /\ n < MaxSessions
  /\ n' = s
  /\ st' = [st EXCEPT ![s] = "Preparing"]
  /\ kind' = [kind EXCEPT ![s] = k]
  /\ sid' = [sid EXCEPT ![s] = IF Fault = "ResumeReusesSession" /\ k = "resume"
                               THEN sid[n] ELSE s]
  /\ note' = [note EXCEPT ![s] = noteId]
  \* The user approves a text grant for every session, which is the case with most to leak.
  /\ grant' = [grant EXCEPT ![s] = IF Fault = "GrantInherited" /\ k \in {"resume", "folder"}
                                   THEN grant[n] ELSE s]
  /\ UNCHANGED <<setup, dev, acc, cut, com, save, bad>>

---------------------------------------------------------------------------
(* User actions. A repeated or competing Start, Resume or switch that the  *)
(* design ignores changes nothing, so it appears here as a guard.          *)

MayStart ==
  /\ sw = "none"
  /\ ~Active \/ (Fault = "CompetingStartAdmitted" /\ n > 0 /\ st[n] # "Preparing")
  /\ ~MayStillBeOpen \/ Fault = "UnconfirmedCloseIgnored"

Start ==
  /\ MayStart
  /\ Begin("start", n + 1)
  /\ userStop' = FALSE
  /\ UNCHANGED switchVars

Resume ==
  /\ MayStart
  /\ \E t \in 1..n : st[t] \in Kept /\ Begin("resume", note[t])
  /\ userStop' = FALSE
  /\ UNCHANGED switchVars

\* Switch Meeting or a Folder switch. The destination may already be blocked.
RequestSwitch ==
  /\ n > 0 /\ sw = "none"
  /\ st[n] = "Recording" \/ (Fault = "SwitchWhilePreparing" /\ st[n] = "Preparing")
  /\ n < MaxSessions
  /\ sw' = "preflight"
  /\ swKind' \in Switched
  /\ destOk' \in BOOLEAN
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, com, save, bad, stale, userStop>>

\* Keep Recording or dismissal while the destination is being checked.
CancelSwitch ==
  /\ sw = "preflight"
  /\ DropSwitch
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, com, save, bad, userStop>>

Stop ==
  /\ Active \/ sw # "none"
  /\ userStop' = TRUE
  /\ IF Fault = "StopIgnoredWhileSaving" /\ sw = "finish"
     THEN UNCHANGED switchVars
     ELSE DropSwitch
  /\ IF st[n] \in Live
     THEN /\ st' = [st EXCEPT ![n] = "Stopping"]
          /\ CloseOpenInputs(n)
          /\ IF st[n] = "Recording" THEN FreezeOffsets(n) ELSE UNCHANGED cut
          /\ bad' = [bad EXCEPT ![n] = IF st[n] = "Preparing" THEN FALSE ELSE @]
     ELSE UNCHANGED <<st, dev, cut, bad>>
  /\ UNCHANGED <<idVars, setup, acc, com, save>>

---------------------------------------------------------------------------
(* Preparation *)

\* All checks passed and the setup is committed.
SetupCommitted(s) ==
  /\ st[s] = "Preparing" /\ ~setup[s] /\ ~bad[s]
  /\ setup' = [setup EXCEPT ![s] = TRUE]
  /\ UNCHANGED <<idVars, st, dev, acc, cut, com, save, bad, switchVars, userStop>>

\* Denied permission, missing Space or a failed setup write.
SetupBlocked(s) ==
  /\ st[s] = "Preparing" /\ ~setup[s] /\ ~bad[s]
  /\ st' = [st EXCEPT ![s] = "Failed"]
  /\ UNCHANGED <<idVars, setup, dev, acc, cut, com, save, bad, switchVars, userStop>>

\* Wait in Preparing until every earlier open is answered and its handle closed.
OpenInputs(s) ==
  /\ st[s] = "Preparing" /\ setup[s] /\ ~bad[s]
  /\ \A i \in Inputs : dev[s][i] = "none"
  /\ \/ EarlierInputsResolved(s)
     \/ /\ Fault = "LateOpenNotAwaited" /\ ~MayStillBeOpen
        /\ \A t \in 1..(s - 1) : InputsSettled(t)
     \/ /\ Fault = "UnconfirmedCloseIgnored"
        /\ \A t \in 1..(s - 1), i \in Inputs : dev[t][i] \notin Unresolved \ {"unconfirmed"}
  /\ dev' = [dev EXCEPT ![s] = [i \in Inputs |-> "opening"]]
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, save, bad, switchVars, userStop>>

\* An earlier input may still be open, so a session that waits for it ends.
WaitingStartBlocked(s) ==
  /\ st[s] = "Preparing" /\ MayStillBeOpen
  /\ Fault # "UnconfirmedCloseIgnored"
  /\ \A i \in Inputs : dev[s][i] = "none"
  /\ st' = [st EXCEPT ![s] = "Failed"]
  /\ UNCHANGED <<idVars, setup, dev, acc, cut, com, save, bad, switchVars, userStop>>

\* The OS answers an open request, at any time or never.
OsOpens(s, i) ==
  /\ dev[s][i] = "opening"
  /\ dev' = [dev EXCEPT ![s][i] = "opened"]
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, save, bad, switchVars, userStop>>

OsOpenFails(s, i) ==
  /\ dev[s][i] = "opening"
  /\ dev' = [dev EXCEPT ![s][i] = "failed"]
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, save, bad, switchVars, userStop>>

\* The core sees a successful open. It accepts only for the session still preparing.
OpenResult(s, i) ==
  LET wanted == st[s] = "Preparing" /\ ~bad[s] IN
  /\ dev[s][i] = "opened"
  /\ wanted \/ Fault # "LateOpenLeaked"
  /\ dev' = [dev EXCEPT ![s][i] = IF wanted \/ Fault = "LateOpenAccepted"
                                  THEN "open" ELSE "closing"]
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, save, bad, switchVars, userStop>>

\* The second case never arises in the design. It lets the fault LateOpenAccepted clean up.
AwaitsClose(s, i) ==
  \/ dev[s][i] = "closing"
  \/ dev[s][i] = "open" /\ st[s] \notin Live

\* The OS confirms a close, in time, late or never.
CloseDone(s, i) ==
  /\ AwaitsClose(s, i) \/ dev[s][i] = "unconfirmed"
  /\ dev' = [dev EXCEPT ![s][i] = "closed"]
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, save, bad, switchVars, userStop>>

CloseTimeout(s, i) ==
  /\ AwaitsClose(s, i)
  /\ dev' = [dev EXCEPT ![s][i] = "unconfirmed"]
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, save, bad, switchVars, userStop>>

\* Start and Resume go on without a failed input. A switch needs every selected input,
\* because the user confirmed the displayed setup.
NeedsEveryInput(s) ==
  \/ kind[s] \in Switched /\ Fault # "SwitchStartsPartly"
  \/ kind[s] \notin Switched /\ Fault = "StartGivesUpOnOneInput"

\* Every request is answered and enough inputs are open.
CaptureReady(s) ==
  /\ st[s] = "Preparing" /\ setup[s] /\ ~bad[s]
  /\ \A i \in Inputs : dev[s][i] \notin {"none", "opening", "opened"}
  /\ \E i \in Inputs : dev[s][i] = "open"
  /\ NeedsEveryInput(s) => \A i \in Inputs : dev[s][i] = "open"
  /\ st' = [st EXCEPT ![s] = "Recording"]
  /\ save' = [save EXCEPT ![s] = "pending"]
  /\ cut' = [cut EXCEPT ![s] = [i \in Inputs |-> IF dev[s][i] = "open" THEN NoCut ELSE 0]]
  /\ UNCHANGED <<idVars, setup, dev, acc, com, bad, switchVars, userStop>>

AbortPreparation(s) ==
  /\ st[s] = "Preparing" /\ ~bad[s]
  /\ LET lost == {i \in Inputs : dev[s][i] \in {"failed", "closing", "unconfirmed", "closed"}}
     IN lost = Inputs \/ (lost # {} /\ NeedsEveryInput(s))
  /\ bad' = [bad EXCEPT ![s] = TRUE]
  /\ CloseOpenInputs(s)
  /\ UNCHANGED <<idVars, st, setup, acc, cut, com, save, switchVars, userStop>>

NotStarted(s) ==
  /\ st[s] = "Preparing" /\ bad[s] /\ InputsSettled(s)
  /\ st' = [st EXCEPT ![s] = "Failed"]
  /\ UNCHANGED <<idVars, setup, dev, acc, cut, com, save, bad, switchVars, userStop>>

---------------------------------------------------------------------------
(* Recording *)

\* A frame reaches the core, also from an input that should have closed. Frames that the
\* gate rejects change nothing.
AcceptFrame(s, i) ==
  /\ dev[s][i] \in {"open", "closing", "unconfirmed"}
  /\ save[s] = "pending"
  /\ acc[s][i] < MaxFrames
  /\ cut[s][i] = NoCut \/ Fault = "FrameAfterCutoff"
  /\ acc' = [acc EXCEPT ![s][i] = @ + 1]
  /\ UNCHANGED <<idVars, st, setup, dev, cut, com, save, bad, switchVars, userStop>>

\* Leave Recording because of a fault. A switch that was still being checked is dropped.
EndCapture(s) ==
  /\ st' = [st EXCEPT ![s] = "Stopping"]
  /\ bad' = [bad EXCEPT ![s] = TRUE]
  /\ FreezeOffsets(s)
  /\ IF sw = "preflight" /\ Fault # "FaultKeepsSwitch" THEN DropSwitch ELSE UNCHANGED switchVars

\* An input ends by itself. Losing one leaves a gap and the meeting can still be Saved.
\* Losing the last one ends the capture as incomplete.
LoseInput(s, i) ==
  /\ st[s] \in Live /\ dev[s][i] = "open"
  /\ dev' = [dev EXCEPT ![s][i] = "closing"]
  /\ IF st[s] = "Preparing"
     THEN UNCHANGED <<st, cut, bad, switchVars>>
     ELSE IF \E j \in Inputs \ {i} : dev[s][j] = "open"
          THEN /\ cut' = [cut EXCEPT ![s][i] = acc[s][i]]
               /\ bad' = [bad EXCEPT ![s] = Fault = "GapMarksIncomplete"]
               /\ UNCHANGED <<st, switchVars>>
          ELSE EndCapture(s)
  /\ UNCHANGED <<idVars, setup, acc, com, save, userStop>>

---------------------------------------------------------------------------
(* Saving *)

\* Transcribe and commit one more accepted frame. Used while recording and in the drain.
CommitFrame(s, i) ==
  /\ save[s] = "pending" /\ com[s][i] < acc[s][i]
  /\ com' = [com EXCEPT ![s][i] = @ + 1]
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, save, bad, switchVars, userStop>>

WriteFails(s) ==
  /\ save[s] = "pending"
  /\ save' = [save EXCEPT ![s] = "expired"]
  /\ IF st[s] = "Recording"
     THEN CloseOpenInputs(s) /\ EndCapture(s)
     ELSE /\ bad' = [bad EXCEPT ![s] = TRUE]
          /\ UNCHANGED <<st, dev, cut, switchVars>>
  /\ UNCHANGED <<idVars, setup, acc, com, userStop>>

DrainTimeout(s) ==
  /\ Fault # "NoDrainDeadline"
  /\ st[s] = "Stopping" /\ save[s] = "pending"
  /\ save' = [save EXCEPT ![s] = "expired"]
  /\ bad' = [bad EXCEPT ![s] = TRUE]
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, com, switchVars, userStop>>

\* The store finishes the transcript and media status in one transaction. An unconfirmed
\* close does not hold it up.
Finalize(s) ==
  /\ st[s] = "Stopping" /\ InputsSettled(s)
  /\ Fault = "StopWaitsForClose" => \A i \in Inputs : dev[s][i] # "unconfirmed"
  /\ save[s] = "expired" \/ (save[s] = "pending" /\ com[s] = acc[s])
  /\ save' = [save EXCEPT ![s] =
       IF save[s] = "pending" /\ ~bad[s] THEN "complete"
       ELSE IF \E i \in Inputs : com[s][i] > 0 THEN "partial" ELSE "failed"]
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, com, bad, switchVars, userStop>>

\* The session receives the outcome. A pending switch goes on only after a complete save
\* with every input closed.
ShowOutcome(s) ==
  /\ st[s] = "Stopping" /\ save[s] \in {"complete", "partial", "failed"}
  /\ st' = [st EXCEPT ![s] =
       IF save[s] = "complete" \/ (Fault = "PartialShownAsSaved" /\ save[s] = "partial")
       THEN "Saved"
       ELSE IF save[s] = "partial" THEN "Recoverable" ELSE "Failed"]
  /\ IF s = n /\ sw = "finish"
     THEN IF /\ ~MayStillBeOpen
             /\ save[s] = "complete" \/ (Fault = "SwitchAfterPartialSave" /\ save[s] = "partial")
          THEN sw' = "recheck" /\ UNCHANGED <<swKind, destOk, stale>>
          ELSE DropSwitch
     ELSE UNCHANGED switchVars
  /\ UNCHANGED <<idVars, setup, dev, acc, cut, com, save, bad, userStop>>

\* Stopped before capture. Opens without an answer do not hold up the user.
AttemptCancelled(s) ==
  /\ st[s] = "Stopping" /\ save[s] = "none" /\ InputsSettled(s)
  /\ st' = [st EXCEPT ![s] = "Cancelled"]
  /\ UNCHANGED <<idVars, setup, dev, acc, cut, com, save, bad, switchVars, userStop>>

---------------------------------------------------------------------------
(* Switching *)

\* The destination changes, loses an input or loses a permission.
DestinationLost ==
  /\ sw # "none" /\ destOk
  /\ destOk' = FALSE
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, com, save, bad, sw, swKind, stale, userStop>>

PreflightBlocked ==
  /\ sw = "preflight"
  /\ ~destOk \/ MayStillBeOpen
  /\ SwitchAnswered
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, com, save, bad, userStop>>

\* The destination is ready: apply the normal Stop cutoff to the current session.
PreflightReady ==
  /\ sw = "preflight" /\ st[n] = "Recording"
  /\ \/ destOk /\ ~MayStillBeOpen
     \/ Fault = "BlockedSwitchStops"
     \/ Fault = "StaleCheckAccepted" /\ stale
     \/ Fault = "FolderSwitchUnchecked" /\ swKind = "folder"
  /\ sw' = "finish"
  /\ st' = [st EXCEPT ![n] = "Stopping"]
  /\ CloseOpenInputs(n)
  /\ FreezeOffsets(n)
  /\ UNCHANGED <<idVars, setup, acc, com, save, bad, swKind, destOk, stale, userStop>>

\* A reply from a cancelled switch arrives and is rejected.
StaleCheckReply ==
  /\ stale
  /\ stale' = FALSE
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, com, save, bad, sw, swKind, destOk, userStop>>

RecheckBlocked ==
  /\ sw = "recheck" /\ ~destOk
  /\ SwitchAnswered
  /\ UNCHANGED <<idVars, st, setup, dev, acc, cut, com, save, bad, userStop>>

RecheckReady ==
  /\ \/ sw = "recheck"
     \/ Fault = "SwitchBeforeSave" /\ sw = "finish" /\ InputsSettled(n)
  /\ destOk \/ Fault = "RecheckSkipped"
  /\ Begin(swKind, IF swKind = "folder" \/ Fault = "SwitchKeepsNote" THEN note[n] ELSE n + 1)
  /\ SwitchAnswered
  /\ UNCHANGED userStop

---------------------------------------------------------------------------

\* Steps that Turnlilt itself must take once they are possible.
Progress ==
  \E s \in Sessions :
    \/ NotStarted(s) \/ AttemptCancelled(s) \/ WaitingStartBlocked(s)
    \/ DrainTimeout(s) \/ Finalize(s) \/ ShowOutcome(s)
    \/ \E i \in Inputs : OpenResult(s, i) \/ CloseTimeout(s, i)

Next ==
  \/ Start \/ Resume \/ RequestSwitch \/ CancelSwitch \/ Stop
  \/ DestinationLost \/ PreflightBlocked \/ PreflightReady
  \/ StaleCheckReply \/ RecheckBlocked \/ RecheckReady
  \/ \E s \in Sessions :
       \/ SetupCommitted(s) \/ SetupBlocked(s) \/ OpenInputs(s) \/ WaitingStartBlocked(s)
       \/ CaptureReady(s) \/ AbortPreparation(s) \/ NotStarted(s)
       \/ WriteFails(s) \/ DrainTimeout(s) \/ Finalize(s)
       \/ ShowOutcome(s) \/ AttemptCancelled(s)
       \/ \E i \in Inputs :
            \/ OsOpens(s, i) \/ OsOpenFails(s, i) \/ OpenResult(s, i)
            \/ CloseDone(s, i) \/ CloseTimeout(s, i) \/ AcceptFrame(s, i) \/ LoseInput(s, i)
            \/ CommitFrame(s, i)

\* Not assumed: that the OS ever answers an open or confirms a close, that the drain ever
\* finishes, or that the user does anything.
Spec == Init /\ [][Next]_vars /\ WF_vars(Progress)

---------------------------------------------------------------------------
(* Safety *)

\* At most one session has an input that is or may be open in the OS, late handles included.
OneCapture ==
  Cardinality({s \in Sessions : \E i \in Inputs : dev[s][i] \in OsOpen}) <= 1

\* No source accepts a frame past its frozen offset.
NoFrameAfterCutoff ==
  \A s \in Sessions, i \in Inputs : cut[s][i] # NoCut => acc[s][i] <= cut[s][i]

\* A switch destination requests no input until the previous session's inputs are closed
\* and the store has a complete save.
DestinationWaitsForSave ==
  \A s \in 2..MaxSessions :
    (kind[s] \in Switched /\ \E i \in Inputs : dev[s][i] # "none")
      => save[s - 1] = "complete" /\ \A i \in Inputs : dev[s - 1][i] \notin Unresolved

\* After a user Stop nothing is pending, preparing or recording until a new user action.
StopCancelsPendingStart ==
  userStop => sw = "none" /\ (n > 0 => st[n] \notin Live)

\* The core never holds an input as usable for a session that is not preparing or recording.
LateOpenNeverRecords ==
  \A s \in Sessions, i \in Inputs : dev[s][i] = "open" => st[s] \in Live

\* Saved means that the store finished and holds every accepted frame.
SavedIsComplete ==
  \A s \in Sessions : st[s] = "Saved" => save[s] = "complete" /\ com[s] = acc[s]

\* Every session has its own ID. Start and Switch Meeting use a new note. A Folder switch
\* keeps the note and Resume uses the note of an earlier kept session.
FreshIdentity ==
  \A s \in 1..n :
    /\ \A t \in 1..(s - 1) : sid[t] # sid[s]
    /\ kind[s] \in {"start", "meeting"} => \A t \in 1..(s - 1) : note[t] # note[s]
    /\ kind[s] = "folder" => note[s] = note[s - 1]
    /\ kind[s] = "resume" => \E t \in 1..(s - 1) : note[t] = note[s] /\ st[t] \in Kept

\* A text grant was approved for this session or there is none.
NoInheritedGrant ==
  \A s \in Sessions : grant[s] \in {0, s}

\* The capture indicator stays on while an input that the core opened is or may be open.
IndicatorStaysOn ==
  (\E s \in Sessions, i \in Inputs : dev[s][i] \in OsOpen \ {"opened"}) => IndicatorOn

\* Losing one of several inputs leaves a gap. It does not make the meeting incomplete.
GapIsNotIncomplete ==
  \A s \in Sessions : st[s] = "Recording" => ~bad[s]

\* A destination is checked only while the current meeting records. A switch is ignored
\* while Preparing and a capture fault cancels it.
CheckOnlyWhileRecording ==
  sw = "preflight" => st[n] = "Recording"

\* A switch ends a recording only when its destination is ready. A Folder switch is no
\* exception. Without a user Stop or a switch, only a fault ends a recording.
BlockedSwitchKeepsRecording ==
  [][ (n > 0 /\ st[n] = "Recording" /\ st'[n] = "Stopping" /\ ~userStop')
        => \/ bad'[n]
           \/ sw = "preflight" /\ destOk /\ ~MayStillBeOpen ]_vars

\* A switch creates its session only while the destination is still valid.
DestinationRechecked ==
  [][ (n' = n + 1 /\ kind'[n'] \in Switched) => destOk ]_vars

\* Start and Resume are ignored until the current session ends and no switch is pending.
StartWaitsForCurrent ==
  [][ (n' = n + 1 /\ kind'[n'] \notin Switched) => ~Active /\ sw = "none" ]_vars

\* A switch destination records only if every selected input opened.
SwitchNeedsEveryInput ==
  [][ \A s \in Sessions :
        (kind[s] \in Switched /\ st[s] = "Preparing" /\ st'[s] = "Recording")
          => \A i \in Inputs : dev[s][i] = "open" ]_vars

\* Start and Resume give up only when no input is left.
StartUsesRemainingInput ==
  [][ \A s \in Sessions :
        (kind[s] \notin Switched /\ st[s] = "Preparing" /\ ~bad[s] /\ bad'[s])
          => \A i \in Inputs : dev[s][i] \notin {"opening", "opened", "open"} ]_vars

---------------------------------------------------------------------------
(* Liveness, under the fairness in Spec *)

StopTerminates ==
  \A s \in Sessions : (st[s] = "Stopping") ~> (st[s] \in Terminal)

\* The OS confirms every close, even if it is late. Only the next property uses this.
OsConfirmsCloses == WF_vars(\E s \in Sessions, i \in Inputs : CloseDone(s, i))

\* Once its session no longer prepares or records, every input that opened is closed. If the
\* OS never confirms the close, the user is told that the input may still be open.
InputsEventuallyClose ==
  /\ \A s \in Sessions, i \in Inputs :
       (dev[s][i] \in OsOpen /\ st[s] \notin Live) ~> (dev[s][i] \in {"closed", "unconfirmed"})
  /\ OsConfirmsCloses =>
       \A s \in Sessions, i \in Inputs :
         (dev[s][i] \in OsOpen /\ st[s] \notin Live) ~> (dev[s][i] = "closed")

---------------------------------------------------------------------------
(* Reachability. Each claim says that a situation never happens. The       *)
(* checker must refute every one, or the passes above would mean little.   *)

NeverLateOpenAfterCancel ==
  ~ \E s \in Sessions, i \in Inputs : st[s] = "Cancelled" /\ dev[s][i] = "opened"
NeverStartWaitsForLateOpen ==
  ~ (n > 1 /\ st[n] = "Preparing" /\ setup[n] /\ ~EarlierInputsResolved(n))
NeverRecordingAfterMeetingSwitch ==
  ~ (n > 1 /\ kind[n] = "meeting" /\ st[n] = "Recording" /\ st[n - 1] = "Saved")
NeverRecordingAfterFolderSwitch ==
  ~ (n > 1 /\ kind[n] = "folder" /\ st[n] = "Recording" /\ st[n - 1] = "Saved")
NeverRecordingAfterResume ==
  ~ (n > 1 /\ kind[n] = "resume" /\ st[n] = "Recording")
NeverRecordingOnOneInput ==
  ~ (n > 0 /\ st[n] = "Recording" /\ \E i \in Inputs : dev[n][i] = "closed")
NeverStartWithoutFailedInput ==
  ~ (n > 0 /\ st[n] = "Recording" /\ \E i \in Inputs : dev[n][i] = "failed")
NeverPartialDestinationClosed ==
  ~ \E s \in Sessions : /\ kind[s] = "meeting" /\ st[s] = "Failed"
                        /\ \E i, j \in Inputs : dev[s][i] = "closed" /\ dev[s][j] = "failed"
NeverSavedWithGap ==
  [][ ~ \E s \in Sessions, i \in Inputs :
          /\ st[s] = "Stopping" /\ st'[s] = "Saved"
          /\ dev[s][i] = "failed" ]_vars
NeverSavedWithInputMaybeOpen ==
  ~ \E s \in Sessions, i \in Inputs : st[s] = "Saved" /\ dev[s][i] = "unconfirmed"
NeverStartAfterLateClose ==
  [][ ~(MayStillBeOpen /\ ~MayStillBeOpen' /\ ~Active /\ n > 0 /\ n < MaxSessions) ]_vars
NeverWaitingStartBlocked ==
  ~ (n > 1 /\ st[n] = "Failed" /\ setup[n] /\ MayStillBeOpen /\ \A i \in Inputs : dev[n][i] = "none")
NeverStopWhileWaitingForLateOpen ==
  [][ ~(n > 1 /\ st[n] = "Preparing" /\ setup[n] /\ ~EarlierInputsResolved(n)
        /\ ~userStop /\ userStop') ]_vars
NeverFaultDuringCheck ==
  [][ ~(sw = "preflight" /\ sw' = "none" /\ st[n] = "Recording" /\ bad'[n]) ]_vars
NeverRecoverable ==
  ~ \E s \in Sessions : st[s] = "Recoverable"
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
NeverRecheckBlocked ==
  [][ ~(sw = "recheck" /\ sw' = "none" /\ ~userStop' /\ n' = n) ]_vars
NeverSwitchDroppedAfterBadSave ==
  [][ ~(sw = "finish" /\ sw' = "none" /\ ~userStop' /\ save[n] # "complete") ]_vars
NeverSwitchDroppedForInputMaybeOpen ==
  [][ ~(sw = "finish" /\ sw' = "none" /\ ~userStop' /\ save[n] = "complete") ]_vars
=============================================================================
