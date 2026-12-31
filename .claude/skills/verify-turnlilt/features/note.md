# Meeting note and transcript

**Open Note** in the menu opens the note of the running meeting, or else the newest one. The
[Library](library.md) opens any other. It shows who spoke, when and what, while people speak, with the Vietnamese under its
sentence. Words that can still change look lighter. Missing words stand in their place. The sample meeting
has a made-up engine with a fixed talk. An ordinary launch has the real engine and model, and no journey ever clicks Start
there. It could not record anyway, because journeys use `--profile` without `--real-inputs`.

## Sub-features

Any screen:

- `speech-ready` proves that the engine and the model in the app start before a meeting, in a process of their own, and end
  with the app.
- `transcript-kept` proves that the note opens during a meeting and after a restart, that the first menu after
  a launch has every row once, and that the store holds the words of
  both sides.
- `transcript-gap` proves that the menu says when there is no transcript, that the meeting goes on, that the message leaves
  once the engine works, and that the end names the missing words.
- `cut-off-meeting` in [profile errors](profile-errors.md) proves that words survive a crash.

Unlocked screen:

- `read-the-note` proves that the note comes to the front, the speakers and words in the window for VoiceOver, that Stop
  does not have the focus, and that the same words show after a restart.

## How to get to it (user POV)

- Choose **Turnlilt > Open Note** while a meeting records, or later.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **Transcript.** Run `apps/macos/scripts/verify.sh run speech-ready transcript-kept transcript-gap`. Each one prints `ok`.
- **In the window.** On an unlocked screen, run `apps/macos/scripts/verify.sh run read-the-note`.
- **Faults.** Run `apps/macos/scripts/verify.sh faults missing-model late-note note-only-now unspoken-outage unspoken-loss`. Each one
  is caught. On an unlocked screen, do the same with `read-the-note`.
- **Outages.** In the sample meeting, **Sample Data > Break Transcript** and **Repair Transcript** stop and start the
  engine.

## Gotchas

- Behind the lock only the window and the store can be checked, not what the window shows.
- **Getting the transcript ready…** shows in the menu until the engine is loaded. Checks of the menu leave it out.
- The app tests prove the scrolling, the lighter words and the focus. How VoiceOver sounds during a meeting has no check.
- Nothing here proves how well the engine understands people.
