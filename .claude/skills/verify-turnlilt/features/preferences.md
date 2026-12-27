# Preferences

Turnlilt keeps where the user put the panel, how its captions look, how long audio stays, and the global shortcut that
hides the panel. **Settings…** in the menu changes all but the place. A new value shows only after the core has saved it. If the save fails, the menu
and Settings say so and keep the old value. A profile from the first version is backed up and updated when it opens.

## Sub-features

Any screen:

- `shortcut-restored` proves that Turnlilt holds the default or saved shortcut from the start, and none when it is off.
- `shortcut-conflict` proves the message for a shortcut that another app holds, that the menu still hides the panel, and
  that Turnlilt takes the shortcut once it is free.
- `migration` proves that a profile from version 1 opens, keeps its revision and has a readable backup.
- `migration-failure` proves that a profile that cannot be backed up is reported and not changed, and opens later.

Unlocked screen:

- `shortcut-change` proves that the controls are disabled while saving, show the old key until the store has the new one,
  and that the new shortcut replaces the old one, fixes a conflict and can be turned off.
- `write-failure` proves that a failed save shows an error and keeps the old value, and that a second try works.

`drag-and-relaunch` and `position-write-failure` cover the position, and `captions-look` how captions look. See
[Captions panel](panel.md).

## How to get to it (user POV)

- Choose **Turnlilt** in the menu bar, then **Settings…**.
- The default shortcut is Control-Shift-Command-H. It hides the panel and never shows it.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **Shortcut.** Run `apps/macos/scripts/verify.sh run shortcut-restored shortcut-conflict`.
- **Older profile.** Run `apps/macos/scripts/verify.sh run migration migration-failure`. The second one shows “Couldn’t
  update this profile. Your data is unchanged.”
- **Changes.** On an unlocked screen, run `apps/macos/scripts/verify.sh run shortcut-change write-failure`.
- **Faults.** Run `apps/macos/scripts/verify.sh faults shortcut-restored shortcut-conflict migration migration-failure`.
- **Proof.** `shortcut-conflict` has a picture of Settings with the message.

## Gotchas

- App tests cover the caption controls in Settings. `captions-look` uses the buttons in the panel.
- The journeys ask macOS who holds the shortcut. Nobody presses it, so the press itself is not covered.
- macOS reports a conflict only when both apps claim the shortcut exclusively. Turnlilt cannot see an app that does not,
  and takes the shortcut from it.
- A normal save is too fast to see the waiting state. Both unlocked journeys plant a trigger that makes the save take over
  two seconds, and longer on a busy Mac.
- `write-failure` makes the profile folder read-only after the app has opened it. That stops a save only without a meeting:
  SQLite keeps its journal open after the first write. `position-write-failure` needs a meeting, so it plants a trigger
  that refuses the save for a time.
- The check for a value shown too early compares its time with the time the store file changed.
