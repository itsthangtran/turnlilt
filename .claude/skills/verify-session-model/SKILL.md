---
name: verify-session-model
description: Check the TLA+ design model of the Turnlilt session coordinator (Start, Stop, Resume, Folder switch and Switch Meeting). Use before and after changing docs/architecture/session-lifecycle.md, the platform effect rules, UX-04, UX-08, UX-13, UX-19 or UX-20, or formal/, and when planning or reviewing changes to the session coordinator. Checks the documented design, not Rust code.
---

# verify-session-model

`formal/SessionLifecycle.tla` describes the session coordinator as the documents define it. TLC, the TLA+ checker, tries
every order of events within small bounds. A pass means that the documented rules agree with each other within these
bounds. **It is not evidence that any code works. Never cite it as such.**

- [Map](../../../core/mutations/README.md): each action and property with its rule, the harm, the Rust code and the faults.
- [Notes on the model](../../../formal/README.md): bounds, assumptions, what is not covered and the source of each action.

**Does your change touch it?** Yes if it changes a rule in the map, a session state, when an input opens or closes, when
speech may end, or what lets a session start, save or switch. Wording, layout, inference and disclosure content do not.

## Run it

Needs Node 22 and Java 17 or later. The first run downloads the pinned checker. On a Mac the check takes about four minutes.

```sh
ak host gate -- node scripts/check-formal.mjs                 # everything
node scripts/check-formal.mjs --trace LateOpenNotAwaited      # the shortest steps to one fault or Never... claim
ak host gate -- node scripts/check-formal.mjs --deep          # the slow properties with frames: 20 minutes, not in CI
```

Without `ak`, run the script directly. It passes only if every property holds, every action is taken, each fault breaks its
own property and each `Never...` claim is refuted. If the checksum of the checker fails, review the new file before changing
the pin, and never skip that check. Do not move the pin to v1.8.0: that project replaces the file in place.

## Compare it with the documents

See what changed in the rules since the model last changed:

```sh
git diff "$(git log -1 --format=%h -- formal/SessionLifecycle.tla)" -- docs/architecture/session-lifecycle.md docs/architecture/platform-boundary.md docs/lld.md docs/product-design.md
```

Compare each changed rule with its action. If the model needs no change, say so in the pull request.

## Read a failure

`TLC exit ... without a result` is an error in the module or the setup, never a finding. Fix that first.

For a violated property, rewrite the trace as a short list in the documents' words, for example "Start A, Stop before the
microphone answers, Start B, A's microphone opens". Open the source of each step:

- **Model error:** a step does something that its source forbids, or a guard from there is missing. Fix the model and name
  the sentence that supports the fix.
- **Design problem:** every step is allowed, or nothing covers it. Report the sequence and the smallest document change that
  settles it. Do not weaken the property, add a guard without a source or change product documents unless asked.

A fault that is accepted means that the check lost its power. A fault rejected for another property means that the fault or
the property changed its meaning. Fix either before trusting a pass.

## Change the model

- Keep document words in names. Add a fault for each new property and a `Never...` claim for each new situation. A new name
  needs a row in the map. The scripts fail without them.
- One action is one indivisible step. The code must keep it so, or the model must split it.
- Properties must not use the helpers of the actions. Otherwise a mistake in a helper hides itself.
- After you change an action, a deadline, a fault or a property that says that something ends, also run `--deep`.
- After you change an action or a property, look for rules that nothing checks:

  ```sh
  node scripts/check-formal.mjs --mutate "Stop:"    # one action: a few minutes. Without a name it takes hours.
  ```

  A survivor that is not in the [notes](../../../formal/README.md#edits-that-change-nothing) is a rule without a check: add a
  property and a fault. `INVALID` proves nothing: fix the script.
- `--mutate` only deletes, inverts or narrows lines. For each variable that a new or changed action sets, ask which property
  limits that change, and plant a wrong effect as a fault.

Run the whole check after the last edit. Adapted from pstack; see [NOTICE.md](NOTICE.md).
