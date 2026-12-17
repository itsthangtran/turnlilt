# AskField

A field at the bottom of a window for questions about meetings, with a short answer that quotes the transcript.

## Scope
The scope follows the view, and the placeholder names it: “Ask about this meeting” (meeting note), “Ask about this meeting so far” (note window while recording), “Ask about <folder>” (folder page), “Ask about your meetings” (Home). After an answer it reads “Ask a follow-up”. Never in the live panel: the panel only says what to say next.

## Anatomy
- **Field:** the floating control bar shape: 48pt, `radius-full`, `bg-elevated`, `shadow-popover`, centered at the bottom of the reading column, `space-4` + 4pt above the window edge. Placeholder in `text-tertiary`. Keyboard focus adds `focus-ring`, 3pt outside.
- **Send:** round 32pt button inside the field: `text-disabled` while empty, `accent-fill` with `text-on-accent` once there is text.
- **Tray:** suggestions and answers never float as a separate popover. They open in one tray that grows up from the field and wraps it: `bg-elevated`, `shadow-popover`, 4pt inset around the field on the sides and bottom, and a corner radius concentric with the field (field radius 24 + inset 4 = 28pt). Content inside starts on the field’s text edge (24pt from the tray edge). The tray closes back to the field alone.
- **Suggestions:** on focus, the tray shows a “Try asking” label and up to four plain rows, 28pt, `app-body`, `radius-m` hover. No chips.
- **Answer:** in the tray: the question (`app-body`, Semibold) with Copy and Close, the answer in `note-body`, then quotes under a `separator` hairline in the Decisions evidence type (italic `note-quote`, speaker in `text-tertiary`, timestamp as an `accent` link). A footer in `text-tertiary` says where the answer came from and that it is not saved. The quotes carry the accessible name “What was said”.
- **Reused for summary sentences (Show What Was Said):** in a meeting note, hovering or focusing a summary sentence tints it `bg-subtle` and shows a 24pt `magnifyingglass` button in the right margin (`fill-hover`, `fill-pressed`; tooltip and accessibility label “Show What Was Said”). It opens a popover below the sentence (`radius-l`), as wide as the reading column: the label “What was said” (`app-caption`, Semibold, `text-tertiary`), a one-line paraphrase in `note-body`, then the quotes under the hairline. No quote: “No quote supports this sentence.” Space opens it, Esc closes it.

## States
Rest · Focus with suggestions · Typing · Loading (spinner, “Reading the transcript…”, Stop) · Answer · No answer (“The transcript doesn’t mention …” and the closest topic) · Error (InlineMessage, Error level, Try Again).

## Content
Answer in one or two short sentences, then the quotes. Every answer has at least one quote with a timestamp; if none exists, use No answer. Never answer from general knowledge. From a folder or Home, the quote names the meeting and date.

## Don’t
Put it in the live panel; show suggestions or answers as a separate `radius-l` popover above the field (two shapes with different corners); add a model picker, attachments or a history menu; box the quotes inside the answer (one container level); stream the answer word by word to VoiceOver (announce it once, complete); use sparkles or “AI” labels.
