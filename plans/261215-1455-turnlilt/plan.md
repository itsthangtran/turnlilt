---
title: "Turnlilt delivery plan"
description: "The direction and the order of Turnlilt. The state of the work is on GitHub."
status: in-progress
priority: P2
effort: ""
branch: main
tags: [macos, design]
created: 2026-12-15
---

# Turnlilt delivery plan

Deliver the [three parts](../../docs/decisions/README.md#adr-014-three-equal-parts) in small steps. Each step is useful alone.

This file has the direction and its reasons. The state is on GitHub: the owner approves a [milestone](https://github.com/itsthangtran/turnlilt/milestones) or a single issue, and the board shows everything else as waiting for approval. **An approved milestone does not approve the next one, a release or a new model.**

## Where we are

| Part | Built | Open |
| --- | --- | --- |
| Understand the call | Recording of both sides, English captions, Vietnamese for each sentence, scroll back, size, opacity, Hide, also by itself when the screen is shared | Vietnamese that waits while the speaker goes on without a clause or a full stop ([#93](https://github.com/itsthangtran/turnlilt/issues/93)), sentences cut by a pause (no repair known, tried in [#52](https://github.com/itsthangtran/turnlilt/issues/52)) |
| Say what you mean | [Answers from a project](../../docs/decisions/README.md#building-the-answers) | The input for the user's own words. A [trial](../reports/261227-2348-research-live-help-directions.md#test-on-this-mac) of typed thoughts narrowly missed its bar. |
| Keep hold of the meeting | Notes in both languages, Library, folders, search that opens the line, Copy and Export | Questions about a meeting. The summary is [dropped](../../docs/deferred.md#dropped). |

These limits are not met and stay recorded. The first two come from made-up speech:

- Vietnamese within 2 seconds after a sentence, for 95% of sentences. An M1 Max reached 85%.
- On a MacBook Air, within 3 seconds for 95%. A replay reached 93%. The other limit there, half of them within 2 seconds, was met with 63%.
- In a recorded meeting of four people, within 3 seconds for 95%. It was 75%, and 77% once clauses had their own Vietnamese. In three such meetings it went from 64% to 68%.
- In the same meeting, 40% of the pauses inside a sentence joined and at most 5% of separate sentences joined. It was 2 of 14 and 4 of 27.

**The recorded meeting** is 15 minutes of ES2002c from the public [AMI corpus](https://groups.inf.ed.ac.uk/ami/corpus/) (CC BY 4.0), played from a file through the speech engine, the translator and the captions on an M1 Max, twice with nearly the same result ([numbers](https://github.com/itsthangtran/turnlilt/issues/93)). Its stored words were 10.7% wrong, missing or added, within the limit of 25%.

**Unverified:** real calls, a share from Zoom or Teams, a real microphone or headset, system audio from macOS, other accents than the [Indian English of six recorded calls](../../docs/decisions/README.md#result-for-indian-english), whether captions help in a meeting, sleep, and permission prompts in daily use.

## Order

| Step | Part | Work | Needs |
| --- | --- | --- | --- |
| 1 | All | Tidy the checks, the documents and the code ([#66](https://github.com/itsthangtran/turnlilt/issues/66), done) | |
| 2 | Afterwards | [Trial of the summary model](https://github.com/itsthangtran/turnlilt/issues/89), done: [both models failed](../../docs/decisions/README.md#result-of-the-trial). The [second trial](https://github.com/itsthangtran/turnlilt/issues/120), with notes by topic, [failed too](../../docs/decisions/README.md#result-of-the-second-trial). The [third](https://github.com/itsthangtran/turnlilt/issues/123), with the whole meeting at once, [stopped early](../../docs/decisions/README.md#result-of-the-third-trial). The [fourth](https://github.com/itsthangtran/turnlilt/issues/125), with cards checked by code, [failed at its first step](../../docs/decisions/README.md#result-of-the-fourth-trial) | |
| 3 | Speak | [Trial of answers from a project, and of Indian English](https://github.com/itsthangtran/turnlilt/issues/127), [done](../../docs/decisions/README.md#result-of-the-answers-trial). The [second trial](../../docs/decisions/README.md#result-of-the-second-trial-1) passed five of six marks | |
| 4 | Speak | [Build answers from a project](https://github.com/itsthangtran/turnlilt/issues/130), done | |
| 5 | Speak | [Type a thought, get a sentence to say](https://github.com/itsthangtran/turnlilt/issues/92) | The owner's own try |
| 6 | Understand | [Hiding when the screen is shared](https://github.com/itsthangtran/turnlilt/issues/112), done. The captions of the recorded meeting are [better, with two marks missed](https://github.com/itsthangtran/turnlilt/issues/93) | |

- **Before step 5** the owner tries 5 to 10 real thoughts with the script that exists. The pass mark is fixed before that. If it fails, the input is not built. The next candidate is answers prepared before the call.
- **Step 6** waits for no call by the owner. A recorded meeting can be repeated and measured, a call cannot. What only a call can show stays unverified.
- **The summary of step 2 is dropped,** together with its step to build it ([#90](https://github.com/itsthangtran/turnlilt/issues/90)) and the choice of a language ([#91](https://github.com/itsthangtran/turnlilt/issues/91)).

**The current milestone** is [Projects, profile and AI services](https://github.com/itsthangtran/turnlilt/milestone/2), approved with its pictures on 2027-01-03. It comes before step 5, and each of its stages is merged on its own:

1. [Projects instead of folders](https://github.com/itsthangtran/turnlilt/issues/135)
2. [A profile, and context that answers use](https://github.com/itsthangtran/turnlilt/issues/136)
3. [Set up and check Claude Code before the meeting](https://github.com/itsthangtran/turnlilt/issues/137)
4. [Answers with an API key or a model on this Mac](https://github.com/itsthangtran/turnlilt/issues/138)
5. [First launch, Start in the Library, Resume, and answers in the note](https://github.com/itsthangtran/turnlilt/issues/139)

What comes after these steps is in [deferred](../../docs/deferred.md), without an order.

## How work runs

1. **Ready.** Each issue says why, when it is done, what it leaves out and how to check it. Fix limits before the first measurement. The owner approves the milestone.
2. **Build.** One commit on `main` for one issue. Issues that were reviewed apart may share a pull request, to save hosted runs. Back up before a change of the store's schema, and restore the backup if it fails.
3. **Check and review.** Follow the [verification guide](../../docs/verification.md). The documents change in the same pull request. Merge, and take the next issue.
4. **Close.** When the milestone is done, show the owner the result, its failure case and what was not checked. A trial that fails is still a result. Then stop.

The [working agreement](../../AGENTS.md) says when to ask the owner.

## Old names

Issues, reports, code and the design index use the item IDs of the earlier plan with milestones M1 to M5. That plan ended on 2026-12-31. M1 was accepted on 2026-12-27. M2 was never accepted, and the steps above replace it and all later milestones.

| Old ID | Now |
| --- | --- |
| S00 to S03 | Built. Records: [native meeting](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-native-meeting.md), [recording](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-recording.md), [speech engine](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-speech-engine-comparison.md) |
| S04 | Captions are built ([record](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-captions.md)). Part D is step 5. |
| S10 | Part 1, the Library, is built ([#61](https://github.com/itsthangtran/turnlilt/issues/61)). Start in the Library and playback are deferred. |
| S11, S12 | [Dropped](../../docs/deferred.md#dropped) with the summary. Confirming decisions and using them in the next call is deferred. |
| S05 to S09, CAL, K01, K02, RES, ASK1, ASK2 | [Deferred](../../docs/deferred.md) |
| S13, S14 | Dropped as items. Each step ends with its own checks, and step 6 begins with the recorded meeting. |
| K03, K04 | [Dropped](../../docs/deferred.md#dropped) |

The full text of the old items is in the [old plan](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-plan-and-log.md), the [record of the captions](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-captions.md) and the [old backlog](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-backlog-m3-to-m5.md).
