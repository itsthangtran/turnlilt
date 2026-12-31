---
name: verify-turnlilt
description: Prove a Turnlilt Mac app change through the real menu, panel and Settings, on the signed app with a temporary profile, and save evidence. Use before calling a change to apps or core done, for "/verify-turnlilt", "verify the app", "run the journeys", or to check another session's exact commit. A complete run also repeats the core, speech, capture and app tests, the lints and the build of the hosted macOS jobs.
---

# verify-turnlilt

Turnlilt is a menu bar app. `apps/macos/scripts/verify.sh` builds and signs it with a small driver app, Turnlilt Verify.
The driver uses the real menu, panel and Settings and reports what they show. Every command runs from the repository
root. Read the [feature map](features/README.md) for what is covered.

**Limits.** Turnlilt Verify may control Turnlilt only. Never ask for wider access and never open System Settings. Keep its
bundle ID, name and signing identity, or the permission is lost. Capture Turnlilt windows only, never a display. Raw
evidence stays in `.evidence/`, which Git ignores.

## Launch

```sh
apps/macos/scripts/verify.sh build               # build and sign both apps
apps/macos/scripts/verify.sh run                 # build, run the core, speech, capture and app tests, then every journey
apps/macos/scripts/verify.sh run launch quit     # build, then run the named journeys
apps/macos/scripts/verify.sh run @any-screen     # build, then run what works behind the lock
apps/macos/scripts/verify.sh run @unlocked       # build, then run what needs an unlocked screen
```

Without names, `run` repeats the build, the lints of the app, the speech and the capture crate, and the core, speech, capture and app tests that `ci.yml` runs in its two macOS jobs, with the same
commands. The merge gate can then accept a commit when GitHub had no macOS runner. A failed, skipped, ignored or filtered
test fails the run, and so do no tests at all and a summary that cannot be read. The journeys then do not start. A run with
names skips these tests and proves nothing about them.

Every build starts without earlier products of our own code, because Cargo would accept a restored file with an old time.
Builds and tests get only `PATH`, `HOME`, `USER`, `LOGNAME`, `TMPDIR` and `LANG` from your shell. Rust must have the version
in `rust-toolchain.toml`. The manifest records the Xcode version, which the repository does not pin. `run` also exits 2
when Git hides a change, an ignored file is among the sources, or a Cargo configuration outside the commit applies.

Local results do not cover ad hoc signing. The runner signs with the Apple Development identity and CI signs ad hoc, so a
change that breaks only ad hoc signing shows up in the next hosted run.

`run` needs no setup. It starts Turnlilt with an empty temporary profile and treats it as ready when Settings is usable or
the menu shows a problem. The Mac must have one Apple Development
identity; with several, set `TURNLILT_SIGN_IDENTITY` to the certificate SHA-1. Never print that value.

**In a macOS guest** the runner signs with an identity named `Turnlilt Verify Guest`. It checks the certificate's name, not
who made it, so make it in the guest and never copy the owner's certificate there: the runner would ignore it, not report
it. The manifest says `environment.machine`: `guest` or `mac`, as macOS answers it. Name it with the result: a guest has no
built-in display, camera, microphone or Apple signature, so its run proves nothing about them.

**macOS must be in Dark**, on a Mac and in a guest: choose it in System Settings, Appearance. In Light, `panel-grows` fails
at `dark-background`, and a run can stop because "the capture of a window is blank".

**The lock matters.** Behind the lock macOS shows the driver the menu and the size of each window, but not what is in a
window, and no app can have the keyboard. Journeys that need either are in the group `@unlocked`. If one of them is
requested while the screen is locked, `run` exits 2 before the first journey. Never keep the Mac awake or change its lock
settings to get around this. Ask the owner to unlock it, then run the group in one go. If the owner
agrees to leave the Mac unlocked, a separate `caffeinate -d -i -t <seconds>` may keep the screen
on for that time. Never start `verify.sh` through `caffeinate`: it stays behind as a child of the runner, and cleanup then
reports a process that did not stop.

| Exit code | Meaning |
| --- | --- |
| 0 | Every requested check passed. |
| 1 | The build, a test or a journey failed, or a planted fault was missed. |
| 2 | The environment stopped the run. This is never a pass. |
| 64 | Wrong command or name. |
| 129, 130, 143 | A signal interrupted the run. |

## Doctor

```sh
apps/macos/scripts/verify.sh doctor
```

Run it first when anything looks wrong. It changes neither the apps nor the source, and exits 2 when it finds a missing
identity, another running Turnlilt, a missing or stale build, a wrong signature, a missing permission, a second session
or files from a killed run. It also says whether the screen is locked and which
journeys that blocks. On a fresh checkout, run `build` before it.

Doctor sees that the driver holds a permission. Only a journey proves that the permission covers Turnlilt: the first step
exits 2 when macOS refuses.

If another Turnlilt is running, it may belong to the user. Ask them to quit it. Never stop it yourself.

## Drive

Journeys are in `apps/macos/Verify/journeys.mjs`. Each one is a list of steps and checks with stable names. List them with:

```sh
apps/macos/scripts/verify.sh list
```

The driver runs one step per launch. `inspect` opens and closes the menu, `act` runs a list of actions such as choosing a
menu item, pressing a button in the panel or moving it, and `quit` chooses **Quit Turnlilt**. After each action it
records every state until nothing changes. It finds controls by title. When a title or message changes in the app, change
it in `journeys.mjs` and, for windows, Settings and Quit, in `apps/macos/Verify/TurnliltApp.swift`.

To cover a new behavior:

1. Add a journey that acts as a user does, then checks what shows and the side effect. Set `unlocked: true` if it reads or
   uses anything in a window.
2. Add a fault that breaks the behavior: a patch in `apps/macos/Verify/patches/` and a line in `faults.json` that names the
   check it must fail. Every journey needs at least one, and `self-test` rejects a journey without one.
3. Run `apps/macos/scripts/verify.sh faults <fault>` and see it caught.
4. Update the feature map.

`launch` requires that no window is open.

The commands for the build and tests are in `apps/macos/Verify/suites.json`. `ci-commands.txt` next to it is the reviewed
copy of every command and environment in the `core` and `macos-app` jobs. A complete run exits 2 when `ci.yml` differs from
it. Other jobs, comments and action versions do not count. After such a change:

1. Decide whether a complete run must repeat the new command. If so, change `suites.json`, or `CI_ENV` in `suites.mjs`, and
   add a fault to `faults.json` for a new suite. A suite that runs tests has the kind `test`, any other `command`. Its
   `tests` name the crate or the scripts whose change makes its faults run before a merge.
2. Update the copy: `apps/macos/scripts/verify.sh ci-commands > apps/macos/Verify/ci-commands.txt`.
3. Run `self-test`.

Never weaken a check or repeat a failed run to get a pass. Report the failure with its check name.

## Evidence

Each run writes `.evidence/<commit>/<run-id>/`:

- `manifest.json` has the kind, commit, `cleanTree`, tool versions, screen lock state, outcomes, timings, and the size and
  SHA-256 of every other file. It holds no paths outside the run, user names or signing data.
- `<journey>/journey.json` has every check, state and stored row.
- `<journey>/<step>-<name>.png` shows the open menu, the panel, the warning or Settings. A blank capture stops the run with
  exit code 2.
- The logs that `suites.json` names, such as `build.log` and `core-tests.log`, hold the output of the build, tests and lints. They contain machine paths.

In a complete run the manifest also has `results`:

| Entry | Fields |
| --- | --- |
| `results.build` and every other suite of kind `command` | `outcome`, `log` |
| `results.core` and every other suite of kind `test` | `outcome`, `passed`, `failed`, `skipped`, `log` |

A failed entry has `failedCheck`, and `failedAt` names the suite and check that stopped the run. No other kind of run has
`results`.

A proof for a commit needs `kind: "run"`, `outcome: "pass"`, `cleanTree: true` and `fullSet: true` at that commit. A
`faults` manifest is never a proof of the app: it runs some journeys only, and has `allFaults` instead of `fullSet`. Name
the lock state from `environment.screen` with the result, because a locked screen proves nothing about an unlocked one. A
run of one group has `fullSet: false`: list the other group as not run. If `environment.screen` is `changed`, the screen was
locked or unlocked during the run, and the unlocked journeys count as not run.
Post only results that the manifest holds. Never post the other files.

## Cleanup

Every run stops what it started and removes its profile, patched sources and lock, also after an error, Ctrl-C, SIGTERM or
SIGHUP. Evidence stays. Nothing can clean up after SIGKILL, so the next command except `doctor` removes what a killed run
left. The lock is held until every process has ended.

Cleanup stops a process only if this or a killed run started it, or if it runs one of our two apps by code signature on a
path inside the session. A program that merely names a session file is left alone. Never stop Turnlilt by name.

Only one session can run per user, across all worktrees. A second one exits 2 at once.

## Helpers

```sh
apps/macos/scripts/verify.sh faults                       # every planted fault
apps/macos/scripts/verify.sh faults hidden-write-error    # one fault
apps/macos/scripts/verify.sh faults launch @unlocked      # every fault of a journey or group
apps/macos/scripts/verify.sh faults build core app        # every fault of the build and tests
apps/macos/scripts/verify.sh faults - < list.txt          # the faults that a file or pipe names
apps/macos/scripts/verify.sh faults --until 2026-01-31T05:30:00Z   # start no other fault after this time
apps/macos/scripts/verify.sh self-test                    # the harness itself, after build
```

A merge needs only the faults of what the change touches, and a sample for shared code. `node scripts/merge-gate.mjs faults`
prints them, and leaves out those with a result that still counts when you name earlier runs with `--faults <manifest>`.
Pipe the list to `faults -`. It prints nothing when no fault is left, and `faults -` then ends with 64 and runs nothing.
After a deadline, `notRun` in the manifest names the
faults that are left. See [which faults a change needs](../../../docs/verification.md#which-faults-a-change-needs) and
[the night run](../../../docs/verification.md#the-night-run).

`faults` works in a disposable copy of the source. It first runs the journeys or tests there without a fault, and they must
pass. Then it plants each fault in turn, requires the journey or suite to fail at the named check, and restores the copy. In a
suite, the `test` that the fault names in `faults.json` must be among those that failed. A patch that no longer applies
exits 2. Update that patch to break the same behavior in the new source.

To be fast, these builds leave out link-time optimization and reuse what earlier builds left, also the ones without a fault.
Only `ring-memory` keeps the optimization of a release, because its fault does not show without it. So `faults` proves
that the checks notice a fault, and only `run` proves the app as it ships. After the last fault, the restored source must
give the same program as before the first one, or the command exits 2.

`self-test` starts look-alike processes and requires cleanup to stop ours and leave the others. It also requires blank
captures to be rejected, test output to be counted correctly and every fault to apply to the current source. Run it after
you change the runner.

Adapted from the pstack `create-verification-skill`; see [NOTICE.md](NOTICE.md).
