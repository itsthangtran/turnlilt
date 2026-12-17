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
- **Status messages** say what happened and what continues: “System audio lost. Recording continues from your microphone.”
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
| Keep Audio | Whether the raw meeting audio is kept for playback, and for how long. | **Keep Audio:** Off, 7 Days, 30 Days, 90 Days, Until Deleted | Retention policy, storage |
| Speaking style | Simple & Natural, Professional, Casual | **Speaking Style** | Tone, persona, mode |
| Hotwords | Words and names recognition should know | “Hotwords”, “Shared with the Space” | Keywords, dictionary |
| Decision | A proposed or confirmed outcome | | Action item, insight |
| What was said | The exact words from the transcript, with speaker and time, behind a summary sentence, a decision or an Ask answer. Action: **Show What Was Said**. | | Evidence, Sources, Citations (on screen; “source” means an audio source) |

Turnlilt has no account: never “Sign in”, “Sign Out”, “Your account”, “Sync” or plan names. Identity-related preferences live in a local profile (“Your name in transcripts”).

## Wording sets

Use these exact words; one meaning each.

**Suggestions on and off**

| Where | Words |
|---|---|
| Action that hides | **Hide Suggestions** |
| Action that restores | **Show Suggestions** |
| State shown while hidden | **Suggestions Hidden** (menu header: “Recording · Suggestions Hidden”) |
| Hidden for screen sharing | “Suggestions hidden while you share your screen.” Never promise the window is excluded from capture. |

**Recording and saving** (each a different fact; never reuse one for another)

| State | Status words | Accessible label |
|---|---|---|
| Idle | — | “Turnlilt” |
| Preparing | “Preparing to record…” | “Turnlilt, preparing to record” |
| Recording | “Recording · 12 min” | “Turnlilt, recording” |
| Recording with a source problem | “Recording · System audio lost” | “Turnlilt, recording, system audio lost” |
| Stopping | “Stopping…” | “Turnlilt, stopping the recording” |
| Saving | “Saving the note…” | “Turnlilt, saving the note” |
| Saved | “Note saved.” + **Open Note** | “Turnlilt, note saved” |
| Incomplete Recording | “Incomplete Recording. Saved up to 31:02; the rest couldn’t be recorded.” + **Open Note** | “Turnlilt, recording incomplete” |
| Save Failed | “Save Failed. The note couldn’t be saved to disk.” + **Try Again** | “Turnlilt, save failed” |

Never “Saved” before the note is on disk; never “Saved” for a partial save; never “Done” or “Complete” as a status. **Stop Meeting** ends the current recording; **Resume** starts a new recording in the same note.

**Processing and privacy**

- “Suggestions run on this Mac.” (on-device)
- “Allow remote suggestions for this meeting?” (review title)
- “Remote suggestions stopped. Recording and transcription continue on this Mac.” (revoked)
- “Remote suggestions aren’t available. Recording and transcription continue on this Mac.” (unavailable)
- Never “sent securely”, “anonymized” or “private” unless it is literally true and specific; never imply that text already sent can be recalled.

**Audio**

- “Audio kept until 14 Jan 2027.”
- “Audio wasn’t kept for this meeting. You can still read the transcript.”
- “Audio expired on 9 Jan 2027. You can still read the transcript.”
- “Audio was deleted. You can still read the transcript.”
- “Audio can’t be found. You can still read the transcript.”
- “Audio will be available after saving.”

**Feedback:** **Useful**, **Incorrect**. Confirmation: “Marked useful.” Never “Thanks”, never “This helps Turnlilt learn.”
