# InlineMessage

A short message inside a window that says what happened and what still works, at one of four levels.

## Levels
| Level | Glyph | Title color |
|---|---|---|
| Progress | Spinner | `text-primary` |
| Error | `xmark.octagon` in `state-error` | `text-primary`; add an action (a native button) |
| Warning | `exclamationmark.triangle` in `state-warning` | `text-primary` |
| Info | `info.circle` in `text-tertiary` | `text-primary` |

Anatomy: glyph in a 14pt box on the first baseline · title (`app-body`, Semibold) · one line in `text-secondary` · optional action. Surface `bg-subtle`, `radius-m`.

## Content
The title states the fact in sentence case; the line below says what still works or what to do. Never “Something went wrong”; never call a partial result complete.

## Don’t
Use red for anything that is not an error; show an icon without words; use it inside the live panel (the panel shows status through the mark).
