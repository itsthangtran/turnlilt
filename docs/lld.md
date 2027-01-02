# Contracts

The records and rules of the core, by topic. **Built**, except where a section says otherwise. The [platform boundary](architecture/platform-boundary.md) says how the app and the core talk, and the [lifecycle](architecture/session-lifecycle.md) says when a recording starts and ends.

## Records and contracts

**Built**, unless a line says otherwise. The records of deferred work are in the [draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-live-replies.md#contracts-that-waited-for-replies).

```mermaid
erDiagram
  SPACE ||--o{ PROJECT : contains
  SPACE ||--o{ NOTE : owns
  PROJECT o|--o{ NOTE : holds
  NOTE ||--o{ SESSION : groups
  SESSION ||--o{ SEGMENT : has
  SEGMENT ||--o{ TRANSLATION : "begins"
```

| Record | What it holds, and what is always true |
| --- | --- |
| Space | A stable ID. There is one Space, and nothing shows it. |
| Project | A stable ID and a name. It holds notes. It can have a code folder and a style for [answers](architecture/disclosure.md#answers-from-a-project). One code folder belongs to one project at most. Without a style, the one from Settings counts. At most one project is chosen. Having a project reads nothing in its folder and allows nothing to be sent. |
| Note | A stable ID, a title, one Space, an optional Project and its sessions in order. |
| Session | One recording: its note, its number in it, its state, Keep Audio at Start, and its start and end. It has its own clock, which begins at 0. Every new session is heard as English. |
| Input of a session | Microphone or system audio, the last accepted frame and how much is stored. A source is not a person. |
| Gap | Where sound or words are missing, and why. Never filled with silence. |
| Segment | Session, source, number, start and end, and the text. Numbers begin again in each session. While it is open, a newer revision replaces an older one. **Only the final text is stored, and it never changes.** |
| Place | A segment and a range of bytes in its text. It is stable, because the text is. A sentence has one place, or several if pauses cut it. |
| Translation | Vietnamese for the words from one place to another in one session. |
| Kept audio | One file for each source, with its state and when it expires. It never stands in for the file of another meeting. |

### Showing a transcript

The core says at any time whether speech can become text. The app never guesses it from the words.

| State | Before Start | While a meeting records |
| --- | --- | --- |
| Loading | “Getting the transcript ready…”, without a warning sign | The same. Audio waits, so no words are lost. |
| Ready | Nothing | The transcript |
| Not working | A warning that Turnlilt cannot transcribe. Start still works. | A warning that there is no transcript right now and that recording continues. While every input is lost, it does not say that recording continues. It goes away once the engine works. The gap stays in the note. |

While Keep Audio is off, both warnings add that nothing, or nothing said now, would be kept.

Opening the menu on the screen offers a meeting and loads the engine. A program that reads the closed menu does neither. Closing it without a Start ends the offer. An open menu does not change, and what is new shows after it closes. Only when transcription turns out not to work does it close by itself, so that the warning is there before Start. The note names each source, not a person. Text that can still change looks lighter and is never stored. A gap stands where the words or the audio are missing, if it can cost a word: from 0.1 s, or when shorter ones of one source and one cause that begin within a second add up to that. Shorter ones get no line, and a finished note states once at its end how long they are for each source. If they add up to one second for one source, that line is a warning and also shows while the meeting runs. The store keeps every gap. A loss is never given as shorter than it is, and it has the same length in the panel and in the note. While the user reads further up, new text does not move the page.

Every end that lost something shows a warning until the user dismisses it. If a note is left, it names each source with missing audio. If words are missing, the same line says what became of the audio: kept, kept for one source only, not kept, not found or deleted. The newest note can be opened after a restart.

### Showing captions

The core decides which sentences the live view shows and what is translated next. Where the user reads back is up to the panel. It publishes no caption itself: the app follows the published transcript, asks the translator and draws the answer. So nothing here can hold up sound, speech or saving.

| Step | Where | Rule |
| --- | --- | --- |
| Text of the call | `turnlilt-speech` | A new text of the open segment about every half second. The microphone gets no captions. |
| Sentences | `turnlilt_core::captions` | A sentence, or a clause of a long one (rules below), is finished once more words follow it, or with the final text of its segment. Each has its own ID: session, source, segment and a number. A sentence that the final text changes gets a new number, so an answer never lands under other words. |
| Joining | `turnlilt_core::captions` | The parts that a pause cut stay lines of their own, with their own IDs, and only the view joins them (rules below). So a correction still finds its line, and no word is lost or doubled. Parts that wait are one request. A translation that is on its way ends first, because it can be read at once and the translator cannot drop a single line. If the request for both fails, each part goes on with its own. |
| Requests | `turnlilt_core::captions` | One at a time, with up to three sentences before it as context. The newest waiting sentence comes first, older ones after it, and none is left out. Turning Show Vietnamese on starts with the sentence on the screen. A sentence that the translator did not even try while it was out of order is asked again once it works. One that failed gets one more try after another sentence has worked, and a third one if the translator went out of order with it. Failures during an outage are not counted. |
| Early request | `turnlilt_core::captions` | When the speaker pauses, the speech engine marks the text that it reads then. If its last sentence ends with an end mark, has at least four words, and no finished sentence waits or is translated, it is asked for at once, and only once for the same words. The answer, also in parts, stays inside the core. A finished sentence with the same words takes it over, also while it is still written. If only a leading “but”, “and” or “so” is gone, or a number up to twenty is written in another form, the answer is a draft: it shows, and the sentence is asked for again after those that have nothing yet. If that fails, the draft stays. With other words it is dropped and asked as usual. A request that runs for words that changed ends first, unseen. |
| Translation | `turnlilt-caption` | On its own thread, in a helper process. It sends the text as it grows, and then exactly one end for each request, unless the meeting stops. |
| What shows live | `turnlilt_core::captions` | The [caption rules](product-design.md#captions). The clock is given by the app, so tests use made-up times. |
| History | `turnlilt_core::captions` | Every finished sentence of the meeting with its Vietnamese, in memory, at most 5,000. If several segments are open, the sentences after an unfinished one wait until it is finished. Until then the last three of them show as spoken English. Views share the sentences and do not copy them. |
| Reading back | `caption_scroll` in `apps/turnlilt` | The position hangs on the topmost visible sentence, so it stays where it is when others come or grow. Only sentences near the screen are measured. |
| Model in memory | `Captioner` in `apps/turnlilt` | Loaded from Start to the end of Stop while Show Vietnamese is on. Also loaded once after the launch and given back at once, because macOS needs most of a minute for the first load of a new build. A meeting that starts meanwhile takes that load over. The helper maps the model file and copies no weight. In a meeting it takes [4.2 GB of the Mac's memory](decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies): wired, anonymous and compressed. `scripts/check-app-dependencies.mjs --bundle` fails on a copy. |

**Exact rules for sentences**

- People talk for a long time without the end of a sentence. So a clause is a line of its own, with its own Vietnamese, if it has at least four words and a comma, and “but” or “so” follows, or “and” or “because” with a subject such as “we”. “Rubber, and wood” stays together. Everything below holds for such a line as for a sentence. The speech engine, and the lines of a note that have no Vietnamese, know only whole sentences.
- A sentence is finished when more words follow it, or at a pause. A small letter after a full stop means that it goes on, except in “um” and “uh”: the engine writes those small at the start of a sentence too. Sentences of up to three words join the next one. Without punctuation, the text up to the next pause counts as one sentence.
- The translation may be prepared at the first moment of a pause. Nothing of it shows, is read out or is stored before the sentence is finished. It is then used only for the same words.
- Two small differences are allowed: a “But”, “And” or “So” at the start of the prepared text that is gone from the finished sentence, and a number up to twenty that is written as a word in one and in digits in the other. The prepared translation then shows at once, and the right one replaces it once, whole. The sentence does not change a second time when another part joins it.
- If the final text has other words than a finished sentence, that sentence is translated again. A changed case or sign is not enough. Apart from those two differences, a translation never shows under other words.
- A short pause can cut a sentence in two. If the second part surely goes on from the first, both become one sentence and are translated again together. The first translation stays until the new one is whole, and then changes once. The sure signs are a small first letter of a word other than “um” or “uh”, “which”, “who”, “to” or “except”, or a first part without any mark at its end. After a comma nothing is joined, because in recorded meetings another sentence followed more often than the rest.
- When the first part has changed once already, or no translation comes for both, each part keeps its own translation, and they show as one paragraph without the full stop between them.
- Other first words join nothing, also “and”, “because” and “but”. In recorded meetings they mostly began a sentence of their own.
- Parts are not joined across words of the participant that are settled by then, across a pause of more than 3 seconds, or to more than 60 words.
- The history of the panel is in memory only and is gone after Stop. It keeps the newest 5,000 sentences, which is hours of talk without a pause and a few megabytes.
- Without Show Vietnamese, both views show only English. Turned on again, Vietnamese starts with the sentence on the screen. Older ones stay in English.

| Translator | Panel |
| --- | --- |
| Loading | English captions and “Getting Vietnamese ready…” |
| Ready | English and Vietnamese |
| Not working | “Vietnamese isn’t available. Captions go on in English.” for 10 seconds, once for each meeting, counted from when the panel is on the screen. Each start of a meeting tries again. |

Texts of the call never appear in debug output or logs.

### Showing an answer

What may be sent, and when, is in the [disclosure rules](architecture/disclosure.md#answers-from-a-project). `turnlilt_core::answers` decides it, and the app passes requests and events on.

| Part | Rule |
| --- | --- |
| Find Answer | Under the finished sentence that the user points at, live and when reading back. It makes room below that sentence, so nothing above the pointer moves. The room stays until the pointer leaves the panel. Where there is no room, it covers the end of the sentence. The keyboard and VoiceOver reach it at the newest sentence. Unseen, it takes no click. A click that began on one sentence never asks about another one. |
| While answers are off, without a chosen project that has a code folder, or if nothing can answer | The panel is as before. |
| The card | Below the captions, which go on. The panel gets no higher than it may be without a card: the captions give room, but the newest one stays, and a card that is still too long scrolls. Its buttons stay below the scrolling part, and Close above it. |
| A source | Is selected in the Finder in the folder of the user, never opened. A path that leads out of the folder is refused. |
| VoiceOver | Says an answer, or why there is none, once when it comes to the visible panel. |
| Hidden panel | The card goes with it, and nothing else shows or names an answer. |

### Keeping the Vietnamese

`turnlilt_core::captions` hands over a translation as soon as it is whole on the screen. A prepared or half-written one stays inside.

| Moment | Rule |
| --- | --- |
| During the meeting | The app passes it on with `Core::keep_translations`, which never waits. It holds the English and the segment of each part, two or more for a joined sentence. |
| In the store | It waits in memory until all of its segments are stored with their final text. The store thread writes it when it has nothing else to do, so it never goes before audio, words or the end of a meeting. |
| Finding its place | The same words are looked for in the final text, without regard to case and signs. They must be whole sentences or clauses there, because inside of a longer one they can mean the opposite. The place is stored in bytes of the segment, whose words never change. |
| Corrected words | With other words it is dropped, as on the screen, and the one for the right words takes the place. |
| A shortened last sentence | A segment can end inside of a sentence that was already whole on the screen. If at least four of its words are left at the same place, it keeps its Vietnamese, on the screen and in the note. That then says more than the English above it. |
| A newer translation | It replaces all that it overlaps: the first part of a joined sentence, or a draft. |
| Stop and Quit | What was whole on the screen is with the core already, and is stored before the core closes. The app goes on with what still waits, for 30 seconds at most or until the next meeting. It is stored if the note still exists. |
| A failed write | It changes nothing about the meeting. The next words or translations try again. |

### The library

`Core::note` gives every sentence of both sides, with its places and its Vietnamese. The app cuts no text itself.

- **Notice.** `State::library_revision` grows with every change of the list, also at the start and end of a meeting. `State::translations_revision` grows when Vietnamese was stored.
- **Projects.** A name has 1 to 60 characters and no line break, and no two projects share one in any case. Names that look the same are the same: the Finder can write “á” as two characters, and the core stores one. A project made from a code folder takes the name of the folder, with a number if that is taken. Deleting a project moves its notes to No Project and leaves its code folder alone. If it was chosen, none is.
- **The chosen project.** A new meeting's note is created in it, together with the session. To choose another one while a meeting prepares or records also moves the note of that meeting, in one transaction. To move that note also chooses its new project. Neither starts a new session. After Stop the note stays. Resume leaves a note in its project.
- **Folders from before schema 9.** Each became a project with the same ID and all its notes. Each project of Settings kept its code folder and its style. If a folder had the same name in any case, the two became one. Of several projects with that name it was the chosen one, or else the first, and the others got a number. The chosen project stayed chosen.
- **Deleting a note.** Refused while it records or saves. One transaction removes the note with its words and Vietnamese and lists its audio files. Then the files go. After a crash the next launch goes on with the list, and a file that stays is tried again every hour.
- **Backups.** The copies of the store from before an update still have the words of a deleted note, so they go with the first note that is deleted, as part of the same step. Only files with the exact names of the store that hold a store of that version go, with their side files. One that cannot go is tried again every hour and at every launch, and the note is deleted all the same. Renaming, moving, or deleting a project leaves the backups alone.
- **No words left in the store.** SQLite overwrites what is deleted (`secure_delete`), also in unused parts of the file. Versions before schema 6 did not, and left copies of words where SQLite had moved rows. So the first launch after that update writes the whole file anew, with the second copy in memory only. For 200 made-up meetings of 60 minutes (123 MB) that took half a second. If that fails or is interrupted, the notes work as before, and it is tried again with every deletion, every hour and at every launch. Only until then can a copy of a deleted word stay. There is no write-ahead log. The store stays locked, so SQLite would keep the finished rollback journal with the old words. For a deletion it is emptied. A copy that the user or Time Machine made, such as the `newer-store` folder of a [restore](restore-a-backup.md), is out of reach, and so is what the disk itself keeps of old blocks.
- **Search.** Every word must begin a word of the title or of one sentence, in English and Vietnamese together. Case and accents do not count, also đ and d. There is no index, so nothing gets out of step or stays after a deletion: the core reads the words of one note after another and frees the store in between. With 200 made-up meetings of 60 minutes (19.6 MB of words) a search took at most 150 ms, and opening the list or a note at most 2 ms, in a release build on an M1 Max. `cargo run --release -p turnlilt-core --example library_speed` measures it.

## Persistence and placement

The core owns all writes, also the place of the panel. The app reports moves and visible bounds, and applies what the core allows. It may hide the panel for safety, but never shows it on its own.

Only the store writes meetings. Put SQLite and audio under the new app identity. Foreign keys and session-scoped queries prevent accidental cross-session joins. Use transactions for session state with related persisted rows. Close or safely finalize media before marking it playable. Reconcile interrupted writes at restart. An audio-free session must not leave retained raw audio behind. Delete audio only when the user asked for it, or when its own row says that it expired or was deleted. Never shorten or overwrite a recording. A file without a row, such as after an older copy of the store was restored, never expires. A file with more audio than its row says expires as a whole with its row, after the time chosen for its session. Show the user every file without a row, every file with audio of which nothing was committed, and every file with over 10 seconds more than its row says. A crash can leave a shorter uncommitted end, which needs no report. Playback stops at the committed audio. A file without any audio may go. Preserve stable session and evidence IDs.

Use the [first place](product-design.md#during-the-meeting) only without a user preference. Store the chosen display and relative bounds per display on explicit drag. Recompute visible bounds on display changes. Return from temporary fallback on reconnect. Keep status and Stop independent of the panel.

For an active meeting, evaluate the first matching rule on every change, before rendering:

| Condition | Presentation |
| --- | --- |
| Manual Hide | Hidden. Only Show or the end of the meeting clears this. |
| Detected sharing without a confirmed exception for this share and meeting | Hidden. Show alone cannot bypass the warning. The app asks Core Graphics whether anything captures the screen: before anything shows, and ten times a second during a meeting. The function is private (`CGSIsScreenWatcherPresent`) and looked up at run time, because macOS has no public one. A capture that stops for less than two seconds has not ended, and if it starts again it needs a new answer. |
| Otherwise | The panel shows. |

Keep manual Hide in memory across direct switches. Never persist a sharing exception. Bind its confirmation to the current meeting and sharing event. Invalidate it on manual Hide, share end or replacement, meeting end or switch. Ignore stale confirmations. Verify focus and fullscreen on a signed build, including clicks on controls.
