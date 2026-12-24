# InlineMessage

One sentence that says what happened, and at most one button that fixes it.

| Level | Glyph | Use |
|---|---|---|
| Progress | Spinner | Saving, writing the summary |
| Success | `checkmark.circle`, `state-success` | A saved note |
| Warning | `exclamationmark.triangle`, `state-warning` | Something is missing but the rest works |
| Error | `xmark.octagon`, `state-error` | It can’t continue until someone acts |
| Info | `info.circle`, `text-tertiary` | Rare. If nothing is wrong, usually say nothing |

**In a window:** `bg-subtle`, `radius-m`; title in `app-body` Semibold, one optional line in `text-secondary`, one optional button. **In the panel, the menu and the pop-up:** glyph and sentence only, no surface.

## Rules
- Show one message at a time: the one that blocks recording first.
- Say what still works. “Microphone disconnected. Others are still being recorded.”
- Warnings and errors stay until they are resolved. Progress and success go away by themselves.

## Don’t
Announce normal conditions, such as local processing or audio that isn’t kept. Use red for anything that isn’t an error, green without the checkmark, or an icon without words.
