# Preferences

**Keep Suggestions Floating** is a menu item with a checkmark. Choosing it saves the opposite value. The checkmark changes
only after the core has saved it, and it is still there after a relaunch. If the save fails, the menu says so and the
checkmark does not change.

## Sub-features

- `toggle` proves that the item is disabled while saving, stays unchecked until the store has the change, is then checked,
  and is still checked after quit and relaunch.
- `write-failure` proves that a failed save shows an error and keeps the old value, and that a second try in the same
  process saves the change and removes the error.

## How to get to it (user POV)

- Choose **Turnlilt** in the menu bar, then **Keep Suggestions Floating**.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **Change and save.** Run `apps/macos/scripts/verify.sh run toggle`. It prints `ok   toggle`. The store holds value 1 at
  revision 1.
- **Failed save.** Run `apps/macos/scripts/verify.sh run write-failure`. It prints `ok   write-failure`. The menu shows
  “Couldn’t save this preference. Try again.” After the second try the store holds value 1 at revision 1. A failed try
  that reached the store would make it revision 2.
- **Faults.** Run `apps/macos/scripts/verify.sh faults optimistic-checkmark early-checkmark preference-not-saved` and
  `apps/macos/scripts/verify.sh faults hidden-write-error stuck-retry`. Each one is caught.
- **Proof.** `toggle/journey.json` has the menu states with their times. `toggle/03-inspect.png` shows the checkmark and
  `write-failure/04-inspect.png` shows the error.

## Gotchas

- A normal save is too fast to see the waiting state. Both journeys plant a trigger that makes the save take over two
  seconds, and longer on a busy Mac.
- The save fails because the journey makes the profile folder read-only after the app has opened it. It then restores the
  folder for the second try.
- The check for an early checkmark compares its time with the time the store file changed.
- The menu closes when the item is chosen, so no screenshot shows the waiting state. The timed states do.
- Turning the preference off again is not covered.
