# AskField

A field at the bottom of a window for questions the user asks about meetings, with a short answer that quotes the transcript. Ask is always started by the user and is separate from live suggestions.

## Scope
The scope follows the view, and the placeholder names it:

| Where | Scope | Placeholder |
|---|---|---|
| Note window while recording | What the user can access from the current recording | “Ask about this meeting so far” |
| Meeting note | The selected note | “Ask about this meeting” |
| Folder page | Meetings in the selected Folder | “Ask about this folder” |
| Space page | Meetings in the selected Space | “Ask about this space” |
| Library Home | None until a Space or one of its Folders is chosen | “Choose where to search” |

After an answer the placeholder reads “Ask a follow-up”. Where the scope can change (Home, a Space), a small scope pull-down sits at the field’s leading edge (28pt capsule, `bg-subtle`, 12pt Medium): “Choose where to search” until a Folder or Space is chosen, then its name. Elsewhere the scope is fixed by the view and named by the placeholder and the answer’s footer. Never search across Folders without an explicit choice, and never across Spaces: every scope sits inside one Space. Answers use only content the user can open in that scope. Never in the live panel: the panel only says what to say next.

## Anatomy
- **Field:** the floating control bar shape: 48pt, `radius-full`, `bg-elevated`, `shadow-popover`, centered at the bottom of the reading column, `space-4` + 4pt above the window edge. Placeholder in `text-tertiary`. Keyboard focus adds `focus-ring`, 3pt outside.
- **Send:** round 32pt button inside the field: `text-disabled` while empty, `accent-fill` with `text-on-accent` once there is text.
- **Tray:** suggestions and answers never float as a separate popover. They open in one tray that grows up from the field and wraps it: `bg-elevated`, `shadow-popover`, 4pt inset around the field on the sides and bottom, and a corner radius concentric with the field (field radius 24 + inset 4 = 28pt). Content inside starts on the field’s text edge (24pt from the tray edge). The tray closes back to the field alone.
- **Suggestions:** on focus, the tray shows a “Try asking” label and up to four plain rows, 28pt, `app-body`, `radius-m` hover. No chips.
- **Answer:** in the tray: the question (`app-body`, Semibold) with Copy and Close, the answer in `note-body`, then quotes under a `separator` hairline (italic `note-quote`, speaker in `text-tertiary`, timestamp as an `accent` link). From more than one meeting, each quote also names its meeting and date: “Marco · Weekly Sync, 12 Dec · 12:20”. A footer in `text-tertiary` names the scope and says the answer is not saved. The quotes carry the accessible name “What was said”.
- **Reused for summary sentences (Show What Was Said):** in a meeting note, hovering or focusing a summary sentence tints it `bg-subtle` and shows a 24pt `magnifyingglass` button in the right margin (`fill-hover`, `fill-pressed`; tooltip and accessibility label “Show What Was Said”). It opens a popover below the sentence (`radius-l`), as wide as the reading column: the label “What was said” (`app-caption`, Semibold, `text-tertiary`), a one-line paraphrase in `note-body`, then the quotes under the hairline. No quote: “No quote supports this sentence.” Space opens it, Esc closes it.

## States
| State | Shown |
|---|---|
| Rest, Focus with suggestions, Typing | Field, tray with suggestions |
| Loading | Spinner, “Reading the transcript…”, Stop |
| Answer | Answer and quotes |
| Scope required | “Choose where to search”; Send stays disabled until a scope is chosen |
| Review before sending | Only when no on-device answer is available: the per-question review sheet (*PrivacyDisclosure*, “This question only”). **Cancel** sends nothing |
| No supporting evidence | The meetings were read and say nothing on it: “The transcript doesn’t mention …” and the closest topic, without quotes |
| Source unavailable | A meeting in scope can’t be read right now: Warning naming it; answer from the rest, saying so |
| Access revoked | The user can no longer open a meeting that was in scope: Info naming it; its content is left out, never quoted |
| Insufficient access | The content isn’t in this scope: Info, and where to ask instead |
| Processing unavailable | Warning: “Answers aren’t available right now. Your question wasn’t sent.” + **Try Again**. Never say that asking always needs a network connection |
| Request cancelled | “Stopped. Nothing was sent or saved.” |
| Error | InlineMessage, Error level, **Try Again** |

## Content and grounding
Answer in one or two short sentences, then the quotes. Every factual answer has at least one quote with its timestamp (and meeting and date when several meetings are in scope); if none exists, use No supporting evidence. Never answer from general knowledge or present it as meeting content. Prefer on-device processing whenever it can answer. A remote answer needs its own review for each question, follow-ups included; Ask never reuses a live-suggestions approval, and never changes Folder context or hotwords by itself.

## Don’t
Put it in the live panel; show suggestions or answers as a separate `radius-l` popover above the field (two shapes with different corners); add a model picker, attachments, a conversation history or sidebar; box the quotes inside the answer (one container level); stream the answer word by word (announce it once, complete); use sparkles, “AI” labels or chat bubbles.

## Validation
Participants: whether the scope pull-down is found on Home, and whether “no supporting evidence” is trusted rather than read as a failure. Native: tray height with long answers at large text sizes.
