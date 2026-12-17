# MeetingLifecycle

From the moment a meeting can start to a saved note: the start summary, the states, save outcomes, Resume, Switch Meeting and the separators in the transcript.

## Before Start
The same summary appears wherever a meeting can start: the calendar notification, the menu bar menu and Library Home. There is no mandatory setup window.

| Row | Shows |
|---|---|
| Space · Folder | The effective Space and Folder (“Acme · Payments Platform”, or “Acme · No Folder”) |
| Inputs | Every selected input (“MacBook Pro Microphone, System audio (Zoom)”) |
| Keep Audio | Pop-up with the Settings value; set here, locked while recording (*AudioRetention*) |
| Suggestions | “On This Mac”, or the provider with **Review…** (*PrivacyDisclosure*) |
| Objective | Optional, this meeting only; never saved to the Folder |

- No Space: “Choose a Space to start.” and **Start Meeting** disabled. No Folder is valid.
- A selected input is denied: the error under the summary and Start disabled until it is fixed or deselected.
- The meeting already recording: **Open Note**. Another meeting while one records: **Switch Meeting…**.
- **Resume** shows the same summary (Keep Audio starts from Settings) and starts a new recording in the existing note, with fresh checks.
- Changing the Folder within the same Space stops the current recording and starts a new one in the same note. Filing a saved note changes no permissions.

## States
| State | Means | Shown as |
|---|---|---|
| Preparing | Start was pressed; inputs are opening. Nothing is saved yet. | `circle.dotted` + “Preparing to record…” |
| Recording | Capture is on. | `record.circle` + “Recording · 12 min” |
| Recording with a lost input | One input dropped; capture continues on a remaining authorized input; the transcript marks the gap. | `exclamationmark.circle` + “Microphone disconnected. Recording continues with system audio.” |
| Stopping | **Stop Meeting** was pressed; capture is closing. | `stop.circle` + “Stopping…” |
| Saving | Capture has ended; the note is being written. | spinner (windows) or `square.and.arrow.down` (menu bar) + “Saving the note…” |
| Saved | The note is on disk, complete. | `checkmark.circle` in `state-success` + “Note saved” + **Open Note** |
| Incomplete Recording | Saved, but part is missing; includes losing the last input, which ends capture. | `exclamationmark.triangle` + what was saved + **Open Note** |
| Save Failed | Not saved as a note. Says what, if anything, can be recovered. | `xmark.octagon` + one of three messages below |

Silence is not a lost input. Stopping is not Saving, and Saving is not Saved.

## Save Failed
| Situation | Title | Action |
|---|---|---|
| Nothing was committed | “This meeting couldn’t be saved” | **Show Details** |
| A verified transcript prefix can be recovered | “Part of the transcript is available” | **Recover Note** |
| Verified retained audio and transcript can be recovered | “Part of the recording is available” | **Recover Note** |

Offer **Recover Note** only when recoverable data was verified. Never say a recording was kept because Keep Audio was on. Saved may close itself; Incomplete Recording and every Save Failed stay until the user acts (menu header, status item, panel).

## Switch Meeting
While Weekly Sync (A) records, the user starts Design Review (B):
1. **Confirm**, naming both: “Switch to Design Review?” · **Keep Recording** (default) or **Switch Meeting**. Keep Recording or dismissing leaves A recording.
2. **Check B without opening inputs.** If B is blocked, say that A is still recording and offer **Stop Current Meeting** and **Keep Recording**.
3. **Stop and save A.** If A’s save fails or is partial, B does not start (“Weekly Sync wasn’t fully saved, so Design Review didn’t start.”).
4. **Recheck B.** If it fails: “Weekly Sync was saved. Design Review hasn’t started.”
5. **Start B** in a new note and recording with its own permissions. A Show Anyway exception never carries over; a manual Hide does. Never promise switching without a gap.

## Separators
- **Input gap** (inside a recording): `separator` hairline with “14:20–14:24 · microphone disconnected, system audio only”.
- **New recording** (Resume, Folder change): “Resumed at 14:41 · 9 min not recorded” (transcript) or “Resumed at 14:41” (note).
- `app-caption`, `text-tertiary`, accessible as a separator with the full sentence. Times only: no IDs, boxes or log lines.

## Don’t
Show a percentage you don’t know, call a partial save complete, auto-dismiss a failure, say “Done”, open the note without being asked, or start B before A is saved.

## Validation
Native: real durations of Stopping, Saving and the Switch Meeting checks; what can actually be verified as recoverable. Participants: whether the start summary is read, and whether “Incomplete Recording” is understood without opening the note.
