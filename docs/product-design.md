# Product requirements and UX

**Status:** Design target, not shipped. **Audience:** People who know their subject but need help responding in spoken English during technical calls. Prioritize understanding Indian English alongside other English accents and EN/VI code-switching. Input accent does not dictate how the participant should sound.

## Before the meeting

Open on the last available Space and Folder with one primary action, Start. A Space alone is valid. If the previous selection is gone, ask for a choice rather than silently switching projects. Show the selection, capture sources, retention and local or remote destination before Start. Expose resolved hotwords and project settings on demand. A new remote grant requires explicit review of its scope. Never start automatically.

A Space is a work environment. A Folder is a project, not a meeting type. Planning, weekly calls and reviews sit together in that Folder. The Library, context, knowledge and decisions remain accessible without a permanent sidebar, four mandatory tabs or a setup form on every call. An optional meeting objective applies only to that call.

### Speaking preferences

Default to **Simple & Natural** without setup. Offer **Professional** and **Casual** alongside it. Show how each would phrase the same example. Personal settings cover preferred response language, style, brevity and optional instructions such as “Use short sentences and keep the technical terms.” A project may override these settings without changing other projects. Show inherited values and let the participant restore them.

Keep “how I speak” distinct from project instructions such as “Explain rollback risks first.” Neither is a system prompt editor. Style may change phrasing, never facts, certainty, commitments, access or timing safeguards. See [context resolution](lld.md#context-resolution).

## During the meeting

The app listens continuously after explicit Start. A small panel follows the display the person chose last time. It has three normal states: listening with no card, listening with the latest card, and reviewing an older card by explicit interaction. It must not bring the app to the foreground when a new card appears. Dragging updates the saved location. Disconnecting the display moves the panel into the remaining visible work area. Users can hide the panel without stopping the meeting. A persistent capture indicator and Stop remain available outside the panel.

Show **one response, not necessarily one sentence**. Lead with a complete sentence the participant can say immediately. Add up to two shorter spoken sentences only when a reason, condition or next step helps. Break at natural pauses. Keep all spoken text readable on the secondary display without scrolling, clicking or assembling fragments. Hide the app's explanation, source detail and feedback behind a disclosure. No priority badges, token-by-token animation or audio alerts. Source loss and unavailable inference are status, not suggestions.

For “Why not 100%, and when can we expand?”, if the project confirms both the 10% plan and the QA condition:

> Let’s start with 10%, as planned.
> If something goes wrong, fewer users are affected.
> We can expand once QA approves.

If the approval condition is unknown, ask what needs to pass instead of inventing QA approval. Silence is better than a redundant reply. An uncertain transcript does not prove the participant failed to understand.

Example: a teammate says “We can roll this out everywhere; rollback should work.” Turnlilt could suggest “Can we start at 10% and confirm the old version still reads the new schema?” The card says why: rollback was assumed but not established. It does not say rollback is broken.

A non-activating panel can still be visible to other participants during screen sharing. Do not promise automatic exclusion. Keep Hide available from the menu bar so the participant can hide suggestions before sharing without stopping capture.

See [one conversation with different outcomes](conversation-intelligence.md#one-conversation-different-outcomes). A suggestion may be relevant to the subject but inappropriate for this participant or already answered. In those cases the panel stays quiet.

### What changes on the panel

| Event | What the participant sees |
| --- | --- |
| Start is pending | Show the requested sources and Stop. If a selected permission is denied, explain which one and return to setup. Never silently switch to a different source. |
| A useful suggestion arrives | Show the complete response without taking focus or animating individual tokens. Do not replace a relevant response mid-read for a routine update. A correction, resolution or topic change retires obsolete advice immediately. Never queue replies. |
| The participant opens an older card | Keep that card still. Show “Back to live” and indicate if a newer card exists. Returning shows only the latest still-relevant card, never a queue. |
| Panel hidden or preferred display lost | Keep recording status, Show and Stop in the menu bar. Use a visible fallback for an open panel. Restore the preferred display on reconnect unless the participant dragged the panel elsewhere. Never unhide it on arrival of a card. |
| A source fails or the live provider goes offline | Identify the missing source or unavailable suggestions separately from the card. Keep recording granted sources. If none remain, end capture and mark the meeting incomplete. |
| Stop pressed | Disable suggestions immediately. Show “Stopping” until capture ends, then saving progress or a recovery message. Never label a partial save complete. |

## After the meeting

After Stop, open the saved meeting as a note. Show summary status, decisions and the last complete summary first. Expand the transcript, suggestions, feedback (useful or wrong) and playback when needed. A timestamp seeks to retained audio; otherwise explain why playback is unavailable. Do not make review wait for summary generation.

Offer to pin a proposed decision directly from the note. Show its source and timestamp; allow edit, confirm or dismiss. If it changes an earlier decision, show what will be replaced. Closing the note requires no action and changes no project knowledge. Moving a meeting changes its Library location, not the context it used or the audience for its evidence.

## Acceptance scenarios

| ID | Observable outcome |
| --- | --- |
| UX-01 | With the call focused on one display, a statement that warrants a response produces a readable card on display two without taking focus. Quiet conversation leaves the current card unchanged. |
| UX-02 | The panel survives fullscreen and display disconnect, returns on-screen, and can be hidden without hiding the recording indicator. |
| UX-03 | Two folders with different glossary terms and context produce separate sessions. Reopening or moving them does not change their recorded context. |
| UX-04 | Start and Stop are explicit. No new live card appears after Stop even if a provider responds late. |
| UX-05 | History reopens the correct summary, transcript and cards. A timestamp seeks to the correct retained audio; a session without audio has no working seek control. |
| UX-06 | An EN/VI code-switched meeting uses scoped hotwords without changing unrelated ordinary words. |
| UX-07 | A new card during review leaves the older card in place. Back to live skips superseded cards. Reconnecting a display does not reveal a hidden panel. |
| UX-08 | Denied permission starts no recording. Losing a source mid-call shows a gap; provider loss does not stop capture. Losing the last source saves an incomplete meeting. |
| UX-09 | Revoking remote access stops further sends and drops pending suggestions. Local transcript and Stop still work. |
| UX-10 | A question to another person produces no direct reply. A later invitation to the group can elicit a neutral clarification. |
| UX-11 | When someone answers or corrects the premise before a draft arrives, the obsolete suggestion never appears. A live card for the resolved issue retires. |
| UX-12 | Conflicting evidence yields a clarification or silence, never an invented decision. A corrected EN/VI identifier does not reappear in the next suggestion with the old spelling. |
| UX-13 | A returning participant can start in the displayed project without retyping context. A missing project cannot silently select another. |
| UX-14 | A simple question gets at most one spoken sentence. A multi-part question can get up to three, readable without scrolling. Switching style preserves numbers, negation, uncertainty and technical terms. |
| UX-15 | The next call in the same Folder can cite a confirmed decision. Dismissed, superseded and other projects’ decisions do not appear. Moving the original call grants no new access. |
| UX-16 | A participant can finish review without pinning anything. A failed summary leaves the transcript, suggestions and earlier confirmed decisions available. |

## Non-goals

No Linux or Windows release, meeting bot, automatic speech or replies, live voice translation, collaboration, cloud sync or importing another app's data. An explicit future decision may reopen these boundaries.
