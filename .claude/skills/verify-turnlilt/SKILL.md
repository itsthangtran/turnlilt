---
name: verify-turnlilt
description: Prove a Turnlilt Mac app change through the real menu, panel and Settings, on the signed app with a temporary profile, and save evidence. Use for a change to recording, storing, deleting, permissions or the visibility of the panel, before a build goes to the owner, for work on the interface, and for "/verify-turnlilt", "verify the app" or "run the journeys".
---

# verify-turnlilt

Turnlilt is a menu bar app. `apps/macos/scripts/verify.sh` builds and signs it with a small driver app, Turnlilt Verify.
The driver uses the real menu, panel and Settings and reports what they show. Every command runs from the repository
root. Read the [feature map](features/README.md) for what is covered, and the
[verification guide](../../../docs/verification.md#what-a-change-needs) for what a change needs.

**Limits.** Turnlilt Verify may control Turnlilt only. Never ask for wider access and never open System Settings. Keep its
bundle ID, name and signing identity, or the permission is lost. Capture Turnlilt windows only, never a display. Raw
evidence stays in `.evidence/`, which Git ignores.

## Launch

```sh
apps/macos/scripts/verify.sh build               # build and sign both apps
apps/macos/scripts/verify.sh run core-journeys   # build, then run the 15 journeys that protect the user's data and privacy
apps/macos/scripts/verify.sh run launch quit     # build, then run the named journeys
apps/macos/scripts/verify.sh run                 # build, then run every journey
apps/macos/scripts/verify.sh run @any-screen     # build, then run what works behind the lock
apps/macos/scripts/verify.sh run @unlocked       # build, then run what needs an unlocked screen
```

`run` repeats no test and no lint of the hosted jobs, so it proves nothing about them.

Every build starts without earlier products of our own code, because Cargo would accept a restored file with an old time.
Builds and tests get only `PATH`, `HOME`, `USER`, `LOGNAME`, `TMPDIR` and `LANG` from your shell. Rust must have the version
in `rust-toolchain.toml`. The manifest records the Xcode version, which the repository does not pin.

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
| 1 | The build or a journey failed, or a planted fault was missed. |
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
2. Break the behavior by hand once and see the journey fail. Keep that as a planted fault only when the journey protects
   words, recordings or privacy: a patch in `apps/macos/Verify/patches/` and a line in `FAULTS` that names the check it must fail.
3. Update the feature map. Give the journey `core: true` only when `docs/verification.md` names it one of the core journeys.

`launch` requires that no window is open.

Never weaken a check or repeat a failed run to get a pass. Report the failure with its check name.

## Evidence

Each run writes `.evidence/<commit>/<run-id>/`:

- `manifest.json` has the kind, commit, `cleanTree`, tool versions, screen lock state, outcomes and timings. It holds no
  paths, user names or signing data.
- `<journey>/journey.json` has every check, state and stored row.
- `<journey>/<step>-<name>.png` shows the open menu, the panel, the warning or Settings. A blank capture stops the run with
  exit code 2.
- `build.log`, and in a round of faults the log of each suite, contain machine paths.

A proof for a commit needs `kind: "run"`, `outcome: "pass"` and `cleanTree: true` at that commit, with all 15 core journeys
in `journeys`. A `faults` manifest is never a proof of the app. If `environment.screen` is `changed`, the screen was locked or
unlocked during the run, and the unlocked journeys count as not run.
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
apps/macos/scripts/verify.sh faults no-backup             # one fault
apps/macos/scripts/verify.sh faults launch @unlocked      # every fault of a journey or group
apps/macos/scripts/verify.sh faults speech app            # every fault of these test suites
apps/macos/scripts/verify.sh self-test                    # the harness itself, after build
```

`faults` works in a disposable copy of the source. It first runs the journeys or tests there without a fault, and they must
pass. Then it plants each fault in turn, requires the journey or suite to fail at the named check, and restores the copy. A
patch that no longer applies exits 2. Update that patch to break the same behavior in the new source. A fault of a suite
names the line that must come, such as the one of the test that must fail: another failed test does not count.

To be fast, these builds leave out link-time optimization and reuse what earlier builds left, also the ones without a fault.
So `faults` proves that the checks notice a fault, and only `run` proves the app as it ships. After the last fault, the restored source must
give the same program as before the first one, or the command exits 2.

`self-test` starts look-alike processes and requires cleanup to stop ours and leave the others. It also requires blank
captures to be rejected and every fault to apply to the current source. Run it after
you change the runner.

Adapted from the pstack `create-verification-skill`; see [NOTICE.md](NOTICE.md).
