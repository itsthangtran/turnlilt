# SuggestionFeedback

An optional, quiet way to mark a suggestion **Useful** or **Incorrect**, kept outside the spoken reply.

## Where
- Inside an expanded **Why This** disclosure, below its quote: the floating panel and the docked Live view.
- On an earlier suggestion in the Live tab or the meeting review: shown on hover or keyboard focus, and always once marked.
- Never beside a sentence, never in the reply itself, never as icons.

## Anatomy and states
Two native toggle buttons (push on/off), small size, Title Case: **Useful**, **Incorrect**. One choice at a time; choosing the other switches, choosing the same again clears it. Selected: the button’s on state with a checkmark, and “Marked useful.” in `app-caption`, `text-tertiary`. Group label for assistive technology: “Feedback on this suggestion”; each button exposes its pressed state. Reachable by Tab and Space.

## Rules
- Optional and silent: no prompt, no toast, no interruption during the meeting.
- Stored with the meeting on this Mac, tied to that suggestion. Never say that Turnlilt learns from it, sends it or acts on it.
- No thumbs, stars, reactions or ratings.

## Validation
Participants: whether feedback is used at all, and whether Incorrect is enough without a reason.
