# Low-level design

**Status:** Design contract. Names describe platform-neutral contracts in the Rust core, not native APIs. The [platform boundary](architecture/platform-boundary.md#state-and-effects) carries commands, queries, events and platform results. Use the [HLA](hla.md) for ownership and the [milestones](../plans/261215-1455-turnlilt/plan.md) for implementation order.

The [session coordinator](architecture/session-lifecycle.md) owns capture transitions. [Project sources](architecture/project-sources.md) owns evidence selection by scope and revision. [Disclosure](architecture/disclosure.md) controls every external send.

## Context resolution

Apply the [entry rules](product-design.md#before-the-meeting) equally to notification, menu and Library. Scope series associations and last-used Folder IDs to the resolved Space. Recheck membership at activation. If a remembered Folder disappeared, show No Folder before starting. Never substitute a different project. Require selection if the Space is unavailable.

Resolve locally at Start. Snapshot effective values and permitted source versions, not copies of every document. The current grant can narrow access at any time. Configuration edits take effect on the next Start. A move never reassigns the original scope.

| Input | Resolution rule |
| --- | --- |
| Personal speaking preferences | Default to simple, natural spoken English. A Folder can replace the style only. Without one it follows the personal style. No global identity is required. |
| Space | Optional display name, aliases, shared context and glossary. Match names locally as audience hints, not proof. Never infer identity from a device or import a roster. |
| Folder | Project description, responsibilities, instructions, approved references, glossary and active decisions. Without a Folder, omit all project-only data. |
| Vocabulary | Merge relevant names and aliases with Space and Folder terms. Deduplicate normalized spellings, preferring Folder labels. Keep identity hints separate from the words used to bias recognition. |
| Meeting | Selected inputs, retention from the app setting and current disclosure grant. |

## Shared domain model

```mermaid
erDiagram
  SPACE ||--o{ FOLDER : contains
  SPACE ||--o{ MEETING_NOTE : owns
  FOLDER o|--o{ MEETING_NOTE : files
  FOLDER ||--o{ PROJECT_SOURCE : links
  PROJECT_SOURCE ||--o{ INDEXED_FILE : covers
  INDEXED_FILE ||--o{ INDEX_ENTRY : describes
  MEETING_NOTE ||--o{ SESSION : groups
  SESSION ||--o{ SEGMENT : records
  SESSION ||--o{ REPLY : produces
  REPLY ||--|{ EVIDENCE_REFERENCE : cites
  SESSION ||--o{ SUMMARY_REVISION : summarizes
```

Links describe identity, not access. An evidence reference may point to speech, a decision or a project source. An index entry is disposable. A citation never changes target when the index refreshes.

## Records and contracts

A `MeetingNote` has a stable ID, one Space, a mutable filing location and an ordered list of session IDs. Each session has its own clock, pinned Folder or No Folder, retention, grants and terminal state. Keep gaps explicit. A note ID alone authorizes no reads.

Compose the note locally from authorized session sections. Summarize each session independently. Keep source IDs, revision and offset on every citation, even when two sessions share a timestamp. Never merge evidence across contexts into a single claim. Recheck access when displaying saved results. A move, rename or Resume grants no new access. See [Ask scope](architecture/disclosure.md#ask-and-note-review).

| Record or boundary | Minimum data and invariant |
| --- | --- |
| `Space`, `Folder` | Stable IDs. A project Folder belongs to one Space. Use the pinned scope, never the current Library selection, for live reads. |
| `MeetingSession` | ID, parent note ID, ordinal, lifecycle state, pinned context and reference versions, retention, text grants, clock origin and source faults. |
| Project evidence | Folder and source IDs, file identity, content revision and span. Keep segment revision and session offset for speech. Distinguish direct evidence from inferred relationships. |
| Research job | Job ID, Folder, approved sources and versions, grant revision, model, affected sections, deadline and usage reservations. Keep job state independent of source readiness and recording state. |
| Brief claim | Stable claim identity, generated revision, observation or inference, source spans and dependency revisions, freshness and inherited disclosure restrictions. A claim is not a decision. |
| User correction or exclusion | Folder, claim identity and reviewed revision, user wording or exclusion, edit revision and review status. A generated update cannot overwrite the [user layer](architecture/project-sources.md#brief-refresh-and-corrections). |
| Request state | Request ID, owner, purpose, destination, grant scope, source versions, cancellation and [transmission evidence](architecture/disclosure.md#cancellation-and-delivery). Separate Live, Ask and research request identities. |
| Capture event | Session ID, `mic` or `system`, selected device, monotonic frame offset, format and payload or state. Map both sources to one session clock. Preserve gaps across device changes. A source is not a speaker identity. |
| `TranscriptSegment` | Session ID, source, stable segment ID, ordered start/end offset, text, language when known, revision and final flag. A revision replaces an earlier value for that ID, never creates an unrelated segment. Keep uncertainty and gap metadata. |
| Live opportunity (memory only) | Session-scoped ID, issue and topic versions, audience hypothesis, supporting revisions, pending reason, opened offset and admission deadline. A resolved issue cannot accept an older result. |
| `LiveRequest` | Session ID, generation, opportunity ID and versions, segment IDs and revisions, permitted excerpt spans and revisions, purpose, allowed fields, expiry and destination. Compose only after a current disclosure check. No network request for empty, duplicate or disallowed input. |
| Model proposal | Request identity, action and supporting input IDs. Waiting needs a reason. A card needs one response of one to three complete spoken sentences, purpose, rationale and evidence. Keep rationale out of spoken text. Reject malformed output, unknown IDs and attempts to change scope. Revalidate against the current opportunity before committing a card. |
| `Recommendation` | Session ID, stable card ID, inferred purpose, speakable text, reason, evidence references, timestamps and feedback. For every update verify generation and source IDs. A supporting source must exist or the claim is marked unverified. |
| Audio and playback | Local media by session, with a track or timeline index and explicit retained, unavailable or deleted state. Seek by session-clock offset. The player must not substitute another meeting's recording on a missing file. |
| `SummaryRevision` | Session ID, job ID, source transcript revision, output language, text and completion state. Only the current uncancelled job for that session, revision and language may publish atomically. Keep the previous completed revision on failure or cancellation. |

### Showing a transcript

The core says at any time whether speech can become text. The app never guesses it from the words.

| State | Before Start | While a meeting records |
| --- | --- | --- |
| Loading | “Getting the transcript ready…”, without a warning sign | The same. Audio waits, so no words are lost. |
| Ready | Nothing | The transcript |
| Not working | A warning that Turnlilt cannot transcribe. Start still works. | A warning that there is no transcript right now and that recording continues. While every input is lost, it does not say that recording continues. It goes away once the engine works. The gap stays in the note. |

While Keep Audio is off, both warnings add that nothing, or nothing said now, would be kept.

Opening the menu offers a meeting and loads the engine. Closing it without a Start ends the offer. While the menu is open, nothing in it moves: a line that goes leaves an empty row, and what comes stands below the last row until the menu closes. The note names each source, not a person. Text that can still change looks lighter and is never stored. A gap stands where the words or the audio are missing, if it can cost a word: from 0.1 s, or when shorter ones of one source and one cause that begin within a second add up to that. Shorter ones get no line, and a finished note states once at its end how long they are for each source. If they add up to one second for one source, that line is a warning and also shows while the meeting runs. The store keeps every gap. A loss is never given as shorter than it is, and it has the same length in the panel and in the note. While the user reads further up, new text does not move the page.

Every end that lost something shows a warning until the user dismisses it. If a note is left, it names each source with missing audio. If words are missing, the same line says what became of the audio: kept, kept for one source only, not kept, not found or deleted. The newest note can be opened after a restart.

### Showing captions

The core decides which sentences the live view shows and what is translated next. Where the user reads back is up to the panel. It publishes no caption itself: the app follows the published transcript, asks the translator and draws the answer. So nothing here can hold up sound, speech or saving.

| Step | Where | Rule |
| --- | --- | --- |
| Text of the call | `turnlilt-speech` | A new text of the open segment about every half second. The microphone gets no captions. |
| Sentences | `turnlilt_core::captions` | A sentence is finished once more words follow it, or with the final text of its segment. Each has its own ID: session, source, segment and a number. A sentence that the final text changes gets a new number, so an answer never lands under other words. |
| Joining | `turnlilt_core::captions` | The parts that a pause cut stay lines of their own, with their own IDs, and only the view joins them ([rules](product-design.md#captions-and-your-own-words)). So a correction still finds its line, and no word is lost or doubled. Parts that wait are one request. A translation that is on its way ends first, because it can be read at once and the translator cannot drop a single line. If the request for both fails, each part goes on with its own. |
| Requests | `turnlilt_core::captions` | One at a time, with up to three sentences before it as context. The newest waiting sentence comes first, older ones after it, and none is left out. Turning Show Vietnamese on starts with the sentence on the screen. A sentence that the translator did not even try while it was out of order is asked again once it works. One that failed gets one more try after another sentence has worked, and a third one if the translator went out of order with it. Failures during an outage are not counted. |
| Early request | `turnlilt_core::captions` | When the speaker pauses, the speech engine marks the text that it reads then. If its last sentence ends with an end mark, has at least four words, and no finished sentence waits or is translated, it is asked for at once, and only once for the same words. The answer, also in parts, stays inside the core. A finished sentence with the same words takes it over, also while it is still written. If only a leading “but”, “and” or “so” is gone, or a number up to twenty is written in another form, the answer is a draft: it shows, and the sentence is asked for again after those that have nothing yet. If that fails, the draft stays. With other words it is dropped and asked as usual. A request that runs for words that changed ends first, unseen. |
| Translation | `turnlilt-caption` | On its own thread, in a helper process. It sends the text as it grows, and then exactly one end for each request, unless the meeting stops. |
| What shows live | `turnlilt_core::captions` | The [caption rules](product-design.md#captions-and-your-own-words). The clock is given by the app, so tests use made-up times. |
| History | `turnlilt_core::captions` | Every finished sentence of the meeting with its Vietnamese, in memory, at most 5,000. Views share the sentences and do not copy them. |
| Reading back | `caption_scroll` in `apps/turnlilt` | The position hangs on the topmost visible sentence, so it stays where it is when others come or grow. Only sentences near the screen are measured. |
| Model in memory | `Captioner` in `apps/turnlilt` | Loaded from Start to the end of Stop while Show Vietnamese is on. Also loaded once after the launch and given back at once, because macOS needs most of a minute for the first load of a new build. A meeting that starts meanwhile takes that load over. The helper maps the model file and copies no weight. In a meeting it takes [4.2 GB of the Mac's memory](decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies): wired, anonymous and compressed. `scripts/check-app-dependencies.mjs --bundle` fails on a copy. |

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
| Finding its place | The same words are looked for in the final text, without regard to case and signs. They must be whole sentences there, because inside of a longer one they can mean the opposite. The place is stored in bytes of the segment, whose words never change. |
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
- **No words left in the store.** SQLite overwrites what is deleted (`secure_delete`), also in unused parts of the file. Versions before schema 6 did not, and left copies of words where SQLite had moved rows. So the first launch after that update writes the whole file anew, with the second copy in memory only. For 200 made-up meetings of 60 minutes (123 MB) that took half a second. If that fails or is interrupted, the notes work as before, and it is tried again with every deletion, every hour and at every launch. Only until then can a copy of a deleted word stay. There is no write-ahead log. The store stays locked, so SQLite would keep the finished rollback journal with the old words. For a deletion it is emptied. A copy that the user or Time Machine made, such as the `newer-store` folder of a [restore](../README.md), is out of reach, and so is what the disk itself keeps of old blocks.
- **Search.** Every word must begin a word of the title or of one sentence, in English and Vietnamese together. Case and accents do not count, also đ and d. There is no index: the core reads the words of one note after another and frees the store in between. With 200 made-up meetings of 60 minutes (19.6 MB of words) a search took at most 150 ms, and opening the list or a note at most 2 ms, in a release build on an M1 Max. `cargo run --release -p turnlilt-core --example library_speed` measures it.

### Ordering live decisions

Use arrival order to determine what was knowable and meeting offsets to place evidence. Never expose a future revision during replay. A request captures the [current opportunity](conversation-intelligence.md#state-owned-by-the-session). A new answer or correction changes the issue version even within the same topic. Reject a result from an obsolete version even if cancellation loses the race. Do not increment the session generation for unrelated speech.

On hide or manual review, distinguish an accepted card from its first visible render. Check validity again on return. Only render a previously unseen line before its deadline. A closed opportunity cannot reopen from a timeout, late lookup or reconnect. Stop clears working memory and pending timers before local drain.

## Persistence and placement

Rust owns all writes, including placement preferences. Native code reports user moves, visible bounds and sharing signals. It applies the authorized mode to actual windows and may suppress rendering for safety, never independently reveal a reply.

Only the store writes meetings. Put SQLite and audio under the new app identity. Foreign keys and session-scoped queries prevent accidental cross-session joins. Use transactions for session state with related persisted rows. Close or safely finalize media before marking it playable. Reconcile interrupted writes at restart. An audio-free session must not leave retained raw audio behind. Delete audio only when the user asked for it, or when its own row says that it expired or was deleted. Never shorten or overwrite a recording. A file without a row, such as after an older copy of the store was restored, never expires. A file with more audio than its row says expires as a whole with its row, after the time chosen for its session. Show the user every file without a row, every file with audio of which nothing was committed, and every file with over 10 seconds more than its row says. A crash can leave a shorter uncommitted end, which needs no report. Playback stops at the committed audio. A file without any audio may go. Preserve stable session and evidence IDs across summary regeneration.

Use the [first placement rule](product-design.md#during-the-meeting) only without a user preference. Store the chosen display and relative bounds per display on explicit drag. Recompute visible bounds on display changes. Return from temporary fallback on reconnect. Keep status and Stop independent of the panel.

For an active meeting, evaluate the first matching rule on every change, before rendering:

| Condition | Presentation |
| --- | --- |
| Manual Hide | Hidden, including earlier suggestions in the note window. Only explicit Show clears this state. |
| Detected sharing without a confirmed exception for this share and meeting | Hidden. Show alone cannot bypass the warning. |
| Otherwise | Panel only. The note window never shows the current reply. |

Keep manual Hide in memory across direct switches. Never persist a sharing exception. Bind its confirmation to the current meeting and sharing event. Invalidate it on manual Hide, share end or replacement, meeting end or switch. Ignore stale confirmations. Recheck reply validity before restoring visibility. Verify focus and fullscreen on a signed build, including clicks on controls.
