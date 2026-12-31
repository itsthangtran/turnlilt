# Product requirements and UX

**Record, not a current rule.** This is the product document until 2026-12-31. The [current one](../../docs/product-design.md) replaced it.

**Status:** Design target, not shipped. **Audience:** People who know their subject but need help responding in spoken English during technical calls. Prioritize understanding Indian English alongside other English accents and EN/VI code-switching. Input accent does not dictate how the participant should sound.

**Delivery scope:** macOS is the only application target in this plan. The [portable core](../../docs/architecture/platform-boundary.md) preserves meeting behavior for future native clients. It does not promise identical device capabilities or a Windows or Linux app.

## Before the meeting

Use a local profile with an optional name and aliases. Set up permissions and defaults on first use. The Library is the main window’s collapsible native sidebar. It groups project Folders under work environments called Spaces. Show Spaces only when there are two or more. Link each calendar account to a Space when it is connected, so a missing Space is rare. A meeting can belong to a Space without a Folder.

- **Scheduled:** With optional calendar access, offer Start Meeting one minute before the event. Use its title and calendar Space. Prefer the recurring series’ Folder, otherwise the last Folder in that Space. Never infer identity from attendees.
- **Ad hoc:** Start Meeting in the menu bar works without calendar access. Use the last selected Space and its last Folder. A missing Folder means visible **No Folder**, never a substitute project. If the Space is missing or ambiguous, ask before recording.
- **Library Home:** Offer Start Meeting on the upcoming event, using its calendar mapping. Selecting a Library item never changes an active recording. A finished note offers Resume instead.
- **All three entries:** The notification, menu and Library show the meeting and its Folder. Add one line only when a setting differs from the default, such as kept audio. No extra line means on-device processing, no kept audio and both inputs available. One click starts a valid configuration without a setup window. It never joins the call or opens the note. No click means no recording. When Start is blocked, show the first blocking problem and one action that fixes it.
- **Processing:** Default to on-device processing. Before Start, remote suggestions require explicit approval for this session’s destination, purpose and text fields, including excerpts. Provider setup alone grants nothing. Offer local-only Start instead. Revoke from the menu bar without losing local capture, transcript or Stop. The remote review has no v1.2 design. See [Deferred](#deferred).
- **Keep Audio:** Default Off. Settings also offers 7, 30 or 90 days, or Until Deleted. The value applies to new recordings and never changes earlier ones. There is no override per meeting. When audio will be kept, say so before Start. Off leaves no raw recording on disk. Explain the playback trade-off in Settings. Notes and transcripts stay local until deleted, independently of audio expiry.

Edit the Folder’s description, hotwords and speaking style in **Folder Settings**. Shared Space hotwords stay in the data model but have no editing surface yet. When they exist, merge them and let the Folder spelling win duplicates. Changing a glossary affects the next session, not the current one.

### Project sources

In a project Folder, choose **Add Source**, select a local document, directory or cloned repository and choose Open. Repeat for other sources. After system permission, there is no configuration step. Turnlilt [prepares sources offline](261231-1932-draft-project-sources.md#add-source) and shows what is ready, incomplete or inaccessible. Start works immediately. New content applies to the next recording.

Why This identifies the file, passage and version behind a claim or says the source is unavailable. A checkout does not prove production behavior. Remove Source stops its use without touching the original. Neither attachment nor local processing grants permission to share.

## Speaking preferences

Default to **Simple & Natural** without setup. Offer **Professional** and **Casual** alongside it. Show how each would phrase the same example. Settings holds the style, one optional instruction such as “Use short sentences and keep the technical terms” and the reading size. Replies are in English.

A Folder can use a different style. Otherwise it follows Settings. The instruction and reading size apply everywhere. There is no Space-level style.

Keep “how I speak” distinct from project instructions such as “Explain rollback risks first.” Neither is a system prompt editor. Style may change phrasing, never facts, certainty, commitments, access or timing safeguards. See [context resolution](261231-1932-draft-live-replies.md#context-resolution).

## During the meeting

### Captions and your own words

**Current direction, owner decision of 2026-12-28 ([ADR-013](../../docs/decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies)).** The panel helps the participant follow the call and say what they already mean. It does not propose replies on its own. Rules below about unrequested replies are [deferred](#deferred). Rules about focus, placement, hiding and sharing apply to captions as they did to replies.

**Captions.** One panel shows the call from top to bottom: the sentence before in dimmed Vietnamese, the sentence to read now in large Vietnamese, and the English that is being said, small. Technical terms and names stay in English.

- Caption the call only, not the participant's microphone. The note keeps both. There, what one side says without a pause stays one passage of up to about 15 seconds, although each sentence is stored on its own.
- English follows the speaker and shows its newest two rows. Vietnamese starts when the sentence is finished. While it is being written it only grows.
- A sentence is finished when more words follow it, or at a pause. Sentences of up to three words join the next one. Without punctuation, the text up to the next pause counts as one sentence.
- The translation may be prepared at the first moment of a pause. Nothing of it shows, is read out or is stored before the sentence is finished. It is then used only for the same words.
- Two small differences are allowed: a “But”, “And” or “So” at the start of the prepared text that is gone from the finished sentence, and a number up to twenty that is written as a word in one and in digits in the other. The prepared translation then shows at once, and the right one replaces it once, whole. The sentence does not change a second time when another part joins it.
- If the final text has other words than a finished sentence, that sentence is translated again. A changed case or sign is not enough. Apart from those two differences, a translation never shows under other words.
- A short pause can cut a sentence in two. If the second part surely goes on from the first, both become one sentence and are translated again together. The first translation stays until the new one is whole, and then changes once. The sure signs are a small first letter, “which”, “who”, “to” or “except”, or a first part without any mark at its end. After a comma nothing is joined, because in recorded meetings another sentence followed more often than the rest.
- When the first part has changed once already, or no translation comes for both, each part keeps its own translation, and they show as one paragraph without the full stop between them.
- Other first words join nothing, also “and”, “because” and “but”. In recorded meetings they mostly began a sentence of their own.
- Parts are not joined across words of the participant that are settled by then, across a pause of more than 3 seconds, or to more than 60 words.
- A finished sentence shows whole, over as many rows as it needs. A new one pushes it up when its Vietnamese begins. The one before that leaves the live view.
- While Show Vietnamese is on, every finished sentence is translated, the newest first and older ones when the translator is free. If the newest waits longer than 3 seconds, it takes its place in English, and the Vietnamese replaces it there.
- The panel grows down to 14 rows of Vietnamese or 60% of the display, whichever is less. What does not fit goes at the top. At the bottom edge of the display the panel grows up.
- The live view empties 15 seconds after its last change, but not while a sentence in it waits for its Vietnamese. The recording indicator stays.
- **Scroll back.** Scrolling up over the panel shows every sentence since the start of the meeting, Vietnamese with its English under it. A sentence without Vietnamese yet shows in English and is filled in where it stands. The topmost visible sentence keeps its place, and the meeting goes on. Only a visible sentence whose Vietnamese needs more rows than its English moves the ones below it. A message covers the text under it. “Back to now · 2 new sentences” or scrolling to the end returns.
- The buttons Earlier Sentences and Later Sentences do the same for the keyboard and VoiceOver. They and Back to now never take the focus from the call.
- Hide, sharing and Stop end the reading back. A panel that returns shows what is said then. A fullscreen app changes nothing.
- The history of the panel is in memory only and is gone after Stop. It keeps the newest 5,000 sentences, which is hours of talk without a pause and a few megabytes.
- Without Show Vietnamese, both views show only English. Turned on again, Vietnamese starts with the sentence on the screen. Older ones stay in English.
- Text size, panel opacity and Show Vietnamese are user choices. Controls appear on hover and keyboard focus and are always exposed to VoiceOver.
- If translation is not available, English captions go on and the panel says so once. Recording never depends on it.
- The note keeps the Vietnamese under its English sentence, only on this Mac (owner decision of 2026-12-31). Every sentence that had its whole Vietnamese on the screen has it in the note. Saving never waits for a translation. Sentences that still wait at Stop are translated for up to 30 seconds more. If the last words of the speech engine change a sentence, only a translation for the right words stays.
- Meetings from before this change, and what the participant says, have no Vietnamese.
- Deleting a meeting removes its words, its Vietnamese and its kept audio, and also the backups that earlier updates left, because they have the same words.

**Your own words.** A global shortcut opens a short input in the same panel. The participant types a thought in Vietnamese, broken English or a mix. Enter returns one English sentence, or two short ones, to say aloud. Escape closes it.

- The panel takes the keyboard only between the shortcut and Enter or Escape, then gives it back to the app that had it. Captions go on, smaller.
- The sentence keeps every number, negation, name, condition and doubt of the thought and adds nothing. A thought without a subject never becomes the participant's own task.
- The sentence stays until the participant dismisses it or asks for another. Captions never replace it. It is never spoken, sent or stored.
- This part starts only after the owner has tried it with his own thoughts, because it narrowly missed its [test](261227-2348-research-live-help-directions.md#test-on-this-mac).

### Unrequested replies (deferred)

The live panel is the only place for the current reply. Never take focus or replay an arrival when the panel moves or returns. The note window keeps the transcript and earlier suggestions, newest first, and never repeats the current reply. The panel can cover the note window. The participant can move it.

On first use, place the panel at top center on the camera display if identifiable without camera access. Otherwise use the current display. A manual move takes precedence. Remember position per display and restore the preferred display after reconnect unless the user moved the panel elsewhere.

**Hide Suggestions** closes the panel and hides earlier suggestions in the note window, without stopping capture. Provide it in the panel, menu and a configurable global shortcut. In the panel, Hide and Stop appear on hover and keyboard focus and are always exposed to VoiceOver. Both are always in the menu. A collapsed status line is not Hide. Keep an accessible capture indicator separate from the unchanged menu bar mark, with Show and Stop available even when hidden. A microphone meter follows real input and stays still in silence. Use a static mic if levels are unavailable.

Changing the active Folder within a Space ends the old session and starts a fresh one in the same note after scope checks. Explain the boundary before switching. Moving a saved note only changes filing. Changing Space requires Stop and a new note.

Show **one response, not necessarily one sentence**. Lead with a complete sentence the participant can say immediately. Add up to two shorter spoken sentences only when a reason, condition or next step helps. Break at natural pauses. Keep all spoken text readable on the secondary display without scrolling, clicking or assembling fragments. Hide the app's explanation, source detail and feedback behind a disclosure. No priority badges, token-by-token animation or audio alerts. Source loss and unavailable inference are status, not suggestions.

For “Why not 100%, and when can we expand?”, if the project confirms both the 10% plan and the QA condition:

> Let’s start with 10%, as planned.
> If something goes wrong, fewer users are affected.
> We can expand once QA approves.

If the approval condition is unknown, ask what needs to pass instead of inventing QA approval. Silence is better than a redundant reply. An uncertain transcript does not prove the participant failed to understand.

Example: a teammate says “We can roll this out everywhere. Rollback should work.” Turnlilt could suggest “Can we start at 10% and confirm the old version still reads the new schema?” The card says why: rollback was assumed but not established. It does not say rollback is broken.

### Sharing a screen

When sharing is detected, close the panel and hide earlier suggestions in the note window. Leave no strip on screen. Recording and transcription continue. Keep manual Hide available before sharing because detection and capture exclusion are not guaranteed. Hiding suggestions does not hide a shared transcript or note window.

The menu then offers the same **Show Suggestions** item. While sharing, it first warns that others may see suggestions. Cancel is the default and keeps them hidden. Confirmation applies only to this share in this meeting. Never offer an always-allow setting. Manual Hide cancels the exception and survives reconnecting and the end of sharing. Show clears manual Hide but still requires confirmation if sharing continues. On share end, clear automatic protection and the exception, then respect manual Hide.

### Switching meetings

If the chosen event is already recording, offer **Open Note**. For a different event, ask once, naming both meetings: **Stop and Start** saves the current meeting before recording into a new note. **Keep Recording** is the default, and dismissal also leaves the current meeting alone. Calendar time alone never switches, stops or joins a call.

Check the destination before stopping. If blocked, say which meeting is still recording and offer **Stop Current Meeting** alongside the fix. After Stop, a failed or incomplete save blocks the switch. Show what can be recovered and state that the next meeting did not start. If the next setup fails after saving, distinguish “Previous meeting saved” from “Next meeting not started.” Retry only on explicit action. A switch can leave a gap.

Switch Meeting can cross Spaces. It never transfers project data or permissions. Carry manual Hide across a direct switch, but discard a sharing exception and reassess sharing. A separate later Start uses normal visibility rules.

See [one conversation with different outcomes](261231-1932-draft-live-replies.md#one-conversation-different-outcomes). A suggestion may be relevant to the subject but inappropriate for this participant or already answered. In those cases the panel stays quiet.

### What changes on the panel

| Event | What the participant sees |
| --- | --- |
| Start is pending | Keep Stop available. On denial, identify the missing permission and return to the entry point without recording or substituting sources. |
| A useful suggestion arrives | Show the complete response without taking focus or animating individual tokens. Do not replace a relevant response mid-read for a routine update. A correction, resolution or topic change retires obsolete advice immediately. Never queue replies. |
| Another speaker takes a turn | Keep a relevant reply through acknowledgments. A speaker change or timer alone never replaces it. |
| The participant reads the transcript or earlier suggestions | Preserve reading position as new ones arrive. The panel has no history controls. |
| Panel hidden or preferred display lost | Keep recording status, Show and Stop in the menu bar. Use a visible fallback for an open panel. Restore the preferred display on reconnect unless the participant dragged the panel elsewhere. Never unhide it on arrival of a card. |
| A source fails or the live provider goes offline | Identify the missing source or unavailable suggestions separately from the card. Keep recording granted sources. If none remain, end capture and mark the meeting incomplete. |
| Stop pressed | Disable suggestions immediately. Show “Saving…” until the note is committed, then the result or a recovery message. Keep the recording indicator until every input has closed. Never label a partial save complete. |

## After the meeting

Stop Meeting from the panel, note or menu. Show Saving, then Saved with **Open Note** only after a successful commit. If recording ended early, say when it stopped and that everything before is saved. Never open a window automatically. If hidden, report status in the menu without revealing the panel. Close the Saved panel on Open Note or after 10 seconds, pausing the countdown for hover or keyboard interaction. Failures and incomplete saves stay visible until acknowledged.

Open Note and Library work before summary completion. Show summary status, the last complete sections and decisions first. Each timestamp opens the transcript and seeks only when its own audio exists. A time beside a line counts from the start of its recording. Clock times appear only in the note’s heading and in gap markers. Without kept audio, show no player. Explain playback only when kept audio is missing or expired. List the meeting’s suggestions in a closed **What Turnlilt suggested** section. Put optional **Useful / Incorrect** feedback under Why This during the meeting, never on the spoken text. Keep marks local to the original reply.

**Resume** on any finished note starts a new session in that note, regardless of date. Resume is one click, with the same checks and the same one-line rule as Start. Do not reuse a remote grant. Distinguish sessions and gaps in the transcript, playback and sourced summary sections.

Offer to pin a proposed decision directly from the note. Show its source and timestamp. Allow edit, confirm or dismiss. If it changes an earlier decision, show which decision it replaces. Closing the note requires no action and changes no project knowledge. Moving a meeting changes its Library location, not the context it used or the audience for its evidence.

## Ask

Ask runs only on an explicit question. The page is the scope: this meeting, during or after it, or the selected Folder. There is no scope menu. A Folder question covers only authorized meetings in that Folder. Never search across Spaces. Questions across a whole Space or from Library Home are [deferred](#deferred).

Cite the transcript or approved evidence at its original revision. When support is missing, say so. Ask has [separate permissions](261231-1932-draft-remote-processing.md#ask-and-note-review), never silently uses a remote service and cannot update project knowledge or feed proactive suggestions.

Investigating linked documentation, code or tests from Ask is [deferred](#deferred) with Project Brief. When it returns, distinguish local defaults from deployment and cite supporting versions. Questions about a meeting do not automatically search a repository. Stop waiting at any time without ending recording.

## Remote review

- **D20:** Cancel before sending or stop waiting afterwards. Turnlilt distinguishes an unsent request, a confirmed send and uncertain delivery. A timeout is not proof that nothing left the Mac. See [message rules](261231-1932-draft-remote-processing.md#cancellation-and-delivery).
- **D21:** Review what may leave this Mac before allowing remote assistance. Live approval covers one recording. Each remote question has its own review, including follow-ups. Only a separate Project Research grant can allow selected code excerpts. It never authorizes meeting content. Show the [effective fields and exclusions](261231-1932-draft-remote-processing.md#permitted-fields), not an unconditional list. Keep on-device processing as the default. Revoking remote help does not stop recording.

## Deferred

Not part of the first release. The rules stay so that later work starts from them.

- **Unrequested replies.** The [trial](261227-2355-research-suggestion-trial-decision.md) of 2026-12-27 found no on-device model whose replies were good enough. UX-01, UX-10, UX-11, UX-12, UX-14 and UX-22 wait with them, as far as they concern replies.
- **Remote suggestions and remote Ask.** Keep [D20 and D21](#remote-review). Draw the review and its states only after M3 shows whether on-device replies are good enough.
- **Project questions in Ask.** Tracing linked documentation, code and tests follows Project Brief research. Live can still cite a pinned passage.
- **Questions across a Space or from Library Home.** They need an explicit scope choice and their own design.
- **Meeting objective.** Removed. If a test shows value, put it in the note, not in a menu.

### Project Brief

**D22 · Background research.** Open a Folder’s Overview to see sources, last update and the optional [Project Brief](261231-1932-draft-project-sources.md#project-brief). Show what the project does, how its parts interact and what remains uncertain. Distinguish observations from inferences. View Sources opens the cited version and passage or explains why it is unavailable. A user can start a meeting even if the Brief has never run.

**D23 · User control.** Keep the generated text read-only. Use Correct on a claim, Exclude from Suggestions to keep it out of Live, or Project Context for manual additions. Label user corrections separately. A disputed claim stops influencing suggestions immediately. When supporting code changes, preserve the edit and offer [review against new evidence](261231-1932-draft-project-sources.md#brief-refresh-and-corrections). Do not promote edits into confirmed decisions.

**D24 · Optional provider.** Configure a provider, model and personal API key once under AI & Processing. In the Folder, review [source access and spending limits](261231-1932-draft-remote-processing.md#project-research-grants) before choosing Enable Project Research. Keep Local Only leaves offline search available. After approval, research runs in the background and refreshes affected sections within the approved scope. Show pending, running, paused, budget exhausted, offline and failed states with usage and relevant Pause, Cancel, Refresh or Revoke actions. Never make recording wait for a provider.

## Acceptance scenarios

| ID | Observable outcome |
| --- | --- |
| UX-01 | With the call focused on one display, a statement that warrants a response produces a readable card on display two without taking focus. Quiet conversation leaves the current card unchanged. |
| UX-02 | The panel survives fullscreen and display disconnect, returns on-screen, and can be hidden without hiding the recording indicator. |
| UX-03 | Two folders with different glossary terms and context produce separate sessions. Reopening or moving them does not change their recorded context. |
| UX-04 | A ready Start takes one click. Ignoring a prompt never starts or joins a call. Stop blocks late cards. Resume keeps the note but starts a fresh session without inherited grants. |
| UX-05 | History reopens the correct summary, transcript and cards. A timestamp seeks to the correct retained audio; a session without audio has no working seek control. |
| UX-06 | An EN/VI code-switched meeting uses scoped hotwords without changing unrelated ordinary words. |
| UX-07 | Transcript and earlier suggestions hold their reading position as new ones arrive. The current reply appears only in the panel. Manual Hide survives sharing and reconnection. |
| UX-08 | Denied permission starts no recording. Losing a source mid-call shows a gap; provider loss does not stop capture. Losing the last source saves an incomplete meeting. |
| UX-09 | Revoking remote access stops further sends and drops pending suggestions. Local transcript and Stop still work. |
| UX-10 | A question to another person produces no direct reply. A later invitation to the group can elicit a neutral clarification. |
| UX-11 | When someone answers or corrects the premise before a draft arrives, the obsolete suggestion never appears. A live card for the resolved issue retires. |
| UX-12 | Conflicting evidence yields a clarification or silence, never an invented decision. A corrected EN/VI identifier does not reappear in the next suggestion with the old spelling. |
| UX-13 | A returning participant starts in the displayed project. A missing Folder shows No Folder. A missing Space blocks Start until selected. A live Folder switch never reuses old context. |
| UX-14 | A simple question gets at most one spoken sentence. A multi-part question can get up to three, readable without scrolling. Switching style preserves numbers, negation, uncertainty and technical terms. |
| UX-15 | The next call in the same Folder can cite a confirmed decision. Dismissed, superseded and other projects’ decisions do not appear. Moving the original call grants no new access. |
| UX-16 | Saved never opens a note unasked. Review works without a confirmed decision or a successful summary. Transcript, suggestions, feedback and earlier decisions survive. Ask cites permitted sources or reports insufficient evidence. |
| UX-17 | Showing suggestions while sharing needs a warning and confirmation. A new share or meeting hides suggestions again while sharing. Manual Hide always wins. |
| UX-18 | The panel’s position survives restart and reconnection. The current reply is never shown in two places. Hide removes the panel and earlier suggestions in the note. |
| UX-19 | Notification, menu and Library resolve the same setup for the same meeting and show the same exception or blocking problem. Concurrent actions start at most one session. |
| UX-20 | A blocked switch leaves the current meeting recording until Stop. Once stopped, it must save successfully before a fresh check and a new note. No overlapping capture, inherited grant or silent failure. |
| UX-21 | Attach multiple sources offline without settings. Start during preparation. Revoking one source prevents its use without interrupting the meeting or modifying files. |
| UX-22 | Live cites the pinned passage or asks for clarification. It never substitutes a newer revision or claims to know production from local code. The same holds for project questions in Ask once they return from [Deferred](#deferred). |
| UX-23 | Cancel, Stop, timeout and revocation report only known transmission facts. Late results never appear. |
| UX-24 | Review lists every permitted category. Excluded text cannot leak through derived content. A follow-up never reuses a question or recording grant. |
| UX-25 | *Deferred.* Without a key, preparing files and starting a meeting still work. A configured key alone sends nothing. Only approved project excerpts reach the selected research destination within the limits. |
| UX-26 | *Deferred.* The Folder shows an attributable Brief. A corrected or excluded claim stops affecting Live immediately. Refresh preserves edits, flags changed evidence and never rewrites confirmed decisions. |
| UX-27 | *Deferred.* Cancellation, revocation, changed scope or exhausted budget blocks further research sends and late publication. Live and Ask work from the map alone without inheriting research permissions. |
| UX-28 | With the call focused, a finished English sentence from the call shows Vietnamese under it within 2 seconds after it was said, with technical terms in English. Numbers, dates, names and negations are the same in both. |
| UX-29 | A translated sentence shows whole and moves up when the next one can be read. Every finished sentence of the others can be read again during the meeting, in both languages, and nothing moves while the participant reads back. No caption moves the focus, and a stopped translator leaves English captions and the recording working. |
| UX-30 | The shortcut, a short thought and Enter give one sayable sentence within 2 seconds. Keys go back to the call afterwards. Nothing is spoken, sent or stored. |

## Non-goals

No Turnlilt account or sign-in, automatic joining, Linux or Windows release, meeting bot, automatic speech or replies, live voice translation, collaboration, cloud sync or importing another app's private store. Disconnecting a provider does not delete local data.
