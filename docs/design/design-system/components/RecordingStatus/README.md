# RecordingStatus

How Turnlilt shows that it is recording, separate from the logo: a status glyph beside the menu bar mark, and the recording capsule with its live microphone level.

## Menu bar status item
One status item: the template mark (`turnlilt-mark-template.svg`, never recolored or animated), followed while a meeting is active by one SF Symbol as a template image. **A circle means capture is open.**

| State | Glyph after the mark | Accessible label |
|---|---|---|
| Idle | none | “Turnlilt” |
| Preparing | `circle.dotted` | “Turnlilt, preparing to record” |
| Recording | `record.circle` | “Turnlilt, recording” |
| Recording with a lost input | `exclamationmark.circle` | “Turnlilt, recording, microphone disconnected” (names the input) |
| Stopping | `stop.circle` | “Turnlilt, stopping the recording” |
| Saving | `square.and.arrow.down` | “Turnlilt, saving the note” |
| Incomplete Recording | `exclamationmark.triangle` | “Turnlilt, recording incomplete” |
| Save Failed | `xmark.octagon` | “Turnlilt, save failed” |

- Shown whenever capture is on, including with suggestions hidden and every Turnlilt window closed or minimized.
- Incomplete Recording and Save Failed stay until the user opens the note, retries or dismisses them in the menu; Saved returns to Idle at once (the menu header offers **Open Note**).
- No elapsed time, text or color in the menu bar by default. The menu (*NativeMenus*) carries the words: “Recording · Payments Platform · 12 min”, any problem as an InlineMessage row, then **Stop Meeting**.
- Glyph changes are instant; nothing blinks or pulses.

## Inputs
- **Before Start:** a selected input whose access is denied blocks capture; Start stays disabled until it is fixed or deselected (*MeetingLifecycle*).
- **During capture:** losing one input marks a gap in the transcript and continues only on a remaining authorized input: “Microphone disconnected. Recording continues with system audio.” The glyph becomes `exclamationmark.circle`.
- **Last input lost:** capture ends as Incomplete Recording.
- **Silence is not loss:** the level rests at its floor; no warning.

## Recording capsule
A 28pt capsule (`bg-subtle`, `radius-full`) in the floating panel’s context line and the note window’s toolbar row: the microphone level and a chevron (the meeting menu), a hairline, then **Stop Meeting** (a neutral 9pt square, never red).

**Microphone level:** four 2.5pt bars in `state-listening`, `radius-full`.
- Reports the actual microphone input; at silence every bar rests at its 3pt floor and stays still. It never idles, breathes or simulates activity, and it is not a waveform.
- Microphone only: it never stands for system audio. A lost system source is said in words beside it. A disconnected microphone turns the level into a static `mic.slash`.
- Level unavailable (preparing, device switching): a static `mic` glyph in the same place.
- Reduce Motion: stepped updates, at most four a second, no easing.
- Accessibility: the meeting menu button is “Microphone on, [device]”; level changes are not announced. It is never the only sign of recording.

## Don’t
Recolor, animate, badge or replace the mark; use a red dot; show a timer or warning text in the menu bar by default; put the level anywhere but the capsule and the meeting menu; build an audio dashboard.

## Validation
Native: the glyph beside the mark in a crowded menu bar and behind the notch, and what remains visible when macOS hides status items for space; level smoothing. Participants: whether the glyph is noticed without searching for it.
