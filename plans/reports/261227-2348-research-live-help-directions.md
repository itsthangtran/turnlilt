# Directions for live help

Research conducted 2026-12-27 to 2026-12-28 (Asia/Saigon), after the [suggestion trial](261227-2355-research-suggestion-trial-decision.md).

**Recommendation:** stop trying to guess what the participant should say. Help them say what they already mean. They give a short thought in Vietnamese, broken English or a mix, and Turnlilt returns one short English sentence, on this Mac, when asked. This form avoids two of the three problems found in the trial, because it never interrupts and sends nothing away. It came close to the quality bar on the third but did not pass it.

[Test](#test-on-this-mac) · [Evidence](#evidence) · [Directions](#directions-ranked) · [Not to copy](#not-to-copy) · [Next steps](#next-steps) · [Open questions](#open-questions)

## Test on this Mac

The bar was written before the cases. "Exact" means both blind judges said that the line keeps the meaning and can be said as it is.

| Round | Model | Exact | Meaning changed, both judges | First sentence, median | Result |
| --- | --- | --- | --- | --- | --- |
| 1, 20 thoughts | Gemma 4 E4B, primary | 14 of 20 (bar 16) | 3 | 0.5 s | Fail |
| 1, 20 thoughts | Gemma 4 12B, reference | 18 of 20 | 0 | 1.4 s | Led to round 2 |
| 2, 30 new thoughts | Gemma 4 12B, primary | 23 of 30 (bar 24) | 2 (bar 0) | 1.3 s | Fail, narrowly |

Round 2 used a new author, the unchanged prompt and one run. The reference Claude Haiku 5.5 got 10 of 20 in round 1, mostly because it added content; the prompt had been tuned for Gemma.

- Both changed meanings in round 2 came from a Vietnamese thought without a subject. "chưa rollback" became "I have not rolled it back yet", which gives the speaker a task.
- The other five failures were one lost reason, one softened statement and three wording errors.
- For comparison, the same 12B model wrote 3 of 14 sayable lines when it had to invent the reply. The tasks and scoring differ, so this shows direction, not size.
- Restating the last question in plain English and Vietnamese was reported without a bar: the judges accepted 20 and 24 of 28. Some Vietnamese lines keep English word order.
- The 12B model peaked at 8.7 GB. It has not run beside the speech engine.

All thoughts were typed text written by agents. Dictation, real calls and the owner's own phrasing are untested.

## Evidence

No study found compares all forms of help, so the ranking is inference.

- **Saying your own thought.** In a [2026 study of voice translation](https://arxiv.org/abs/2604.18171) with 25 pairs, confidence rose and workload fell, mostly for weaker speakers. Partners did not rate the speaking higher. In a [2025 experiment](https://arxiv.org/abs/2505.01678) with 31 teams, typed help did not improve self-rated speaking, and a request took 52 s on average. Input speed decides whether this works.
- **Understanding.** Captions 2 s late [improved comprehension](https://inria.hal.science/hal-01590538v1) for 30 Chinese speakers (2011), even with 10% wrong words. In its pilot of 12, a delay of 4 s removed the benefit.
- **Unrequested full replies.** In a [2026 study](https://doi.org/10.1145/3816046.3816235) of 38 non-native speakers (abstract read), word explanations were easy to use, while suggested replies took effort to judge.
- **Unrequested short facts.** [LlamaPIE](https://aclanthology.org/2025.findings-acl.710.pdf) (2025, 15 people) whispered one to three words from notes and raised recall from 37% to 87%. It tested memory, not language.
- **Preparation.** A [2022 meta-analysis](https://doi.org/10.1093/applin/amac026) (abstract read) finds that planning helps second-language speech.

## Directions, ranked

1. **Say my thought.** On request, on this Mac. Closest to the need and to our own test result.
2. **Readable captions within 2 s, and one key to restate the last question.** Captions exist from S03. Their word error rate on real Indian English is unknown.
3. **Prepared answers.** Before the call, notes become short reviewed cards. In the call the app only picks one or stays silent. This suits facts such as limits and dates. Against it: loose matching served [wrong answers on 11 to 34% of requests](https://arxiv.org/abs/2611.40702) in another setting, and unforeseen questions are not covered. Test coverage by hand first.
4. **After the call,** review the phrases that were missing. Cheap, but it does not help live.

**A remote model is no longer the next question.** If one is needed later, Apple's [Private Cloud Compute](https://developer.apple.com/documentation/foundationmodels/adding-server-side-intelligence-with-private-cloud-compute) offers a server model to apps on macOS 27, with [conditions](https://developer.apple.com/private-cloud-compute/) that include App Store distribution, a daily limit and an entitlement. Anthropic keeps [Opus 5.6 text for at least 30 days](https://support.claude.com/en/articles/15425695-covered-models) by default.

## Not to copy

- **Hiding from other participants.** It invites distrust, and [detectors exist](https://techcrunch.com/2025/04/29/startups-launch-products-to-catch-people-using-ai-cheating-app-cluely/).
- **Changing or translating the voice.** Google Meet already [supports Vietnamese](https://support.google.com/meet/answer/16221730?hl=en), and Krisp sells accent conversion.
- **A full script after every pause.** Our trial and the 2026 study both speak against it.

## Next steps

1. The owner tries 5 to 10 thoughts he really had in calls with a local script that saves no text (`.evidence/s04-trial/thought/try-it.command`), and reports only how many lines he would say. He does not paste them into the agent chat, because that text leaves the Mac. No app work is needed. This is a new question, his own use, and not another attempt at the same bar.
2. If he would say most of them, propose S04 with a new scope: a key, a short input, one sentence. Show the sentence for him to check; never speak it. Leave the subject out or ask when the thought has none.
3. In that sprint first measure the 12B model beside the speech engine, and typing against dictation. Dictation needs the call microphone muted, or colleagues hear the Vietnamese.
4. Do not tune further on synthetic thoughts. The round 2 bar said that a failure ends that line.

## Open questions

- Is the harder moment understanding the question or finding the words? The first would move direction 2 to the top.
- Can he type or dictate a thought fast enough while others wait?
- Do his employer and clients allow recording and assistance? Rules differ by country, and this report is not legal advice.
