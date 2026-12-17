# SpokenResponse

How a suggested reply of one to three spoken sentences is set, so it can be read aloud after one glance. Full rules: *Live panel*.

## Anatomy
Context line (who and what, about 30 characters at most; no logo, the controls capsule on the right shows the live level) · opener (`live-opener`, `text-primary`) · up to two follow-ups (`live-follow`, `text-secondary`) · numbers 1–3 in the hanging margin, “1” in `accent`, or the turn dash for a single sentence. Surface: opaque `bg-panel`, `radius-l`.

## Variants
- **One sentence:** turn dash, no number.
- **Two or three sentences:** numbers, “1” in `accent`.
- **Empty:** context line only, reading “Listening”.
- **Saved:** after Stop, “Note saved” with Open Note; the panel closes on Open Note or after 10 seconds, paused while the pointer is over it.
- **Unavailable:** the InlineMessage warning glyph (`exclamationmark.triangle`, `state-warning`) at the start of the context line and the words in `state-warning`; never a placeholder sentence. Errors use `xmark.octagon` in `state-error`; saving uses the spinner. Same 14pt box, so the words start at one edge.
- **Docked:** the same reply inside the note window’s Live tab while a meeting records. It appears automatically while the note window is visible on screen (also side by side with the meeting app), and the floating panel hides; when the note window is covered, minimized or closed, the panel floats again. Same anatomy and type on `bg-panel`, `radius-l`, a `separator` hairline instead of the window shadow. No control moves it (no Pop Out or Show in Note Window); Keep Suggestions Floating in the menu bar menu is the one override. Earlier replies are listed below it (`note-body`, with times); reading back happens there, never in the floating panel. Only one of floating or docked shows at a time.

## Content
The opener is a complete sentence that works alone. Follow-ups give a reason, condition or next step. Phrases of at most 32 characters (opener) and 42 (follow-ups) at size M. Technical terms, numbers and units stay exactly as spoken (“orders-v2”, “p95”, “250 ms”).

## Accessibility
Read as one region in sentence order; numbers and dash are hidden from assistive technology. Spoken text holds 7:1 contrast.

## Don’t
Put the Turnlilt mark in the panel, stream words in, stack several replies, highlight words, scroll, add confidence scores, model names, emoji or icons, or use this layout for notifications.
