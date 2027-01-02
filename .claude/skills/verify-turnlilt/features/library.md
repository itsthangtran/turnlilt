# Library, search and export

**Open Turnlilt** in the menu opens the Library. It lists every stored meeting by date and in projects, also a meeting that
records now. A search looks in titles, English and Vietnamese, and its results open the note at the line. A meeting can be
renamed, moved and deleted in its row. An open note can also be exported as text.

## Sub-features

All of them need an unlocked screen:

- `library-reopens` proves that the Library comes to the front, that a meeting is listed while it records and after Stop
  without a restart, and that its Vietnamese is under its own sentence after a restart.
- `library-search` proves that words without accents find a line in Vietnamese and that a result far down in a long
  meeting opens at that line.
- `library-projects` proves that a new project gets the keyboard and takes a meeting, that its **Context** has no code folder yet, that it keeps
  the meeting after a restart, and that the meeting goes back to **No Project** when the project is deleted.
- `library-delete` proves that a meeting cannot be deleted while it records, that a question with **Cancel** as its default
  comes first, and that no file of the profile
  has words or Vietnamese of a deleted meeting, not even the copy that an earlier update left.
- `note-export` proves that **Export…** writes the title, the times, who spoke, the English and the Vietnamese.

## How to get to it (user POV)

- Choose **Turnlilt > Open Turnlilt**. Right-click a row for its menu, or press Control-Return on it.
- Choose **Turnlilt > Open Note** after a meeting and press **Export…**.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md), and an unlocked screen.

- **Journeys.** Run `apps/macos/scripts/verify.sh run library-reopens library-search library-projects library-delete note-export`.
- **Proof.** Look at the pictures for cut words. They show the list, both tabs of a project, search results, the question and a note.

## Gotchas

- Rune does not offer the menu of a row to VoiceOver as macOS does. Turnlilt gives the row an action **Show Menu**, and the
  journeys use that. The right click and Control-Return have no check.
- macOS draws the save dialog in a process of its own. `note-export` types the folder with the keyboard, only while
  Turnlilt is in front, and saves only when the dialog shows that folder. macOS then remembers it as the last one.
- `library-search` plants 120 more lines, so that the last one is far below the window.
- Not covered: choosing a code folder in the dialog of macOS, how VoiceOver sounds, an input method, deleting a meeting with kept audio, and the time that a large library takes.
  `cargo run --release -p turnlilt-core --example library_speed` measures that time with 200 made-up meetings.
