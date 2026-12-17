# InlineMessage

A short message inside a window or menu that says what happened and what still works, at one of five levels.

## Levels
| Level | Glyph | Use |
|---|---|---|
| Progress | Spinner | Stopping, saving, loading: “Saving the note…” |
| Success | `checkmark.circle` in `state-success` | Only a saved note (“Note saved” + **Open Note**) |
| Error | `xmark.octagon` in `state-error` | Needs action: the three Save Failed messages (*MeetingLifecycle*), a denied input before Start; add an action (a native button) |
| Warning | `exclamationmark.triangle` in `state-warning` | Degraded but working: an input lost during capture, Incomplete Recording, remote processing stopped or unavailable, audio can’t be found |
| Info | `info.circle` in `text-tertiary` | Facts with nothing to fix: audio not kept or expired, on-device processing, a review needed before Start, suggestions hidden while sharing |

Anatomy: glyph in a 14pt box on the first baseline · title (`app-body`, Semibold) · one line in `text-secondary` · optional action. Surface `bg-subtle`, `radius-m`. In a menu, the same glyph, title and line without the surface.

## Content
The title states the fact in sentence case (or a fixed state name: **Incomplete Recording**, **Save Failed**); the line below says what still works or what to do. Never “Something went wrong”; never call a partial result complete. Wording sets: *Content & writing*.

## Persistence
Success and progress may disappear on their own. Incomplete Recording and every Save Failed never disappear on their own; they stay until the user opens, recovers or dismisses them. **Recover Note** appears only when recoverable data was verified.

## Don’t
Use red for anything that is not an error; show an icon without words; use green without a checkmark; put a message inside the spoken reply (the panel shows status in its context line).
