---
name: verify-turnlilt
description: Prove a Turnlilt Mac app change through the real status menu, on the signed app with a temporary profile, and save evidence. Use before calling a change to apps/macos or core done, for "/verify-turnlilt", "verify the app", "run the journeys", or to check another session's exact commit. Covers the menu bar app only; core tests run with cargo.
---

# verify-turnlilt

Turnlilt is a menu bar app. `apps/macos/scripts/verify.sh` builds and signs it with a small driver app, Turnlilt Verify.
The driver opens the real menu, chooses items and reports what the menu shows. Every command runs from the repository
root. Read the [feature map](features/README.md) for what is covered.

**Limits.** Turnlilt Verify may control Turnlilt only. Never ask for wider access and never open System Settings. Keep its
bundle ID, name and signing identity, or the permission is lost. Capture Turnlilt windows only, never a display. Raw
evidence stays in `.evidence/`, which Git ignores.

## Launch

```sh
apps/macos/scripts/verify.sh build               # build and sign both apps
apps/macos/scripts/verify.sh run                 # build, then run every journey
apps/macos/scripts/verify.sh run toggle quit     # build, then run the named journeys
```

`run` needs no setup. It starts Turnlilt with an empty temporary profile and treats it as ready when the preference is
usable or the menu shows a problem. It works while the screen is locked. The Mac must have one Apple Development
identity; with several, set `TURNLILT_SIGN_IDENTITY` to the certificate SHA-1. Never print that value.

| Exit code | Meaning |
| --- | --- |
| 0 | Every requested check passed. |
| 1 | A journey failed, or a planted fault was missed. |
| 2 | The environment stopped the run. This is never a pass. |
| 64 | Wrong command or name. |
| 129, 130, 143 | A signal interrupted the run. |

## Doctor

```sh
apps/macos/scripts/verify.sh doctor
```

Run it first when anything looks wrong. It changes neither the apps nor the source, and exits 2 when it finds a missing
identity, another running Turnlilt, a missing or stale build, a wrong signature, a missing permission, a second session
or files from a killed run. It also says whether the screen is locked. On a fresh checkout, run `build` before it.

Doctor sees that the driver holds a permission. Only a journey proves that the permission covers Turnlilt: the first step
exits 2 when macOS refuses.

If another Turnlilt is running, it may belong to the user. Ask them to quit it. Never stop it yourself.

## Drive

Journeys are in `apps/macos/Verify/journeys.mjs`. Each one is a list of steps and checks with stable names. List them with:

```sh
apps/macos/scripts/verify.sh list
```

The driver runs one step per launch: `inspect` opens and closes the menu, `toggle` chooses **Keep Suggestions Floating**,
and `quit` chooses **Quit Turnlilt**. It finds items by title. When a title or message changes in the app, change it in
`journeys.mjs` and, for the two actions, in `apps/macos/Verify/TurnliltVerify.swift`.

To cover a new behavior:

1. Add a journey that acts through the menu, then checks the menu and the side effect.
2. Add a fault that breaks the behavior: a patch in `apps/macos/Verify/patches/` and a line in `FAULTS` that names the
   check it must fail. Every journey needs at least one, and `self-test` rejects a journey without one.
3. Run `apps/macos/scripts/verify.sh faults <fault>` and see it caught.
4. Update the feature map.

`launch` requires that no window is open. When a feature adds one, pass its title to `checkWindows` in the journeys that
show it.

Never weaken a check or repeat a failed run to get a pass. Report the failure with its check name.

## Evidence

Each run writes `.evidence/<commit>/<run-id>/`:

- `manifest.json` has the kind, commit, `cleanTree`, tool versions, screen lock state, outcomes, timings, and the size and
  SHA-256 of every other file. It holds no paths outside the run, user names or signing data.
- `<journey>/journey.json` has every check, menu state and stored row.
- `<journey>/<step>.png` shows the open menu just before the step acts. A blank capture stops the run with exit code 2.
- `build.log` is the build output.

A proof for a commit needs `kind: "run"`, `outcome: "pass"`, `cleanTree: true` and `fullSet: true` at that commit. A
`faults` manifest is never a proof of the app: it runs some journeys only, and has `allFaults` instead of `fullSet`. Name
the lock state from `environment.screen` with the result, because a locked screen proves nothing about an unlocked one.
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
apps/macos/scripts/verify.sh self-test                    # the harness itself, after build
```

`faults` first runs the journeys on the unpatched source, where they must pass. It then builds a disposable copy per fault
and requires the journey to fail at the named check. A patch that no longer applies exits 2. Update that patch to break
the same behavior in the new source.

`self-test` starts look-alike processes and requires cleanup to stop ours and leave the others. It also requires blank
captures to be rejected. Run it after you change the runner.

Adapted from the pstack `create-verification-skill`; see [NOTICE.md](NOTICE.md).
