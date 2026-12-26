# Profile errors

Turnlilt keeps its data in a profile folder. If it cannot open or read the data, or another copy is using it, the menu says so
and Settings cannot be opened. Quit still works.

## Sub-features

- `profile-unusable` proves the message, that Settings is disabled and that the file in the way is unchanged.
- `profile-unreadable` proves the same for a store that opens but has lost its preferences, and that nothing is written over
  it.
- `cut-off-meeting` proves that after a crash while recording the menu says once how much was saved, and that it names audio
  on the disk that no meeting shows.
- `profile-in-use` proves the message in the second copy and that the first copy still works.

## How to get to it (user POV)

- Open Turnlilt when its profile folder cannot be read or created, or when its data is damaged.
- Open a second copy of Turnlilt while the first one is running.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **Unusable profile.** Run `apps/macos/scripts/verify.sh run profile-unusable`. It prints `ok   profile-unusable`. The menu
  shows “Turnlilt couldn’t read this profile.”
- **Damaged store.** Run `apps/macos/scripts/verify.sh run profile-unreadable`. It prints `ok   profile-unreadable`. The
  menu shows the same message.
- **Profile in use.** Run `apps/macos/scripts/verify.sh run profile-in-use`. It prints `ok   profile-in-use`. The second
  menu shows “Another copy of Turnlilt is using this profile.”
- **Crash.** Run `apps/macos/scripts/verify.sh run cut-off-meeting`. It kills the app four seconds into a sample meeting
  and opens the profile again.
- **Faults.** Run `apps/macos/scripts/verify.sh faults profile-unusable profile-unreadable profile-in-use cut-off-meeting`.
  Each one is caught.
- **Proof.** `profile-unusable/01-inspect-menu.png` and `profile-in-use/02-inspect-menu.png` show the messages.
  `profile-unreadable/02-inspect-menu.png` shows the message for the damaged store.

## Gotchas

- The contrast of a message is measured in the picture of the menu, because AppKit dims disabled items by itself.
- The unusable profile is a file where the folder should be. The damaged store has no preferences table. A folder without
  permission and a file that is not a store are not covered.
- A profile from a newer version of Turnlilt has its own message and is not covered.
