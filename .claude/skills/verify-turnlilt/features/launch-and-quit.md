# Launch and quit

Turnlilt starts as an item in the menu bar, with no window, panel or Dock icon. The first menu has Start Meeting,
its project, Open Turnlilt, Settings and Quit.
Quit ends the process.

## Sub-features

- `launch` proves the menu bar item, the exact menu, the stored defaults, and that there is no meeting, panel, window or
  Dock icon. It never clicks Start. With `--profile` alone the app cannot record.
- `quit` proves that Quit ends the process normally, leaves nothing running and lets the same profile open again.
- `quit-during-load` proves that no helper is left when the app quits or crashes while both models load. It needs a
  build with the caption model.

## How to get to it (user POV)

- Open Turnlilt, then choose **Turnlilt** in the menu bar.
- Choose **Quit Turnlilt** in that menu.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **First launch.** Run `apps/macos/scripts/verify.sh run launch`. It prints `ok   launch`. The store holds the
  default shortcut and no panel position at revision 0.
- **Quit.** Run `apps/macos/scripts/verify.sh run quit`. It prints `ok   quit`.
- **Proof.** `launch/01-inspect-menu.png` shows the first menu.

## Gotchas

- Windows and the Dock icon are read once, just after the first menu closes. A window that opens later is not seen.
- The Command-Q shortcut is not covered.
- Every journey quits from the menu, so a broken Quit fails all of them at a `process-ended` check.
