# Launch and quit

Turnlilt starts as an item in the menu bar, with no window, panel or Dock icon. The first menu has Settings and Quit.
Quit ends the process. If the app was built from parts that do not match, the menu says so and nothing is opened.

## Sub-features

- `launch` proves the menu bar item, the exact menu, the stored defaults, and that there is no meeting, panel, window or
  Dock icon.
- `quit` proves that Quit ends the process normally, leaves nothing running and lets the same profile open again.
- `component-mismatch` proves that an app linked to a core with another interface shows the problem, disables
  Settings and creates no profile.

## How to get to it (user POV)

- Open Turnlilt, then choose **Turnlilt** in the menu bar.
- Choose **Quit Turnlilt** in that menu.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **First launch.** Run `apps/macos/scripts/verify.sh run launch`. It prints `ok   launch`. The store holds the
  default shortcut and no panel position at revision 0.
- **Quit.** Run `apps/macos/scripts/verify.sh run quit`. It prints `ok   quit`.
- **Mismatched parts.** Run `apps/macos/scripts/verify.sh run component-mismatch`. It prints `ok   component-mismatch`. The
  menu shows “Turnlilt components don’t match. Rebuild the app.”
- **Faults.** Run `apps/macos/scripts/verify.sh faults launch quit component-mismatch`. Each one is caught.
- **Proof.** `launch/01-inspect-menu.png` shows the first menu and `component-mismatch/01-inspect-menu.png` shows the
  problem.

## Gotchas

- `component-mismatch` builds a second, deliberately mismatched app, so it takes longer than the others.
- Windows and the Dock icon are read once, just after the first menu closes. A window that opens later is not seen.
- The Command-Q shortcut is not covered.
- Every journey quits from the menu, so a broken Quit fails all of them at a `process-ended` check.
