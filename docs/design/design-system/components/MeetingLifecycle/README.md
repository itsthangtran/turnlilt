# MeetingLifecycle

The states of a meeting from Start to a saved note, the messages for each save outcome, Resume, and the quiet separator between recordings.

## States
| State | Means | Shown as |
|---|---|---|
| Preparing | Start was pressed; the microphone is opening. Nothing is saved yet. | `circle.dotted` + “Preparing to record…” |
| Recording | Capture is on. | `record.circle` + “Recording · 12 min” |
| Stopping | **Stop Meeting** was pressed; capture is closing. | `stop.circle` + “Stopping…” |
| Saving | Capture has ended; the note is being written. | spinner (windows) or `square.and.arrow.down` (menu bar) + “Saving the note…” |
| Saved | The note is on disk, complete. | `checkmark.circle` in `state-success` + “Note saved” + **Open Note** |
| Incomplete Recording | Saved, but part of the recording is missing. | `exclamationmark.triangle` + what was saved + **Open Note** |
| Save Failed | The note could not be saved. | `xmark.octagon` + cause and fix + **Try Again** |

Rules:
- Stopping is not Saving, and Saving is not Saved. Show Saved only after the note is on disk; never for a partial save.
- Saved may close itself (the panel message after a few seconds). Incomplete Recording and Save Failed never disappear on their own: they stay in the menu header and the status item until the user opens, retries or dismisses them.
- The note does not open automatically; **Open Note** opens it.
- Playback is unavailable while saving (*AudioRetention*).

## Resume
**Resume** (toolbar row, after Stop) starts a new recording inside the same note, with its own context, permissions and Keep Audio setting. It never continues the old recording silently.

## Session separator
Between recordings, the transcript and the note show a `separator` hairline with one caption in `app-caption`, `text-tertiary`: “Resumed at 14:41 · 9 min not recorded” (transcript) or “Resumed at 14:41” (note). Accessible as a separator: “Recording 2 started at 14:41, 9 minutes after recording 1 ended.” No IDs, no boxes, no technical log lines.

## Don’t
Show a percentage you don’t know, call a partial save complete, auto-dismiss a failure, say “Done”, or open the note without being asked.

## Validation
Native: real durations of Stopping and Saving (whether Stopping needs to be visible at all). Participants: whether “Incomplete Recording” is understood without opening the note.
