# AskField

A field at the bottom of a page for questions about what was said, with a short answer and the quotes behind it. The user always starts it. It is never in the live panel.

## Scope
The page is the scope, and the placeholder names it. There is nothing to choose.

| Page | Placeholder |
|---|---|
| Meeting note, during or after | “Ask about this meeting” |
| Folder | “Ask about this Folder” |

Home has no field. An answer never uses another Folder or another Space.

## Anatomy
- **Field:** 48pt, `radius-full`, `bg-elevated`, `shadow-popover`, centered under the reading column. Send is a 32pt round button: `text-disabled` when empty, `accent-fill` with text.
- **Tray:** examples and answers open in one tray that grows up from the field and wraps it, 4pt inset, so its corner is 24 + 4 = 28pt.
- **Answer:** the question with Copy and Close; one or two sentences in `note-body`; the quotes in `note-quote` with speaker and time. From a Folder, each quote also names its meeting. A caption says where it came from and that it isn’t saved.

## States
| State | Shows |
|---|---|
| Rest, focus | The field; on focus, up to three examples |
| Working | Spinner, “Reading the transcript…”, Stop |
| Answer | Sentences and quotes |
| Not in the meeting | “This meeting doesn’t mention a budget.” |
| Failed | “Couldn’t get an answer.” + **Try Again** |

If a meeting in the Folder can’t be read, answer from the rest and say so in the caption.

## Rules
- Every answer has at least one quote. No quote, no answer.
- Never answer from general knowledge. Never stream words; show and announce the answer once, complete.
- **Show What Was Said** uses the same quotes: point at a summary sentence, press the `magnifyingglass` button in the margin, and they open below it.

## Don’t
Add a scope menu, a history, attachments, a model picker, chips, sparkles or chat bubbles.

## Validation
Participants: whether “doesn’t mention” is trusted rather than read as a failure. Native: long answers at large text sizes.
