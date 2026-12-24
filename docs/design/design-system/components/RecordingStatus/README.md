# RecordingStatus

How Turnlilt says that it is recording, and what happened after Stop: a glyph beside the menu bar mark, a microphone level, and one line of words.

## Menu bar
The template mark, never recolored or animated, followed by at most one SF Symbol as a template image.

| State | Glyph | Accessible label |
|---|---|---|
| Idle | none | “Turnlilt” |
| Recording | `record.circle` | “Turnlilt, recording” |
| Recording with a problem | `exclamationmark.circle` | “Turnlilt, recording, microphone disconnected” (names the problem) |
| Needs attention | `exclamationmark.triangle` | “Turnlilt, microphone access is off” or “Turnlilt, a meeting couldn’t be saved” |

A circle means recording is on. The glyph shows whenever recording is on, also with the panel hidden and every window closed. After Stop it stays until every input has closed.

## Microphone level
Four 2.5pt bars in `state-listening`, in the panel’s top line, the note window and Settings › Microphone. It reports the real microphone only. In silence the bars rest at 3pt and stay still. It never idles or pretends, and it never stands for other people’s audio. With Reduce Motion it updates in steps, at most four a second.

## After Stop
One line, in the panel; if the panel is hidden, as the first row of the menu.

| Result | Words | Button |
|---|---|---|
| Saving | “Saving…” | — |
| Saved | “Saved · 42 min” | **Open Note** |
| Saved, but incomplete | “Stopped at 31:02. Everything before that is saved.” | **Open Note** |
| Not saved | “This meeting couldn’t be saved.” | **Recover Note**, only when recoverable data was verified |

Saved closes by itself. The other two stay until the user acts. Never “Saved” before the note is on disk.

## Losing an input
One input lost: recording continues with the other and the transcript marks the gap. The last input lost: recording ends as incomplete. Silence is not a lost input.

## Don’t
Use a red dot, pulse or blink, put time or text in the menu bar, or show “Preparing” or “Stopping” as separate states.

## Validation
Native: the glyph in a crowded menu bar and behind the notch; smoothing of the level; what can really be recovered. Participants: whether the glyph is noticed without looking for it.
