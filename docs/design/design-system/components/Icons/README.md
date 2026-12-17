# Icons

Every SF Symbol in use, by exact name, with where it appears. Rules: *Iconography*. This list is the handoff: the app uses these names with the real symbols; the preview shows stand-ins.

## In use

| Group | Symbol | Where |
|---|---|---|
| Navigation | `sidebar.left` | Show or hide the sidebar (note window, Library) |
| Navigation | `house` | Home in the Library sidebar |
| Navigation | `folder` | Folders in the sidebar, the folder pull-down |
| Navigation | `tray` | No Folder |
| Navigation | `doc` | A meeting in a list |
| Navigation | `plus` | New Space, New Folder |
| Navigation | `chevron.right`, `chevron.down` | Disclosure groups, submenus, pull-downs |
| Navigation | `chevron.up.chevron.down` | Pop-up buttons (drawn by the control) |
| Settings | `gearshape`, `text.bubble`, `calendar`, `mic` | General, Speaking Style, Calendar, Audio (sidebar, `accent`) |
| Actions | `arrow.up` | Send in the ask field |
| Actions | `doc.on.doc` | Copy an answer |
| Actions | `xmark` | Close (answer, meeting start pop-up) |
| Actions | `magnifyingglass` | Show What Was Said |
| Actions | `play.fill`, `pause.fill` | Playback |
| Actions | `stop.fill` | Stop Meeting in the recording capsule |
| Status | `info.circle`, `exclamationmark.triangle`, `xmark.octagon` | Info, Warning, Error messages |
| Status | `checkmark.circle`, `circle` | Note saved (with `state-success`); confirmed and proposed decisions |
| Live | `mic` | Microphone menu; static fallback for the microphone level in the recording capsule |
| Live | `mic.slash` | Microphone disconnected during capture (replaces the level in the capsule) |
| Recording status | `circle.dotted` | Preparing (after the menu bar mark) |
| Recording status | `record.circle` | Recording |
| Recording status | `exclamationmark.circle` | Recording with a lost input |
| Recording status | `stop.circle` | Stopping |
| Recording status | `square.and.arrow.down` | Saving |
| Recording status | `exclamationmark.triangle`, `xmark.octagon` | Incomplete Recording, Save Failed (also the Warning and Error alerts) |

Not symbols: the Turnlilt mark (the only custom glyph; never altered to show state), the microphone level meter (four bars, *RecordingStatus*), the native progress spinner, menu checkmarks and the icons macOS 27 adds to standard menu items.

## Rules
- Add a symbol only when none listed can carry the meaning, and add it to this table in the same change.
- Regular weight unless the label is Semibold; one weight per view. Size follows the label (about 1.15×), never fixed.
- **Rendering:** monochrome in a text role by default; recording-status glyphs are template images in the menu bar; `accent` for sidebar rows and confirmed decisions; `state-warning` and `state-error` only on their alert glyphs. Never multicolor or palette.
- **Symbol effects:** only the system replace transition when a symbol swaps (play ↔ pause). No bounce, pulse, breathe or variable-color animation: nothing pulses or blinks. With Reduce Motion the swap is instant.
- **Stand-ins:** preview glyphs follow SF Symbols geometry at one optical weight: stroke about 0.09 × the rendered size (1.2–1.6 pt), round caps and joins.

## Removed
The account menu (no Turnlilt account), `pin` (pin/unpin is gone), `speaker.wave.2`, `doc.text` (now `doc`), `arrow.left`, `quote.opening` (quotes use typographic marks), Pop Out and the eye glyph.

## Don’t
Mix stroke weights, use sharp-cornered custom icons, put decorative icons on menu items or buttons that already have words, animate a symbol to show that Turnlilt is listening, or use thumbs, stars or reaction icons for feedback (it uses the words Useful and Incorrect).
