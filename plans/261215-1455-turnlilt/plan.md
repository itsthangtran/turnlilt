---
title: "Turnlilt delivery plan"
description: "Deliver the three parts of Turnlilt in small steps, one approved step at a time."
status: in-progress
priority: P2
effort: ""
branch: main
tags: [macos, design]
created: 2026-12-15
---

# Turnlilt delivery plan

Deliver the [three parts](../../docs/decisions/README.md#adr-014-three-equal-parts) in small steps. Each step is useful alone. **The owner approves each step before work on it starts.** An approved step does not approve the next one, a release or a new model.

## Where we are

| Part | Built | Open |
| --- | --- | --- |
| Understand the call | Recording of both sides, English captions, Vietnamese for each sentence, scroll back, size, opacity, Hide | Speed on a MacBook Air, sentences cut by a pause ([#52](https://github.com/itsthangtran/turnlilt/issues/52)), a choice of the meeting language, hiding when the screen is shared |
| Say what you mean | Nothing in the app | Everything. A [trial](../reports/261227-2348-research-live-help-directions.md#test-on-this-mac) of typed thoughts narrowly missed its bar. |
| Keep hold of the meeting | Notes in both languages, Library, folders, search that opens the line, Copy and Export | Summary, decisions, evidence, language of the summary, questions |

Two limits are not met and stay recorded. All numbers come from made-up speech:

- Vietnamese within 2 seconds after a sentence, for 95% of sentences. An M1 Max reached 85%.
- On a MacBook Air, within 3 seconds for 95%. A replay reached 93%. The other limit there, half of them within 2 seconds, was met with 63%.

**Unverified:** real calls, a real microphone or headset, real voices and accents, sleep, and permission prompts in daily use.

## Order

| Step | Part | Work | Done when | State |
| --- | --- | --- | --- | --- |
| 1 | All | Tidy the checks, the documents and the code ([#66](https://github.com/itsthangtran/turnlilt/issues/66)) | The list in the issue | Done 2026-12-31 ([#71](https://github.com/itsthangtran/turnlilt/pull/71)) |
| 2 | Afterwards | [Trial of the summary model](../../docs/decisions/README.md#adr-004-try-the-bundled-model-first-for-the-summary), two hours at most | The pass marks hold, or the trial stops as written there | Not approved |
| 3 | Afterwards | Summary and decisions in English. Point at one to see its sentences, click to open the line. | UX-05, UX-16 and UX-31 | Not approved. Needs step 2. |
| 4 | Understand, afterwards | Two settings: the [language of the meeting and of the summary](../../docs/product-design.md#language) | UX-32 | Not approved. The second needs step 3. |
| 5 | Speak | [Your own words](../../docs/product-design.md#your-own-words): type a thought, get a sentence to say | UX-30 | Not approved. Needs the owner's own try first. |
| 6 | Understand | The worst caption problem of the owner's real calls, and hiding when the screen is shared | Agreed when the step is chosen | Not approved |

- **Before step 5** the owner tries 5 to 10 real thoughts with the script that exists. The pass mark is fixed before that. If it fails, the input is not built. The next candidate is answers prepared before the call.
- **Step 6** needs one real call. It can happen at any time and blocks nothing.
- **If the trial in step 2 fails,** go on with step 4, for the language of the meeting, or with step 5. Never ship points without evidence instead.

What comes after these steps is in [deferred](../../docs/deferred.md), without an order.

## How a step runs

1. **Ready.** Write the goal, what is left out, what it needs and how it passes into an issue. Fix limits before the first measurement. The owner approves it.
2. **Build.** Work on that step only. Keep changes small. Back up before a change of the store's schema, and restore the backup if it fails.
3. **Check.** Follow the [verification guide](../../docs/verification.md). Say what was not checked.
4. **Review.** Show the result and its failure case to the owner. He accepts it, asks for changes or stops. A trial that fails is still a result.
5. **Close.** Update the documents and the table above. Then stop.

**Ask first** before raising the minimum macOS version above 26.0, doing something that cannot be undone, spending money, sending text anywhere, or adding a tool or model.

## Old names

Issues, reports, code and the design index use the item IDs of the earlier plan with milestones M1 to M5. That plan ended on 2026-12-31. M1 was accepted on 2026-12-27. M2 was never accepted, and the steps above replace it and all later milestones.

| Old ID | Now |
| --- | --- |
| S00 to S03 | Built. Records: [native meeting](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-native-meeting.md), [recording](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-recording.md), [speech engine](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-speech-engine-comparison.md) |
| S04 | Captions are built ([record](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-captions.md)). Part D is step 5. |
| S10 | Part 1, the Library, is built ([#61](https://github.com/itsthangtran/turnlilt/issues/61)). Start in the Library and playback are deferred. |
| S11, S12 | Step 3. Confirming decisions and using them in the next call is deferred. |
| S05 to S09, CAL, K01, K02, RES, ASK1, ASK2 | [Deferred](../../docs/deferred.md) |
| S13, S14 | Dropped as items. Each step ends with its own checks, and step 6 begins with a real call. |
| K03, K04 | [Dropped](../../docs/deferred.md#dropped) |

The full text of the old items is in the [old plan](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-plan-and-log.md), the [record of the captions](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-captions.md) and the [old backlog](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-backlog-m3-to-m5.md).
