---
name: project-goals
description: What Turnlilt is trying to reach, what goes first when two goals collide, and how each one is measured. Use when choosing what to work on, when a gain in one place costs another, or before calling something good enough. Not for choosing between two designs with the same effect, which belongs to design-principles.
---

# project-goals

Turnlilt helps a person who knows the subject but works in English as a second language. The [three parts](../../../docs/decisions/README.md#adr-014-three-equal-parts) are equal as a product. When one change helps one goal and harms another, the higher line wins, except between 1 and 2.

| | Goal | Measured by | State |
| --- | --- | --- | --- |
| 1 | No meeting is lost | Planted faults, recovery tests and the journeys `cut-off-meeting` and `migration` | Checked with made-up sound only |
| 2 | Nothing leaves the Mac but a question about a project that the user sends himself, and Hide hides | Network checks in CI, journey `answer-consent`, journeys `hide-and-show`, `shortcut-restored`, `no-surprise-reveal` and `hidden-while-shared` | Checked. Shares from Zoom and Teams are unverified. |
| 3 | The call goes on undisturbed | Focus and panel journeys, memory of the whole Mac | No run beside a real call yet |
| 4 | The words can be trusted | Meaning kept on held-back lines. For answers from a project, the marks of [ADR-015](../../../docs/decisions/README.md#trial-of-the-answers-and-of-indian-english). | Made-up lines, judged by models |
| 5 | The words come in time to follow | Vietnamese within 2 seconds after a sentence, for 95% of sentences. 3 seconds on a MacBook Air. | [Not met](../../../plans/261215-1455-turnlilt/plan.md#where-we-are) |
| 6 | It is quick and pleasant to use | Pictures from the journeys, and the owner | No measure |

Goals 1 and 2 are never traded against each other: find a way that keeps both, or ask the owner. **He has not decided the order of 3 to 6.** It is read from how the app was built: Vietnamese waits until a sentence is finished, so trust came before speed. If a choice depends on that order alone and is hard to undo, ask him.

## Good enough

- A goal with a limit is reached when the limit is, not when it feels fast. Fix the limit before you measure, with [empirical-research](../empirical-research/SKILL.md).
- A limit that is reached needs no more work. Take the next goal that is not.
- A change without a goal above is not worth its risk, unless the owner asked for it.

## The work itself

The owner approves results, and his time is the scarce part. A check that finds nothing for a long time costs him too. Propose to delete it, with what it found so far. A move to the night only hides the cost. More rules are no goal.
