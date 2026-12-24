# SpokenResponse

One suggested reply of one to three spoken sentences, set so it can be read aloud after one glance. It is the whole live panel. Line breaking and replacement: *Live panel*.

## Anatomy
- **Top line:** one line, `live-context`. It carries the topic (“Priya · rollout plan”), or a problem, or the result of stopping. The microphone level sits at its end.
- **Reply:** the opener (`live-opener`, `text-primary`), then up to two follow-ups (`live-follow`, `text-secondary`). Numbers in the margin, “1” in `accent`. A single sentence gets the turn dash instead.
- **Why This:** a closed disclosure under the reply. Inside: what was said, who and when, what it draws on, and **Useful** / **Incorrect**.

Surface: `bg-panel`, `radius-l`, opaque.

## Hide and Stop
Two small buttons appear at the end of the top line when the pointer is over the panel or the keyboard is in it. Nothing moves when they appear. They are always exposed to VoiceOver, as “Hide Suggestions” and “Stop Meeting”, and always in the menu bar menu.

## States
| State | Top line | Below |
|---|---|---|
| Reply | Topic | One to three sentences |
| Nothing to suggest | “Suggestions appear here when there’s something useful to say.” | — |
| Input lost | “Microphone disconnected. Others are still being recorded.” | The last reply stays |
| Unavailable | “Suggestions stopped working. Still recording.” | — |
| After Stop | See *RecordingStatus* | — |
| Hidden | No panel at all | — |

## Where it appears
The panel is the only place for the current reply. The note window lists earlier ones.

1. **Hide Suggestions** closes the panel until **Show Suggestions**.
2. While screen sharing is detected the panel closes by itself. **Show Suggestions** asks first, and the answer lasts for that share. A manual Hide always wins.

Hiding also hides earlier suggestions in the note window while recording. It never hides the transcript. Never promise that sharing is always detected.

## Reading sizes
S, M (default), L and XL scale the whole reply together; the panel grows taller and never scrolls. Values: *Live panel*.

## Feedback
Two toggle buttons, inside Why This only. One choice at a time; pressing it again clears it. No prompt and no thank-you. Never say that Turnlilt learns from it.

## Accessibility
Read as one region in sentence order; numbers and the dash are hidden. A new reply is announced once, complete. A reply that comes back after Show is not announced again. Spoken text holds 7:1.

## Don’t
Stream words, highlight, scroll, count down, queue replies, or put the logo, icons, scores or model names in the panel.

## Validation
Participants: finding Hide and Stop when they are not visible; when a reply should be replaced. Native: detecting sharing; keyboard focus without taking it from the call; displays and full screen.
