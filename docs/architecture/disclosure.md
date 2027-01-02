# Disclosure

**One thing can leave the Mac: a question with its [answer from a project](#answers-from-a-project).** It goes only after a click, and only while the user has answers turned on in Settings. Everything else stays. `scripts/check-repository-rules.mjs` and the two dependency checks keep network code out of the app itself.

The rules below hold for every feature that sends text. Answers from a project depart from three of them, by decision of the owner: a setting is the consent, it holds for more than one recording, and the exact text does not show before it goes. The [draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-remote-processing.md) has the rest: allowed fields, project research, costs and diagrams.

## Rules

- **Local access is no consent to send.** A setting for a provider, a chosen file or a started recording allows nothing.
- The user first sees the destination, the purpose and the exact text, and then agrees. The core checks this again at each send and before it shows a result.
- One consent covers one purpose in one recording. It is never used for another one, and a new destination needs a new one. It never passes to the next recording, also not through Resume or Switch Meeting.
- Never send audio, unfinished words, whole files, code, names of the user's profile, or a text that a model made from any of them. Answers from a project are the only exception, for code and for facts that were found in it.
- Leave out credentials, other projects and meetings outside the question entirely.
- Never promise that a text is anonymous, or that a service deleted something.
- If a local model fails, never switch to a service by itself.
- The user can take consent back at any time. That stops further sends and never the recording.
- Keys live in the key store of macOS, never in the database, a log or a prompt. Logs hold times, states and sizes, no content.

## Answers from a project

**Approved by the owner on 2027-01-02** ([#130](https://github.com/itsthangtran/turnlilt/issues/130)), with the pictures. He first approved a question in each meeting and then, on the same day, a switch in its place.

| | Rule |
| --- | --- |
| Where to | Claude, through the Claude Code that is installed on this Mac and the account that is signed in there. Turnlilt holds no key and opens no connection itself. |
| What goes | The chosen sentence, the finished sentences of both sides from the three minutes before it, and what the model reads in the chosen project. For the wording: the facts that were found, the style and the instruction of the user. |
| What never goes | Sound, unfinished words, the rest of the meeting, other meetings, the title of the note, and other projects. |
| When | Only after a click on Find Answer, and it goes at once. Never by itself. |
| Consent | A switch in Settings, “Answers with Claude Code”, off at first. The text beside it names the destination, the question, the three minutes of talk, the code and documents, and that the talk holds words of the other people. Turning it on is the consent. It holds for all later recordings and for the project that is chosen, also after the user changes it in the menu or on the panel. The panel names that project beside Find Answer. Turning it off takes it back: a request that runs ends, and Find Answer goes away. Another destination needs a consent of its own. |
| The price | Nothing in the meeting reminds the user of what goes, and he does not see the exact text before. In a meeting whose words must not go out, he has to leave Find Answer alone or turn the switch off. |
| What the model can read | A temporary copy, never the folder itself. It holds only files that Git tracks, of listed kinds, and none with a name or a line that looks like a key. Files over 1 MB are left out, and a project over 50,000 such files or 200 MB is refused. That check can miss a key that looks like ordinary text. |
| What the model can do | Read and search in the copy. No command, no change, no web, no other tool. An answer after any other call, or after output that Turnlilt does not know, is thrown away. |
| What stays | No session of Claude Code. The copy goes at the end of the recording and at Quit. After a crash it goes at the next launch, and so does the rest of a copy of some ten thousand files, because Quit waits only a moment. Answers are in memory only and go with the recording. |

What the service keeps, and for how long, depends on the account of the user. The app makes no promise about it. The talk holds the words of other people, and whether they may be sent is for the user to settle.

## Ask and note review

Questions about meetings are [deferred](../deferred.md). When they come:

- Ask runs only on a question by the user. Nothing searches old meetings by itself.
- The page is the scope: this meeting or this project. A question never crosses Spaces.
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
