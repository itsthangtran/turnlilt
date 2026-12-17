# Content & writing

Two kinds of text appear in Turnlilt, with different rules: **suggested replies**, which the user will say, and **interface copy**, which Turnlilt says to the user.

## Suggested replies

- **One reply, one to three sentences.** The opener works alone; the user may stop after it.
- **Spoken, not written.** Contractions (“I’d”, “we’d”), short words, one idea per sentence. No parentheses, semicolons or bullet points.
- **Phrase-set.** Break points with every sentence. Opener phrases ≤ 32 characters, follow-up phrases ≤ 42 at size M.
- **Keep exact terms.** Technical terms, names, numbers and units appear exactly as used in the meeting or folder: “orders-v2”, “p95”, “250 ms”, “Thảo”.
- **Honest certainty.** Uncertainty stays uncertain (“I need to check…”); no invented approvals, dates or commitments.

| Do | Don’t |
|---|---|
| “Could we test the rollback process first?” | “It would perhaps be prudent to consider validating the rollback procedure prior to proceeding.” |
| “Let’s start with 10%, as planned.” | “Let’s start with 10% once QA approves.” (when QA approval is not established) |
| “I need to check a few things before I can confirm.” | “Sure, that works.” (a commitment the user did not make) |

## Interface copy

- **Capitalization (macOS):** Title Case for buttons, menu items, window titles, segmented controls and tabs: **Start**, **Stop Meeting**, **Hide Suggestions**, **Show Suggestions**, **Why This**. Sentence case for everything else: checkbox labels, help text, status messages, errors, tooltips.
- **Status messages** say what happened and what continues: “System audio lost. Recording continues from your microphone.”
- **Errors** say what failed and what to do: “Microphone access is off. Open System Settings to turn it on.” A duplicate hotword is a warning, not an error: “orders-v2 is already a hotword.” Hotwords may contain spaces (“Lena Park”, “QA sign-off”).
- **No AI talk.** Never “AI”, “model”, “generating”, “thinking”, “I”. Turnlilt has no persona in its interface.
- **No apologies, no exclamation marks, no emoji.**
- **Time and numbers:** 12:41 for timestamps, 42 min for durations, 14 Dec 2026 for dates in metadata, tabular figures. Use the user’s locale for dates in the app; replies use the form spoken in the meeting.
- **Names** keep full diacritics everywhere.

## Glossary

| Term | Use | Avoid |
|---|---|---|
| Suggestion | What appears in the panel | Recommendation card, prompt, AI response |
| Speaking style | Simple & Natural, Professional, Casual | Tone, persona, mode |
| Folder | A group of meetings inside a Space; holds a description and hotwords that suggestions use. | Project, workspace, channel |
| Space | A work environment (company, personal) | Org, tenant |
| Hotwords | Terms recognition should know | Keywords, vocabulary list |
| Decision | Proposed or confirmed outcome | Action item, insight |
| Meeting note | The page after Stop | Report, recap, analytics |
| What was said | The exact words from the transcript, with speaker and time, behind a summary sentence, a decision or an Ask answer. Action: **Show What Was Said**. | Evidence, Sources, Citations (on screen; “source” means an audio source) |
