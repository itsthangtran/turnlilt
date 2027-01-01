# Contracts

The records and rules of the core, by topic. **Built**, except where a section says otherwise. The [platform boundary](architecture/platform-boundary.md) says how the app and the core talk, and the [lifecycle](architecture/session-lifecycle.md) says when a recording starts and ends.

## Records and contracts

**Built**, unless a line says otherwise. The records of deferred work are in the [draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-live-replies.md#contracts-that-waited-for-replies).

```mermaid
erDiagram
  SPACE ||--o{ FOLDER : contains
  SPACE ||--o{ NOTE : owns
  FOLDER o|--o{ NOTE : files
  NOTE ||--o{ SESSION : groups
  SESSION ||--o{ SEGMENT : has
  SEGMENT ||--o{ TRANSLATION : "begins"
  SESSION ||--o| SUMMARY : "not built"
  SUMMARY ||--|{ POINT : "not built"
  POINT ||--|{ EVIDENCE : "not built"
```

| Record | What it holds, and what is always true |
| --- | --- |
| Space, Folder | Stable IDs. There is one Space, and nothing shows it. A Folder only says where a note is filed. |
| Note | A stable ID, a title, one Space, an optional Folder and its sessions in order. |
| Session | One recording: its note, its number in it, its state, Keep Audio at Start, and its start and end. It has its own clock, which begins at 0. It does not store a language yet. |
| Input of a session | Microphone or system audio, the last accepted frame and how much is stored. A source is not a person. |
| Gap | Where sound or words are missing, and why. Never filled with silence. |
| Segment | Session, source, number, start and end, and the text. Numbers begin again in each session. While it is open, a newer revision replaces an older one. **Only the final text is stored, and it never changes.** |
| Place | A segment and a range of bytes in its text. It is stable, because the text is. A sentence has one place, or several if pauses cut it. |
| Translation | Vietnamese for the words from one place to another in one session. |
| Kept audio | One file for each source, with its state and when it expires. It never stands in for the file of another meeting. |

### Summary

**Not built.** The model has not passed its [trial](decisions/README.md#adr-004-try-the-bundled-model-first-for-the-summary).

| Record | What it holds | Rule |
| --- | --- | --- |
| Summary | Session, language, version of the model and the instructions, time | At most one for each session. Only a complete one is stored. |
| Point | Summary, order, kind (sentence of the summary, or decision), text | Text belongs to a point, never to one block. |
| Evidence | Point, order, first place and end place | At least one for each point. Both places are in the session of the summary and in one source. The first is before the end. |

1. **The model never writes a place.** The app numbers the sentences in its request and the model answers with numbers. The app turns them into places and drops a number it did not give. A point without a valid number is dropped.
2. **Evidence is a range of words, not a sentence number and not a whole segment.** Vietnamese that comes after Stop can join two sentences, so their numbers move. A segment never changes, but it can hold 15 seconds and several sentences, so on its own it would mark words that nobody meant. A place has both advantages. Translations are stored the same way, and a search result already opens the note at a place, also after late Vietnamese has joined its sentence to the one before.
3. **The words are read from the transcript when they show,** in both languages, with You or Others and the time. No copy is stored, and no model runs.
4. **A click opens the transcript at the first place.** The note marks a row. A passage without Vietnamese can be one row of up to 15 seconds, so more than the sentence can be marked.
5. **Each session has its own summary.** A note with two recordings shows two, each under its own time.
6. **It is written whole or not at all.** Summary, points and evidence go into the store in one transaction and replace the old ones there. A failed, cancelled or late job changes nothing. Whether one is being written or has failed is state in memory, not in the store. After a restart a missing summary can be asked for again.
7. **It starts after the save and after the last Vietnamese,** which takes up to 30 seconds. It never delays a save. Start of a meeting ends the job, because captions need the model, and it begins again later.
8. **It says when words are missing.** That comes from the state and the gaps of the session. A session without any words gets none.
9. **Deleting a note deletes it too,** in the same transaction. The rules for [backups and overwritten words](#the-library) cover the new tables.
10. **Copy and Export** contain the summary. Search does not, for now.

No revision of the transcript is stored, because nothing can change a finished one. If transcripts can be edited one day, or the audio is read again, evidence must also say which version it means. An old link must never point into new words.

**What must change in the helper.** `turnlilt-caption` answers with at most 200 tokens within 8 seconds and keeps one waiting line. Its context of 8,192 tokens does not hold an hour of talk. A summary needs a second kind of job with its own limits. Captions always go first, and their answers must stay the same.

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
- **Folders.** A name has 1 to 60 characters and no line break, and no two folders of a Space share one in any case. Deleting a folder moves its notes to No Folder.
- **Deleting a note.** Refused while it records or saves. One transaction removes the note with its words and Vietnamese and lists its audio files. Then the files go. After a crash the next launch goes on with the list, and a file that stays is tried again every hour.
- **Backups.** The copies of the store from before an update still have the words of a deleted note, so they go with the first note that is deleted, as part of the same step. Only files with the exact names of the store that hold a store of that version go, with their side files. One that cannot go is tried again every hour and at every launch, and the note is deleted all the same. Renaming, moving, or deleting a folder leaves the backups alone.
- **No words left in the store.** SQLite overwrites what is deleted (`secure_delete`), also in unused parts of the file. Versions before schema 6 did not, and left copies of words where SQLite had moved rows. So the first launch after that update writes the whole file anew, with the second copy in memory only. For 200 made-up meetings of 60 minutes (123 MB) that took half a second. If that fails or is interrupted, the notes work as before, and it is tried again with every deletion, every hour and at every launch. Only until then can a copy of a deleted word stay. There is no write-ahead log. The store stays locked, so SQLite would keep the finished rollback journal with the old words. For a deletion it is emptied. A copy that the user or Time Machine made, such as the `newer-store` folder of a [restore](restore-a-backup.md), is out of reach, and so is what the disk itself keeps of old blocks.
- **Search.** Every word must begin a word of the title or of one sentence, in English and Vietnamese together. Case and accents do not count, also đ and d. There is no index, so nothing gets out of step or stays after a deletion: the core reads the words of one note after another and frees the store in between. With 200 made-up meetings of 60 minutes (19.6 MB of words) a search took at most 150 ms, and opening the list or a note at most 2 ms, in a release build on an M1 Max. `cargo run --release -p turnlilt-core --example library_speed` measures it.

## Persistence and placement

The core owns all writes, also the place of the panel. The app reports moves and visible bounds, and applies what the core allows. It may hide the panel for safety, but never shows it on its own.

Only the store writes meetings. Put SQLite and audio under the new app identity. Foreign keys and session-scoped queries prevent accidental cross-session joins. Use transactions for session state with related persisted rows. Close or safely finalize media before marking it playable. Reconcile interrupted writes at restart. An audio-free session must not leave retained raw audio behind. Delete audio only when the user asked for it, or when its own row says that it expired or was deleted. Never shorten or overwrite a recording. A file without a row, such as after an older copy of the store was restored, never expires. A file with more audio than its row says expires as a whole with its row, after the time chosen for its session. Show the user every file without a row, every file with audio of which nothing was committed, and every file with over 10 seconds more than its row says. A crash can leave a shorter uncommitted end, which needs no report. Playback stops at the committed audio. A file without any audio may go. Preserve stable session and evidence IDs across summary regeneration.

Use the [first place](product-design.md#during-the-meeting) only without a user preference. Store the chosen display and relative bounds per display on explicit drag. Recompute visible bounds on display changes. Return from temporary fallback on reconnect. Keep status and Stop independent of the panel.

For an active meeting, evaluate the first matching rule on every change, before rendering:

| Condition | Presentation |
| --- | --- |
| Manual Hide | Hidden. Only Show or the end of the meeting clears this. |
| Detected sharing without a confirmed exception for this share and meeting | Hidden. Show alone cannot bypass the warning. The app asks Core Graphics whether anything captures the screen: before anything shows, and ten times a second during a meeting. The function is private (`CGSIsScreenWatcherPresent`) and looked up at run time, because macOS has no public one. A capture that stops for less than two seconds has not ended, and if it starts again it needs a new answer. |
| Otherwise | The panel shows. |

Keep manual Hide in memory across direct switches. Never persist a sharing exception. Bind its confirmation to the current meeting and sharing event. Invalidate it on manual Hide, share end or replacement, meeting end or switch. Ignore stale confirmations. Verify focus and fullscreen on a signed build, including clicks on controls.
