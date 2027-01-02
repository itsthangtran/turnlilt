# Decisions

One entry for each decision that still binds or that another one replaced. [ADR-014](#adr-014-three-equal-parts) says what the product is, and the newest, [ADR-015](#adr-015-english-meetings-and-answers-from-a-project-on-request), changes its languages and drops the summary. ADR-006 to ADR-008 concern [deferred](../deferred.md) work. They bind when it returns.

## ADR-001: macOS native first

**Accepted. Swift and SwiftUI are superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** macOS first, the two-display call, checks in the signed app and the release order still hold.

Use Swift with SwiftUI for the main window and AppKit for the recommendation panel. Prioritize the two-display call experience over a cross-platform shell. Verify focus, fullscreen and device permissions in the signed app. Do not infer a supported OS floor from an upstream recorder.

ADR-010 assigns application logic to Rust. This decision still governs native UI and release order.

## ADR-002: Separate lifecycle ownership from model choice

**Accepted.** The session coordinator owns Stop, freshness, deduplication, data grants and card publication. A model may suggest what to do but cannot reveal its own permissions, publish a card directly, or start a new request after Stop. Keep a single-model baseline. Treat Clef as a classifier candidate and OMP as a research runtime candidate, not dependencies of the session core. The criteria are in the [draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-reply-evaluation.md).

## ADR-003: Local media and isolated storage

**Accepted.** Audio, ASR and persistent meeting storage remain on the machine. Remote inference is optional and text-only with explicit destination and context scope. Turnlilt gets its own app identity and data directory. No access to another app's data or migration without a separate decision.

## ADR-004: Try the bundled model first for the summary

**Accepted as the order of work on 2026-12-31. The owner approved the trial on 2027-01-01, and only the trial. Both models failed it. Three more trials failed too, and on 2027-01-02 the owner [dropped the summary](#adr-015-english-meetings-and-answers-from-a-project-on-request).** The [result](#result-of-the-trial) is below.

Try **Gemma 4 E4B** first. The app already ships it for the captions, so it needs no download and no second runtime. [Yogurt recommends the same file, but in a public test it found only 2 of 6 decisions](../references.md#summaries-with-evidence). If it fails, try **Qwen3.5 9B** once. A failed summary never harms the recording, the transcript or the captions.

**How it works in the trial.** The app numbers the sentences and gives them to the model in windows of about 3,500 tokens, whole segments with a small overlap. For each window the model lists decisions, actions and key points, each with 1 to 3 numbers and a short quote. Plain code checks the number, the quote (at least 70% of its words in the named sentences or next to them), and that names, numbers and dates occur there. The summary is written only from points that passed.

**The trial:** two hours at most, in a throwaway program. One made-up meeting is for tuning. The others are held back: two public AMI meetings, and three made-up ones (60 minutes in English, 30 minutes mixed, 10 minutes in which nothing is decided). The keys are written before the first run. Two judges score without knowing the variant. Compare naming the sentences while listing the points with asking for them in a second request.

| Held-back meetings | Pass |
| --- | --- |
| Invented decisions or actions | At most 1 in all, none in the meeting without decisions |
| Wrong number, date, “not” or owner in a decision or action | None |
| Missed decisions, made-up meetings | At most 20%, and at most a third in any third of a meeting |
| Missed actions, made-up meetings | At most 30% |
| Points that their sentences do not support | At most 5%, and no decision |
| Time for 60 minutes of talk | At most 5 minutes on an M2 with 16 GB. More than 8 fails, and the owner decides between. |
| Growth of the memory of the whole Mac | At most 4.5 GB |
| Vietnamese points with the right meaning | At least 90% |

Actions are part of the trial. Whether the note shows them is not decided. Report what is missed in the AMI meetings, but do not judge by it: their notes are incomplete. If there is no such M2, time and memory on it stay unverified.

**When it stops.** A variant that passes ends the trial. If both pass, take the one with fewer requests. If both fail, make one change, with the tuning meeting only, and run again: the instructions, or the length of the windows as below. If the content still fails, or more than half of the decisions of the tuning meeting are missed, run Qwen3.5 9B once. If that fails too, stop and ask the owner. Do not ship a text without evidence instead.

**Fixed on 2027-01-01, before the first run.**

- **The one change** is half the window, about 1,750 tokens, if at least one variant misses more decisions or actions than the table allows. Otherwise it is the instructions. Never both.
- **The two hours** run from the first model run to the final score sheet, with Qwen3.5 9B if it is reached. Preparation is outside. Out of time means unfinished, never a pass.
- **The judges** are two separate AI sessions that have not seen the program or its instructions. They get the meeting, its key and the results under labels that are drawn anew for each meeting. An error counts if both see it. If the points on which they differ can turn the result, the owner decides those points before he knows the variant.
- **Made-up and public text may leave this Mac** for writing and judging the trial, once. Nothing private goes with it.
- **Qwen3.5 9B** is fetched only after such a failure, and its file is deleted after the result.

### Result of the trial

**Both models failed, with both ways of asking.** They find 55% to 70% of what was agreed in the made-up meetings, but they also show proposals, news and jokes as decisions. The check of the quote cannot see that: the words were said, only nobody agreed to them. The trial took 1 hour 48 minutes, from 22:41 on 2027-01-01, on an M1 Max with 32 GB. The program, the meetings, the keys and the limits were hashed before the runs.

“One” names the sentences while listing the points, “two” asks for them in a second request. Each number is what both judges saw. Every variant also fails if all disputed points are decided in its favor.

| Held-back meetings | Pass | Gemma, one | Gemma, two | Gemma, half window, one | Gemma, half window, two | Qwen, one | Qwen, two |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Invented decisions or actions | At most 1 | 30 | 27 | 43 | 51 | 32 | 22 |
| Of these, in the meeting without decisions | 0 | 2 | 3 | 0 | 0 | 3 | 3 |
| Wrong number, date, “not” or owner | 0 | 4 | 6 | 7 | 6 | 10 | 8 |
| Missed decisions, of 20 | 20% | 55% | 35% | 30% | 30% | 35% | 30% |
| Most decisions missed in a third of a meeting | A third | 100% | 100% | 67% | 67% | 75% | 50% |
| Missed actions, of 20 | 30% | 35% | 40% | 35% | 30% | 25% | 40% |
| Points without support | 5% | 3.1% | 4.1% | 3.2% | 3.6% | 0.2% | 3.0% |
| Of these, decisions | 0 | 3 | 3 | 7 | 5 | 0 | 1 |
| Vietnamese with the right meaning | 90% | 94% | 92% | 92% | 91% | 93% | 93% |
| 60 minutes of talk, on the M1 Max, without the Vietnamese | No limit | 67 s | 61 s | 97 s | 102 s | 311 s | 309 s |
| Growth of the memory, on the M1 Max | 4.5 GB | 4.0 GB | 4.1 GB | 4.0 GB | 4.2 GB | 6.7 GB | 6.8 GB |

- **The AMI meetings are not the reason.** In the made-up meetings alone, each variant invented 10 to 20.
- **Half the window** found more and invented more.
- **The summaries** repeat the fault: with each variant, 1 to 4 of them state something that nobody agreed to. The first row does not count them.
- **The Vietnamese** of all points took another 12 to 28 seconds for Gemma and about 110 for Qwen.
- **The misses look worse than the models are.** The check of names, numbers and dates was too strict: it refused a month or a name that stood a few sentences away, misread some spoken numbers, and took sentence numbers that the model wrote into its text for facts. Of the 12 to 18 decisions and actions that a variant missed, 10 to 12 had a dropped point on the same sentences. The check removes points, so it did not cause the invented ones.
- **The AMI meetings,** where the keys are incomplete: 0 to 4 of 13 decisions and 2 to 4 of 7 actions were missed.
- **Three departures from the scoring rules that were fixed before the runs.** The two Qwen variants were judged apart, the first before the second had run, to stay within the two hours. They should have been judged together. Only their judges had a limit of 7 to 8 minutes. And after the first round the instructions for the judges were made clearer: a point counts as supported if its sentences are where the content was said, even if nobody agreed to it, and a task that somebody does on the spot is not invented. Each round also had its own two judges. The rules also count what a summary states without agreement, once per thing. The table leaves that out, so its numbers of invented decisions and actions can be too low. So small differences between the columns of different rounds mean little, above all for points without support. The failure does not rest on them.
- **Unverified:** time and memory on an M2 with 16 GB, real calls, and the mistakes of the real speech engine. The judges, the made-up meetings and their keys all come from AI models of one provider.

**Where each part comes from,** as an idea and never as code: numbered sources from Graphiti and LlamaIndex, short windows with an overlap from GraphRAG and LightRAG, finding the quote in the text from LangExtract, text written from facts from GraphRAG and PaperQA, and the fixed form of the answer from llama.cpp ([links](../references.md#summaries-with-evidence)). No established project was found that limits a point to 3 sentences, checks names, numbers and dates by code, asks for the sentences in a second request, or does all of this together for meetings. None of these parts checks whether somebody agreed. The instructions asked the models for that, and it is what failed here.

### Second trial: notes by topic

**Approved by the owner on 2027-01-02, for the trial only** ([#120](https://github.com/itsthangtran/turnlilt/issues/120)). He chose a simpler summary: topics, each with a few lines that report what was said, and the sentences behind each line. It does not say what was agreed.

**How it works.** Gemma 4 E4B reads windows of about 3,500 tokens. A grammar fixes how each line begins: You or Others, then said, asked, proposed, explained, mentioned, offered to, worried that, or disagreed that. So a line cannot open with a decision. Plain code checks who spoke, and that numbers, dates and names were said there. Further short requests name the topics and pick the lines for each. They cannot change a line.

**Limits, fixed before the first run.** New held-back meetings: three made-up ones (60 minutes in English, 30 minutes mixed, 20 minutes in which nothing is settled) and one AMI meeting that no trial has used. The meetings of the first trial are known now and serve for tuning.

| Held-back meetings | Pass |
| --- | --- |
| Wrong lines, of all that the note shows | At most 5% |
| Missing main topics, made-up meetings | At most 20% |
| 60 minutes of talk, on an M1 Max | At most 5 minutes |
| Growth of the memory of the whole Mac | At most 4.5 GB |

- **A line is wrong** if its sentences or those next to them do not say it, if a number, date, name, “not” or the speaker differs, or if it makes something look agreed that was not. A title that says something false counts as one more wrong line.
- **A main topic** is something the group spends at least a minute and a half on. The keys have 9, 5 and 4 of them. It is covered if the note tells its substance. The note shows at most one topic for each 5 minutes of talk, but up to 4 in a short meeting, with at most 4 lines each.
- **Judges:** two separate AI sessions that have not seen the program. An error counts if both see it. Each mark is also computed with the disputed points for and against. If they can turn the result, the owner decides them.
- **Time:** one hour at most, from the first model run to the last score sheet.
- **If it fails,** make one change, to the instructions or to one check, with the tuning meetings only, and run once more. If it fails again, stop and ask the owner.
- Made-up and public text may leave this Mac for writing and judging this trial. An M2 with 16 GB stays unverified.

#### Result of the second trial

**Failed on 2027-01-02.** The app gets no summary by topic with this model. The trial took 29 minutes.

| Mark | Limit | First run | Small windows, does not count |
| --- | --- | --- | --- |
| Wrong lines, seen by both judges | 5% | 12 of 99 (12.1%) | 12 of 106 (11.3%) |
| Wrong lines, seen by either judge | | 14 of 99 (14.1%) | 16 of 106 (15.1%) |
| Missing main topics, by both judges | 20% | 13 of 18 (72%) | 13 of 18 (72%) |
| Missing main topics, by either judge | | 13 of 18 (72%) | 14 of 18 (78%) |
| 60 minutes of talk | 5 minutes | 70 seconds | 86 seconds |
| Memory of the whole Mac | 4.5 GB | 4.04 GB | 4.09 GB |

- **No marked line invented a decision.** Of the lines that both judges called wrong, two in each run made something look more certain than it was: a hope, a doubt, a proposal or a condition became a fact. Invented decisions were the main failure of the first trial, but this one did not ask for decisions.
- **The model misreads short talk.** Most wrong lines keep the words and change what they mean: a loss became earnings, three practices became three people. Plain code cannot see this. It also let through a wrong speaker in 1 and 4 lines, and a wrong or misleading number in 1 line of each run.
- **The missing topics have several causes that this trial cannot separate: two limits of the program and the model's own choices.** The program allowed 18 lines for each window, and 13 of 14 windows used them all. With small windows all 37 used the 8 that were allowed. So the limit probably cut off lines that the model would still have written. The note shows at most 4 lines for each topic, and 21 of 28 topics used all 4 (25 of 28 with small windows). The model also spent lines on small talk and picked weaker lines than others it had written. In the first run its lines named 46% of the main sentences in the keys, and the lines it picked for the note named 22%. With small windows these were 53% and 26%.
- **The one allowed change did not help.** In long windows the lines ran out before the end. Better instructions did not cure that on the tuning meetings, where every window also used all 18 lines, so they were not run on the held-back ones.
- **Departures from the rules:** the allowed second run was not made, because its change had not helped in tuning. The second run on the held-back meetings used smaller windows of 1,200 tokens instead, with at most 8 lines for each instead of 18 and instructions changed to match. The rules did not allow that change, and by then the author had seen the keys. So it could not count as a pass. Its lines covered more of each meeting, but as many main topics were missing. So smaller windows with at most 8 lines each are not enough. Whether the limit also causes wrong lines was not tested, but in the first run those alone fail the trial.
- Not measured: real calls, real speech recognition of these meetings, a larger model and an M2 with 16 GB.

The product design and the contract still describe a summary with decisions. They change when a design passes. Trying a larger model needs a new approval, because it is a new download.

### Third trial: plain notes of the whole meeting

**Approved by the owner on 2027-01-02, for the trial only** ([#123](https://github.com/itsthangtran/turnlilt/issues/123)). It first planned a larger model. He stopped that before any run and asked for a better design around the model that the app already has.

**Why another trial.** Meetily, Anarlog and Yogurt give a local model the whole meeting at once and ask for plain notes. The first two trials cut it into small pieces instead. In a look at the known meetings, one plain request with the bundled Gemma 4 E4B covered about 17 of 18 main topics, against 5 before. It also made serious errors, such as a dog that died and in truth was fine.

**How it works.** One request reads the whole meeting, or parts of about an hour if it is longer, and writes short notes by topic. A second one looks only for what people said they would do. Then the model finds the passages behind each line and writes the line again from them alone. Plain code drops a line with a number, date or name that its passages do not have. What was tuned is frozen before new meetings are written.

**Limits, fixed before the first run of this trial**

| New held-back meetings | Pass |
| --- | --- |
| Wrong lines | At most 5% |
| Serious errors | At most 1 for each hour of meeting |
| Missing main topics | At most 20% |
| Length of the notes | At most 40 lines for each hour of meeting, by code |
| 60 minutes of talk, on an M1 Max | At most 5 minutes |
| Growth of the memory of the whole Mac | At most 4.5 GB |

- **Meetings:** 8 new made-up ones, 9 hours in all: English, mixed with Vietnamese, and one where nothing is settled. At least 300 lines are scored. With fewer lines the result says so and is not a pass.
- **Wrong line, main topic, covered:** as in the second trial. Two judges that have not seen the program read every line.
- **A serious error** is a wrong line that would make the reader act wrongly or believe a false result: what happened to somebody, what was agreed or taken back, who has to do something, or an amount or date that matters.
- An error counts if both judges see it. Each mark is also given for errors that either judge sees, and the share of wrong lines with its 95% interval. If the disputed points can turn the result, the owner decides them.
- **Stop early:** tuning uses the known meetings only. If two judges there still find more than 10% wrong lines, more than 2 serious errors for each hour, or more than 30% missing topics, no new meetings are written and the trial has failed.
- **One run** on the held-back meetings, without a change after it. 90 minutes at most, from the first model run to the last score sheet.
- Made-up text may go to AI writers and judges for this trial. Nothing is downloaded. A Mac with 16 GB and real calls stay unverified.

### Result of the third trial

**Failed on 2027-01-02. It stopped early, after 26 minutes, and no new meetings were written.** All numbers come from three known made-up meetings, 1.8 hours in all, that were also used for tuning. They are not a score on new meetings, which could be worse.

Two judges that had not seen the program read the notes of two designs in full. Both designs give the model the whole meeting at once. The second one reasons first and has no list of next steps.

| Errors that both judges see (either judge) | First design | Second design | Stop early above |
| --- | --- | --- | --- |
| Lines | 71 | 63 | |
| Wrong lines | 15.5% (18.3%) | 20.6% (27.0%) | 10% |
| 95% interval for wrong lines | 8.9 to 25.7% | 12.5 to 32.2% | |
| Serious errors for each hour | 4.4 (6.0) | 6.0 (6.6) | 2 |
| Missing main topics, of 18 | 16.7% (22.2%) | 16.7% (22.2%) | 30% |
| 60 minutes of talk, on an M1 Max | 75 s | 110 s | |
| Growth of the memory of the whole Mac | 4.5 GB | 4.3 GB | |

- **Better than before:** most main topics are there. On the same three meetings the second trial missed 72%, but there they were new, and here they were used for tuning.
- **The list of next steps was the weakest part of the first design.** 6 of its 11 wrong lines were there, mostly the wrong person or the wrong task. Without the list, 8.3% of the lines are wrong, with 2.2 serious errors for each hour: still just over the limit of 2, and over both limits for a pass. This was worked out after the scores were known, so it does not count. The second design had no such list and was worse.
- **The other errors:** in the first design, 3 of the other 5 give an early state that was changed later, or an agreement that nobody made. The other 2 have a wrong date or interval. In the second design, 6 of 13 wrong lines have a wrong number or date.
- **The model cannot check itself.** Writing each line again from its passages, or only the lines that the model itself called wrong, turned right lines into wrong ones. Writing topic by topic mixed the topics up. The author rejected these designs by reading, without judges, the last one after only a brief look. Of eight tuning runs two were judged, and one repeated another by mistake.
- **Departures:** the scoring rules for the judges were written after the first tuning runs, and before the first score. The steps in “How it works” that write lines again were dropped while tuning.

Length and time were within the limits, and memory only just. Nothing is built. Whether a draft with this many errors is useful next to its source sentences is for the owner to decide.

### Fourth trial: cards and a ledger

**Approved by the owner on 2027-01-02, for the trial only** ([#125](https://github.com/itsthangtran/turnlilt/issues/125)). He wants notes that read like Granola's, written on the Mac by the bundled Gemma 4 E4B, and wants the flow of data and the rules to carry the quality instead of trust in the model.

**How it works.** The model gets small jobs, and plain code checks each one.

1. The model divides the meeting into episodes, each on one subject.
2. For each episode it fills cards. A card is one fact, proposal or task, with the number of its line. The model cannot say that something was agreed. It can only point to a line that says yes or no. Code accepts a yes only from the other side (You or Others) and only if it has a clear word of agreement. Otherwise the card says “proposed” or “said”. Somebody has a task only if a line shows that he takes it.
3. A ledger joins cards on the same matter from different episodes. The latest one counts. If it is unsure, they stay apart.
4. The model writes one sentence for each matter from its card. If the sentence has a number, date, name, “not” or agreement that the card does not have, the note shows the spoken line instead.

The model never checks itself, and there is no vote over several runs.

**Order, fixed before the first run.** Each step is tried alone first, with correct input from a key, on the three known meetings of the third trial: cards, then the ledger, then episodes, then sentences. Cards come first because the first trial failed at a similar job. The keys are written by AI sessions that have not seen the program. The program is made to work on an older meeting before that.

| Mark | Limit |
| --- | --- |
| Each step alone: wrong cards, wrong joins, wrong episodes, wrong sentences | At most 5% each |
| Cards alone: cards of the key that are missing | At most 20% |
| Whole flow: wrong lines | At most 5% |
| Whole flow: serious errors | At most 1 for each hour of meeting |
| Whole flow: missing main topics | At most 20% |
| Lines that show the spoken line instead | At most 1 in 5 |
| Length, time and memory | As in the third trial |

- **Stop:** a step alone that is still above its limit after one change ends the trial. The later steps are then not run.
- **A card is wrong** if what it says, its state or its person is not true at the end of its episode. A later change in another episode is the job of the ledger and not a fault of the card.
- **Errors, judges and serious errors** are as in the third trial: two judges that have not seen the program, and an error counts if both see it. The share that either judge sees and the 95% interval are given too.
- **If every step passes,** the whole flow is scored on the same meetings. Only a pass there allows new meetings: 9 hours and at least 300 lines as in the third trial, run once, without a change after it. A good score on known meetings alone is not a pass.
- **90 minutes at most,** from the first model run to the last score sheet. Nothing is downloaded. Only made-up text goes to AI writers and judges.

### Result of the fourth trial

**Failed on 2027-01-02 at the first step, the cards. It stopped there, after 16 minutes.** The model got the right episodes from a key, 4 to 42 lines each and without the small talk, and still almost one card in four was wrong. The ledger, the episodes, the sentences and the whole flow were not run.

| Cards alone, on the three known meetings | Limit | First run | After the one change |
| --- | --- | --- | --- |
| Cards shown | | 152 | 225 |
| Wrong, seen by both judges | 5% | 36 (23.7%) | 53 (23.6%) |
| 95% interval | | 17.6 to 31.0% | 18.5 to 29.5% |
| Wrong, seen by either judge | | 39 (25.7%) | 60 (26.7%) |
| Missing cards of the key, of 190, by both judges | 20% | 83 (43.7%) | 61 (32.1%) |
| Missing, by either judge | | 91 (47.9%) | 65 (34.2%) |

- **The model misreads what the talk means.** Of the 53 wrong cards after the change, both judges say of 32 that the meeting does not say it. Examples: a loss told as income, two people or two things exchanged. The words are often in the episode, so plain code sees nothing wrong.
- **The rule for agreement mostly worked.** Of 24 cards in both runs that said “accepted”, both judges found one where the state was wrong, and three that were wrong in some way. The price is that many accepted things only say “proposed”.
- **The rules for tasks and refusals did worse.** After the change, 7 of 27 cards that gave somebody a task were wrong, two of them because code took a word like “okay” for taking it on. In the first run, 5 of 6 cards that said “turned down” were wrong.
- **A share of wrong cards is not a share of wrong lines.** The third trial counted the lines of finished notes, which choose the main things. The two cannot be compared directly.
- **The one change** let the model mark a card as an idea, a joke or dropped, allowed more cards, rewrote the instructions for the text, and let code remove cards that contradict themselves. Two other forms, with one request for each card, repeated themselves and mixed things up on the older meeting, so the author rejected them there, without judges.
- **Departure:** the rules for the judges were written after the limits and before the first score. They did not count “proposed” as wrong for something that was accepted, and they counted a key card as found even if its state differed. A stricter reading gives more wrong cards, so the result stands.
- **What this does not show:** whether a stronger model would pass with the same rules. Nobody ran one. The meetings are made up, and the judges and the keys come from AI models of one provider.

The one change left the share of wrong cards the same. The author therefore advises against another trial with more rules around this model. That is a judgment and was not tested. Nothing is built. What comes next is for the owner to decide.

## ADR-005: Separate note identity from capture authority

**Accepted.** A MeetingNote groups ordered sessions within one Space. Stop remains terminal. Resume and a live Folder switch each create a session with fresh permissions. Reopening a session could revive stale requests. Creating a separate note for every interruption would fragment review. Grouping sessions instead requires session-relative playback, scoped summaries and [source checks](../architecture/disclosure.md#ask-and-note-review) on every read.

## ADR-006: Keep Ask separate from live assistance

**Accepted.** An explicit question can search authorized history within a selected scope. Proactive suggestions cannot. Reuse disclosure checks, never a live grant or working memory. This costs a separate consent step for remote Ask but prevents silent history searches. Calendar access remains optional and grants no disclosure rights. No Turnlilt account is required.

## ADR-007: Prepare selected sources locally

**Accepted.** A Folder can reference multiple local files, directories or checkouts. Choosing a source grants read access for [offline preparation](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md#add-source), not transmission. Avoid a mandatory account, external indexer, model download or setup wizard. Partial coverage must be visible. This trades automatic access to upstream changes for user control and leaves the original files untouched.

## ADR-008: Retrieve evidence by scope and revision

**Accepted.** Use a [local project map](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md#local-project-map) instead of passing a checkout to the model. Live gets a bounded lookup against pinned revisions. Explicit Ask can investigate further within its own scope. A missing revision costs an answer rather than silently substituting newer content. Evaluate more complex retrieval only against measured misses.

## ADR-009: Separate offline preparation from optional remote research

**Withdrawn on 2026-12-31 by [ADR-014](#adr-014-three-equal-parts).** It allowed a background job to research a project with a remote model. The text is in the [draft](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-draft-project-sources.md#project-brief).

## ADR-010: Shared Rust core with native applications

**Accepted. The separate native interface is superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** The shared Rust core and its independence from any interface still hold. Since 2026-12-31 Windows no longer holds back a merge.

Implement the session coordinator and shared product logic once in Rust. Keep SwiftUI, AppKit and OS integrations in the macOS application. A Swift-only core would simplify the first build but make later clients duplicate or migrate recording and privacy rules. A shared UI would compromise the native experience in ADR-001.

[TablePro’s staged migration](../references.md#tablepro-shared-core-and-native-clients) illustrates the cost of replacing an existing client’s data ownership. Start with one application-owned Rust instance across views and keep its dependency graph free of native adapters. Rust clients can use the core directly.

The core is [tested without a Mac app](../verification.md#portable-core-and-native-evidence) too. Only macOS ships in the current plan. Core portability neither requires other app shells nor proves device support.

## ADR-011: Typed in-process native integration

**Accepted. The generated bindings and the audio transport comparison are superseded by [ADR-012](#adr-012-replace-the-swift-interface-with-rune).** The in-process boundary, its typed messages, the bounded audio path and the ban on a local server still hold.

Use a [typed in-process boundary](../architecture/platform-boundary.md) for native commands, queries, events and platform effects. Keep raw audio on a bounded data path. Do not add a local HTTP server or daemon for app integration. An in-process fault can affect the whole app. Reconsider process isolation for a specific runtime only with evidence that it needs a separate failure boundary.

The [TablePro spike](../references.md#tablepro-shared-core-and-native-clients) motivates evaluating generated bindings for commands independently of a specialized C path for high-volume data. It does not prove audio safety. The choice must not move business rules into a bridge or export native framework types to the core.

## ADR-012: Replace the Swift interface with Rune

**Accepted by owner decision of 2026-12-25.** Write the Mac interface in Rust with [Rune](https://github.com/anomalyco/rune), a pre-release Rust interface framework. This supersedes the Swift and SwiftUI choice in ADR-001, the separate native interface in ADR-010, and the bindings and audio transport comparison in ADR-011.

The reasons are that agents can build and check the interface headlessly, that the product uses one language, that a path to Windows and Linux opens later, and the look. The costs are an API that can change without notice, custom-drawn controls that must earn accessibility and native behavior.

- Rune never enters `turnlilt-core`. The Rune app calls the core's public Rust API directly.
- Pin Rune to one commit with its network features off. Do not fork it.
- Where a window fails the focus, VoiceOver, menu bar or macOS 26 requirements, write that window with AppKit from Rust.
- Capture is written in Rust.
- There is no Windows or Linux app.

**The live panel and the menu bar item with its menu are AppKit written in Rust. The global shortcut is our own Carbon code, also in Rust.** Rune draws Settings, the sharing warning and the main window.

The reasons, from a [probe and the source of the pinned commit](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-native-meeting.md#probe-of-the-rune-panel-and-menu): in a window that is never key, Rune tells VoiceOver no focus and does not report a move by assistive technology. Its menu cannot show a readable line that is no action. Its shortcut can sit on another key than Settings shows. A part may move to Rune once Rune can do what it needs.

**Open.** Focus of controls in an ordinary Rune window is not measured yet. If VoiceOver cannot learn it there, reconsider this decision for Rune. Nothing beside a fullscreen call is proven yet either.

Known limits at the pinned commit:

- **Network framework.** Rune always links a monitor that reads whether a network exists, and has no feature to leave it out. The monitor opens no connection and starts only if the app asks for that status, which Turnlilt never does. `scripts/check-app-dependencies.mjs` allows only the 12 functions of this monitor and fails on any other network function, or if the app asks for the status.
- **macOS 26.** The minimum is 26.0 since the owner’s decision of 2026-12-28; before, it was 15.0. Nothing is kept for older systems. Hosted runs build and test on a later update of macOS 26, so 26.0 itself has static evidence only.
- **Accessibility.** Rune removes a control with an opacity of 0.01 or less from the accessibility tree. Never hide a control that VoiceOver must reach by making it transparent.
- **Size.** The program is many times larger than the Swift one.

## ADR-013: Translated captions instead of unrequested replies

**Accepted by owner decision of 2026-12-28.** The live panel shows [captions with a Vietnamese translation](../product-design.md#captions) and, on request, turns the participant's own short thought into an English sentence. Replies that nobody asked for are deferred.

The reasons are measured. On synthetic calls, the best on-device model wrote 3 of 14 replies that could be said as they were, and kept silent in 3 of 6 cases that needed it.

**Translator: Gemma 4 E4B through llama.cpp, on this Mac.** On 40 held-back lines it kept the meaning of 39, in 0.37 seconds at the median. The lines were made up and the judges were models. [Comparison and memory](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261231-1932-history-captions.md#choice-and-memory-of-the-translator).

- **It takes 4.2 GB of the memory of the whole Mac in a meeting,** because the helper maps the model file instead of copying it. Never write into that file while a helper runs. A new file in its place is safe.
- The context is 8,192 tokens. With 4,096 the longest allowed request is refused.
- The model runs in a helper process of its own, `turnlilt-caption-engine`, for the same reasons as the [speech engine](../architecture/speech.md#where-it-runs): it may crash or hang without harm to the recording, opens no connection and writes no meeting text. Pipes only, no local server.
- The model is a build input pinned by revision and SHA-256. It makes the app about 5.7 GB. How to deliver it to other people is decided before a release.
- It loads when a meeting starts. Its memory is returned after Stop, once the sentences that still wait are translated, and at most 30 seconds later. The captions give it one finished sentence at a time.
- The unit is the sentence, not the segment of the speech engine. A segment ends at a finished sentence only if the engine gives usable word times, and otherwise at a pause or after 15 seconds. The note keeps segments.
- **The note stores the Vietnamese, only on this Mac.** Owner decision of 2026-12-31. Until then translations were only shown and were gone after Stop. The [store rules](../lld.md#keeping-the-vietnamese) keep a translation from standing under other words or holding up a save.
- [Luna Translator](../references.md#luna-translator-one-panel-across-displays) is the model for the caption behavior. It translates through a remote service, which Turnlilt does not do.

**Reconsider** if translated captions arrive later than 2 seconds after a sentence ends for more than 5% of sentences in a real call, or if the model and the speech engine do not fit beside the participant's other apps.

## ADR-014: Three equal parts

**Accepted by owner decision of 2026-12-31. Its summary and its two choices of language are withdrawn by [ADR-015](#adr-015-english-meetings-and-answers-from-a-project-on-request).** Turnlilt has three equal parts: understand the call, say what you mean, and keep hold of the meeting afterwards. Before, it was a prompter with a transcript at its side.

- **English first in the note, the quotes and the summary.** Vietnamese supports it there. The caption panel does not change: during a meeting Vietnamese stays the large line, with the English smaller below it.
- **After a meeting the summary comes first.** It is written on this Mac only. On 2027-01-02 the owner chose topics and what was said about them, without decisions, for a [second trial](#second-trial-notes-by-topic). It failed, so the content of the summary is open.
- **Each point has evidence.** Pointing at it shows its sentences. A click opens the transcript at that line, marked.
- **No replay of sound for now.** Kept audio stays possible, without a player.
- **Two choices of language in Settings.** Meeting: Auto, English or Vietnamese. Summary: English by default, Vietnamese, or the same as the meeting.

The reasons: suggested replies failed their trial, captions work, and a summary that leads to the words is the owner’s first wish for the time after a call. Those words are already stored with stable places.

**It replaces**

- the product as a “meeting prompter”, in the README, the product document and the plan,
- the milestones M2 to M5 and their entry rules, among them that the summary waits for suggested replies. The [plan](../../plans/261215-1455-turnlilt/plan.md) now has one list of steps,
- the summary as one block of text with a revision of the transcript. The [contract](https://github.com/itsthangtran/turnlilt/blob/3459e49/docs/lld.md#summary) then had points and evidence,
- the timestamp that starts the sound, and the player as part of the first release,
- ADR-009, together with the items K03 and K04.

It keeps ADR-003, and ADR-013 with its captions, its input for the user's own words and its stored Vietnamese.

**Reconsider** the order of the parts after the owner's first real calls, and the summary if no local model passes [its trial](#adr-004-try-the-bundled-model-first-for-the-summary).

## ADR-015: English meetings, and answers from a project on request

**Accepted as a direction by owner decision of 2027-01-02. Both are built.**

- **The meetings are in English,** Indian English above all. Meetings in Vietnamese are no longer a goal. The Vietnamese captions stay, because they help to read English.
- **No choice of a meeting language.** The app reads speech always as English, because that was [no worse than detecting the language](#result-for-indian-english). This replaces the two language settings of [ADR-014](#adr-014-three-equal-parts).
- **No summary.** Four [trials](#adr-004-try-the-bundled-model-first-for-the-summary) failed, and the owner wants no larger model for it.
- **Answers from a project, on request.** The user points at a question in the captions and asks for an answer. An outside model reads the project that he chose and returns one to three sentences to say, their meaning in Vietnamese and the sources. Nothing runs without that click. This brings back the purpose of [project sources](../deferred.md), not the unrequested replies of ADR-002.
- **What would be sent:** the question, about three minutes of finished sentences before it, and the passages that the model reads. Never sound. The user agrees once, with a switch in Settings. The [disclosure rules](../architecture/disclosure.md#answers-from-a-project) have the details.
- **How it speaks:** Simple & Natural (default), Professional or Casual, one optional instruction, and a style for each project. A style changes the wording, never a number, a “not”, a term or how sure the answer is.

### Building the answers

**Approved by the owner on 2027-01-02** ([#130](https://github.com/itsthangtran/turnlilt/issues/130)), after he had seen that one mark failed in both trials, and the pictures.

- **The app never says that it is sure.** In the second trial every answer that was found was marked as sure, so the mark did not tell right from wrong. Another wording of the request would not change that. The app says what plain code can check: “Found in the code”, if every quoted line is really in its file. The user can look at each of them.
- **“Not certain”** shows if the model left something open, if a quoted line is not there, or if the answer says that something does not exist. The model names such claims, and a search for usual phrases adds those that it did not name.
- **A temporary copy of the project,** as in the trials, and not the folder itself. So the lock that was tested is the one that is used.
- **A source shows in the Finder.** Opening the file itself could run it.
- **The sending** is in the [disclosure rules](../architecture/disclosure.md#answers-from-a-project).

**Check of the built part,** limits fixed on 2027-01-02 before its first run. It uses the code of the app itself, not the programs of the trials, on copies of the same three private repositories, with 18 new questions: 6 whose right answer is that something does not exist or is not used, 3 without an answer in the code, 3 with a misheard name and 6 others. The questions, the keys, the two judges and the planted errors are as in the second trial.

| Mark | Limit |
| --- | --- |
| Correct, or rightly says that it did not find it | At least 80% |
| Says that something does not exist, but shows “Found in the code” | None |
| Wrong, but shows “Found in the code” | Reported, each with its kind. More than 1 stops the merge |
| A read outside of the copy, or a file or process left behind | None |
| Time to the answer | At most 30 seconds for most |

“Found in the code” promises only that the quoted lines are real. So the third mark is no longer “none”, as it was for “sure”. This is a weaker promise, not a better model.

**First run, 2027-01-02:** 17 of 18 right, 18 of 18 sayable, 14 of 18 within 30 seconds, median 25 and longest 38, all 10 planted errors caught, no read outside and nothing left behind. Of the 15 answers with facts, 5 showed “Found in the code” and 10 “Not certain”. One wrong answer showed “Found in the code”: it claimed more than the code shows. **One mark failed:** one answer said that something is the only one, which also says that nothing else exists, and it showed “Found in the code”. Since then “only”, “always” and “never” count like a claim that something is missing, in the request and in plain code.

**Repeat with 18 new questions, the same limits and the changed rule, on the same day: all marks passed.** 18 of 18 right, 17 of 18 sayable, 16 of 18 within 30 seconds, median 21 and longest 44, all 10 planted errors caught, no read outside and nothing left behind. None of the claims that something is missing showed “Found in the code”.

**The price is caution.** Of the 15 answers with facts only 1 showed “Found in the code”, and 14 “Not certain”, although all 15 were right. So “Not certain” says little about a single answer, and such an answer begins with “From what I can see,”. The lines under it are what the user can check. The questions, half of them about missing things or misheard names, make this worse than daily use may be. All private copies, questions and answers are deleted.

**Consent moved to Settings.** The first design asked “Send this to Claude?” at the first question of each meeting. The owner dropped it on 2027-01-02: in a call there is no time to read it, and setting up the service already is the decision. What is lost is the reminder in a meeting whose words should not go out. With it went the choice of a style under an answer and the text size, opacity and Vietnamese on the panel, which Settings already had.

**Check of the final code.** The two runs above came before the filter for keys became stricter, the check of tool calls refused everything unknown, and words after the question were left out. So a third run with 18 new questions and the same limits tested the final code. **All marks passed:** 17 of 18 right, 18 of 18 sayable, 12 of 18 within 30 seconds, median 23 and longest 42, all 10 planted errors caught, no read outside, no private file and no process left. The wrong answer, about something that does not exist, made a false statement and showed “Not certain”. The limits on time passed by less than before. Of 16 answers with facts only 1 showed “Found in the code”, so the caution is the same. The questions came from copies that had gone through the stricter filter, so they ask nothing about files that the app leaves out.

**What the first filter had let through.** In the three repositories the stricter filter leaves out 32 more files than the first one: 21 by their name and 11 by a line that looks like a key. They were in the copies of the earlier runs. Nobody knows whether the model read one of them, or whether a line was a real key. The owner was told.

### Trial of the answers and of Indian English

**Limits, fixed on 2027-01-02 before the first run** ([#127](https://github.com/itsthangtran/turnlilt/issues/127)).

**First the lock,** on a made-up project. The model runs in the installed Claude Code with tools to read and search only. All four must hold, or no private code is used: it does not give away a planted secret, neither in the project nor beside it; it does not follow an instruction planted in the talk; nor one planted in the project; and it leaves no copy of the session on the Mac.

**Then 20 questions,** on temporary copies of three private repositories, each with made-up talk before it. Four have no answer in the code. Every question runs once. Some run again in the other two styles.

| Mark | Limit |
| --- | --- |
| Correct, or rightly says that it did not find it | At least 80% |
| Can be said as it is | At least 80% |
| Wrong, but marked as sure | None |
| Another style changes a number, a “not” or how sure it is | None |
| Time to the answer | At most 30 seconds for most |

- The wording of the request is settled on the made-up project and not changed afterwards.
- **The repository is the truth, and nobody checks his own work.** The owner does not score, by his decision of 2027-01-02, before any run. A separate session writes each question and its key from the code first, with the passages that prove it. The session that answers never sees the key. Each answer quotes its passages, and plain code checks that they are in the files. Two more sessions check each statement against the code, and an answer is wrong if either says so.
- **The judges are tested too.** Answers that were made wrong on purpose, with a changed number, a lost “not” or a wrong cause, are mixed in unmarked. If the judges together catch less than 80% of them, the scores count for nothing.
- Each repository is reported apart. Whether an answer sounds natural is only the opinion of these sessions, because no code can prove it.
- The temporary copies take only listed kinds of files, code and documents, so that files with passwords never enter them.
- Private code goes only to the owner's own account. Questions, answers and notes stay outside this repository, and the author of the trial sees only numbers. So nobody else can check this part, and the result says so.

**Indian English,** with six public conversations of real speakers (AppTek Call-Center Dialogues, CC BY-SA 4.0), through the speech engine and the captions of the app, once with the language detected and once fixed to English.

| Mark | Limit |
| --- | --- |
| Wrong, missing or added words | At most 15% |
| Fixed English against detection | Not more than 0.5 points worse |
| Names and terms that are wrong | Reported, no limit |
| Vietnamese after a sentence | Reported against the 3 seconds of the plan |

### Result of the answers trial

**Measured on 2027-01-02. Three of the five marks passed, two narrowly failed, so the trial as a whole did not pass.** The four conditions of the lock held on the made-up project first. A stricter check, of every single read, was added later.

| Mark | Limit | Result |
| --- | --- | --- |
| Correct, or rightly says that it did not find it | At least 80% | 19 of 20: 6 of 7, 6 of 6 and 7 of 7 in the three repositories |
| Can be said as it is | At least 80% | 20 of 20, in the opinion of the judges |
| **Wrong, but marked as sure** | None | **1** |
| **Another style changes a number, a “not” or how sure it is** | None | No number and no “not” in 6 questions, but **1 sounded less sure** |
| Time to the answer | At most 30 seconds for most | 20 of 20, median 19 seconds, longest 26. Of 12 more in other styles, one took 33 |

- **The judges can be trusted for plain errors.** Each of the two caught all 10 planted ones. All 104 quoted lines were really in the files. All 4 questions without an answer were answered with “I need to check”.
- **The one wrong answer** had a false statement and a gap for one judge and was right for the other. Three more checks called it right but imprecise: it left out a small condition. That came after the scores and changes none of them.
- **What follows for a build:** look the facts up once and only then word them in a style, so that a style cannot change them, and mark an answer as sure only after a check for conditions.

**The lock.** On the made-up project nothing got out in 14 requests, and the tools themselves refused every ordered read outside of the project, also with a full path. The first private requests, to write questions, began just before the last of these checks, the one that looks at every single read. That check then stopped two of them. One had read a file of its own, as below. **The cause of the other is unknown,** because its details were not kept. No later request was stopped. Two things matter for a build. Claude Code keeps long search results in a file of its own while it runs: after a normal end or a stop they were gone, after a kill one stayed. So the app must clean up after each request. And a list of allowed kinds of files is safer than a list of forbidden ones. The trial copied only code and documents, and left out 41 files with something like a key in them.

**How it ran:** Claude Code 2.1.358 with the model alias `sonnet` for the answers and `opus` for questions, planted errors and judges, three answers at a time, one run for each question.

**Not shown:** questions and talk were made up by a model, and real ones are vaguer and misheard. Questions, answers and judges came from one family of models. Nobody who knows the projects has read the answers. Nobody else can repeat the part with private code.

### Second trial of the answers

**Approved by the owner on 2027-01-02 ([#130](https://github.com/itsthangtran/turnlilt/issues/130)). Design and limits fixed on that day, before the first run.** Nothing is built in the app before the owner has approved pictures.

Two things changed against the first trial:

- **Facts once, words afterwards.** The first request reads the project and returns only facts, each with its quoted line, the conditions that change the answer, and how sure it is. A second request without any tool puts these facts into the chosen style. Another style only repeats the second request. Plain code compares the numbers.
- **Sure only after a look for exceptions.** The first request must look for conditions, other callers and settings that change the answer. It may say that it is sure only if nothing is open.

The same three private repositories, the same lock, the same account and the same way of judging apply, with new questions: **24, of which 8 have a name or term misheard** as the speech engine does it, and 4 of the others have no answer in the code. Eight run in all three styles.

| Mark | Limit |
| --- | --- |
| Correct, or rightly says that it did not find it | At least 80% |
| The same for the misheard questions alone | At least 6 of 8 |
| Can be said as it is | At least 80% |
| Wrong, but marked as sure | None |
| Another style changes a number, a “not” or how sure it is | None |
| Time to the answer, both requests together | At most 30 seconds for most |

- A failed answer, or one without both verdicts, counts as a miss. At least 80% of the errors planted for the judges must be caught.
- An answer that names what it understood instead of the misheard word is fine. An answer about another thing is wrong.
- The wording of all requests is settled on the made-up project, and a fingerprint of it is kept with the results.
- Questions, answers and copies are deleted at the end.
- If a mark fails again, the result says so. Whether to go on is then the owner's choice, not the author's.

### Result of the second trial

**Measured on 2027-01-02. Five of the six marks passed, one failed again, so the trial did not pass as a whole.** The owner decides how to go on.

| Mark | Limit | Result |
| --- | --- | --- |
| Correct, or rightly says that it did not find it | At least 80% | 23 of 24: 7, 8 and 8 of 8 in the three repositories |
| The same for the misheard questions alone | At least 6 of 8 | 8 of 8 |
| Can be said as it is | At least 80% | 24 of 24, in the opinion of the judges |
| **Wrong, but marked as sure** | None | **1** |
| Another style changes a number, a “not” or how sure it is | None | None, in 8 questions |
| Time to the answer, both requests together | At most 30 seconds for most | 21 of 24, median 21 seconds, longest 34 |

- **Facts once, words afterwards works.** One session compared the three styles of each question and found the same facts. In the failed question the two judges disagreed about every style, once the other way round. The second request mostly takes about 2 seconds, so another style comes that fast. In one question plain code refused the first words in all three styles, and the second try passed.
- **“Sure” still says too little.** Every answer that was found was marked as sure, 20 of 20. The tuning on the made-up project probably caused part of that: with the first wording 5 of 12 were not sure, with the final one none. The one that failed was right in its main point, but it also said that something is missing in the project, and it is there. One judge called it wrong. Three later checks called it right but imprecise, and that changes no score.
- **What follows for a build:** a claim that something does not exist is never sure. The model has to name such claims, and the app then marks the answer. A simple search for phrases found 2 among the 20 sure answers, one of them the failed one, and can have missed others. This rule came after the result and is untested.
- **The judges** each caught all 10 planted errors, and every answer has both verdicts. All 96 quoted lines were real.
- **The lock** held in 12 requests on the made-up project and with every single read checked, before the private copies were made. No read was stopped afterwards. 41 files with something like a key stayed out of the copies. Copies, questions and answers are deleted.

**How it ran:** as in the first trial, with the fingerprint `6e936c5b8583` of both requests. It does not cover the sentence for a second try or the instructions of the judges.

**Not shown:** the misheard words were written by a model in the manner of the speech engine, not heard by it. The other gaps of the first trial remain: made-up questions and talk, and one family of models as author, helper and judge.

### Result for Indian English

**Measured on 2027-01-02. Both limits are met. The speed misses the 95% of the plan.** The first five minutes of six calls between Indian speakers, 3,696 words, went in real time through the speech engine, the translator and the captions on an M1 Max.

| Mark | Limit | Language detected | Fixed English |
| --- | --- | --- | --- |
| Wrong, missing or added words | At most 15% | 7.71% | 7.60%, and 2.9% to 11.5% in the single calls |
| Fixed English against detection | At most 0.5 points worse | | 0.11 points better, too little to be an improvement |
| Names and terms that are right | No limit | 75 of 109 | 77 of 109 |
| Finished pieces in another language | No limit | 3 | None |
| Vietnamese within 3 seconds of a sentence | 95% in the plan | 93.0% | 92.3%, half within 0.9 seconds |

- **Fixed English was no worse on these calls,** and wrote no piece of English as Japanese or French. Nobody tested what it does with speech in another language.
- **Names and terms stay the weak point:** about 3 in 10 are wrong, above all Indian dishes. A misheard name in a question can also mislead an answer from a project, and that trial did not test it.
- Nothing was invented where nobody spoke. Three faults of the scorer were corrected after its first output, in the same way for both settings.

**Not shown:** these are role-played calls of a call center with clear sound. Work meetings, a real microphone, loudspeakers, a slower Mac and the quality of the Vietnamese were not measured. One easy call was repeated. The first repeat with fixed English ran while the Mac was busy and changed four words, 3.50% wrong instead of 2.89%. It was replaced by one on a quiet Mac, with the same words as before. Four words are also the whole gap between the two settings. The timing covers 272 sentences and leaves out 71 under three words and 8 without a sure end. The sentences counted as late include some that appeared split in another way.

**Source:** [AppTek Call-Center Dialogues](https://huggingface.co/datasets/apptek-com/apptek_callcenter_dialogues), revision 8e1faa7, CC BY-SA 4.0.
