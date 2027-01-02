# Disclosure

**Today nothing leaves the Mac**, and there is no way to allow it. `scripts/check-repository-rules.mjs` and the two dependency checks keep network code out.

Everything below is **not built**. These rules hold from the first feature that would send text. The [draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-remote-processing.md) has the rest: allowed fields, project research, costs and diagrams.

## Rules

- **Local access is no consent to send.** A setting for a provider, a chosen file or a started recording allows nothing.
- The user first sees the destination, the purpose and the exact text, and then agrees. The core checks this again at each send and before it shows a result.
- One consent covers one purpose in one recording. It is never used for another one, and a new destination needs a new one. It never passes to the next recording, also not through Resume, a Folder switch or Switch Meeting.
- **Open:** [answers from a project](../decisions/README.md#adr-015-english-meetings-and-answers-from-a-project-on-request) need two changes here: to send passages of code, and to agree once for a meeting without seeing each text first. Until the owner approves building them, both are forbidden.
- Never send audio, unfinished words, whole files, code, names of the user's profile, or a text that a model made from any of them.
- Leave out credentials, other projects and meetings outside the question entirely.
- Never promise that a text is anonymous, or that a service deleted something.
- If a local model fails, never switch to a service by itself.
- The user can take consent back at any time. That stops further sends and never the recording.
- Keys live in the key store of macOS, never in the database, a log or a prompt. Logs hold times, states and sizes, no content.

## Ask and note review

Questions about meetings are [deferred](../deferred.md). When they come:

- Ask runs only on a question by the user. Nothing searches old meetings by itself.
- The page is the scope: this meeting or this Folder. A question never crosses Spaces.
- An answer names its sentences. Without a sentence it says that it does not know.
- An answer changes no note and no decision.
- If text may go to a service, each question needs its own consent, also a second one on the same topic.

## Cancellation and delivery

Two facts stay apart: whether the app still waits for a result, and whether text has left the Mac. A timeout does not prove that nothing was sent, so the app never says so.

| What is known | Message |
| --- | --- |
| Local work stopped | “Stopped.” |
| Nothing was sent | “This request wasn’t sent.” |
| It was sent | “Stopped waiting. Your request was sent to [service].” |
| It may have been sent | “Stopped waiting. Your request may have been sent to [service].” |

A late result is dropped. An uncertain send is never repeated by itself.
