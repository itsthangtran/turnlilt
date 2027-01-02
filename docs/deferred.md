# Deferred

None of this is built or approved, and it has no order. Each item needs the owner's approval, an issue and its own step in the [plan](../plans/261215-1455-turnlilt/plan.md). The drafts keep the full rules for a return. Do not read them for current work.

| Item | What it would do | Why not now | Rules that already hold, and the draft |
| --- | --- | --- | --- |
| Suggestions during the call | Propose a reply that nobody asked for | The best model on this Mac wrote [3 of 14 usable replies](../plans/reports/261227-2355-research-suggestion-trial-decision.md) | The core decides what shows, never the model ([ADR-002](decisions/README.md#adr-002-separate-lifecycle-ownership-from-model-choice)). [Policy](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-live-replies.md), [evaluation](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-reply-evaluation.md) |
| Calendar | Offer Start one minute before an event | Start in the menu works | Never records or joins by itself, and a calendar never says who is in the call. [Old product design](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-product-design.md#before-the-meeting) |
| Spaces and what a Folder knows | Description, speaking style and names of a project | They serve replies and word lists | Moving a note changes where it is, not what it may use |
| Word list | Names and terms that the speech engine should know | The chosen engine takes no list, so this means a [new comparison](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-speech-engine-comparison.md#outside-the-ranking-what-a-glossary-changes) | A change counts from the next meeting on |
| Project sources | Use chosen documents and code as evidence for unrequested replies | Answers on request come first ([ADR-015](decisions/README.md#adr-015-english-meetings-and-answers-from-a-project-on-request)) | Read only, on this Mac, by scope and revision (ADR-007, ADR-008). [Draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md) |
| Playback | Play kept audio from a line | The owner does not need it now | A line opens its own recording or says that there is none |
| Confirming decisions | Edit, confirm or dismiss a decision, and use it in the next call | Needs a model that finds decisions. None did | Only the user confirms a decision. A new summary never overwrites one. [Draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md#project-decisions) |
| Resume | Go on in a finished note | The core can do it, the app has no button | A new session with fresh checks ([lifecycle](architecture/session-lifecycle.md#continuation)) |
| Questions about one meeting | Ask, with the sentences as evidence | Not asked for since the summary was dropped | Only on an explicit question (ADR-006). [Rules](architecture/disclosure.md#ask-and-note-review) |
| Questions across meetings | Ask about a Folder | Needs questions about one meeting | The same, and never across Spaces |
| Sending text to a service | Better models for captions and notes | Only answers on request send anything | [Disclosure](architecture/disclosure.md) |
| Start in the Library or from a notification | A second and third way to Start | The menu works | All ways use the same checks |

## Dropped

The **summary** of a meeting with its decisions and evidence, and the **choice of a language** for the meeting and the summary, since 2027-01-02. Four trials failed, and all meetings are in English. The old [contract](https://github.com/itsthangtran/turnlilt/blob/3459e49/docs/lld.md#summary) and [product text](https://github.com/itsthangtran/turnlilt/blob/3459e49/docs/product-design.md#summary) stay in the history.

K03, investigating a project question, and K04, the Project Brief, are out of the plan since 2026-12-31: they researched code for replies that no longer exist. This withdraws [ADR-009](decisions/README.md#adr-009-separate-offline-preparation-from-optional-remote-research).
