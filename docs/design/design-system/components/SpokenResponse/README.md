# SpokenResponse

How a suggested reply of one to three spoken sentences is set, so it can be read aloud after one glance, and when it may change. Full rules: *Live panel*.

## Anatomy
Context line (who and what, about 30 characters at most; no logo; the recording capsule on the right shows the microphone level and holds Stop Meeting) · opener (`live-opener`, `text-primary`) · up to two follow-ups (`live-follow`, `text-secondary`) · numbers 1–3 in the hanging margin, “1” in `accent`, or the turn dash for a single sentence · **Why This**, a closed disclosure under the reply (its expanded content holds the optional *SuggestionFeedback*). Surface: opaque `bg-panel`, `radius-l`. Nothing else goes inside the reply: no feedback buttons, icons or controls.

## Variants
- **One sentence:** turn dash, no number.
- **Two or three sentences:** numbers, “1” in `accent`.
- **Empty:** context line only, reading “Suggestions appear here when there’s something useful to say.”
- **Unavailable:** the warning glyph (`exclamationmark.triangle`, `state-warning`) at the start of the context line and the words in `state-warning`; never a placeholder sentence. Saving uses the spinner. Same 14pt box, so the words start at one edge.
- **Saved and failures:** after Stop the panel shows the *MeetingLifecycle* message: “Note saved” with **Open Note** (may close by itself), or Incomplete Recording / Save Failed (stay until acted on). The note never opens by itself.
- **Where it appears** follows one ordered rule, first match wins (*Live panel › Where suggestions appear*): (1) manual Hide hides the current and earlier suggestions; (2) detected screen sharing hides them unless the user chose **Show Anyway** for this share in this meeting; (3) **Keep Suggestions Floating** is on, or no active Live view is visible: floating only; (4) otherwise docked in the Live tab only.
- **Docked:** the same reply inside the note window’s **Live** tab, while that view is visible and active. Same anatomy and type on `bg-panel`, `radius-l`, a `separator` hairline instead of the window shadow. No control moves it (no Pop Out or Show in Note Window). Only one of floating or docked shows at a time. **Keep Suggestions Floating** (a checked menu item, off by default, personal, remembered across restarts and Folders) overrides docking only; the Live tab still lists earlier suggestions without copying the current one.
- **Moving or restoring** a reply (docked ↔ floating, or after Show) shows it in place: no arrival crossfade, no second VoiceOver announcement.
- **Suggestions Hidden:** after **Hide Suggestions** the floating panel closes completely (no strip) and the Live tab shows only “Suggestions Hidden” with **Show Suggestions**; earlier suggestions are hidden too. Recording continues; status and **Stop Meeting** stay in the menu bar. A new reply never brings them back; manual Hide survives window changes, docking, display reconnects and a direct Switch Meeting.
- **Hidden for screen sharing:** “Suggestions hidden while you share your screen.” The menu offers **Show Anyway…**, which warns “People in the meeting may see your suggestions, depending on what you share.” with **Cancel** (default, keeps them hidden) and **Show Anyway**. No Always Allow. The exception ends with a manual Hide, when the share ends or is replaced, and when the meeting ends or is switched. **Show Suggestions** clears a manual Hide but, while sharing, goes through the same warning. Hiding suggestions never hides a shared note window or transcript; never claim detection or capture exclusion is guaranteed.
- **Compact (optional):** the floating panel reduced to its context line and capsule. Not hiding: a new suggestion still appears. Never labeled Hide.

## Stability
Replace on a meaningful change in conversational relevance, not merely on a speaker turn.
- A complete reply appears at once; never streamed or animated word by word. Never promise a reply when a speaker finishes.
- Keep a useful reply while the user may be reading it. Acknowledgments, interruptions, another speaker’s turn and routine updates don’t replace a still-relevant reply mid-read.
- Remove a reply when its premise is corrected, the question is resolved or the topic materially changes; replace it only if there is a better one.
- Never queue replies for display one after another; never remove a relevant reply on a timer.
- The floating panel shows only the current suggestion. Earlier suggestions live in the Live tab, newest first, with their times (`note-body`).
- Replacement uses the crossfade in *Motion*.

## Content
The opener is a complete sentence that works alone. Follow-ups give a reason, condition or next step. Phrases of at most 32 characters (opener) and 42 (follow-ups) at size M. Technical terms, numbers and units stay exactly as spoken (“orders-v2”, “p95”, “250 ms”).

## Accessibility
Read as one region in sentence order; numbers and dash are hidden from assistive technology. A new reply is announced once, complete. Spoken text holds 7:1 contrast.

## Don’t
Put the Turnlilt mark in the panel, stream words in, stack or queue several replies, highlight words, scroll, add pause buttons, progress bars, countdowns, confidence scores, model names, emoji, icons or feedback controls inside the reply, or use this layout for notifications.

## Validation
Participants: when people expect a reply to be replaced, and whether keeping it through other speakers’ turns helps or confuses. Native: docking, Hide and Show Anyway across Spaces, full screen and display reconnects; how reliably screen sharing is detected.
