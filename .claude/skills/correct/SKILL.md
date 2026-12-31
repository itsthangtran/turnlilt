---
name: correct
description: Turn a mistake agents repeat in this repository into something the next agent cannot do. Use for "/correct", when the user corrects the same class of mistake a second time, or when a review finds one again.
---

# correct

Assume the next agent sees only the files it opens, copies the nearest example and takes the shortest path that passes.
Change the repository so that this path is right.

## Find the class

Read recent commits, reverts, owner-written review comments and [AGENTS.md](../../../AGENTS.md). Group mistakes by cause,
not by file. Act once a class has happened **twice**. The first time, fix only that instance.

## Fix it at the highest level that works

1. **Make it impossible.** Give each piece of state one owner and each task one supported way. Hide internals, use types
   that cannot hold the bad state, derive lists from one source, and delete the old way an agent would copy.
2. **Add a lint or check with a planted violation.** Text rules go in `scripts/check-repository-rules.mjs`, dependency
   rules in `scripts/check-core-dependencies.mjs`. The error names the file, the rule and what to do instead. Plant the
   past mistake in the self-test of the rules script. The dependency script has no self-test, so add the forbidden
   dependency, show the script failing, then remove it.
3. **Add a test of the behavior** and see it fail once without the fix. For the Mac app, prefer a Rust test. Add a journey
   with [verify-turnlilt](../verify-turnlilt/SKILL.md) only for what a user sees, and a planted fault only when the journey
   guards recording, storing, deleting, permissions or the visibility of the panel.
4. **Write a rule last,** only for a judgment call. Nothing fails when an agent skips it.

## Prove it

Show the check failing on the real past mistake, then passing on the fix. CI runs the same command as a local run. Never
weaken a check to get a pass, and ask the user before adding an exception. Use one commit per class.

## Record it

If a written rule failed, delete it in the change that enforces it. Add a line to `AGENTS.md` only for a judgment call.

**Reply** with each class, its two occurrences, the level chosen and why a higher level did not work.

Adapted from the pstack `correct` skill; see [NOTICE.md](NOTICE.md).
