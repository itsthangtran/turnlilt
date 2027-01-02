# Product

Turnlilt helps people who know their subject but work in English as a second language with online meetings. It runs on macOS. It has three equal parts: understand the call, say what you mean, and keep hold of the meeting afterwards.

**English comes first, and Vietnamese supports it.** The call is in English, and Vietnamese helps where English is hard. Everything runs on this Mac. The decisions on the [three parts](decisions/README.md#adr-014-three-equal-parts) and on [English meetings](decisions/README.md#adr-015-english-meetings-and-answers-from-a-project-on-request) give the reasons.

Each section says **Built**, **Partly built** or **Not built**. Built means that it is in the app and was tested with made-up sound. Real calls and a real microphone are unverified everywhere.

## Before the meeting

**Partly built.** Start Meeting is in the menu bar. It works with one click, without a setup window, and never joins the call.

- Without Start nothing is recorded.
- If Start is blocked, the menu shows the first problem and one action that fixes it.
- If audio will be kept, the app says so before Start.
- **Keep Audio** is Off by default. Settings also offers 7, 30 or 90 days, or Until Deleted. The choice applies to new recordings and never changes earlier ones. Off leaves no sound on the disk. Words stay until the meeting is deleted, whatever happens to the audio. The app has no player, so kept audio can only be stored and deleted.

Start is in the menu, and on the page of a project in the Library. A meeting belongs to the project that was chosen last. The item under Start names it and changes it, before or during a meeting. While the screen is shared its title says only “Project”. The list that it opens still has the names, because only the user opens it. Start on a page chooses that project first.

Not built: Start from a calendar or from a notification. Both are [deferred](deferred.md).

## Speaking preferences

**Partly built.** Settings has the Hide shortcut, Keep Audio, the text size, the opacity of the panel, Show Vietnamese and Hide while sharing, and what belongs to [answers from a project](architecture/disclosure.md#answers-from-a-project):

- **Answers.** The switch “Answers with Claude Code”, off at first, and whether Claude Code is on this Mac. Settings only looks for its program and does not start it.
- **Wording.** The style of answers, which is Simple & Natural, Professional or Casual, and one optional instruction of up to 200 characters.
- **Projects.** A button opens the Library, where the projects are.

### Language

Meetings are in English, and Vietnamese only helps to read it. There is no choice of a language for the meeting. The app always reads speech as English, so words in another language come out wrong. [ADR-015](decisions/README.md#adr-015-english-meetings-and-answers-from-a-project-on-request) has the reasons and the measurement.

## During the meeting

The panel is the only window that opens by itself. It floats above the call, also above a fullscreen one, and never takes the keyboard. On first use it stands at the top center of the display with a camera, otherwise of the current display. After that it stays where the user drags it, on each display. If its display goes away, it moves to one that is there, and returns later.

### Captions

**Built.** The panel shows, from top to bottom, the sentence before in dimmed Vietnamese, the sentence to read now in large Vietnamese, and the English that is being said, small. Technical terms and names stay in English.

- It shows the call, not the user's own microphone. The note keeps both.
- English follows the speaker. Vietnamese comes when a sentence is finished, or a clause before “but”, “so” or “and we”, and only grows while it is written. The last words of the speech engine can correct it once.
- A finished sentence shows whole. A new one pushes it up when its Vietnamese begins. If the newest sentence waits for more than 3 seconds, it takes its place in English, and the Vietnamese replaces it there.
- Every finished sentence is translated, the newest first. If a short pause cut a sentence and the parts surely belong together, they become one. The [caption contract](lld.md#showing-captions) has the exact rules.
- The panel grows to at most 14 rows of Vietnamese or 60% of the display. It empties 15 seconds after its last change, but not while a sentence still waits. The sign that it records stays.
- **Scroll back.** Scrolling up shows every sentence since the start in both languages. The view holds its place while the meeting goes on. “Back to now” returns and counts the new sentences. The buttons Earlier Sentences and Later Sentences do the same for the keyboard and VoiceOver.
- The panel has only what a meeting needs: read back, Hide and Stop, and what belongs to an answer. Text size, opacity and Show Vietnamese are in Settings and act at once. Controls appear on hover and with keyboard focus. VoiceOver always finds them.
- Without a translator, English goes on and the panel says so once.

**Partly met:** the speed, above all when the speaker goes straight on, and sentences that a pause cuts in two ([plan](../plans/261215-1455-turnlilt/plan.md#where-we-are)).

**Decided:** the panel keeps Vietnamese as the large line with the English smaller below it. English comes first only in the note.

### Hide, Stop and problems

**Built.**

- **Hide Captions** closes the panel and goes on recording. It is on the panel, in the menu and on a global shortcut, which Settings can change. Only Show Captions brings the panel back during that meeting. The next meeting starts with the panel shown.
- The sign that it records, Show and Stop are always in the menu, also when the panel is hidden.
- If an input is lost, the app says which one is missing and goes on with the other. If none is left, the meeting ends as incomplete.
- Not built: a microphone meter, which follows real sound and rests in silence.
- The panel plays no sound and shows no badges.
- If the Mac is silent for a minute, the app says since when. Silence never ends a recording.
- The speech engine or the translator may fail. Recording goes on, and the app says what is missing.

### Sharing a screen

**Built.** Everybody who sees a shared screen can read the captions, and macOS has no public way to keep a window out of it. So the panel leaves by itself while any app captures the screen, for a share or a recording:

- When a capture starts, the panel closes and leaves nothing on the screen. Recording goes on, and the menu says why the captions are hidden. Two seconds after the capture ends, they come back.
- **Hide while sharing** in Settings turns this off. It is On by default.
- The app does not know which display or window is shared, or by whom on this Mac. Sharing one window hides the captions with some apps and not with others. Sharing a tab of Chrome does not. What others share in the call, and a picture of the screen, never do.
- Show Captions then warns that others may read them. Cancel is the default. A yes counts for this share in this meeting only.
- Hide always wins. The end of a share does not undo it.
- Others can see the panel for a moment when a share starts, and detection can miss a share. So Hide, before sharing, stays the way to be sure, and the app never promises that captions are private. If macOS can no longer tell, Settings says so.

### Switching meetings

**Partly built.** The core and the sample meeting have it. Nothing offers a second meeting in real use yet.

Turnlilt asks once and names both meetings. **Keep Recording** is the default. **Stop and Start** first saves the current meeting and then starts the next one in a new note. If the current one cannot be saved, the next one does not start. A switch can leave a gap in the sound. See the [lifecycle](architecture/session-lifecycle.md#switch-meeting).

### Your own words

**Not built.** A global shortcut opens a short input in the panel. The user types a thought in Vietnamese, broken English or a mix. Enter returns one English sentence, or two short ones, to say aloud. Escape closes it.

- The panel has the keyboard only between the shortcut and Enter or Escape. Captions go on, smaller.
- The sentence keeps every number, name, negation, condition and doubt, and adds nothing. A thought without a subject never becomes the user's own task.
- It stays until the user closes it or asks for another. It is never spoken, sent or stored.
- It is built only after the owner's own try with real thoughts, because it narrowly missed its [test](../plans/reports/261227-2348-research-live-help-directions.md#test-on-this-mac).

### What changes on the panel

| Event | What the user sees |
| --- | --- |
| Start is pending | Stop is available. If a permission is missing, the app names it, and nothing records. |
| New words or Vietnamese | They appear without taking the focus. While the user reads back, only a visible sentence whose Vietnamese needs more rows moves those below it. |
| The panel is hidden or its display is gone | The menu keeps the sign, Show and Stop. New words never bring the panel back. |
| Stop | “Saving…” until the meeting is stored, then Saved with **Open Note**, or what went wrong. The sign that it records stays until every input has closed. |

## After the meeting

Saved appears only when everything is stored. It leaves on Open Note or after 10 seconds, and waits while the pointer or the keyboard is on it. A failed or incomplete save stays until the user dismisses it. No window opens by itself.

### The note and the Library

**Built.**

- The Library lists every meeting, in projects if the user makes some. The user can rename, move and delete meetings and projects. Deleting a project keeps its meetings, which move to No Project, and touches no file on the Mac.
- A project starts with a name or with a code folder. Its page has two tabs. Meetings lists its meetings. Context has its code folder, which no other project can use, and its style, which is the one of Settings until the user picks another.
- The note of a meeting that records shows its project. Moving it changes the project of the meeting, so the next answer reads the code of that project.
- Search finds words in titles, English and Vietnamese, also without accents, and opens the note at the line.
- A note has all sentences of both sides, named You and Others, with the time from the start of the recording. Clock times are only in the heading and at gaps. Vietnamese stands under each sentence that had it. What the user says has none.
- Missing sound or words show as a gap in their place.
- **Copy** and **Export…** give plain text or Markdown.
- Deleting a meeting removes its words, its Vietnamese, its audio and the backups that still have them.

## Answers from a project

**Built.** Needs Claude Code on the Mac, the switch “Answers with Claude Code” in Settings, and a chosen project with a code folder. Without them the panel offers nothing.

- **Asking.** Find Answer shows under the finished sentence at which the user points, also when he reads back. One click looks for the answer. Nothing is asked without it. The name of the project stands beside it, and a click on the name changes the project. That takes an open answer away and moves the note of the meeting.
- **Consent.** Given once with the switch in Settings, which says what goes to Claude. Nothing in the meeting asks for it again.
- **Waiting.** The captions go on above the card. It counts the seconds and can be stopped. It then says whether the question may have been sent.
- **The answer.** One to three English sentences to say, their Vietnamese, and the lines of the project that prove them. A line shows its file in the Finder. Copy takes the English.
- **How far to trust it.** “Found in the code” means that every quoted line is really there, not that the answer is right. “Not certain” shows if something stayed open, or if the answer says that something does not exist, is the only one or is always so: no line can prove that. “Not found” comes with a polite sentence to say.
- **Style.** Natural, Professional and Casual change the words, not the facts. It is chosen in Settings, and a project can have its own.
- The card leaves with the panel when the screen is shared, and for good at the end of the recording. Answers are not in the note.

[Disclosure](architecture/disclosure.md#answers-from-a-project) has what is sent, [ADR-015](decisions/README.md#building-the-answers) the reasons and measurements.

## Where the design differs

The [design snapshot](design/README.md) is older than these decisions. Until the owner changes it, this document decides:

| Design | Decision |
| --- | --- |
| A note begins with a summary and its evidence. | There is no summary. The note is the transcript. |
| Lines name people, such as “Marco · 8:20”. | The app knows two sides: “Others · 8:20” or “You · 8:20”. |
| All screens center on suggested replies. | Captions and three equal parts. Answers come only when the user asks. |

## Deferred

Suggested replies, the calendar, project sources, playback and questions about meetings are [deferred](deferred.md). They are not promises.

## Acceptance scenarios

The numbers stay the same, because tests, reports and the design use them. The missing ones belong to deferred work: UX-01, UX-03, UX-06, UX-09 to UX-15 and UX-21 to UX-27. Their text is in the [old product design](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-product-design.md#acceptance-scenarios).

| ID | State | What can be observed |
| --- | --- | --- |
| UX-02 | Built | The panel survives a fullscreen call and a lost display, returns on the screen, and can be hidden without hiding the sign that it records. |
| UX-04 | Partly built | A ready Start takes one click. Nothing starts without it. After Stop nothing late appears. Resume keeps the note and starts a new recording in it (in the core, without a button). |
| UX-05 | Built | The Library opens the right note, also after a restart, a move to another project and with two recordings in one note. |
| UX-07 | Built | The transcript keeps its reading position when new words come. Hide survives a lost display and the end of a share. |
| UX-08 | Built | Without permission nothing records. A lost input shows a gap, and the other goes on. Losing the last one saves an incomplete meeting. |
| UX-16 | Built | Saved never opens a note by itself. |
| UX-17 | Sample only | While a share is known, Show Captions needs a warning and a yes. A new share hides them again. Hide always wins. |
| UX-18 | Built | The place of the panel survives a restart and a reconnected display. Hide removes the panel. |
| UX-19 | Deferred, rule holds | Every way to Start resolves the same setup and shows the same problem. Two at once start at most one recording. |
| UX-20 | Sample only | A blocked switch leaves the current meeting recording. A stopped one must be saved before the next starts. The two never overlap. |
| UX-28 | Built, speed not met | A finished sentence of the call shows Vietnamese within 2 seconds, with technical terms in English. Numbers, dates, names and negations are the same in both. |
| UX-29 | Built | A finished sentence shows whole. Every one can be read again during the meeting, and nothing moves while the user reads back. Without a translator, English and the recording go on. |
| UX-30 | Not built | The shortcut, a short thought and Enter give a sentence to say within 2 seconds. The keys go back to the call. Nothing is spoken, sent or stored. |
| UX-31, UX-32 | Dropped | They described the summary and the choice of a language ([old text](https://github.com/itsthangtran/turnlilt/blob/3459e49/docs/product-design.md#acceptance-scenarios)). |
| UX-33 | Built | A question in the captions gets an answer from the chosen project, with its lines, after a click. Nothing is sent while the switch in Settings is off, and nothing of it stays after the recording. |

## Non-goals

No account, no joining of calls, no bot in a meeting, no speech or replies by itself, no live voice translation, no shared notes, no cloud sync, no import from other apps, and no app for Linux or Windows.
