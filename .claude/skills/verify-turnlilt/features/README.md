# Turnlilt verification map

This map lists what a user can do in the Mac app today and how each behavior is proved. Read it before running a journey,
then use the matching feature file.

## Baseline preconditions

- `apps/macos/scripts/verify.sh doctor` passes, or reports only a missing or stale build, which `run` fixes.
- No other Turnlilt is running.
- Each journey starts with its own empty profile. Never point a journey at a real profile.

## Driving conventions

- Drive only through `apps/macos/scripts/verify.sh`. Do not start the driver app by hand.
- Find controls by title, never by position.
- Plant store failures only while Turnlilt is closed. It holds the store while it runs.
- Quit from the menu, then read the store.

## Proof and skip reporting

- Proof has the action, what showed after it and the stored value after quitting.
- Say whether the screen was locked. List the journeys of a group that did not run.
- Report results by journey and check name, for example `migration` at `store-updated`.
- An exit code of 2 means unverified. Say what stopped the run.
- Do not report a behavior as verified because another journey passed.

## Feature entry contract

Each file has a title, one paragraph on what the user sees, and four sections in this order: `Sub-features`,
`How to get to it (user POV)`, `Driving it with verify.sh` and `Gotchas`. Sub-features name the journey that proves them.

## Features

- [Captions panel](panel.md) covers captions, recording, placement, size, Hide, Show, Stop, the keyboard focus of a call, and answers from a project.
- [Meeting note](note.md) covers the live and saved transcript, missing words and the speech engine.
- [Library](library.md) covers the list of meetings, projects, search, deletion and export.
- [Preferences](preferences.md) covers the Hide shortcut, conflicts, failed saves and profiles from an older version.
- [Launch and quit](launch-and-quit.md) covers the first menu, no window or Dock icon, and Quit.
- [Profile errors](profile-errors.md) covers a profile that cannot be opened, cannot be read or is already in use, and recordings that a crash left behind.
