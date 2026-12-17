# Content & writing

Two kinds of text appear in Turnlilt, with different rules: **suggested replies**, which the user will say, and **interface copy**, which Turnlilt says to the user.

## Suggested replies

- **One reply, one to three sentences.** The opener works alone; the user may stop after it.
- **Spoken, not written.** Contractions (“I’d”, “we’d”), short words, one idea per sentence. No parentheses, semicolons or bullet points.
- **Phrase-set.** Break points with every sentence. Opener phrases ≤ 32 characters, follow-up phrases ≤ 42 at size M.
- **Keep exact terms.** Technical terms, names, numbers and units appear exactly as used in the meeting or Folder: “orders-v2”, “p95”, “250 ms”, “Thảo”.
- **Honest certainty.** Uncertainty stays uncertain (“I need to check…”); no invented approvals, dates or commitments.

| Do | Don’t |
|---|---|
| “Could we test the rollback process first?” | “It would perhaps be prudent to consider validating the rollback procedure prior to proceeding.” |
| “Let’s start with 10%, as planned.” | “Let’s start with 10% once QA approves.” (when QA approval is not established) |
| “I need to check a few things before I can confirm.” | “Sure, that works.” (a commitment the user did not make) |

## Interface copy

- **Capitalization (macOS):** Title Case for buttons, menu items, window titles, segmented controls, tabs and fixed state names (**Start Meeting**, **Stop Meeting**, **Hide Suggestions**, **Show Suggestions**, **Open Note**, **Why This**, **Suggestions Hidden**, **Incomplete Recording**, **Save Failed**). Sentence case for everything else: checkbox labels, help text, status messages, errors, tooltips.
- **Status messages** say what happened and what continues: “Microphone disconnected. Recording continues with system audio.”
- **Errors** say what failed and what to do: “Microphone access is off. Open System Settings to turn it on.” A duplicate hotword is a warning, not an error: “orders-v2 is already a hotword.” Hotwords may contain spaces (“Lena Park”, “QA sign-off”).
- **No AI talk.** Never “AI”, “model”, “generating”, “thinking”, “I”. Turnlilt has no persona in its interface.
- **No internals.** Never session IDs, generations, inference, evidence revisions, authorization scopes, tokens or providers’ API terms in ordinary copy. Say “this recording”, “this meeting”, “this Folder”.
- **No apologies, no exclamation marks, no emoji.**
- **Time and numbers:** 12:41 for timestamps, 42 min for durations, 14 Dec 2026 for dates in metadata, tabular figures. Use the user’s locale for dates in the app; replies use the form spoken in the meeting.
- **Names** keep full diacritics everywhere.

## Vocabulary

| Term | Meaning | Use | Avoid |
|---|---|---|---|
| Space | A work environment, such as a company or personal workspace. Holds calendars, shared vocabulary and Folders. | “Acme”, “Personal”; **Edit Spaces…** | Org, tenant, workspace (as a product word) |
| Folder | A project within a Space. Holds project context, hotwords and optional speaking-preference overrides. | **Folder** pop-up, **Edit Folders…** | Project (as a UI label), channel |
| No Folder | A valid meeting context in a Space without project context. | “No Folder” as a choice, never “None” or “Unassigned” | Uncategorized, Inbox |
| Meeting note | The document for one meeting. It can hold several recordings. | “Note saved”, **Open Note** | Report, recap, session |
| Recording | One period from Start to Stop inside a note, with its own context, permissions and Keep Audio setting. Called a *recording session* in specifications only. | “Recording 2”, “Resumed at 14:41” | Session, session ID, capture run |
| Live | The view in the note window while recording: the current suggestion, earlier suggestions and live meeting content. | The **Live** tab | Feed, stream, chat |
| Suggestion | A complete response the user can say aloud. Not a chat message. | “Suggestions”, **Hide Suggestions** | Recommendation card, prompt, AI response, message |
| Ask | A question the user asks about meeting content they can access. Separate from suggestions. | “Ask about this meeting” | Chat, assistant, copilot |
| Keep Audio | Whether the raw meeting audio is kept for playback, and for how long. Chosen before each recording; locked while it runs. | **Keep Audio:** Off, 7 Days, 30 Days, 90 Days, Until Deleted | Retention policy, storage |
| Speaking style | Simple & Natural, Professional, Casual | **Speaking Style** | Tone, persona, mode |
| Hotwords | Words and names recognition should know | “Hotwords”, “Shared with the Space” | Keywords, dictionary |
| Decision | A proposed or confirmed outcome | | Action item, insight |
| What was said | The exact words from the transcript, with speaker and time, behind a summary sentence, a decision or an Ask answer. Action: **Show What Was Said**. | | Evidence, Sources, Citations (on screen; “source” means an audio source) |

Turnlilt has no account: never “Sign in”, “Sign Out”, “Your account”, “Sync” or plan names. Identity-related preferences live in a local profile on this Mac: your name, optional aliases (“Thảo”, “Tina”) and role.

## Wording sets

Use these exact words; one meaning each. Examples use fictional names, Spaces and providers.

**Where processing happens** (the one sentence to use wherever storage or sending comes up)

> Audio stays on this Mac. Speech recognition runs here. Only text you approve can be sent to a service.

Capture, recognition and stored notes, transcripts and audio are local. No audio is ever sent to a provider. Setting up a provider grants nothing. Never say transcripts or notes “never leave this Mac” (approved excerpts can), and never promise that text already sent can be recalled.

**Suggestions on and off**

| Where | Words |
|---|---|
| Empty panel (no reply yet) | “Suggestions appear here when there’s something useful to say.” Never promise a reply when someone finishes speaking. |
| Action that hides | **Hide Suggestions** |
| Action that restores | **Show Suggestions** (while sharing, it opens the warning below; it never bypasses it) |
| State shown while hidden | **Suggestions Hidden** (menu header: “Recording · Suggestions Hidden”) |
| Hidden because sharing was detected | “Suggestions hidden while you share your screen.” |
| Showing anyway while sharing | Menu item **Show Anyway…** → alert “Show suggestions while sharing?” · “People in the meeting may see your suggestions, depending on what you share.” · **Cancel** (default) · **Show Anyway**. Never **Always Allow**. |
| Docking preference | **Keep Suggestions Floating** (checked menu item, off by default) |
| Honesty | Never promise that sharing is always detected or that a window is excluded from capture. Hiding suggestions never hides a shared note window or transcript. |

**Before Start** (calendar notification, menu bar menu, Library Home, Resume)

| Row | Example |
|---|---|
| Space · Folder | “Acme · Payments Platform” or “Acme · No Folder” |
| Inputs | “MacBook Pro Microphone, System audio (Zoom)” |
| Keep Audio | “Off” (set here; locked while recording) |
| Suggestions | “On This Mac” or “Example Provider · review before Start” |
| Objective (optional) | “Agree on the rollout date” (this meeting only) |

No Space: “Choose a Space to start.” and **Start Meeting** stays disabled. No Folder is valid. A meeting that is already recording offers **Open Note**; another meeting offers **Switch Meeting…**.

**Inputs**

- Before Start, a selected input is denied: “Microphone access is off. Turn it on in System Settings or deselect the microphone.” Start is disabled until fixed.
- One input lost during capture: “Microphone disconnected. Recording continues with system audio.” The transcript marks the gap.
- The last input lost: the recording ends as Incomplete Recording: “Recording stopped at 31:02. No audio input was available.”
- Silence is not loss: never warn about it.

**Recording and saving** (each a different fact; never reuse one for another)

| State | Status words | Accessible label |
|---|---|---|
| Idle | — | “Turnlilt” |
| Preparing | “Preparing to record…” | “Turnlilt, preparing to record” |
| Recording | “Recording · 12 min” | “Turnlilt, recording” |
| Recording with a lost input | “Recording · Microphone disconnected” | “Turnlilt, recording, microphone disconnected” |
| Stopping | “Stopping…” | “Turnlilt, stopping the recording” |
| Saving | “Saving the note…” | “Turnlilt, saving the note” |
| Saved | “Note saved.” + **Open Note** | “Turnlilt, note saved” |
| Incomplete Recording | “Incomplete Recording. Saved up to 31:02; the rest couldn’t be recorded.” + **Open Note** | “Turnlilt, recording incomplete” |
| Save Failed · nothing saved | “This meeting couldn’t be saved.” + **Show Details** | “Turnlilt, save failed” |
| Save Failed · transcript recoverable | “Part of the transcript is available.” + **Recover Note** | “Turnlilt, save failed, transcript recoverable” |
| Save Failed · audio and transcript recoverable | “Part of the recording is available.” + **Recover Note** | “Turnlilt, save failed, recording recoverable” |

Never “Saved” before the note is on disk or for a partial save; never “Done” or “Complete”. Offer **Recover Note** only when recoverable data was verified; never say a recording was kept just because Keep Audio was on. Failures and incomplete saves never dismiss themselves. **Stop Meeting** ends the current recording; **Resume** starts a new recording in the same note.

**Switch Meeting**

- Confirm: “Switch to Design Review?” · “Weekly Sync is still recording. Switching stops and saves it, then starts Design Review.” · **Keep Recording** (default) · **Switch Meeting**.
- Blocked before stopping: “Design Review can’t start: microphone access is off. Weekly Sync is still recording.” · **Stop Current Meeting** · **Keep Recording**.
- A’s save failed or was partial: “Weekly Sync wasn’t fully saved, so Design Review didn’t start.”
- Recheck failed after saving: “Weekly Sync was saved. Design Review hasn’t started.”
- Never “seamless” or “no gap”.

**Processing and privacy**

- “Suggestions run on this Mac.” (on-device)
- Live review title: “Use remote suggestions for this recording?” Duration: “This recording only.”
- Ask review title: “Send this question to Example Provider?” Duration: “This question only.”
- “Remote suggestions are off for this recording. To use them, start a new recording.” (after starting locally, or after revoking)
- “Remote suggestions stopped. Pending requests were cancelled. Recording and transcription continue on this Mac.” (turned off or revoked)
- “Remote suggestions aren’t available. Recording and transcription continue on this Mac.” (unavailable)
- Never “sent securely”, “anonymized” or “private” unless it is literally true and specific.

**Audio**

- “Audio kept until 14 Jan 2027.” (recorded 15 Dec 2026, Keep Audio 30 Days)
- “Audio wasn’t kept for this meeting. You can still read the transcript.”
- “Audio expired on 10 Dec 2026. You can still read the transcript.” (recorded 3 Dec, 7 Days)
- “Audio was deleted. You can still read the transcript.”
- “Audio can’t be found. You can still read the transcript.”
- “Audio will be available after saving.”

**Feedback:** **Useful**, **Incorrect**. Confirmation: “Marked useful.” Never “Thanks”, never “This helps Turnlilt learn.”
