# NativeMenus

Menus, tooltips, progress, disclosures and dividers, used natively with Turnlilt copy rules, and the order of the menu bar menu.

## Rules
- **Menus:** Title Case items; a checkmark for the current choice; an ellipsis for items that need more input; disabled items stay visible; no icons on Turnlilt’s own actions (standard items keep the icons macOS 27 gives them, see *Iconography*).
- **Tooltips:** sentence case, describe the action (“Play from 12:41”, “Go to 12:41” without audio), only on icon-only controls.
- **Progress:** determinate only when the fraction is real; otherwise a spinner with words (“Saving the note…”). Never a percentage for Stopping or Saving you don’t know.
- **Disclosures:** native triangles, Title Case label, quiet metadata beside it in `text-tertiary`.
- **Dividers:** `separator`, 1pt at most.

## Menu bar menu
Opened from the status item (*RecordingStatus*). Its order is fixed so Stop Meeting is always found in the same place:
1. **Header** (disabled, `text-tertiary`, sentence case): the state in words: “Recording · Payments Platform · 12 min”, “Recording · Suggestions Hidden”, “Saving the note…”, “Note saved”, “Incomplete Recording”, “Save Failed”, or “Coming Up” when idle.
2. **Problem**, if any: one InlineMessage-style row (glyph, title, line), at most one.
3. **Primary actions:** while capture is on, **Stop Meeting** first, then **Hide Suggestions** or **Show Suggestions**, then **Keep Suggestions Floating**. After saving: **Open Note**; after a failure: **Try Again** or **Open Note**, and **Dismiss** for Incomplete Recording. Idle: **Start Meeting**.
4. **Meeting settings:** Folder ▸, Keep Audio for This Meeting ▸, Suggestions ▸ (On This Mac, Remote…).
5. **Standard items:** Open Turnlilt, Settings…, Quit Turnlilt.

No account, sign-in, sync or plan items.

## Meeting menu (recording capsule)
Microphone (with the level and device choices), Folder for this meeting, Suggestions (where they run), Keep Audio for This Meeting, Audio Settings…. Same rules as above.
