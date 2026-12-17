# NativeMenus

Menus, tooltips, progress, disclosures and dividers, used natively with Turnlilt copy rules, and the order of the menu bar and meeting menus.

## Rules
- **Menus:** Title Case items; a checkmark for the current choice and for checked preferences; an ellipsis for items that need more input or a confirmation (**Show Anyway…**, **Switch Meeting…**); disabled items stay visible; no icons on Turnlilt’s own actions (standard items keep the icons macOS 27 gives them, see *Iconography*).
- **Tooltips:** sentence case, describe the action (“Play from 12:41”, “Go to 12:41” without audio), only on icon-only controls.
- **Progress:** determinate only when the fraction is real; otherwise a spinner with words (“Saving the note…”). Never a percentage for Stopping or Saving you don’t know.
- **Disclosures:** native triangles, Title Case label, quiet metadata beside it in `text-tertiary`.
- **Dividers:** `separator`, 1pt at most.

## Menu bar menu
Opened from the status item (*RecordingStatus*). Its order is fixed so Stop Meeting is always found in the same place:
1. **Header** (disabled, `text-tertiary`, sentence case): the state in words: “Recording · Payments Platform · 12 min”, “Recording · Suggestions Hidden”, “Saving the note…”, “Note saved”, “Incomplete Recording”, “Save Failed”, or “Coming Up” when idle.
2. **Problem or notice**, if any: one InlineMessage-style row (glyph, title, line), at most one: a lost input, suggestions hidden for screen sharing, a save failure.
3. **Primary actions:**
   - Idle: the next meeting with its start summary (Space · Folder, inputs, Keep Audio, suggestions; *MeetingLifecycle*), then **Start Meeting**. Another meeting while one records: **Switch Meeting…**; the meeting already recording: **Open Note**.
   - While capture is on: **Stop Meeting** first; then **Hide Suggestions**, **Show Suggestions** (after a manual Hide) or **Show Anyway…** (only while hidden for screen sharing); then **Keep Suggestions Floating** (checked item, off by default, personal, remembered across restarts and Folders).
   - After saving: **Open Note**. Incomplete Recording: **Open Note**. Save Failed: **Recover Note** only when recoverable data was verified, otherwise **Show Details…**.
4. **This recording** (read-only while recording): Suggestions (“On This Mac” or the provider) and Keep Audio. They are set before Start; the only change allowed is **Turn Off Remote Suggestions**.
5. **Standard items:** Open Turnlilt, Settings…, Quit Turnlilt.

No account, sign-in, sync or plan items.

## Meeting menu (recording capsule)
Microphone (level and device), Folder for this meeting (changing it within the Space starts a new recording in the same note), Suggestions and Keep Audio (read-only), Audio Settings…. Same rules as above.
