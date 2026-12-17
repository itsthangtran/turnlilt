# Product requirements and UX

**Status:** Design target, not shipped. **Audience:** People who know their subject but need help responding in spoken English during technical calls. Prioritize understanding Indian English alongside other English accents and EN/VI code-switching. Input accent does not dictate how the participant should sound.

## Before the meeting

Use a local profile with optional name, aliases and role. Set up permissions and defaults on first use. The Library is the main window’s collapsible native sidebar. It groups project Folders under work environments called Spaces. Show the Space selector only when needed. A meeting can belong to a Space without a Folder.

- **Scheduled:** With optional calendar access, offer Start Meeting one minute before the event. Use its title and calendar Space. Prefer the recurring series’ Folder, otherwise the last Folder in that Space. Never infer identity from attendees.
- **Ad hoc:** Start Meeting in the menu bar works without calendar access. Use the last selected Space and its last Folder. A missing Folder means visible **No Folder**, never a substitute project. If the Space is missing or ambiguous, ask before recording.
- **Both entries:** Show the resolved project, sources, audio retention and processing destination before the click. One click starts a valid configuration without a setup window. It never joins the call or opens the note. No click means no recording. Use the menu to change inputs or retention and inspect vocabulary, project settings or an optional meeting objective.
- **Processing:** Default to on-device processing. Before Start, remote suggestions require explicit approval for this session’s destination, purpose and text fields, including excerpts. Provider setup alone grants nothing. Offer local-only Start instead. Revoke from the menu bar without losing local capture, transcript or Stop.
- **Keep Audio:** Default Off. Settings also offers 7, 30 or 90 days, or Until Deleted. Allow an override before each Start. Off leaves no raw recording on disk. Explain the playback trade-off before selection. Notes and transcripts stay local until deleted, independently of audio expiry.

Edit shared hotwords on the Space page and project terms on the Folder page. Show the merged result on demand. Folder spelling wins duplicates. Changing a glossary affects the next session, not the current one.

### Speaking preferences

Default to **Simple & Natural** without setup. Offer **Professional** and **Casual** alongside it. Show how each would phrase the same example. Personal settings cover preferred response language, style, brevity and optional instructions such as “Use short sentences and keep the technical terms.” A project may override these settings without changing other projects. Show inherited values and let the participant restore them.

Settings holds personal defaults. Each Folder starts with **Use Personal Settings** and can override individual values. There is no Space-level style override.

Keep “how I speak” distinct from project instructions such as “Explain rollback risks first.” Neither is a system prompt editor. Style may change phrasing, never facts, certainty, commitments, access or timing safeguards. See [context resolution](lld.md#context-resolution).

## During the meeting

Start in Listening with a floating panel. Show the current response in exactly one place: docked when the note’s Live view is visible, floating when covered, minimized or closed. Side by side counts as visible even when the call has focus. Never take focus on arrival. Earlier replies belong only in Live, newest first below the current reply.

On first use, place the panel at top center on the camera display if identifiable without camera access. Otherwise use the current display. A manual move takes precedence. Remember position per display and restore the preferred display after reconnect unless the user moved the panel elsewhere.

**Hide Suggestions** removes suggestions from both surfaces without stopping capture. Provide it in the panel, menu and a configurable global shortcut. A collapsed status line is not Hide. Keep an accessible capture indicator separate from the unchanged menu bar mark, with Show and Stop available even when hidden. A microphone meter follows real input and stays still in silence. Use a static mic if levels are unavailable.

Changing the active Folder within a Space ends the old session and starts a fresh one in the same note after scope checks. Explain the boundary before switching. Moving a saved note only changes filing. Changing Space requires Stop and a new note.

Show **one response, not necessarily one sentence**. Lead with a complete sentence the participant can say immediately. Add up to two shorter spoken sentences only when a reason, condition or next step helps. Break at natural pauses. Keep all spoken text readable on the secondary display without scrolling, clicking or assembling fragments. Hide the app's explanation, source detail and feedback behind a disclosure. No priority badges, token-by-token animation or audio alerts. Source loss and unavailable inference are status, not suggestions.

For “Why not 100%, and when can we expand?”, if the project confirms both the 10% plan and the QA condition:

> Let’s start with 10%, as planned.
> If something goes wrong, fewer users are affected.
> We can expand once QA approves.

If the approval condition is unknown, ask what needs to pass instead of inventing QA approval. Silence is better than a redundant reply. An uncertain transcript does not prove the participant failed to understand.

Example: a teammate says “We can roll this out everywhere. Rollback should work.” Turnlilt could suggest “Can we start at 10% and confirm the old version still reads the new schema?” The card says why: rollback was assumed but not established. It does not say rollback is broken.

Hide suggestions when sharing is detected. Restore only an automatic hide when sharing ends. Manual Hide persists until Show, including across docking and reconnection. Detection and capture exclusion are not guaranteed. Keep manual Hide available before sharing. Hiding suggestions does not hide a shared transcript or note window.

See [one conversation with different outcomes](conversation-intelligence.md#one-conversation-different-outcomes). A suggestion may be relevant to the subject but inappropriate for this participant or already answered. In those cases the panel stays quiet.

### What changes on the panel

| Event | What the participant sees |
| --- | --- |
| Start is pending | Show requested sources and Stop. On denial, identify the missing permission and return to the entry point without recording or substituting sources. |
| A useful suggestion arrives | Show the complete response without taking focus or animating individual tokens. Do not replace a relevant response mid-read for a routine update. A correction, resolution or topic change retires obsolete advice immediately. Never queue replies. |
| Another speaker takes a turn | Keep a relevant reply through acknowledgments. A speaker change or timer alone never replaces it. |
| The participant reads history in Live | Preserve reading position as new replies arrive. Returning to the current reply shows only the latest relevant one. The floating panel has no history controls. |
| Panel hidden or preferred display lost | Keep recording status, Show and Stop in the menu bar. Use a visible fallback for an open panel. Restore the preferred display on reconnect unless the participant dragged the panel elsewhere. Never unhide it on arrival of a card. |
| A source fails or the live provider goes offline | Identify the missing source or unavailable suggestions separately from the card. Keep recording granted sources. If none remain, end capture and mark the meeting incomplete. |
| Stop pressed | Disable suggestions immediately. Show “Stopping” until capture ends, then saving progress or a recovery message. Never label a partial save complete. |

## After the meeting

Stop Meeting from the panel, note or menu. After capture ends, show Saving, then **Saved · Open Note** only after a successful commit. Never open a window automatically. If hidden, report status in the menu without revealing the panel. Close the Saved panel on Open Note or after 10 seconds, pausing the countdown for hover or keyboard interaction. Failures and incomplete saves stay visible until acknowledged.

Open Note and Library work before summary completion. Show summary status, the last complete sections and decisions first. Each timestamp opens the transcript and seeks only when its own audio exists. Explain unavailable playback. Put optional **Useful / Incorrect** feedback under Why This and in review, never on the spoken text. Keep marks local to the original reply.

**Resume** on any finished note starts a new session in that note, regardless of date. Show the effective scope and retention again. Do not reuse a remote grant. Distinguish sessions and gaps in the transcript, playback and sourced summary sections.

Offer to pin a proposed decision directly from the note. Show its source and timestamp. Allow edit, confirm or dismiss. If it changes an earlier decision, show which decision it replaces. Closing the note requires no action and changes no project knowledge. Moving a meeting changes its Library location, not the context it used or the audience for its evidence.

## Ask

Ask runs only on an explicit question. In Live, use authorized content of this meeting. In a note, limit answers to that note. Folder and Space questions cover only authorized sources in the selected scope. Library Home requires a scope before searching multiple projects. Never search across Spaces.

Cite the transcript or approved evidence at its original revision. When support is missing, say so. Ask has [separate permissions](lld.md#ask-and-note-review), never silently uses a remote service and cannot update project knowledge or feed proactive suggestions.

## Acceptance scenarios

| ID | Observable outcome |
| --- | --- |
| UX-01 | With the call focused on one display, a statement that warrants a response produces a readable card on display two without taking focus. Quiet conversation leaves the current card unchanged. |
| UX-02 | The panel survives fullscreen and display disconnect, returns on-screen, and can be hidden without hiding the recording indicator. |
| UX-03 | Two folders with different glossary terms and context produce separate sessions. Reopening or moving them does not change their recorded context. |
| UX-04 | A ready menu or calendar entry takes one click. Ignoring a prompt never starts or joins a call. Stop blocks late cards. Resume keeps the note but starts a fresh session without inherited grants. |
| UX-05 | History reopens the correct summary, transcript and cards. A timestamp seeks to the correct retained audio; a session without audio has no working seek control. |
| UX-06 | An EN/VI code-switched meeting uses scoped hotwords without changing unrelated ordinary words. |
| UX-07 | Live history holds its reading position. Returning skips superseded replies. Docking never duplicates a reply. Manual Hide survives sharing, reconnection and docking. |
| UX-08 | Denied permission starts no recording. Losing a source mid-call shows a gap; provider loss does not stop capture. Losing the last source saves an incomplete meeting. |
| UX-09 | Revoking remote access stops further sends and drops pending suggestions. Local transcript and Stop still work. |
| UX-10 | A question to another person produces no direct reply. A later invitation to the group can elicit a neutral clarification. |
| UX-11 | When someone answers or corrects the premise before a draft arrives, the obsolete suggestion never appears. A live card for the resolved issue retires. |
| UX-12 | Conflicting evidence yields a clarification or silence, never an invented decision. A corrected EN/VI identifier does not reappear in the next suggestion with the old spelling. |
| UX-13 | A returning participant starts in the displayed project. A missing Folder shows No Folder. A missing Space blocks Start until selected. A live Folder switch never reuses old context. |
| UX-14 | A simple question gets at most one spoken sentence. A multi-part question can get up to three, readable without scrolling. Switching style preserves numbers, negation, uncertainty and technical terms. |
| UX-15 | The next call in the same Folder can cite a confirmed decision. Dismissed, superseded and other projects’ decisions do not appear. Moving the original call grants no new access. |
| UX-16 | Saved never opens a note unasked. Review works without pinning or a successful summary. Transcript, replies, feedback and earlier decisions survive. Ask cites permitted sources or reports insufficient evidence. |

## Non-goals

No Turnlilt account or sign-in, automatic joining, Linux or Windows release, meeting bot, automatic speech or replies, live voice translation, collaboration, cloud sync or importing another app's private store. Disconnecting a provider does not delete local data.
