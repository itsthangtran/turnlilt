# Native

The macOS controls, menus and alerts Turnlilt uses, shown with its labels. They are references, not redesigns: the app uses the system control, and the user’s accent color applies.

## Controls
- **Size sets the shape.** Choose the native control size and let macOS draw it. Large controls are capsules; regular ones have rounded corners. Never set a corner radius on a native control.

| Place | Native size | In previews |
|---|---|---|
| A window’s control row: Notes / Transcript, the Folder pull-down, **Resume**, **Stop Meeting**, **Folder Settings…** | Large | 28pt capsule |
| The meeting pop-up’s one button | Extra large | 32pt capsule |
| Content, the live panel, Settings, sheets and alerts | Regular | 24pt, 6pt corners |

- The control row is a native segmented control, pull-down button and push button in one row. It is not drawn by Turnlilt. The point sizes are for reading previews; the system’s sizes win.
- Neutral buttons keep a visible edge in Dark, and a selected segment is lighter than its track. Check both in Dark and with Increase Contrast.
- **Start** is the prominent button (`accent-fill`) wherever it appears, because `accent` means *start here*. **Fix…**, **Switch…** and **Open Note** are not prominent.
- One primary button per view.
- Settings are pop-ups, switches and fields with a label on the left. Add help text only when the label can’t say it.
- A field error sits under the field: the problem and the fix.

## Menu bar menu
The order never changes, so **Stop Meeting** is always in the same place.

| Idle | Recording |
|---|---|
| A problem, if there is one, and its fix | “Recording · 12 min” |
| **Start Weekly Sync**, or **Start Meeting** when nothing is coming up | A problem, if there is one |
| **Folder ▸** | **Stop Meeting** |
| | **Switch to Design Review…**, only when it’s starting |
| | **Hide Suggestions** or **Show Suggestions** |
| | **Open Note** |
| Open Turnlilt, Settings…, Quit Turnlilt | Open Turnlilt, Settings…, Quit Turnlilt |

Nothing else goes in the menu. Settings live in Settings; Folder details live in the Folder.

## Alerts
Two buttons; the one that changes nothing is the default. Used for: showing suggestions while sharing, switching meetings, changing the Folder while recording, deleting a Folder.

## Labels
Title Case for buttons and menu items, sentence case for everything else. An ellipsis when more input or a confirmation follows. No icons on Turnlilt’s own menu items.

## Don’t
Draw custom toggles or segmented controls, hide an unavailable action behind a long explanation, or add account, sync or plan items.
