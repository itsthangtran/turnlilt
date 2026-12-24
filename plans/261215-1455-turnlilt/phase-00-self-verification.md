---
phase: 0
title: "Self-verification"
status: completed
priority: P1
effort: ""
dependencies: []
---

# Sprint 0: Self-verification

**Goal:** an agent can prove a Turnlilt change works, and a change that breaks a written rule cannot merge. Part of the [approved M1 run](plan.md#approved-m1-run). No product behavior changes here.

**Starting point:** a signed probe with bundle ID `com.itsthangtran.turnlilt.verify` can read Turnlilt's menu through the Accessibility API. macOS limits it to Turnlilt, and Finder refuses it. Keep that bundle ID and the Apple Development signature, because the permission belongs to them.

## Work items

Each item is one pull request with its own evidence. A, B and D can run in parallel. C needs B.

- [x] **A · Rules as checks.** Owns `scripts/check-*.mjs`, `.github/workflows/ci.yml`, `.gitignore`, `AGENTS.md` and lint settings.
  - Forbid `unsafe` in the core.
  - Reject network libraries in the core graph and network APIs in the Mac app. M1 sends nothing.
  - Reject Swift code that opens a database or keeps its own preference store. Rust owns durable state.
  - Reject tracked evidence, machine paths and signing identities in files.
  - Check relative links and anchors in tracked Markdown.
  - Every error names the file, the rule and the supported alternative. `--self-test` plants one violation per rule and fails if any is missed.
  - Add a table to `AGENTS.md` that pairs each rule with its check. Remove prose that a check now replaces.
- [x] **B · Verification app.** Owns `apps/macos/Verify/`, `apps/macos/scripts/verify.sh` and `.claude/skills/verify-turnlilt/`.
  - One command builds and signs both apps, starts Turnlilt with a temporary profile, runs named journeys, saves evidence and cleans up only what it started.
  - Journeys use the real menu. They also read the store after the app quits, to confirm the side effect.
  - Capture Turnlilt windows and menus by window ID. Never capture a display.
  - A `doctor` step reports a missing permission, a stale build or a running copy before any journey starts.
  - Write `.evidence/<commit>/<run>/manifest.json` with the commit, clean-tree state, tool versions, journey outcomes and a SHA-256 per file.
  - Refuse to run two UI sessions at once.
  - Seed the feature map with preferences, launch and quit, and profile errors.
- [x] **C · Merge gate.** Owns `scripts/merge-gate.mjs`.
  - Accept a verdict only for a clean tree at the pull request's head commit, with a passing manifest whose hashes still match.
  - Post the `verify/mac-local` status with a sanitized summary. Refuse text that contains a machine path, an email address or a signing identity.
  - Merge only when required checks and the verdict are green at that same commit.
  - Then add `verify/mac-local` to the required checks on `main`.
- [x] **D · Session model.** Owns `formal/`, `scripts/check-formal.mjs` and `.claude/skills/verify-session-model/`.
  - Model Start, Stop, Resume and Switch from the [session lifecycle](../../docs/architecture/session-lifecycle.md), including late device results, repeated actions, failed saves and Stop during a switch.
  - Check at least: one capture at most, no accepted frame after cutoff, B never opens before A is closed and saved, a user Stop cancels a pending start, and a late open is closed.
  - Pin `tla2tools.jar` 1.7.4 by SHA-256 and download it to an ignored directory. The 1.8.0 file is a moving pre-release that is replaced in place, so its hash cannot stay pinned.
  - Each property has a broken variant that the checker must reject. One command runs them all.
  - The coordinator does not exist yet, so the model describes the design. S02 must map each step to Rust code and test that code with generated event orders.
- [x] **E · Correction skill.** Adapt `correct` into `.claude/skills/`. Turn a mistake into a check once it has happened twice.

Skills adapted from [pstack](https://github.com/cursor/plugins/tree/3f7f415a493a0d5d42c8a178469f0146e8e7f6a1/pstack) keep the MIT notice and name that revision.

## Gate

Start S01 only when all of these hold at one commit on `main`:

- [x] The full journey set passes ten times in a row without a retry.
- [x] The verifier rejects every planted app fault: a checkmark set before the core confirms, a preference that is not saved, a hidden write error, and an app that accepts a mismatched core.
- [x] Every rule check and every model property has been shown to fail.
- [x] A pull request without a verdict for its head commit cannot merge.
- [x] No evidence file, machine path or signing identity is tracked, posted or present in CI artifacts. GitHub's generic runner paths (`/Users/runner`, `/home/runner`, `D:\a`) do not identify the owner and are allowed in CI logs.

If the journeys are unreliable or a planted fault is missed, stop and report. Do not weaken the check.

## Record

| Item | Commit | Environment | Outcome | Evidence SHA-256 (first 16) |
| --- | --- | --- | --- | --- |
| Sprint 0 exit | `c250db2` | macOS 27.3 (26C62), Xcode 27.3 (27C47), Swift 6.4.4, Rust 1.100.1, arm64, screen locked | Pass: 10 of 10 consecutive full runs with 8 journeys and 80 checks each. 15 of 15 planted faults caught, each at its named check. Rule checks and model properties shown to fail. Merge without a verdict refused. No private values found. | Run 10 `5cb2c569c2b1ae7a`, faults `0439ea7fe846032e` |

An independent verifier ran this gate. What it left open:

- **Unlocked screen: unverified.** Every run had the screen locked.
- **Mac CI on `main`:** the job got no runner at this commit, so it did not run there. It passed on the identical tree in [#9](https://github.com/itsthangtran/turnlilt/pull/9).
- **Checks without a shipped self-test:** the model property `TypeOK`, the design snapshot, formatting, Clippy and the `unsafe` ban. The verifier planted a violation of each and all were rejected.
- **Merge through the GitHub API:** not tried. The block rests on the branch protection settings and the `BLOCKED` state.
