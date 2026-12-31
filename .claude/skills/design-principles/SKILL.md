---
name: design-principles
description: Choose between two reasonable ways to build or show something in Turnlilt. Use when a change has a tradeoff, when you are about to ask the owner which way to go, or when a review argues about taste. Not for facts that can be measured, which belong to empirical-research.
---

# design-principles

Take the first line that settles the choice, and name it under "Tradeoffs" in the pull request. The links have the decisions behind them.

## Never give these up

1. **The recording outlives everything else.** Speech, translation, the summary and the interface may fail. The recording goes on, and what is stored stays. Anything heavy or fragile runs in a process of its own. ([ADR-013](../../../docs/decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies))
2. **Say only what is true.** Saved means that everything is stored. A gap, a missing word or a late translation is shown, never smoothed over. ([After the meeting](../../../docs/product-design.md#after-the-meeting))
3. **Rather nothing than something invented.** Without a sentence behind it, a point is not shown. Without the right source, the answer is that we do not know. ([ADR-014](../../../docs/decisions/README.md#adr-014-three-equal-parts), [ADR-008](../../../docs/decisions/README.md#adr-008-retrieve-evidence-by-scope-and-revision))
4. **The meeting stays on this Mac.** A local part that fails is never replaced by a service. ([Disclosure](../../../docs/architecture/disclosure.md#rules))
5. **The user decides what others can see and what is recorded.** Hide wins over everything for that meeting, and the next one starts with the panel shown. Only Start records, and only the user or the loss of every input ends it. The app never promises more secrecy than it has. ([Sharing a screen](../../../docs/product-design.md#sharing-a-screen))

## Usual choices

- **Every wait has a limit.** Stop and Quit end in time, also with a stuck disk or a silent device. What was stored is recovered later. The next meeting does not start while the last one cannot be saved. ([Failure rules](../../../docs/architecture/session-lifecycle.md#ordering-and-failure-rules))
- **What helps now goes first.** English shows at once, and Vietnamese when the sentence is finished. If it falls behind, the newest sentence comes first and none is left out. A translation never stands under other words. ([Captions](../../../docs/product-design.md#captions))
- **One owner for each fact.** The core decides about the session, the store and permissions. The interface shows it and asks. ([ADR-002](../../../docs/decisions/README.md#adr-002-separate-lifecycle-ownership-from-model-choice), [ADR-010](../../../docs/decisions/README.md#adr-010-shared-rust-core-with-native-applications))
- **Show only what is unusual.** The normal state needs no text, no setup window and no question. A problem, or something odd such as a long silence, gets one message and one action. ([Design](../../../docs/design/README.md#v12-decisions))
- **Do not disturb a person in a call.** Nothing takes the keyboard, moves the line that they are reading or opens a window by itself. ([During the meeting](../../../docs/product-design.md#during-the-meeting))
- **What the system does better, the system does.** Use AppKit where our own drawing fails focus, VoiceOver or the menu bar. ([ADR-012](../../../docs/decisions/README.md#adr-012-replace-the-swift-interface-with-rune))
- **Remove instead of keeping both.** No second way, no support for older systems and no setting that hides an undecided question.
- **Make a mistake impossible before you forbid it:** a type, then a check, then a test, and a sentence last. ([correct](../correct/SKILL.md))

## Nothing fits

Look at [project-goals](../project-goals/SKILL.md), take the way that is easier to undo, and write down why. Ask the owner only in the cases of the [working agreement](../../../AGENTS.md).

**When the owner corrects a choice,** add the missing principle here in the same change, with a link to his decision. Change or remove the line that misled you. A correction that fits an existing line needs no new one.
