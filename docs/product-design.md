# Product requirements and UX

**Status:** Proposed design, not shipped. **Audience:** A participant in a technical meeting, often with the call on one display and Turnlilt on another.

## Before the meeting

The Library opens to the active Space and its Folders. A Space owns shared context and a glossary. A Folder adds its purpose, relevant terminology and approved references. The meeting setup shows the selected Folder, capture sources, resolved hotwords, audio retention choice and any remote text destination before Start. A meeting may use a Space without a Folder. Start freezes the effective context and disclosure grant for that session. Moving the meeting later changes where it appears in the Library, not what the live model saw.

## During the meeting

The app listens continuously after explicit Start. A small panel follows the display the person chose last time. It has three normal states: listening with no card, listening with the latest card, and reviewing an older card by explicit interaction. It must not bring the app to the foreground when a new card appears. Dragging updates the saved location. Disconnecting the display moves the panel into the remaining visible work area. Users can hide the panel without stopping the meeting. A persistent capture indicator and Stop remain available outside the panel.

Show one usable line first, then a short reason and optional evidence. A card can suggest a reply, a clarifying question or a risk worth raising. Do not create a card solely because someone asked a question, nor replace a useful card with a duplicate. An unsupported claim never appears as a verified fact. Display explicit source loss or unavailable live inference as status, not as a recommendation.

Example: a teammate says “We can roll this out everywhere; rollback should work.” Turnlilt could suggest “Can we start at 10% and confirm the old version still reads the new schema?” The card says why: rollback was assumed but not established. It does not say rollback is broken.

## After the meeting

History opens the saved session with AI Summary, Transcript, recommendations and Playback. The default review view shows the summary and decisions before the full transcript. Selecting a timestamp seeks to that moment if audio was kept. If audio was not retained, the transcript and cards still work and the player explains why audio is unavailable. Provide explicit feedback on a card, at least useful or wrong, to make replay and live evaluation comparable.

## Acceptance scenarios

| ID | Observable outcome |
| --- | --- |
| UX-01 | With the call focused on one display, a statement that warrants a response produces a readable card on display two without taking focus. Quiet conversation leaves the current card unchanged. |
| UX-02 | The panel survives fullscreen and display disconnect, returns on-screen, and can be hidden without hiding the recording indicator. |
| UX-03 | Two folders with different glossary terms and context produce separate sessions. Reopening or moving them does not change their recorded context. |
| UX-04 | Start and Stop are explicit. No new live card appears after Stop even if a provider responds late. |
| UX-05 | History reopens the correct summary, transcript and cards. A timestamp seeks to the correct retained audio; a session without audio has no working seek control. |
| UX-06 | An EN/VI code-switched meeting uses scoped hotwords without changing unrelated ordinary words. |

## Non-goals

No Linux or Windows release, meeting bot, automatic speech or replies, live voice translation, collaboration or cloud sync. Do not migrate or modify Sufflor data. An explicit future decision may reopen these boundaries.
