# Preferences

**Keep Suggestions Floating** is a menu item with a checkmark. Choosing it saves the opposite value. The checkmark changes
only after the core has saved it, and it is still there after a relaunch. If the save fails, the menu says so and the
checkmark does not change.

## Sub-features

- `toggle` proves that the item is disabled and unchecked while saving, checked after the save, stored, and still checked
  after quit and relaunch.
- `write-failure` proves that a failed save shows an error, keeps the old value and can be tried again.

## How to get to it (user POV)

- Choose **Turnlilt** in the menu bar, then **Keep Suggestions Floating**.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **Change and save.** Run `apps/macos/scripts/verify.sh run toggle`. It prints `ok   toggle`. The store holds value 1 at
  revision 1.
- **Failed save.** Run `apps/macos/scripts/verify.sh run write-failure`. It prints `ok   write-failure`. The menu shows
  “Couldn’t save this preference. Try again.” and the store holds value 0 at revision 0.
- **Faults.** Run `apps/macos/scripts/verify.sh faults optimistic-checkmark preference-not-saved hidden-write-error`. Each
  one is caught.
- **Proof.** `toggle/journey.json` has the menu states with their times. `toggle/03-inspect.png` shows the checkmark and
  `write-failure/03-inspect.png` shows the error.

## Gotchas

- A normal save is too fast to see the waiting state. Both journeys plant a trigger that makes the save take over two
  seconds, and longer on a busy Mac.
- The menu closes when the item is chosen, so no screenshot shows the waiting state. The timed states do.
- Turning the preference off again is not covered.
