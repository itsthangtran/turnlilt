#!/usr/bin/env node
// Merge gate (AGENTS.md). Binds a verifier's result to one pull request commit through the commit
// status verify/mac-local, and merges only the commit that status is on. USAGE has the commands.
//
// Every refusal has a code in REFUSALS. The self-test plants each one against a fake GitHub and
// fails for a code without a plant. GitHub text is public, so everything posted passes postable().
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';

import { isPrivate } from './check-repository-rules.mjs';
import { NIGHT_TITLE, Unreadable, faultsBetween, nightLine, readFaults, readNightLine, touchedFaults } from './needed-faults.mjs';

const USAGE = `usage:
  merge-gate.mjs verdict <pr> --result pass --manifest <path> --checks <ids> [--risks <ids>] [--faults <path>]... [--replace-fail] [--dry-run]
  merge-gate.mjs verdict <pr> --result pass --no-app-change <reason> --checks <ids> [--risks <ids>] [--faults <path>]... [--replace-fail] [--dry-run]
  merge-gate.mjs verdict <pr> --result fail --checks <ids> [--manifest <path>] [--dry-run]
  merge-gate.mjs merge <pr> [--dry-run]
  merge-gate.mjs rerun-main [--dry-run]
  merge-gate.mjs faults [--faults <path>]...
  git diff --name-only --no-renames origin/main... | merge-gate.mjs risk
  merge-gate.mjs --self-test

Run the copy of this script that is on main, from an up-to-date main checkout, with a worktree of
the pull request's head commit as the current directory. A pull request cannot bring its own gate.

risk     Prints the risk of the changed files, then why it is high or which journeys it needs.
           high       An independent session verifies: a complete "verify.sh run", the faults that the
                      faults command lists, and the risks it names itself with --risks. Every file
                      that no list here names is high.
           normal     The author may record the verdict, from a run of at least those journeys.
           documents  The author may record the verdict, with --no-app-change.
verdict  Checks the evidence for that risk at the pull request's head commit. A run must be clean and
         passing. --no-app-change is for files that the journeys cannot observe, from a clean checkout
         of the head commit. A change to a check stays high, also without a run.
         It says when no rule names a changed file, and when the last night run missed a fault, did not
         finish, or is older than the last change of shared code on main.
         It posts the commit status verify/mac-local and keeps a record in .evidence/verdicts/ of
         the main checkout, which every worktree shares.
merge    Squashes the exact commit that has a passing verdict and green required checks. It checks
         the evidence again, so keep the worktree that holds it until the merge.
faults   Prints the planted faults that the commit of the current directory still needs, compared with
         origin/main, so fetch first. Give it earlier results with --faults, and it leaves out those that
         still count. Pipe the list to "verify.sh faults -".
rerun-main
         Reruns the hosted macOS jobs of main when GitHub gave one of them no runner. GitHub gives
         up after about 15 minutes, so run it some time after a merge.

docs/verification.md has the rules for each risk and for the hosted macOS jobs.

--checks        Comma-separated IDs of what the verifier checked: letters, digits, dots and hyphens.
                With a manifest, "journeys" is enough for the full set. A pass must include
                "checks-changed" when the pull request changes scripts/, formal/, .github/workflows/,
                apps/macos/Verify/ or verify.sh. It says that the verifier reviewed those changes
                and that they weaken no check. "fixes-main" allows a merge while main is red.
--risks         Comma-separated IDs of the risks that the review tested, such as late-words-lost. A pass of
                high risk needs them.
--faults        The manifest of a "verify.sh faults" run, of this commit or an earlier one. Name every run
                that counts, also one that missed a fault. A pass of high risk needs a caught result for
                each fault that the change needs. An earlier result counts while the changes since then
                do not need the fault again. scripts/needed-faults.mjs has the rule for both. A result
                for a fault of a suite counts only with the names of the tests that failed.
--replace-fail  Needed for a pass on a commit that has a fail. It says that the verifier resolved the
                reason for the fail, which a journey run may not cover. With a manifest, the run
                must also have finished after the fail.
--dry-run       Checks everything, but posts, records and merges nothing.

The author and the verifier use one GitHub account, so the status binds a result to a commit and its
evidence. It does not prove who verified. It names the risk, so a pass without a reviewer is visible.

A new manifest version needs two pull requests, because main's gate judges both. First teach this
script to accept the new version as well as the old one. After that merges, change verify.mjs.

Exit codes: 0 done, 1 refused or stopped, 64 wrong usage.`;

const CONTEXT = 'verify/mac-local';
const BASE = 'main';
const CHECKS_CHANGED = 'checks-changed';
const FIXES_MAIN = 'fixes-main';
// Job names in ci.yml. main has no result under a new name, and a missing result refuses every merge.
// So to rename a job, first merge a gate that accepts both names, at the head and on main. Then
// rename the job and remove the old name here. Merges wait until main has a result under the new one.
const MACOS_JOBS = ['Core (macos-26)', 'Mac build and tests'];
const MACOS_LABEL = 'macos-26';
const SUITE_LIST = 'apps/macos/Verify/suites.json';
const MACOS_SUITES = { build: 'command', core: 'test', app: 'test' }; // What the two macOS jobs always run.
const GATE_FILES = ['merge-gate.mjs', 'check-repository-rules.mjs', 'needed-faults.mjs'];
const REPOSITORY = path.join(import.meta.dirname, '..');
const DESCRIPTION_LIMIT = 140; // GitHub rejects longer status descriptions.

// Only people read these. docs/verification.md sets the rules for a merge, so it is not one of them.
const DOCUMENTS = /^(?:docs\/(?!verification\.md$)|plans\/|README\.md$)/;
const INSTRUCTIONS = /(?:^|\/)(?:\.|agents|claude)/i; // Agents follow these, in any folder.

// Files with nothing but texts, colors and sizes, each with the journeys that show them. Name every
// file: a pattern would also match a file that nobody has judged. A file that decides anything is high,
// also what to say about a recording or which button Return presses. The self-test refuses some of those.
const NORMAL = {
  'apps/turnlilt/src/messages.rs': ['migration-failure', 'profile-unusable', 'profile-unreadable', 'profile-in-use',
    'shortcut-conflict', 'shortcut-change', 'write-failure', 'position-write-failure'],
  'apps/turnlilt/src/note_samples.rs': ['read-the-note'], // only for tests
  'apps/turnlilt/src/theme.rs': ['first-placement', 'panel-grows', 'panel-controls', 'captions-readable', 'captions-history', 'captions-look', 'read-the-note',
    'shortcut-change', 'write-failure', 'sharing-warning', 'leave-meeting', 'profile-unusable'],
};

/** The risk of a change: `high` for any file that nobody has named, and for no files at all. */
function riskOf(paths) {
  const isDocument = (file) => DOCUMENTS.test(file) && !INSTRUCTIONS.test(file);
  const unnamed = paths.find((file) => !isDocument(file) && !Object.hasOwn(NORMAL, file));
  if (unnamed !== undefined || !paths.length) return { risk: 'high', because: unnamed ?? 'no files' };
  const journeys = [...new Set(paths.flatMap((file) => (Object.hasOwn(NORMAL, file) ? NORMAL[file] : [])))];
  return { risk: journeys.length ? 'normal' : 'documents', journeys };
}

// Paths that cannot change what the app journeys see. Anything else needs a journey run. Never add
// .gitignore: it decides what counts as a clean tree. Remove an entry if the app build starts to read it.
const NOT_OBSERVABLE = [
  /^(?:docs|plans|formal|scripts)\//,
  /^\.claude\/skills\//,
  /^\.github\/workflows\//,
  /^(?:AGENTS|CLAUDE|README)\.md$/,
];

// What decides whether a change passes. A pull request that weakens it is judged by the weaker version.
const CHECKS = /^(?:(?:scripts|formal|\.github\/workflows|apps\/macos\/Verify)\/|apps\/macos\/scripts\/verify\.sh$)/;

const REFUSALS = {
  'not-open': 'the pull request is not open',
  'wrong-base': `the pull request does not target ${BASE}; retarget it first`,
  'not-from-main': `this script or one that it reads differs from ${BASE}; run the copy in an up-to-date ${BASE} checkout`,
  'manifest-unreadable': 'the manifest is missing or is not a version 3 verify.sh manifest',
  'machine-unknown': 'the manifest does not name its machine as mac or guest; run the verify.sh of an up-to-date branch',
  'stale-head': 'the manifest is for another commit; run verify.sh at the pull request head',
  'wrong-kind': 'the manifest is not from "verify.sh run", or that of --faults not from "verify.sh faults"',
  'failed-run': 'the run or one of its journeys did not pass, or the run of the faults did not finish',
  'dirty-tree': 'the run did not start from a clean tree',
  'partial-set': 'the run did not cover every journey that this change needs; run verify.sh run without names, or see the risk command',
  'suites-invalid': `${SUITE_LIST} must give each suite the kind test or command and a log, and list the build, the core tests and the app tests`,
  'suite-unknown': `the manifest has a result for a suite that ${SUITE_LIST} at the head commit does not list`,
  'results-unproven': 'the manifest does not show every listed suite passing, with tests run and none failed or skipped',
  'faults-unreadable': 'the lists of faults, suites and journeys at the head commit do not fit together; run verify.sh self-test',
  'faults-missing': 'no result counts for a planted fault that this change needs; run what the faults command lists',
  'fault-missed': 'a planted fault that this change needs was missed, and no later change needs it again; make its check stronger',
  'commit-unknown': 'the commit of a faults run is not in this repository, so what changed since is unknown',
  'risk-unnamed': 'a pass of high risk names the risks that the review tested; add --risks',
  'missing-file': 'an evidence file is missing',
  'outside-evidence': 'an evidence path leaves the run directory',
  'tampered-evidence': 'an evidence file no longer matches its recorded size and SHA-256',
  'files-incomplete': 'GitHub did not list every changed file',
  'app-change': 'the journeys may observe this change; verify it with a manifest',
  'checks-unreviewed': `this changes a check; review that it weakens nothing, then add ${CHECKS_CHANGED} to --checks`,
  'fail-stands': 'a fail stands on this commit; resolve it, then add --replace-fail, with a manifest only for a run that finished after the fail',
  'wrong-checkout': 'this is not a clean checkout of the pull request head commit',
  'private-text': 'the text holds a machine path, an email address or a signing identity',
  'raw-text': 'the text has several lines or control characters; post one sanitized line',
  'long-text': `the status text is over ${DESCRIPTION_LIMIT} characters; name fewer checks or shorten the reason`,
  'not-owner': 'the repository owner did not write this pull request',
  'no-verdict': 'there is no readable verdict record for this pull request',
  'head-moved': 'the head commit changed after the verdict; verify the new commit',
  'verdict-failed': 'the latest verdict is a fail',
  'status-mismatch': `the posted ${CONTEXT} status is missing or does not match the local record`,
  'check-missing': `a check that ${BASE} requires has not reported on this commit, or ${BASE} requires none`,
  'check-not-green': `a check that ${BASE} requires is not green on this commit`,
  'macos-missing': 'a hosted macOS job does not exist for this commit; if it was renamed, update this script first',
  'macos-running': 'a hosted macOS job is running; wait for its result',
  'macos-failed': 'a hosted macOS job failed, or was cancelled after it got a runner',
  'macos-ambiguous': `a hosted macOS job appears twice in one attempt or does not run on ${MACOS_LABEL}; fix ci.yml`,
  'macos-failed-before': 'a hosted macOS job got no runner, and its newest result in an earlier run of this pull request is a failure; only a hosted success clears it',
  'runs-incomplete': 'GitHub did not list every CI run or job; try again',
  'macos-unproven': 'GitHub gave a hosted macOS job no runner; rerun the job, or use the manifest of a complete run',
  'main-red': `the newest hosted macOS result on ${BASE} is a failure; only a fix may merge, with ${FIXES_MAIN} in --checks and both macOS jobs green`,
  'main-unknown': `no recent CI run on ${BASE} has a result for a hosted macOS job`,
  'commits-incomplete': 'GitHub did not list every commit, so the merge message cannot be checked',
};

class Refusal extends Error {
  constructor(code, detail) {
    super(`${code}: ${REFUSALS[code]}${detail ? ` (${detail})` : ''}`);
    this.code = code;
  }
}
class UsageError extends Error {}

const refuse = (code, detail) => { throw new Refusal(code, detail); };
const sha256 = (data) => createHash('sha256').update(data).digest('hex');

/** Returns text that may be published. The refusal never repeats the text. */
function postable(text, { multiline = false } = {}) {
  if (isPrivate(text)) refuse('private-text');
  if (!multiline && /[\p{Cc}\u2028\u2029]/u.test(text)) refuse('raw-text');
  return text;
}

// --- GitHub. `io.gh` runs gh with these arguments and returns its output.

const get = (io, url) => JSON.parse(io.gh(['api', url]));
const getPages = (io, url) => JSON.parse(io.gh(['api', '--paginate', '--slurp', `${url}${url.includes('?') ? '&' : '?'}per_page=100`]));

function readRepository(io) {
  const repo = get(io, 'repos/{owner}/{repo}');
  return { repo, api: `repos/${repo.full_name}` };
}

function readPullRequest(io, number) {
  const { repo, api } = readRepository(io);
  const pr = get(io, `${api}/pulls/${number}`);
  if (pr.state !== 'open') refuse('not-open');
  requireMainCopy(io, api);
  return { number, api, repo: repo.full_name, ownerId: repo.owner.id, owner: repo.owner.login, data: pr, head: pr.head.sha };
}

/** The hash Git gives this file's content. */
function blobHash(file) {
  const data = fs.readFileSync(file);
  return createHash('sha1').update(`blob ${data.length}\0`).update(data).digest('hex');
}

/** Requires that the running gate is the one on main, so a pull request cannot loosen its own gate. */
function requireMainCopy(io, api) {
  const onMain = new Map(get(io, `${api}/git/trees/${BASE}:scripts`).tree.map(({ path: name, sha }) => [name, sha]));
  const changed = GATE_FILES.find((name) => onMain.get(name) !== blobHash(path.join(import.meta.dirname, name)));
  if (changed) refuse('not-from-main', changed);
}

const verdictStatus = (statuses) => statuses.find(({ context }) => context === CONTEXT);
const readStatuses = (io, pr) => getPages(io, `${pr.api}/commits/${pr.head}/status`).flatMap((page) => page.statuses);

/** The changed files with their risk. A rename counts at both paths. */
function readChange(io, pr) {
  // The changed files depend on the base, and the status stays on the commit if the base changes.
  if (pr.data.base.ref !== BASE) refuse('wrong-base');
  const files = getPages(io, `${pr.api}/pulls/${pr.number}/files`).flat();
  if (files.length === 0 || files.length !== pr.data.changed_files) refuse('files-incomplete');
  const paths = files.flatMap((file) => [file.filename, file.previous_filename ?? file.filename]);
  return { paths, ...riskOf(paths) };
}

/** Requires that this kind of verdict covers every changed file. */
function requireCoveredFiles({ paths }, { manifestSha256, checks }) {
  const observable = !manifestSha256 && paths.find((file) => !NOT_OBSERVABLE.some((pattern) => pattern.test(file)));
  if (observable) refuse('app-change', observable);
  const check = !checks.includes(CHECKS_CHANGED) && paths.find((file) => CHECKS.test(file));
  if (check) refuse('checks-unreviewed', check);
}

// --- Verdict

/** Reads the manifest once, so its hash and its checked content are the same bytes. */
function readManifest(file) {
  let bytes, manifest;
  try {
    bytes = fs.readFileSync(file);
    manifest = JSON.parse(bytes);
  } catch {
    // Refused below, like a manifest of another version.
  }
  const { screen, machine } = manifest?.environment ?? {};
  if (manifest?.schemaVersion !== 3 || (screen !== undefined && !/^[a-z]{1,10}$/.test(screen))) refuse('manifest-unreadable');
  if (!['mac', 'guest'].includes(machine)) refuse('machine-unknown');
  return { manifest, screen, machine, file: fs.realpathSync(file), hash: sha256(bytes) };
}

/** Requires that every listed file is there and has not changed since the run. */
function requireFiles({ manifest: { files }, file: manifestFile }) {
  const dir = path.dirname(manifestFile);
  for (const { path: name, bytes, sha256: hash } of files) {
    const file = path.resolve(dir, name);
    if (name.startsWith('..') || path.relative(dir, file) !== name) refuse('outside-evidence');
    if (!fs.existsSync(file)) refuse('missing-file', name);
    if (fs.realpathSync(file) !== file) refuse('outside-evidence', name); // a symlink
    const data = fs.readFileSync(file);
    if (data.length !== bytes || sha256(data) !== hash) refuse('tampered-evidence', name);
  }
}

/** Requires a passing run with every journey that this risk needs, and evidence that has not changed since. */
function requireProof(io, pr, proof, change) {
  const { manifest } = proof;
  if (manifest.kind !== 'run') refuse('wrong-kind');
  if (manifest.outcome !== 'pass') refuse('failed-run');
  if (manifest.cleanTree !== true) refuse('dirty-tree');
  const { journeys, files } = manifest;
  if (!Array.isArray(journeys) || journeys.length === 0) refuse('partial-set');
  if (manifest.fullSet !== true) {
    if (change.risk === 'high') refuse('partial-set', `high risk because of ${change.because}`);
    const missing = change.journeys.find((id) => !journeys.some((journey) => journey.id === id));
    if (missing) refuse('partial-set', missing);
  }
  if (journeys.some((journey) => journey.outcome !== 'pass')) refuse('failed-run');
  if (!Array.isArray(files)) refuse('manifest-unreadable');
  for (const { id } of journeys) {
    if (!files.some((file) => file.path === `${id}/journey.json`)) refuse('missing-file', `${id}/journey.json is not listed`);
  }
  if (manifest.fullSet === true) {
    requireResults(manifest, readSuites(io, pr));
  }
  requireFiles(proof);
}

/**
 * Reads the manifest of a run of planted faults. A run that missed some still proves the others. One that
 * did not finish proves nothing, because its last step shows that no fault reached the next.
 */
function readFaultRun(file) {
  const proof = readManifest(file);
  const { kind, outcome, cleanTree, commit, faults = [], files } = proof.manifest;
  if (kind !== 'faults') refuse('wrong-kind');
  if (!['pass', 'fail'].includes(outcome)) refuse('failed-run', outcome === 'interrupted' ? outcome : undefined);
  if (cleanTree !== true) refuse('dirty-tree');
  if (!/^[0-9a-f]{40}$/.test(commit) || !Array.isArray(faults) || !Array.isArray(files)) refuse('manifest-unreadable');
  const bare = faults.find(({ id }) => !files.some((listed) => listed.path.startsWith(`${id}/`)));
  if (bare) refuse('missing-file', `nothing is listed for ${bare.id}`);
  requireFiles(proof);
  return proof;
}

/**
 * The planted faults of the commit `to`, by what a change since `from` needs: `run` at this commit, `reused`
 * from an earlier one, `missing`, or left for the `night`. `unnamed` has the changed files without a rule.
 * A fault that is needed only for the sample is left for the night when another needed fault runs at this
 * commit and proves the same: that the same journey, or the same check of the same suite, can still fail.
 */
function judgeFaults(io, from, to, faultRuns) {
  const { all, touched } = faultsBetween(io.git);
  let list, needed, onlySample, unnamed;
  try {
    list = all(to);
    ({ ids: needed, onlySample, unnamed } = touched(from, to));
  } catch (error) {
    if (error instanceof Unreadable) refuse('faults-unreadable', error.message);
    throw error;
  }
  const results = faultRuns.flatMap(({ manifest: { commit, faults = [] } }) => {
    try {
      io.git(['cat-file', '-e', `${commit}^{commit}`]);
    } catch {
      refuse('commit-unknown', commit.slice(0, 7));
    }
    const outdated = new Set(touched(commit, to).ids);
    return faults.filter(({ id }) => !outdated.has(id)).map((fault) => ({ ...fault, commit }));
  });
  // Judged again by the list at `to`, also when the run called the fault caught.
  const isCaught = ({ id, outcome, failedCheck, failedTests }) => {
    const { check, test } = list.get(id);
    return outcome === 'caught' && failedCheck === check && (!test || failedTests.includes(test));
  };
  // A run from before the names were recorded can have called a fault caught because of another test.
  const isUnnamed = ({ id, outcome, failedTests }) => outcome === 'caught' && list.get(id).suite && !Array.isArray(failedTests);
  const counting = results.filter((result) => needed.includes(result.id) && !isUnnamed(result));
  const missed = counting.find((result) => !isCaught(result));
  if (missed) refuse('fault-missed', [missed.id, ...missed.failedTests?.length ? ['but these tests failed:', ...missed.failedTests.slice(0, 3)] : []].join(' '));
  const caught = (id) => counting.filter((result) => result.id === id);
  const isRun = (id) => caught(id).some(({ commit }) => commit === to);
  const isMissing = (id) => !caught(id).length;
  const proves = (id) => {
    const { suite, journey, check, stale } = list.get(id);
    return JSON.stringify(suite ? { suite, check, stale } : { journey });
  };
  // A reused result does not count here: it says nothing about the shared code of this commit.
  const proven = new Set(needed.filter((id) => !onlySample.includes(id) && (isRun(id) || isMissing(id))).map(proves));
  const isLeftOut = (id) => !needed.includes(id) || (isMissing(id) && onlySample.includes(id) && proven.has(proves(id)));
  return {
    run: needed.filter(isRun),
    reused: needed.filter((id) => !isRun(id) && caught(id).length),
    missing: needed.filter((id) => isMissing(id) && !isLeftOut(id)),
    night: [...list.keys()].filter(isLeftOut),
    unnamed,
  };
}

/** The commit of main that this pull request builds on. */
const mergeBase = (io, pr) => get(io, `${pr.api}/compare/${BASE}...${pr.head}`).merge_base_commit.sha;

/**
 * What the night run leaves unproven on the commit `base` of main, or null. It refuses nothing: a merge may
 * wait for the night, but a night that found something or did not run must not go unnoticed. Only an issue
 * of the owner counts, because anybody can open one.
 */
function nightNote(io, api, login, base) {
  const issue = getPages(io, `${api}/issues?state=all&creator=${encodeURIComponent(login)}`).flat()
    .find(({ title, user, pull_request: isPull }) => title === NIGHT_TITLE && user.login === login && !isPull);
  const last = readNightLine(issue?.body);
  if (!last) return 'no finished run is reported yet';
  const at = `the last run, at ${last.commit.slice(0, 7)},`;
  const notes = [];
  if (last.missed.length) notes.push(`${at} missed ${last.missed.join(' ')}`);
  else if (last.failed) notes.push(`${at} failed without a planted fault`);
  if (last.left) notes.push(`${at} left ${last.left} faults`);
  try {
    const { shared } = faultsBetween(io.git).touched(last.commit, base);
    if (shared.length) notes.push(`since ${at} shared code has changed on ${BASE}: ${shared.slice(0, 3).join(' ')}${shared.length > 3 ? ' …' : ''}`);
  } catch {
    notes.push(`since ${at} something has changed on ${BASE} that cannot be read here`);
  }
  return notes.join('; ') || null;
}

/** Requires a result that counts for each fault that this pull request needs. */
function requireFaults(io, pr, faultRuns) {
  const { missing, ...judged } = judgeFaults(io, mergeBase(io, pr), pr.head, faultRuns);
  if (missing.length) refuse('faults-missing', `${missing.length}: ${missing.slice(0, 5).join(' ')}${missing.length > 5 ? ' …' : ''}`);
  return judged;
}

/** The suites that the runner lists at this commit. */
function readSuites(io, pr) {
  const { type, content } = get(io, `${pr.api}/contents/${SUITE_LIST}?ref=${pr.head}`);
  if (type !== 'file') refuse('suites-invalid', type);
  return parseSuites(Buffer.from(content, 'base64').toString('utf8'));
}

function parseSuites(text) {
  let suites;
  try {
    suites = JSON.parse(text) ?? {};
  } catch {
    refuse('suites-invalid', 'not JSON');
  }
  for (const [id, suite] of Object.entries(suites)) {
    if (!/^[a-z][a-z0-9-]*$/.test(id) || !['test', 'command'].includes(suite?.kind) || typeof suite.log !== 'string') refuse('suites-invalid', id);
  }
  for (const [id, kind] of Object.entries(MACOS_SUITES)) {
    if (!Object.hasOwn(suites, id) || suites[id].kind !== kind) refuse('suites-invalid', id);
  }
  return suites;
}

/** Requires the test and build results that can stand in for a hosted macOS job. */
function requireResults({ results, files }, suites) {
  const unknown = Object.keys(results ?? {}).find((id) => !Object.hasOwn(suites, id));
  if (unknown) refuse('suite-unknown', unknown);
  for (const [id, { kind }] of Object.entries(suites)) {
    const result = results?.[id];
    if (result?.outcome !== 'pass') refuse('results-unproven', id);
    const { passed, failed, skipped } = result;
    const counted = Number.isInteger(passed) && passed > 0 && failed === 0 && skipped === 0;
    const uncounted = [passed, failed, skipped].every((count) => count === undefined);
    if (!(kind === 'test' ? counted : uncounted)) refuse('results-unproven', `${id} counts`);
    if (!files.some((file) => file.path === result.log && file.bytes > 0)) refuse('missing-file', `the ${id} log is not listed or is empty`);
  }
}

/** The status for a record. merge derives it again, so a changed record or status does not match. A long one is refused, never cut. */
function statusFor({ result, risk, manifestSha256, machine, screen, noAppChange, faults, checks }) {
  const description = postable([
    result,
    ...(risk ? [risk === 'documents' ? 'documents only' : `${risk} risk`] : []),
    ...(manifestSha256 ? [`manifest ${manifestSha256.slice(0, 16)}`] : []),
    ...(machine === 'guest' ? ['in a macOS guest'] : []),
    ...(screen ? [`screen ${screen}`] : []),
    ...(noAppChange ? [`no app change (${noAppChange})`] : []),
    ...(faults ? [`faults ${faults.run.length}+${faults.reused.length}`, `${faults.night.length} at night`] : []),
    `checks ${checks.join(' ')}`,
  ].join(', '));
  if (description.length > DESCRIPTION_LIMIT) refuse('long-text');
  return { state: result === 'pass' ? 'success' : 'failure', context: CONTEXT, description };
}

const FAULT_TEXT = {
  run: 'Faults run at this commit', reused: 'Faults reused from earlier commits', night: 'Faults left for the night', unnamed: 'Changed files that no rule names',
};

const verdictsDir = (io) => path.join(io.root, '.evidence/verdicts');
const recordFile = (io, number) => path.join(verdictsDir(io), `pr-${number}.json`);

function readRecord(io, number) {
  try {
    const record = JSON.parse(fs.readFileSync(recordFile(io, number), 'utf8'));
    if (record.schemaVersion === 1 && record.pr === number && Array.isArray(record.checks)) return record;
  } catch {
    // Handled like a record of another shape.
  }
  return undefined;
}

/** An older pass must not hide a newer fail, whichever session recorded or posted it. */
function requireNoStandingFail(io, pr, { proof, replaceFail }) {
  const record = readRecord(io, pr.number);
  const posted = verdictStatus(readStatuses(io, pr));
  const fails = [
    ...(record?.commit === pr.head && record.result !== 'pass' ? [record.recordedAt] : []),
    ...(posted && posted.state !== 'success' ? [posted.created_at] : []),
  ];
  const finishedAfter = (time) => !proof || Date.parse(proof.manifest.finishedAt) > Date.parse(time);
  if (fails.length && !(replaceFail && fails.every(finishedAfter))) refuse('fail-stands');
}

function verdict(io, number, { result, manifest: manifestFile, noAppChange, checks, risks, faults: faultFiles, replaceFail, dryRun }) {
  const pr = readPullRequest(io, number);
  const proof = manifestFile && readManifest(manifestFile);
  if (proof && proof.manifest.commit !== pr.head) refuse('stale-head');
  const change = result === 'pass' ? readChange(io, pr) : undefined;
  // Relative to the main checkout, also when the evidence is in another worktree.
  const fromRoot = ({ file }) => path.relative(io.root, file);
  const record = {
    schemaVersion: 1, pr: number, commit: pr.head, result, risk: change?.risk, checks,
    manifest: proof && fromRoot(proof),
    manifestSha256: proof?.hash, machine: proof?.machine, screen: proof?.screen, noAppChange, recordedAt: new Date().toISOString(),
  };
  if (result === 'pass') {
    if (proof) requireProof(io, pr, proof, change);
    requireCoveredFiles(change, record);
    // Without a manifest, the checkout is what ties the verifier's work to this commit.
    if (!proof && (io.git(['rev-parse', 'HEAD']).trim() !== pr.head
      || io.git(['status', '--porcelain', '--untracked-files=all']) !== '')) refuse('wrong-checkout');
    if (change.risk === 'high') {
      if (!risks?.length) refuse('risk-unnamed');
      record.risks = risks;
      const faultRuns = faultFiles.map(readFaultRun);
      record.faults = requireFaults(io, pr, faultRuns);
      record.faultRuns = faultRuns.map((faultRun) => ({ manifest: fromRoot(faultRun), sha256: faultRun.hash }));
    }
    requireNoStandingFail(io, pr, { proof, replaceFail });
    record.night = nightNote(io, pr.api, pr.owner, mergeBase(io, pr)) ?? undefined;
  }
  const status = statusFor(record);
  for (const [kind, ids] of Object.entries(record.faults ?? {})) io.say(`${FAULT_TEXT[kind]}: ${ids.length ? ids.join(' ') : 'none'}`);
  if (record.night) io.say(`Night run: ${record.night}.`);
  if (dryRun) {
    io.say(`Dry run: would post ${status.state} on ${pr.head}: ${status.description}`);
    return;
  }
  // The record goes first: if posting fails, the two differ and merge refuses.
  fs.mkdirSync(verdictsDir(io), { recursive: true });
  fs.writeFileSync(recordFile(io, number), `${JSON.stringify(record, null, 2)}\n`);
  io.gh(['api', '--method', 'POST', `${pr.api}/statuses/${pr.head}`,
    ...Object.entries(status).flatMap(([key, value]) => ['-f', `${key}=${value}`])]);
  io.say(`Posted ${status.state} on ${pr.head}: ${status.description}`);
}

// --- Merge

function requireGreenChecks(io, pr, statuses) {
  const required = get(io, `${pr.api}/branches/${BASE}/protection/required_status_checks`).checks;
  if (!required.length) refuse('check-missing');
  const runs = getPages(io, `${pr.api}/commits/${pr.head}/check-runs`).flatMap((page) => page.check_runs);
  // requireMacosJobs judges the macOS jobs, whether or not GitHub requires them.
  for (const { context, app_id: app } of required.filter((check) => !MACOS_JOBS.includes(check.context))) {
    const fromApp = app > 0; // otherwise any source may report it
    // A rerun replaces the earlier run, so only the newest one counts.
    const run = runs.filter(({ name, app: source }) => name === context && (!fromApp || source.id === app))
      .reduce((newest, next) => (newest && newest.id > next.id ? newest : next), undefined);
    const status = fromApp ? undefined : statuses.find((posted) => posted.context === context);
    if (!run && !status) refuse('check-missing', context);
    if ((run && run.conclusion !== 'success') || (status && status.state !== 'success')) refuse('check-not-green', context);
  }
}

// --- Hosted macOS jobs. The Actions API lists only GitHub Actions jobs, and only of this workflow,
// so no other app or workflow can supply a result under the same name.

const WORKFLOW = 'actions/workflows/ci.yml/runs';
const byNewest = (a, b) => b.id - a.id;

/** Every entry of a list that reports its own length. */
function getAll(io, url, key) {
  const pages = getPages(io, url);
  const entries = pages.flatMap((page) => page[key]);
  if (entries.length !== pages[0].total_count) refuse('runs-incomplete');
  return entries;
}
const readJobs = (io, api, run) => getAll(io, `${api}/actions/runs/${run.id}/jobs?filter=all`, 'jobs');

/** What one attempt of a job says. Anything unknown is a failure. */
function attemptState({ status, conclusion, runner_id: runnerId, runner_name: runnerName, steps, started_at: started, completed_at: completed }) {
  if (status === 'queued') return runnerId || runnerName || steps?.length ? 'running' : 'no-runner';
  if (status !== 'completed') return 'running';
  if (conclusion === 'success') return 'success';
  // How GitHub reports a job that never got a runner. A missing field does not count.
  const hadNone = runnerId === 0 && runnerName === '';
  // A rerun of other jobs copies such a job into the new attempt, which started after the job ended.
  const isCopy = runnerId === null && runnerName === null && Date.parse(completed) < Date.parse(started);
  return conclusion === 'cancelled' && (hadNone || isCopy) && Array.isArray(steps) && steps.length === 0 ? 'no-runner' : 'failed';
}

/**
 * The state of a named job over all its attempts. One without a runner must not hide an earlier failure.
 * A skipped job proves nothing, so it counts as missing. CI skips these for documents.
 */
function jobState(jobs, name) {
  const attempts = jobs.filter((job) => job.name === name && job.conclusion !== 'skipped').sort(byNewest);
  const isOnlyOne = (job) => attempts.filter((other) => other.run_id === job.run_id && other.run_attempt === job.run_attempt).length === 1;
  if (!attempts.every((job) => isOnlyOne(job) && job.labels?.length === 1 && job.labels[0] === MACOS_LABEL)) return 'ambiguous';
  const states = attempts.map(attemptState);
  return states.find((state) => state !== 'no-runner') ?? states[0] ?? 'missing';
}

/**
 * Whether a push cancelled this job: a newer run of the branch was created while the job ran. GitHub
 * can also report a job that hit its time limit as cancelled, and that is a failure.
 */
const wasReplaced = (job, run, newerRuns) => job.conclusion === 'cancelled' && !job.steps?.some((step) => step.conclusion === 'failure')
  && newerRuns.some((newer) => newer.event === run.event
    && Date.parse(newer.created_at) >= Date.parse(job.started_at) && Date.parse(newer.created_at) <= Date.parse(job.completed_at));

/** The newest result of each macOS job in these runs. An unfinished attempt hides neither an earlier attempt nor an older run. */
function newestResults(io, api, runs, { pushesCancel }) {
  const results = new Map();
  for (const [index, run] of runs.entries()) {
    const jobs = readJobs(io, api, run)
      .filter((job) => job.status === 'completed' && !(pushesCancel && wasReplaced(job, run, runs.slice(0, index))));
    for (const name of MACOS_JOBS) {
      const state = jobState(jobs, name);
      if (!results.has(name) && !['missing', 'no-runner'].includes(state)) results.set(name, state === 'success' ? 'success' : 'failed');
    }
    if (results.size === MACOS_JOBS.length) break;
  }
  return results;
}

/**
 * The newest hundred CI runs of main, newest first. A fork can also call its branch main, and the night run
 * has no macOS job.
 */
const readMainRuns = (io, api) => get(io, `${api}/${WORKFLOW}?branch=${BASE}&per_page=100`).workflow_runs
  .filter((run) => !['pull_request', 'schedule'].includes(run.event)).sort(byNewest);

/**
 * The runs of this pull request, newest first, including commits that a force-push removed. GitHub can
 * leave a run's pull request out, so a run of the branch since the pull request opened also counts.
 */
function readBranchRuns(io, pr, headRuns) {
  const { head: { ref, repo }, created_at: opened } = pr.data;
  const runs = getAll(io, `${pr.api}/${WORKFLOW}?branch=${encodeURIComponent(ref)}`, 'workflow_runs');
  if (!headRuns.some(({ id }) => runs.some((run) => run.id === id))) refuse('runs-incomplete');
  return runs.filter((run) => (run.pull_requests?.length
    ? run.pull_requests.some(({ number }) => number === pr.number)
    : (run.head_repository?.id ?? repo.id) === repo.id && !(Date.parse(run.created_at) < Date.parse(opened)))).sort(byNewest);
}

function requireMacosJobs(io, pr, { checks, risk, proof }) {
  const needed = risk === 'documents' ? [] : MACOS_JOBS;
  const runs = getAll(io, `${pr.api}/${WORKFLOW}?head_sha=${pr.head}`, 'workflow_runs');
  const jobs = needed.length ? runs.flatMap((run) => readJobs(io, pr.api, run)) : [];
  // A newer run that skipped the jobs, for example for another base branch, leaves them unproven.
  const newest = jobs.filter((job) => job.run_id === Math.max(...runs.map(({ id }) => id)));
  const states = needed.map((name) => [name, jobState(newest, name) === 'missing' ? 'missing' : jobState(jobs, name)]);
  for (const [name, state] of states) {
    if (state === 'missing') refuse('macos-missing', name);
    if (state === 'ambiguous') refuse('macos-ambiguous', name);
    if (state === 'running') refuse('macos-running', name);
    if (state === 'failed') refuse('macos-failed', name);
  }
  const main = newestResults(io, pr.api, readMainRuns(io, pr.api), { pushesCancel: false });
  const red = MACOS_JOBS.find((name) => main.get(name) === 'failed');
  if (red && !(checks.includes(FIXES_MAIN) && needed.length && states.every(([, state]) => state === 'success'))) refuse('main-red', red);
  const unknown = MACOS_JOBS.find((name) => !main.has(name));
  if (unknown) refuse('main-unknown', unknown);
  const starved = states.filter(([, state]) => state !== 'success').map(([name]) => name);
  if (!starved.length) return;
  // A complete run has the results of every suite, so it stands in for both jobs.
  if (proof?.manifest.fullSet !== true) refuse('macos-unproven', starved[0]);
  const earlier = newestResults(io, pr.api, readBranchRuns(io, pr, runs), { pushesCancel: true });
  for (const name of starved) {
    if (earlier.get(name) === 'failed') refuse('macos-failed-before', name);
    io.say(`${name} got no runner. The local results in the manifest stand in for it.`);
  }
}

function rerunMain(io, { dryRun }) {
  const { api } = readRepository(io);
  requireMainCopy(io, api);
  let run, jobs;
  // A finished run without these jobs was for documents, so the one before it counts.
  for (run of readMainRuns(io, api)) {
    jobs = readJobs(io, api, run);
    if (run.status !== 'completed' || MACOS_JOBS.some((name) => jobState(jobs, name) !== 'missing')) break;
  }
  if (!run) refuse('main-unknown');
  const waiting = MACOS_JOBS.filter((name) => jobState(jobs, name) === 'no-runner');
  if (!waiting.length) io.say(`Nothing to rerun: every macOS job of ${BASE}'s newest CI run got a runner or does not exist.`);
  else if (run.status !== 'completed') io.say(`${BASE}'s newest CI run has not finished. Try again later.`);
  else if (dryRun) io.say(`Dry run: would rerun ${waiting.join(' and ')} on ${run.head_sha}.`);
  else {
    for (const [index, name] of waiting.entries()) {
      const { id } = jobs.filter((job) => job.name === name).sort(byNewest)[0];
      try {
        io.gh(['api', '--method', 'POST', `${api}/actions/jobs/${id}/rerun`]);
      } catch (error) {
        // GitHub may refuse a second rerun in a run that the first one has restarted.
        if (index === 0) throw error;
        io.say(`GitHub did not accept a rerun of ${name} yet. Run rerun-main again when this run has finished.`);
        return;
      }
      io.say(`Requested a rerun of ${name} on ${run.head_sha}.`);
    }
  }
}

/** The squash message, written here so that exactly the checked text is what reaches main. */
function squashMessage(io, pr) {
  const messages = getPages(io, `${pr.api}/pulls/${pr.number}/commits`).flat().map(({ commit }) => commit.message);
  if (messages.length === 0 || messages.length !== pr.data.commits) refuse('commits-incomplete');
  return {
    subject: postable(`${pr.data.title} (#${pr.number})`),
    body: postable(messages.length === 1
      ? messages[0].split('\n').slice(1).join('\n').trim()
      : messages.map((message) => `* ${message}`).join('\n\n'), { multiline: true }),
  };
}

function merge(io, number, { dryRun }) {
  const pr = readPullRequest(io, number);
  if (pr.data.user.id !== pr.ownerId) refuse('not-owner');
  const record = readRecord(io, number) ?? refuse('no-verdict');
  if (record.commit !== pr.head) refuse('head-moved');
  if (record.result !== 'pass') refuse('verdict-failed');
  const statuses = readStatuses(io, pr);
  const posted = verdictStatus(statuses);
  const expected = statusFor(record);
  if (posted?.state !== expected.state || posted.description !== expected.description) refuse('status-mismatch');
  const change = readChange(io, pr);
  if (record.risk !== change.risk) refuse('status-mismatch', 'risk');
  let proof;
  if (record.manifestSha256) {
    proof = readManifest(path.resolve(io.root, record.manifest));
    if (proof.hash !== record.manifestSha256) refuse('tampered-evidence', 'manifest.json');
    // Also refuses the verdict of a gate that did not know the field and so posted nothing about a guest.
    if (proof.machine !== record.machine) refuse('status-mismatch', 'machine');
    requireProof(io, pr, proof, change);
  }
  requireCoveredFiles(change, record);
  if (change.risk === 'high') {
    if (!record.risks?.length) refuse('risk-unnamed');
    const faultRuns = (record.faultRuns ?? []).map(({ manifest, sha256: hash }) => {
      const faultRun = readFaultRun(path.resolve(io.root, manifest));
      if (faultRun.hash !== hash) refuse('tampered-evidence', 'manifest.json of a faults run');
      return faultRun;
    });
    if (JSON.stringify(requireFaults(io, pr, faultRuns)) !== JSON.stringify(record.faults)) refuse('status-mismatch', 'faults');
  }
  requireGreenChecks(io, pr, statuses);
  requireMacosJobs(io, pr, { checks: record.checks, risk: change.risk, proof });
  const { subject, body: message } = squashMessage(io, pr);
  const inGuest = proof?.machine === 'guest';
  const { faults, risks } = record;
  const night = nightNote(io, pr.api, pr.owner, mergeBase(io, pr)); // It may have run since the verdict.
  if (night) io.say(`Night run: ${night}.`);
  const verified = [
    ...(inGuest ? ['Verified in a macOS guest.'] : []),
    ...(faults ? [`Planted faults: ${faults.run.length} run, ${faults.reused.length} reused, ${faults.night.length} left for the night.`] : []),
    ...(faults?.unnamed.length ? [postable(`No rule names these files: ${faults.unnamed.join(' ')}`)] : []),
    ...(night ? [postable(`Night run: ${night}.`)] : []),
    ...(risks ? [postable(`Risks tested: ${risks.join(', ')}.`)] : []),
  ].join('\n');
  const body = `${message}\n\n${verified}`.trim();
  const where = inGuest ? ', verified in a macOS guest' : '';
  if (dryRun) {
    io.say(`Dry run: would squash #${number} at ${pr.head}${where}: ${subject}`);
    return;
  }
  io.gh(['pr', 'merge', String(number), '--repo', pr.repo, '--squash', '--match-head-commit', pr.head,
    '--subject', subject, '--body', body]);
  io.say(`Merged #${number} at ${pr.head}${where}. In about 20 minutes, run: merge-gate.mjs rerun-main`);
}

/** Prints the faults that the commit of this checkout still needs, one in a line, and nothing else. */
function listFaults(io, faultFiles) {
  const head = io.git(['rev-parse', 'HEAD']).trim();
  const base = io.git(['merge-base', `origin/${BASE}`, head]).trim();
  const { risk } = riskOf(io.git(['diff', '--name-only', '--no-renames', '-z', base, head, '--']).split('\0').filter(Boolean));
  if (risk !== 'high') {
    io.note(`${head.slice(0, 7)} has the risk ${risk} and needs no planted fault.`);
    return;
  }
  const { run: done, reused, missing, night, unnamed } = judgeFaults(io, base, head, faultFiles.map(readFaultRun));
  io.note(`${head.slice(0, 7)} still needs ${missing.length} planted faults. ${done.length} ran, ${reused.length} are reused, ${night.length} are left for the night.`);
  if (unnamed.length) io.note(`${FAULT_TEXT.unnamed}: ${unnamed.join(' ')}`);
  for (const id of missing) io.say(id);
}

// --- Commands

const CHECK_ID = /^[A-Za-z0-9][A-Za-z0-9.-]*$/;
const readIds = (text) => text.split(',').map((id) => id.trim());

function run(io, argv) {
  let parsed;
  try {
    parsed = parseArgs({
      args: argv,
      allowPositionals: true,
      options: {
        manifest: { type: 'string' }, result: { type: 'string' }, checks: { type: 'string' },
        risks: { type: 'string' }, faults: { type: 'string', multiple: true, default: [] },
        'no-app-change': { type: 'string' }, 'replace-fail': { type: 'boolean' }, 'dry-run': { type: 'boolean', default: false },
      },
    });
  } catch (error) {
    throw new UsageError(error.message);
  }
  const { manifest, result, checks, risks, faults, 'no-app-change': noAppChange, 'replace-fail': replaceFail, 'dry-run': dryRun } = parsed.values;
  const [command, pr, ...extra] = parsed.positionals;
  const otherOptions = [manifest, result, checks, risks, noAppChange, replaceFail].some((value) => value !== undefined);
  if (command === 'faults') {
    if (pr !== undefined || otherOptions || dryRun) throw new UsageError('faults takes only --faults');
    return listFaults(io, faults);
  }
  const verdictOptions = otherOptions || faults.length > 0;
  if (command === 'rerun-main') {
    if (pr !== undefined || verdictOptions) throw new UsageError('rerun-main takes only --dry-run');
    return rerunMain(io, { dryRun });
  }
  if (!['verdict', 'merge'].includes(command) || !/^[1-9]\d*$/.test(pr ?? '') || extra.length) {
    throw new UsageError('name a command and a pull request number');
  }
  if (command === 'merge') {
    if (verdictOptions) throw new UsageError('merge takes only --dry-run');
    return merge(io, Number(pr), { dryRun });
  }
  const ids = readIds(checks ?? '');
  if (![...ids, ...(risks === undefined ? [] : readIds(risks))].every((id) => CHECK_ID.test(id))) throw new UsageError('--checks and --risks need comma-separated IDs, such as launch,toggle. An ID has letters, digits, dots and hyphens');
  if (result !== 'pass' && result !== 'fail') throw new UsageError('--result must be pass or fail');
  if (manifest === '' || noAppChange?.trim() === '') throw new UsageError('--manifest and --no-app-change need a value');
  if (result === 'pass' && (manifest === undefined) === (noAppChange === undefined)) {
    throw new UsageError('a pass needs either --manifest or --no-app-change');
  }
  if (result === 'fail' && noAppChange !== undefined) throw new UsageError('a fail does not take --no-app-change');
  if (result === 'fail' && (replaceFail || risks !== undefined || faults.length)) throw new UsageError('a fail does not take --replace-fail, --risks or --faults');
  return verdict(io, Number(pr), {
    result, manifest, noAppChange: noAppChange?.trim(), checks: ids, risks: risks === undefined ? undefined : readIds(risks), faults, replaceFail, dryRun,
  });
}

/** A line for the terminal, unless it holds a private value. */
const printable = (line) => (isPrivate(line) ? 'A message was withheld because it contains a private value.' : line);
const say = (line) => console.log(printable(line));
const note = (line) => console.error(printable(line));

function execute(command, args) {
  try {
    return execFileSync(command, args, { encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'pipe'] });
  } catch (error) {
    const reason = String(error.stderr || error.code || 'no output').trim().split('\n')[0];
    throw new Error(`${command} ${args[0]} failed: ${reason}`);
  }
}

function realIo() {
  const git = (args) => execute('git', args);
  const common = git(['rev-parse', '--path-format=absolute', '--git-common-dir']).trim();
  return { gh: (args) => execute('gh', args), git, say, note, root: path.dirname(common) };
}

// --- Self-test

const HEAD = 'a1'.repeat(20);
const MOVED = 'b2'.repeat(20);
const BASE_COMMIT = 'c3'.repeat(20);
const EARLIER = 'd4'.repeat(20);
const NIGHT = 'e5'.repeat(20);
const PRIVATE_PATH = ['', 'Users', 'someone', 'notes'].join('/');
const PRIVATE_EMAIL = ['someone', 'corp.com'].join('@');
const JOURNEY_IDS = ['launch', 'quit'];
const PASS = ['verdict', '7', '--result', 'pass', '--checks', 'launch,quit'];
const DOCS_ONLY = [...PASS, '--no-app-change', 'documentation'];
const FAIL = ['verdict', '7', '--result', 'fail', '--checks', 'launch'];
const MERGE = ['merge', '7'];

/** One attempt of a macOS job, as the Actions API reports it. `job` is its index in MACOS_JOBS. */
const ATTEMPTS = {
  success: { status: 'completed', conclusion: 'success', runner_id: 9, runner_name: 'GitHub Actions 9', steps: [{}] },
  failure: { status: 'completed', conclusion: 'failure', runner_id: 9, runner_name: 'GitHub Actions 9', steps: [{}] },
  timedOut: { status: 'completed', conclusion: 'timed_out', runner_id: 9, runner_name: 'GitHub Actions 9', steps: [{}] },
  cancelledOnRunner: { status: 'completed', conclusion: 'cancelled', runner_id: 9, runner_name: 'GitHub Actions 9', steps: [{}] },
  running: { status: 'in_progress', conclusion: null, runner_id: 9, runner_name: 'GitHub Actions 9', steps: [{}] },
  starved: { status: 'completed', conclusion: 'cancelled', runner_id: 0, runner_name: '', steps: [] },
  copied: { status: 'completed', conclusion: 'cancelled', runner_id: null, runner_name: null, steps: [], started_at: '2026-01-01T02:00:00Z', completed_at: '2026-01-01T01:00:00Z' },
  queued: { status: 'queued', conclusion: null, runner_id: null, runner_name: null, steps: [] },
  skipped: { status: 'completed', conclusion: 'skipped', runner_id: 0, runner_name: '', steps: [] },
};
const minute = (count) => new Date(Date.UTC(2026, 0, 1, 0, count)).toISOString();
const attempt = (id, job, kind, number = 1) => ({ id, run_attempt: number, name: MACOS_JOBS[job], labels: [MACOS_LABEL], ...ATTEMPTS[kind] });
/** A CI run that starts at minute `id` of a fixed day. Its jobs end half a minute later. */
const ciRun = (id, ...kinds) => ({
  id, event: 'push', status: 'completed', head_sha: HEAD, created_at: minute(id), pull_requests: [], head_repository: { id: 3 },
  jobs: kinds.map((kind, job) => ({ ...attempt(id * 10 + job, job, kind), started_at: minute(id), completed_at: minute(id + 0.5) })),
});

const SUITES = {
  build: { kind: 'command', log: 'build.log', tests: [] },
  core: { kind: 'test', log: 'core-tests.log', tests: ['core/crates/turnlilt-core'] },
  app: { kind: 'test', log: 'app-tests.log', tests: ['apps/turnlilt'] },
};
const VERIFY = 'apps/macos/Verify';
/** The first three are the sample. The first is in the file that the pull request changes. */
const FAULTS = {
  'ignored-quit': { journey: 'quit', check: 'ended' },
  'dock-icon': { journey: 'launch', check: 'no-icon' },
  'failing-core': { suite: 'core', check: 'none-failed', test: 'planted_failure' },
  'slow-quit': { journey: 'quit', check: 'in-time' },
  'lost-words': { suite: 'core', check: 'none-failed', test: 'store::tests::keeps_words' },
};
const SECONDS = { 'ignored-quit': 10, 'dock-icon': 10, 'failing-core': 5, 'slow-quit': 90, 'lost-words': 40 };
const PATCHED = {
  'ignored-quit': 'apps/turnlilt/src/app.rs',
  'dock-icon': 'apps/turnlilt/src/launch.rs',
  'failing-core': 'core/crates/turnlilt-core/tests/planted.rs',
  'slow-quit': 'apps/turnlilt/src/windows.rs',
  'lost-words': 'core/crates/turnlilt-core/src/store.rs',
};
const journeysText = (steps = {}, helper = 'const WAIT = 1;') => `${helper}

export const JOURNEYS = {
  launch: {
    ${steps.launch ?? 'run: 1,'}
  },
  'quit': {
    ${steps.quit ?? 'run: 2,'}
  },
};

export const GROUPS = {};
`;
const CAPTURE_SUITES = {
  ...SUITES,
  capture: { kind: 'test', log: 'capture-tests.log' },
  'capture-lint': { kind: 'command', log: 'capture-lint.log' },
};

const nightIssue = (result = {}) => ({
  title: NIGHT_TITLE, user: { login: 'o' }, body: `Text.\n\n${nightLine({ commit: NIGHT, failed: false, missed: [], left: 0, ...result })}\n`,
});

/** An acceptable pull request, its evidence and a fake gh and git. A case then breaks one thing. */
function fakeWorld(dir) {
  // Evidence of another worktree, beside the main checkout.
  const evidence = path.join(dir, 'worktree/.evidence/run');
  const world = {
    file: (name) => path.join(evidence, name),
    pr: { state: 'open', title: 'test: sample', base: { ref: 'main' }, head: { sha: HEAD, ref: 'topic/a+b', repo: { id: 3 } }, user: { id: 1 },
      created_at: minute(12), changed_files: 1, commits: 1 },
    files: [{ filename: 'apps/turnlilt/src/app.rs' }],
    commits: [{ commit: { message: 'test: sample\n\nWhy.' } }],
    required: [{ context: 'Core', app_id: 5 }, { context: CONTEXT, app_id: -1 }],
    headRuns: [ciRun(20, 'success', 'success')],
    earlierRuns: [],
    mainRuns: [ciRun(10, 'success', 'success')],
    suites: { head: SUITES, type: 'file' }, // a string is the text of the file
    unlisted: {}, // entries that GitHub counts but does not return, by list
    scripts: GATE_FILES.map((name) => ({ path: name, sha: blobHash(path.join(import.meta.dirname, name)) })),
    checkRuns: [{ id: 10, name: 'Core', status: 'completed', conclusion: 'success', app: { id: 5 } }],
    statuses: [],
    checkout: { head: HEAD, changes: '' },
    knownCommits: [HEAD, EARLIER, BASE_COMMIT, NIGHT],
    since: [], // what changed from EARLIER to HEAD
    sources: { 'faults.json': JSON.stringify(FAULTS), 'suites.json': JSON.stringify(SUITES), 'journeys.mjs': journeysText(),
      'fault-times.json': JSON.stringify({ seconds: SECONDS }) },
    functions: { 'core/crates/turnlilt-core/src/store/tests.rs': ['keeps_words', 'counts_words'], 'apps/turnlilt/src/words.rs': ['keeps_words'] },
    issues: [nightIssue()],
    sinceNight: [], // what changed on main after the last night run
    older: {}, // the sources that differ at every other commit than HEAD
    patched: { ...PATCHED },
    writes: [],
    said: [],
    noted: [],
  };
  const files = ['build.log', 'core-tests.log', 'app-tests.log', 'capture-tests.log', 'capture-lint.log', ...JOURNEY_IDS.map((id) => `${id}/journey.json`)].map((name) => {
    const data = `evidence for ${name}\n`;
    fs.mkdirSync(path.dirname(world.file(name)), { recursive: true });
    fs.writeFileSync(world.file(name), data);
    return { path: name, bytes: data.length, sha256: sha256(data) };
  });
  world.manifest = {
    schemaVersion: 3, kind: 'run', commit: HEAD, cleanTree: true, fullSet: true, outcome: 'pass',
    environment: { machine: 'mac', screen: 'locked' }, finishedAt: '2020-01-01T00:00:00.000Z',
    journeys: JOURNEY_IDS.map((id) => ({ id, outcome: 'pass' })), files,
    results: {
      core: { outcome: 'pass', passed: 12, failed: 0, skipped: 0, log: 'core-tests.log' },
      app: { outcome: 'pass', passed: 4, failed: 0, skipped: 0, log: 'app-tests.log' },
      build: { outcome: 'pass', log: 'build.log' },
    },
  };
  // Beside the run: every fault at the head commit, and room for a run at an earlier one.
  const faultRun = (name, commit, ids) => {
    const folder = path.join(dir, 'worktree/.evidence', name);
    const listed = ids.map((id) => {
      fs.mkdirSync(path.join(folder, id), { recursive: true });
      fs.writeFileSync(path.join(folder, id, 'journey.json'), id);
      return { path: `${id}/journey.json`, bytes: id.length, sha256: sha256(id) };
    });
    return {
      file: path.join(folder, 'manifest.json'),
      manifest: {
        schemaVersion: 3, kind: 'faults', commit, cleanTree: true, outcome: 'pass', environment: { machine: 'guest', screen: 'unlocked' }, files: listed,
        faults: ids.map((id) => ({ id, outcome: 'caught', expectedCheck: FAULTS[id].check, failedCheck: FAULTS[id].check,
          ...(FAULTS[id].suite && { suite: FAULTS[id].suite, failedTests: ['tests::another', FAULTS[id].test] }) })),
      },
    };
  };
  world.faultRun = faultRun;
  world.faultRuns = [faultRun('faults', HEAD, Object.keys(FAULTS))];
  const suiteFile = (list, type) => ({
    type, content: Buffer.from(typeof list === 'string' ? list : JSON.stringify(list, null, 2)).toString('base64').replace(/.{60}/g, '$&\n'),
  });
  const answers = {
    'repos/{owner}/{repo}': () => ({ full_name: 'o/r', owner: { id: 1, login: 'o' } }),
    'repos/o/r/pulls/7': () => world.pr,
    'repos/o/r/git/trees/main:scripts': () => ({ tree: world.scripts }),
    'repos/o/r/branches/main/protection/required_status_checks': () => ({ checks: world.required }),
    [`repos/o/r/contents/apps/macos/Verify/suites.json?ref=${HEAD}`]: () => suiteFile(world.suites.head, world.suites.type),
    'repos/o/r/actions/workflows/ci.yml/runs?branch=main': () => ({ workflow_runs: world.mainRuns }),
    [`repos/o/r/compare/main...${HEAD}`]: () => ({ merge_base_commit: { sha: BASE_COMMIT } }),
  };
  const counted = (key, list, first = []) => {
    const total_count = first.length + list.length + (world.unlisted[key] ?? 0);
    const name = key === 'jobs' ? 'jobs' : 'workflow_runs';
    return [{ total_count, [name]: first }, { total_count, [name]: list }];
  };
  // Two pages each, so that reading only the first page is noticed.
  const pages = {
    'repos/o/r/issues?state=all&creator=o': () => [[], world.issues],
    'repos/o/r/pulls/7/files': () => [[], world.files],
    'repos/o/r/pulls/7/commits': () => [[], world.commits],
    [`repos/o/r/commits/${HEAD}/check-runs`]: () => [{ check_runs: [] }, { check_runs: world.checkRuns }],
    [`repos/o/r/commits/${HEAD}/status`]: () => [{ statuses: [] }, { statuses: world.statuses }],
    [`repos/o/r/actions/workflows/ci.yml/runs?head_sha=${HEAD}`]: () => counted('head', world.headRuns),
    'repos/o/r/actions/workflows/ci.yml/runs?branch=topic%2Fa%2Bb': () => counted('branch', world.earlierRuns, world.hideHeadRun ? [] : world.headRuns),
  };
  const jobPages = (url) => {
    const id = Number(/^repos\/o\/r\/actions\/runs\/(\d+)\/jobs\?filter=all$/.exec(url)?.[1]);
    const jobs = [...world.headRuns, ...world.earlierRuns, ...world.mainRuns].find((run) => run.id === id)?.jobs.map((job) => ({ ...job, run_id: id }));
    return jobs && (() => counted('jobs', jobs.slice(1), jobs.slice(0, 1)));
  };
  const gitAnswers = {
    'rev-parse HEAD': () => `${world.checkout.head}\n`,
    'status --porcelain --untracked-files=all': () => world.checkout.changes,
    [`merge-base origin/main ${HEAD}`]: () => `${BASE_COMMIT}\n`,
  };
  const changed = {
    [BASE_COMMIT]: () => world.files.flatMap(({ filename, previous_filename: previous }) => [filename, ...(previous ? [previous] : [])]),
    [EARLIER]: () => world.since,
    [NIGHT]: () => world.sinceNight,
    [HEAD]: () => [],
  };
  const readGit = {
    'cat-file': ([, commit]) => { if (!world.knownCommits.includes(commit.split('^')[0])) throw new Error('unknown commit'); return ''; },
    diff: ([, , , from]) => changed[from]().map((file) => `${file}\0`).join(''),
    grep: ([, , commit, , folder]) => (folder === `${VERIFY}/patches`
      ? Object.entries(world.patched).flatMap(([id, file]) => [`--- a/${file}`, `+++ b/${file}`, ...(id === 'failing-core' ? ['+fn planted_failure() {'] : [])]
        .map((line) => `${commit}:${VERIFY}/patches/${id}.patch:${line}\n`))
      : Object.entries(world.functions).flatMap(([file, names]) => names.map((name) => `${commit}:${file}:    fn ${name}() {\n`))).join(''),
    show: ([object]) => {
      const [commit, file] = object.split(':');
      const name = path.basename(file);
      return (commit === HEAD ? undefined : world.older[name]) ?? world.sources[name];
    },
  };
  world.io = {
    root: path.join(dir, 'main'),
    say: (line) => world.said.push(line),
    note: (line) => world.noted.push(line),
    git: (args) => gitAnswers[args.join(' ')]?.() ?? readGit[args[0]](args.slice(1)),
    gh(args) {
      if (args[0] === 'pr') {
        world.writes.push(args);
        return '';
      }
      if (args.includes('POST')) {
        if (world.refuseWrite?.(args)) throw new Error('refused by GitHub');
        world.writes.push(args);
        if (!args.includes('-f')) return '';
        const fields = args.filter((_, i) => args[i - 1] === '-f').map((field) => /^(\w+)=(.*)$/s.exec(field).slice(1));
        world.statuses = [{ ...Object.fromEntries(fields), created_at: new Date().toISOString() }];
        return '';
      }
      const url = args.at(-1).replace(/[?&]per_page=100$/, '');
      const answer = args.includes('--paginate') ? pages[url] ?? jobPages(url) : answers[url];
      if (!answer) throw new Error(`the fake gh has no answer for ${url}`);
      return JSON.stringify(answer());
    },
  };
  return world;
}

const RISKS = ['--risks', 'late-quit'];
const faultOptions = (world) => world.faultRuns.flatMap(({ file }) => ['--faults', file]);
const withManifest = (world) => [...PASS, '--manifest', world.file('manifest.json'), ...RISKS, ...faultOptions(world)];
const changes = (...names) => (world) => {
  world.files = names.map((filename) => ({ filename }));
  world.pr.changed_files = names.length;
};
const docsChange = changes('docs/README.md');
const NORMAL_FILE = 'apps/turnlilt/src/messages.rs';
/** A run of only some journeys, as for a change of normal risk. */
const partialRun = (ids) => (world) => {
  world.manifest.fullSet = false;
  world.manifest.journeys = ids.map((id) => ({ id, outcome: 'pass' }));
  for (const id of ids) {
    fs.mkdirSync(world.file(id), { recursive: true });
    fs.writeFileSync(world.file(`${id}/journey.json`), id);
    world.manifest.files.push({ path: `${id}/journey.json`, bytes: id.length, sha256: sha256(id) });
  }
};
const normalChange = (world) => {
  changes(NORMAL_FILE, 'docs/README.md')(world);
  partialRun(NORMAL[NORMAL_FILE])(world);
};
/** Adds the tests and the lint of the capture crate to the list and to the results. */
const withCapture = (world) => {
  world.suites.head = CAPTURE_SUITES;
  world.manifest.results.capture = { outcome: 'pass', passed: 9, failed: 0, skipped: 0, log: 'capture-tests.log' };
  world.manifest.results['capture-lint'] = { outcome: 'pass', log: 'capture-lint.log' };
};
const badResults = (change) => (world) => {
  withCapture(world);
  change(world.manifest.results, world);
};
const headSuites = (list, type = 'file') => (world) => { Object.assign(world.suites, { head: list, type }); };
/** All results are from an earlier commit, and `files` changed since. `older` are sources as they were then. */
const earlierFaults = (files, older = {}, ids = Object.keys(FAULTS)) => (world) => {
  world.faultRuns = [world.faultRun('earlier', EARLIER, ids)];
  world.since = files;
  // What changed since the earlier commit also changed since main.
  for (const filename of files) if (!world.files.some((file) => file.filename === filename)) world.files.push({ filename });
  world.pr.changed_files = world.files.length;
  Object.assign(world.older, older);
};
const faultManifest = (change) => (world) => change(world.faultRuns[0].manifest, world);
/** A change of the store, with this result for the fault that breaks it. */
const coreFault = (change) => (world) => {
  changes(PATCHED['lost-words'])(world);
  change(world.faultRuns[0].manifest.faults.find(({ id }) => id === 'lost-words'));
};
const REVIEWED = (world) => [...withManifest(world), '--checks', `journeys,${CHECKS_CHANGED}`];
const ALL = Object.keys(FAULTS).join(' ');
const SAMPLE = 'ignored-quit dock-icon failing-core';
const listOf = (faults) => ({ 'faults.json': JSON.stringify({ ...FAULTS, ...faults }) });
// [what changed after every fault ran, the files, the faults that this change needs again, sources as they were]
const NEEDS = [
  ['nothing', [], ''],
  ['documents and workflows', ['docs/a.md', '.github/workflows/ci.yml', 'scripts/night.mjs', `${VERIFY}/fault-times.json`], ''],
  ['another file of the app', ['apps/turnlilt/src/menu.rs'], ''],
  ['the file that a fault breaks', ['apps/turnlilt/src/app.rs'], 'ignored-quit'],
  ['a patch', [`${VERIFY}/patches/slow-quit.patch`], 'slow-quit'],
  ['a file of the core that no fault breaks', ['core/crates/turnlilt-core/src/clock.rs'], 'failing-core'],
  ['the file with the test of a fault', ['core/crates/turnlilt-core/src/store/tests.rs'], 'failing-core lost-words'],
  ['a file of another crate with a test of the same name', ['apps/turnlilt/src/words.rs'], ''],
  ['a journey', [`${VERIFY}/journeys.mjs`], 'ignored-quit slow-quit', { 'journeys.mjs': journeysText({ quit: 'run: 3,' }) }],
  ['what the journeys share', [`${VERIFY}/journeys.mjs`], 'ignored-quit dock-icon', { 'journeys.mjs': journeysText({}, 'const WAIT = 2;') }],
  ['journeys that cannot be read as they were', [`${VERIFY}/journeys.mjs`], ALL, { 'journeys.mjs': 'export {};' }],
  ['the check that must fail', [`${VERIFY}/faults.json`], 'slow-quit', listOf({ 'slow-quit': { journey: 'quit', check: 'other' } })],
  ['the test that must fail', [`${VERIFY}/faults.json`], 'lost-words', listOf({ 'lost-words': { ...FAULTS['lost-words'], test: 'store::tests::counts_words' } })],
  ['a fault that is new in the list', [`${VERIFY}/faults.json`], 'slow-quit', listOf({ 'slow-quit': undefined })],
  ['the command of a suite', [`${VERIFY}/suites.json`], 'failing-core lost-words', { 'suites.json': JSON.stringify({ ...SUITES, core: { ...SUITES.core, args: ['test'] } }) }],
  ...['TurnliltApp.swift', 'TurnliltVerify.swift', 'drive.mjs', 'screenshot.mjs', 'pointer.mjs'].map((name) => [`${name}, which only the journeys use`, [`${VERIFY}/${name}`], 'ignored-quit dock-icon']),
  ['what the sample meeting says', ['apps/turnlilt/src/sample_speech.rs'], 'ignored-quit dock-icon'],
  ...[`${VERIFY}/processes.mjs`, 'apps/turnlilt/scripts/build.sh', 'apps/turnlilt/build.rs', 'apps/turnlilt/Cargo.toml', 'Cargo.toml', 'Cargo.lock',
    'rust-toolchain.toml', 'scripts/fetch-models.mjs', 'core/crates/turnlilt-core/models.json'].map((file) => [`the shared file ${file}`, [file], SAMPLE]),
  ...[`${VERIFY}/new.mjs`, 'scripts/new.mjs', 'core/crates/new/src/lib.rs', '.gitignore', 'new-place/a.rs'].map((file) => [`${file}, which no rule names`, [file], SAMPLE]),
  ...['verify.mjs', 'checkout.mjs', 'suites.mjs', 'faults.mjs'].map((name) => [`${name}, which plants and judges`, [`${VERIFY}/${name}`], ALL]),
  ['verify.sh', ['apps/macos/scripts/verify.sh'], ALL],
];

// [refusal code, what is planted, how, arguments when not a pass with the manifest]
const VERDICT_CASES = [
  ['not-open', 'closed pull request', (w) => { w.pr.state = 'closed'; }],
  ['stale-head', 'manifest for an older commit', (w) => { w.pr.head.sha = MOVED; }],
  ['stale-head', 'fail with a manifest for another commit', (w) => { w.manifest.commit = MOVED; },
    (w) => [...FAIL, '--manifest', w.file('manifest.json')]],
  ['not-from-main', 'changed gate', (w) => { w.scripts[0].sha = MOVED; }],
  ['not-from-main', 'changed rules script', (w) => { w.scripts[1].sha = MOVED; }],
  ['not-from-main', 'main without the rules script', (w) => { w.scripts.pop(); }],
  ['wrong-kind', 'faults manifest', (w) => { w.manifest.kind = 'faults'; }],
  ['failed-run', 'failed run', (w) => { w.manifest.outcome = 'fail'; }],
  ['failed-run', 'failed journey in a passing run', (w) => { w.manifest.journeys[1].outcome = 'fail'; }],
  ['dirty-tree', 'dirty tree', (w) => { w.manifest.cleanTree = false; }],
  ['partial-set', 'partial journey set', (w) => { w.manifest.fullSet = false; }],
  ...['apps/turnlilt/src/new.rs', 'apps/turnlilt/src/messages.rs/new.rs', 'apps/turnlilt/src/note.rs', 'apps/turnlilt/src/controls.rs', 'apps/turnlilt/src/platform/theme.rs', 'apps/turnlilt/src/Messages.rs', 'apps/turnlilt/Info.plist', 'core/crates/turnlilt-core/src/messages.rs', 'new-place/messages.rs', 'docs/verification.md', 'docs/design/CLAUDE.md', 'plans/a/agents.md', 'docs/.claude/skills/a/SKILL.md', 'toString']
    .map((file) => ['partial-set', `normal change with ${file}`, (w) => { normalChange(w); changes(NORMAL_FILE, file)(w); }]),
  ['partial-set', 'high-risk file renamed to a normal one', (w) => {
    normalChange(w);
    w.files[0].previous_filename = 'apps/turnlilt/src/app.rs';
  }],
  ['partial-set', 'normal change without one of its journeys', (w) => { normalChange(w); w.manifest.journeys.pop(); }],
  ['partial-set', 'two normal changes with the journeys of one', (w) => { normalChange(w); changes(NORMAL_FILE, 'apps/turnlilt/src/theme.rs')(w); }],
  ['failed-run', 'normal change with a failed journey', (w) => { normalChange(w); w.manifest.journeys[0].outcome = 'fail'; }],
  ['app-change', 'docs-only claim on a normal change', changes(NORMAL_FILE), () => DOCS_ONLY],
  ['partial-set', 'no journeys', (w) => { w.manifest.journeys = []; }],
  ['manifest-unreadable', 'missing manifest', () => {}, (w) => [...PASS, '--manifest', w.file('none.json')]],
  ['manifest-unreadable', 'old manifest version', (w) => { w.manifest.schemaVersion = 2; }],
  ['manifest-unreadable', 'unknown manifest version', (w) => { w.manifest.schemaVersion = 4; }],
  ['results-unproven', 'manifest without results', (w) => { delete w.manifest.results; }],
  ...['core', 'app', 'build', 'capture', 'capture-lint'].flatMap((id) => [
    ['results-unproven', `missing ${id} result`, badResults((r) => { delete r[id]; })],
    ['results-unproven', `failed ${id} result`, badResults((r) => { r[id].outcome = 'fail'; })],
    ['missing-file', `${id} log that is not listed`, badResults((r) => { r[id].log = 'other.log'; })],
    ['missing-file', `${id} result without a log`, badResults((r) => { delete r[id].log; })],
  ]),
  ...['core', 'app', 'capture'].map((id) => ['results-unproven', `${id} tests without any count`, badResults((r) => {
    r[id] = { outcome: 'pass', log: r[id].log };
  })]),
  ...['build', 'capture-lint'].flatMap((id) => ['passed', 'failed', 'skipped'].map((field) => [
    'results-unproven', `${id} command with a ${field} count`, badResults((r) => { r[id][field] = 0; })])),
  ['suite-unknown', 'capture result at a head commit without the crate', (w) => {
    withCapture(w);
    w.suites.head = SUITES;
  }],
  ['suite-unknown', 'failed result of an unknown suite', badResults((r) => { r.other = { outcome: 'fail' }; })],
  ...Object.keys(SUITES).map((id) => ['suites-invalid', `suite list without ${id}`,
    headSuites(Object.fromEntries(Object.entries(SUITES).filter(([other]) => other !== id)))]),
  ...Object.keys(SUITES).map((id) => ['suites-invalid', `${id} listed as the other kind`,
    headSuites({ ...SUITES, [id]: { ...SUITES[id], kind: SUITES[id].kind === 'test' ? 'command' : 'test' } })]),
  ['suites-invalid', 'suite list that is a symlink', headSuites(SUITES, 'symlink')],
  ...['export const SUITES = {};', 'null', '[]', '"build"', '3'].map((text) => ['suites-invalid', `suite list with the text ${text}`, headSuites(text)]),
  ...[
    { kind: 'lint' }, { kind: undefined }, { kind: ['test'] }, { log: undefined }, { log: 3 },
  ].map((change) => ['suites-invalid', `suite with ${JSON.stringify(change)} for ${Object.keys(change)}`,
    headSuites({ ...SUITES, speech: { ...SUITES.core, ...change } })]),
  ['suites-invalid', 'suite that is null', headSuites({ ...SUITES, speech: null })],
  ['suites-invalid', 'suite name with a space', headSuites({ ...SUITES, 'a b': SUITES.core })],
  ...['core', 'app', 'capture'].flatMap((id) => [
    ['results-unproven', `no ${id} tests`, badResults((r) => { r[id].passed = 0; })],
    ['results-unproven', `${id} count as text`, badResults((r) => { r[id].passed = '12'; })],
    ['results-unproven', `failed ${id} test`, badResults((r) => { r[id].failed = 1; })],
    ['results-unproven', `skipped ${id} test`, badResults((r) => { r[id].skipped = 1; })],
    ['results-unproven', `${id} without a skipped count`, badResults((r) => { delete r[id].skipped; })],
  ]),
  ['missing-file', 'empty test log', badResults((r, w) => {
    fs.writeFileSync(w.file('core-tests.log'), '');
    Object.assign(w.manifest.files.find((file) => file.path === 'core-tests.log'), { bytes: 0, sha256: sha256('') });
  })],
  ['manifest-unreadable', 'free text as the screen state', (w) => { w.manifest.environment.screen = 'free text'; }],
  ['machine-unknown', 'manifest without an environment', (w) => { delete w.manifest.environment; }],
  ...[undefined, 'vm', 'Guest', 'guest ', '', null, true, ['guest']].map((machine) => [
    'machine-unknown', `machine ${JSON.stringify(machine)}`, (w) => { w.manifest.environment.machine = machine; }]),
  ['manifest-unreadable', 'manifest without files', (w) => { delete w.manifest.files; }],
  ['missing-file', 'deleted evidence', (w) => fs.rmSync(w.file('build.log'))],
  ['missing-file', 'journey without evidence', (w) => { w.manifest.files.pop(); }],
  ['tampered-evidence', 'changed evidence of the same size', (w) => fs.writeFileSync(w.file('build.log'), 'Evidence for build.log\n')],
  ['tampered-evidence', 'wrong recorded size', (w) => { w.manifest.files[0].bytes += 1; }],
  ['outside-evidence', 'path outside the run', (w) => {
    w.manifest.files.find((file) => file.path === 'capture-tests.log').path = '../run/capture-tests.log'; // not a listed suite here
  }],
  ...['scripts/x.mjs', 'formal/x.tla', '.github/workflows/ci.yml', 'apps/macos/Verify/journeys.mjs', 'apps/macos/scripts/verify.sh']
    .map((file) => ['checks-unreviewed', `manifest pass on a change to ${file}`, changes('core/a.rs', file)]),
  ['checks-unreviewed', 'docs-only claim on a changed script', changes('scripts/x.mjs'), () => DOCS_ONLY],
  ['checks-unreviewed', 'script renamed into docs', (w) => { w.files = [{ filename: 'docs/a.mjs', previous_filename: 'scripts/a.mjs' }]; }],
  ['files-incomplete', 'file list cut short for a manifest', (w) => { w.pr.changed_files = 2; }],
  ['wrong-base', 'manifest pass against another branch', (w) => { w.pr.base.ref = 'other'; }],
  ['outside-evidence', 'symlinked evidence', (w) => {
    fs.renameSync(w.file('build.log'), w.file('../elsewhere.log'));
    fs.symlinkSync('../elsewhere.log', w.file('build.log'));
  }],
  ['app-change', 'docs-only claim on an app change', () => {}, () => DOCS_ONLY],
  ...['new-place/readme.md', '.gitignore', 'Cargo.lock', 'Cargo.toml', 'core/docs/x.md', 'core/README.md']
    .map((file) => ['app-change', `docs-only claim on ${file}`, changes('docs/README.md', file), () => DOCS_ONLY]),
  ['app-change', 'app file renamed into docs', (w) => { w.files = [{ filename: 'docs/a.md', previous_filename: 'core/a.md' }]; }, () => DOCS_ONLY],
  ['files-incomplete', 'file list cut short', (w) => { docsChange(w); w.pr.changed_files = 2; }, () => DOCS_ONLY],
  ['wrong-base', 'docs-only claim against another branch', (w) => { docsChange(w); w.pr.base.ref = 'other'; }, () => DOCS_ONLY],
  ['wrong-checkout', 'docs-only claim from another commit', (w) => { docsChange(w); w.checkout.head = MOVED; }, () => DOCS_ONLY],
  ['wrong-checkout', 'docs-only claim from a changed checkout', (w) => { docsChange(w); w.checkout.changes = '?? x\n'; }, () => DOCS_ONLY],
  ['risk-unnamed', 'high risk without the risks that were tested', () => {}, (w) => withManifest(w).filter((it) => !RISKS.includes(it))],
  ['faults-missing', 'high risk without any run of faults', (w) => { w.faultRuns = []; }],
  ['faults-missing', 'needed fault that the run left out', (w) => { w.faultRuns = [w.faultRun('faults', HEAD, ['dock-icon', 'failing-core'])]; }],
  ['faults-missing', 'changed way to plant a fault with only the sample', (w) => {
    changes(`${VERIFY}/verify.mjs`)(w);
    w.faultRuns = [w.faultRun('faults', HEAD, ['ignored-quit', 'dock-icon', 'failing-core'])];
  }, REVIEWED],
  ['faults-missing', 'changed driver without the sample of the journeys', (w) => {
    changes(`${VERIFY}/drive.mjs`)(w);
    w.faultRuns = [w.faultRun('faults', HEAD, ['ignored-quit', 'failing-core'])];
  }, REVIEWED],
  ['faults-missing', 'file that no rule names without the sample', (w) => {
    changes('new-place/a.rs')(w);
    w.faultRuns = [w.faultRun('faults', HEAD, ['ignored-quit', 'dock-icon'])];
  }],
  ['faults-missing', 'changed core test without the fault that it must catch', (w) => {
    changes('core/crates/turnlilt-core/src/store/tests.rs')(w);
    w.faultRuns = [w.faultRun('faults', HEAD, ['ignored-quit', 'dock-icon', 'failing-core', 'slow-quit'])];
  }],
  ['faults-missing', 'result from before a change of what the fault breaks', earlierFaults(['apps/turnlilt/src/app.rs'])],
  ['faults-missing', 'fault of a suite from a run that did not record the failed tests', coreFault((fault) => { delete fault.failedTests; })],
  ['fault-missed', 'fault of a suite where only another test failed', coreFault((fault) => { fault.failedTests = ['tests::another']; })],
  ['fault-missed', 'fault of a suite where the test failed under another name', coreFault((fault) => { fault.failedTests = ['other::tests::keeps_words']; })],
  ['fault-missed', 'fault that failed at another check', faultManifest((m) => { m.faults[0].failedCheck = 'other'; })],
  ['fault-missed', 'missed fault', faultManifest((m) => {
    m.outcome = 'fail';
    Object.assign(m.faults[0], { outcome: 'missed', failedCheck: null });
  })],
  ['fault-missed', 'fault missed at an earlier commit and caught now, with nothing changed', (w) => {
    const earlierRun = w.faultRun('earlier', EARLIER, ['ignored-quit']);
    Object.assign(earlierRun.manifest.faults[0], { outcome: 'missed', failedCheck: null });
    w.faultRuns.push(earlierRun);
  }],
  ['commit-unknown', 'result of a commit that is not here', faultManifest((m) => { m.commit = MOVED; })],
  ['manifest-unreadable', 'an option as the commit of a faults run', faultManifest((m) => { m.commit = '--output=x'; })],
  ['wrong-kind', 'journey run as the run of faults', faultManifest((m) => { m.kind = 'run'; })],
  ...['environment', 'interrupted', undefined].map((outcome) => ['failed-run', `run of faults with the outcome ${outcome}`, faultManifest((m) => { m.outcome = outcome; })]),
  ['dirty-tree', 'run of faults from a dirty tree', faultManifest((m) => { m.cleanTree = false; })],
  ['missing-file', 'fault without evidence', faultManifest((m) => { m.files.shift(); })],
  ['missing-file', 'missing manifest file of a fault', (w) => fs.rmSync(path.join(path.dirname(w.faultRuns[0].file), 'ignored-quit/journey.json'))],
  ['tampered-evidence', 'changed evidence of a fault', (w) => fs.writeFileSync(path.join(path.dirname(w.faultRuns[0].file), 'ignored-quit/journey.json'), 'Ignored-quit')],
  ...[
    ['a list that is not JSON', (w) => { w.sources['faults.json'] = 'export {}'; }],
    ['a fault without a patch', (w) => { delete w.patched['dock-icon']; }],
    ['a fault of an unknown journey', (w) => { w.sources['faults.json'] = JSON.stringify({ ...FAULTS, 'dock-icon': { journey: 'other', check: 'a' } }); }],
    ['a fault of an unknown suite', (w) => { w.sources['faults.json'] = JSON.stringify({ ...FAULTS, 'failing-core': { suite: 'other', check: 'a' } }); }],
    ['a suite without its tests', (w) => { w.sources['suites.json'] = JSON.stringify({ ...SUITES, core: { ...SUITES.core, tests: undefined } }); }],
    ['a named test that no longer exists', (w) => { w.functions = {}; }],
    ['a named test that only another crate has', (w) => { delete w.functions['core/crates/turnlilt-core/src/store/tests.rs']; }],
    ['a fault of a suite that names no test', (w) => Object.assign(w.sources, listOf({ 'lost-words': { suite: 'core', check: 'none-failed' } }))],
    ['a fault of a journey that names a test', (w) => Object.assign(w.sources, listOf({ 'slow-quit': { ...FAULTS['slow-quit'], test: 'keeps_words' } }))],
    ['times that are not numbers', (w) => { w.sources['fault-times.json'] = '{"seconds":{"slow-quit":"1"}}'; }],
    ['no journeys', (w) => { w.sources['journeys.mjs'] = 'export {};'; }],
  ].map(([name, plant]) => ['faults-unreadable', name, plant]),
  ['private-text', 'machine path in the reason', docsChange, () => [...PASS, '--no-app-change', `see ${PRIVATE_PATH}`]],
  ['private-text', 'email address in the reason', docsChange, () => [...PASS, '--no-app-change', `ask ${PRIVATE_EMAIL}`]],
  ['private-text', 'signing identity in the reason', docsChange, () => [...PASS, '--no-app-change', ['Apple Development', 'someone'].join(': ')]],
  ['raw-text', 'several lines in the reason', docsChange, () => [...PASS, '--no-app-change', 'first\nsecond']],
  ['long-text', 'long reason', docsChange, () => [...PASS, '--no-app-change', 'long '.repeat(40)]],
];

const setStatus = (world, change) => Object.assign(world.statuses[0], change);
const editRecord = (world, change) => {
  const file = recordFile(world.io, 7);
  fs.writeFileSync(file, JSON.stringify({ ...JSON.parse(fs.readFileSync(file)), ...change }));
};

// Runs at the head commit, or on main, given as the kinds of attempt of the two macOS jobs.
const head = (...kinds) => (w) => { w.headRuns = [ciRun(20, ...kinds)]; };
const main = (...runs) => (w) => { w.mainRuns = runs.map((kinds, i) => ciRun(10 - i, ...kinds)); };
/** Earlier runs of the pull request, newest first, before a head commit that got no runner. */
const earlier = (...runs) => (w) => {
  head('starved', 'success')(w);
  w.earlierRuns = runs.map((kinds, i) => ciRun(19 - i, ...kinds));
};
/** Changes the core job of the run at the head commit. */
const headJob = (kind, change) => (w) => {
  head('success', 'success')(w);
  Object.assign(w.headRuns[0].jobs[0], ATTEMPTS[kind], change);
};

// Planted after an accepted verdict. `docs` makes that a docs-only verdict, and `normal` one for a normal change.
const MERGE_CASES = [
  ['not-open', 'closed pull request', (w) => { w.pr.state = 'closed'; }],
  ['wrong-base', 'another base branch', (w) => { w.pr.base.ref = 'other'; }],
  ['not-owner', 'pull request from someone else', (w) => { w.pr.user.id = 2; }],
  ['no-verdict', 'no local record', (w) => fs.rmSync(recordFile(w.io, 7))],
  ['no-verdict', 'record of another pull request', (w) => editRecord(w, { pr: 8 })],
  ['head-moved', 'commit pushed after the verdict', (w) => { w.pr.head.sha = MOVED; }],
  ['verdict-failed', 'fail after a pass', (w) => run(w.io, FAIL)],
  ['not-from-main', 'changed gate', (w) => { w.scripts[0].sha = MOVED; }],
  ['tampered-evidence', 'evidence changed after the verdict', (w) => fs.writeFileSync(w.file('build.log'), 'Evidence for build.log\n')],
  ['tampered-evidence', 'manifest changed after the verdict', (w) => fs.appendFileSync(w.file('manifest.json'), '\n')],
  ['tampered-evidence', 'manifest of the faults changed after the verdict', (w) => fs.appendFileSync(w.faultRuns[0].file, '\n')],
  ['tampered-evidence', 'evidence of a fault changed after the verdict', (w) => fs.writeFileSync(path.join(path.dirname(w.faultRuns[0].file), 'ignored-quit/journey.json'), 'Ignored-quit')],
  ['faults-missing', 'record without the run of faults', (w) => editRecord(w, { faultRuns: undefined })],
  ['faults-missing', 'journey changed behind a reused result', (w) => { w.older['journeys.mjs'] = journeysText({ quit: 'run: 3,' }); w.since = [`${VERIFY}/journeys.mjs`]; }, 'reused'],
  ['status-mismatch', 'record with other counts of faults', (w) => editRecord(w, { faults: { run: ['ignored-quit'], reused: ['dock-icon'], night: ['failing-core'], unnamed: [] } })],
  ['status-mismatch', 'record that names other faults', (w) => editRecord(w, { faults: { run: ['dock-icon'], reused: [], night: ['ignored-quit', 'failing-core', 'slow-quit', 'lost-words'], unnamed: [] } })],
  ['risk-unnamed', 'record without the tested risks', (w) => editRecord(w, { risks: [] })],
  ['manifest-unreadable', 'evidence removed after the verdict', (w) => fs.rmSync(w.file('manifest.json'))],
  ['checks-unreviewed', 'script change behind a verdict without it', changes('scripts/x.mjs')],
  ['status-mismatch', 'high-risk file behind a verdict for normal risk', changes(NORMAL_FILE, 'core/a.rs'), 'normal'],
  ['status-mismatch', 'record without a risk', (w) => editRecord(w, { risk: undefined })],
  ['partial-set', 'high-risk file behind a changed record and status', (w) => {
    changes(NORMAL_FILE, 'core/a.rs')(w);
    editRecord(w, { risk: 'high' });
    setStatus(w, { description: w.statuses[0].description.replace('normal risk', 'high risk') });
  }, 'normal'],
  ['macos-unproven', 'no runner for a normal change', head('success', 'starved'), 'normal'],
  ['macos-missing', 'macOS jobs that CI skipped for a normal change', head('skipped', 'skipped'), 'normal'],
  ['macos-missing', 'newer run that skipped green macOS jobs', (w) => { w.headRuns = [ciRun(20, 'success', 'success'), ciRun(21, 'skipped', 'skipped')]; }],
  ['macos-failed', 'skipped rerun after a failure', (w) => {
    head('failure', 'success')(w);
    w.headRuns[0].jobs.push({ ...attempt(300, 0, 'skipped', 2), labels: [] });
  }],
  ['main-red', 'documents that claim to fix main', (w) => {
    run(w.io, ['verdict', '7', '--result', 'pass', '--checks', FIXES_MAIN, '--no-app-change', 'documentation']);
    main(['success', 'failure'])(w);
  }, 'docs'],
  ['main-red', 'documents run over a failure on main', main(['skipped', 'skipped'], ['success', 'failure'], ['success', 'success'])],
  ['status-mismatch', 'no posted status', (w) => { w.statuses = []; }],
  ['status-mismatch', 'status for another manifest', (w) => setStatus(w, { description: w.statuses[0].description.replace(/manifest \w+/, `manifest ${'0'.repeat(16)}`) })],
  ['status-mismatch', 'record for another manifest', (w) => editRecord(w, { manifestSha256: '0'.repeat(64) })],
  ['status-mismatch', 'failed status', (w) => setStatus(w, { state: 'failure' })],
  ['check-missing', 'required check without a result', (w) => { w.checkRuns = []; }],
  ['check-missing', 'required check from another app', (w) => { w.checkRuns[0].app.id = 6; }],
  ['check-missing', 'no required checks', (w) => { w.required = []; }],
  ['check-not-green', 'red required check', (w) => { w.checkRuns[0].conclusion = 'failure'; }],
  ['check-not-green', 'skipped required check', (w) => { w.checkRuns[0].conclusion = 'skipped'; }],
  ['check-not-green', 'neutral required check', (w) => { w.checkRuns[0].conclusion = 'neutral'; }],
  ['check-not-green', 'red rerun of a green check', (w) => { w.checkRuns.unshift({ ...w.checkRuns[0], id: 11, conclusion: 'failure' }); }],
  ['check-not-green', 'unfinished required check', (w) => Object.assign(w.checkRuns[0], { status: 'in_progress', conclusion: null })],
  ['check-not-green', 'pending required status', (w) => {
    w.required.push({ context: 'other', app_id: null });
    w.statuses.push({ context: 'other', state: 'pending' });
  }],
  ...['success', 'starved'].flatMap((other) => ['running', 'failure', 'timedOut', 'cancelledOnRunner', 'skipped'].flatMap((kind) => {
    const code = { running: 'macos-running', skipped: 'macos-missing' }[kind] ?? 'macos-failed';
    return [
      [code, `macOS core job ${kind}, the other ${other}`, head(kind, other)],
      [code, `Mac build job ${kind}, the other ${other}`, head(other, kind)],
    ];
  })),
  ...[{ runner_id: 9 }, { runner_name: 'x' }, { steps: [{}] }].map((change) => [
    'macos-running', `queued macOS job with ${Object.keys(change)}`, headJob('queued', change)]),
  ...[
    { runner_id: 9 }, { runner_name: 'x' }, { steps: [{}] },
    { runner_id: undefined }, { runner_name: undefined }, { steps: undefined }, { runner_id: null }, { runner_name: null }, { steps: null },
  ].map((change) => ['macos-failed', `cancelled macOS job with ${Object.keys(change)} ${Object.values(change)}`, headJob('starved', change)]),
  ...[
    { runner_id: 9 }, { runner_id: 0 }, { runner_id: undefined }, { runner_name: 'x' }, { runner_name: '' }, { runner_name: undefined },
    { steps: [{}] }, { steps: null }, { steps: undefined }, { conclusion: 'failure' },
    { started_at: ATTEMPTS.copied.completed_at }, { started_at: '2026-01-01T00:00:00Z' }, { started_at: null }, { started_at: undefined },
    { completed_at: null }, { completed_at: undefined },
  ].map((change) => ['macos-failed', `copied macOS job with ${Object.keys(change)} ${Object.values(change)}`, headJob('copied', change)]),
  ['macos-failed', 'copied macOS job after a failure', (w) => {
    head('failure', 'success')(w);
    w.headRuns[0].jobs.push(attempt(300, 0, 'copied', 2));
  }],
  ...[['macos-15'], ['macos-26', 'other'], [], undefined].map((labels) => [
    'macos-ambiguous', `macOS job with the labels ${labels}`, headJob('starved', { labels })]),
  ['macos-ambiguous', 'green second job of the same name over a failure', (w) => {
    head('failure', 'success')(w);
    w.headRuns[0].jobs.push({ ...w.headRuns[0].jobs[0], ...ATTEMPTS.success, id: 300 });
  }],
  ['macos-failed-before', 'failure in an earlier run', earlier(['failure', 'success'])],
  ['macos-failed-before', 'failure before an earlier run without a runner', earlier(['starved', 'success'], ['failure', 'success'], ['success', 'success'])],
  ['macos-failed-before', 'running rerun of a failure in an earlier run', (w) => {
    earlier(['failure', 'success'])(w);
    w.earlierRuns[0].jobs.push(attempt(300, 0, 'running', 2));
  }],
  ['macos-failed-before', 'time limit in an earlier run', earlier(['cancelledOnRunner', 'success'])],
  ['macos-failed-before', 'time limit in a rerun that started after the newer run', (w) => {
    earlier(['cancelledOnRunner', 'success'])(w);
    Object.assign(w.earlierRuns[0].jobs[0], { started_at: minute(21), completed_at: minute(51) });
  }],
  ['macos-failed-before', 'earlier failed step in a job that a push cancelled', (w) => {
    earlier(['cancelledOnRunner', 'success'])(w);
    Object.assign(w.earlierRuns[0].jobs[0], { completed_at: minute(20.1), steps: [{ conclusion: 'failure' }] });
  }],
  ['macos-failed-before', 'job that failed while a newer run started', (w) => {
    earlier(['failure', 'success'])(w);
    w.earlierRuns[0].jobs[0].completed_at = minute(20.1);
  }],
  ['macos-failed-before', 'job cancelled while a run of another event started', (w) => {
    earlier(['cancelledOnRunner', 'success'])(w);
    w.earlierRuns[0].jobs[0].completed_at = minute(20.1);
    w.earlierRuns[0].event = 'workflow_dispatch';
  }],
  ['macos-failed-before', 'failure behind a job that a push cancelled', (w) => {
    earlier(['cancelledOnRunner', 'success'], ['failure', 'success'])(w);
    w.earlierRuns[0].jobs[0].completed_at = minute(20.1);
  }],
  ['macos-failed-before', 'failure at an earlier commit in a run that names the pull request', (w) => {
    earlier(['failure', 'success'])(w);
    Object.assign(w.earlierRuns[0], { pull_requests: [{ number: 7 }], created_at: minute(1), head_sha: MOVED });
  }],
  ['macos-failed-before', 'failure in a run without a repository', (w) => {
    earlier(['failure', 'success'])(w);
    w.earlierRuns[0].head_repository = null;
  }],
  ...['head', 'branch', 'jobs'].map((list) => ['runs-incomplete', `${list} list cut short`, (w) => {
    head('starved', 'success')(w);
    w.unlisted[list] = 1;
  }]),
  ['runs-incomplete', 'branch list without the head run', (w) => {
    head('starved', 'success')(w);
    w.hideHeadRun = true;
  }],
  ['macos-missing', 'no CI run at the head', (w) => { w.headRuns = []; }],
  ['macos-missing', 'renamed macOS job', (w) => { w.headRuns[0].jobs[1].name = 'Mac build'; }],
  ['macos-missing', 'macOS result from another app', (w) => {
    w.headRuns[0].jobs.pop();
    w.checkRuns.push({ id: 11, name: MACOS_JOBS[1], status: 'completed', conclusion: 'success', app: { id: 6 } });
  }],
  ['macos-failed', 'rerun without a runner after a failure', (w) => {
    head('failure', 'success')(w);
    w.headRuns[0].jobs.push(attempt(300, 0, 'starved', 2));
  }],
  ['macos-failed', 'second run without a runner after a failure', (w) => { w.headRuns = [ciRun(21, 'starved', 'success'), ciRun(20, 'failure', 'success')]; }],
  ['macos-failed', 'failed rerun of a green macOS job', (w) => { w.headRuns[0].jobs.push(attempt(300, 0, 'failure', 2)); }],
  ...['scripts/check-core-dependencies.mjs', 'scripts/new.mjs', '.github/workflows/ci.yml'].map((file) => [
    'macos-unproven', `no runner and a no-app-change verdict on ${file}`, (w) => {
      changes('docs/README.md', file)(w);
      run(w.io, ['verdict', '7', '--result', 'pass', '--checks', CHECKS_CHANGED, '--no-app-change', 'checks', ...RISKS, ...faultOptions(w)]);
      head('success', 'starved')(w);
    }, 'docs']),
  ['main-red', 'failed macOS core job on main', main(['failure', 'success'])],
  ['main-red', 'failed Mac build job on main', main(['success', 'failure'])],
  ['main-red', 'cancelled on a runner on main', main(['success', 'cancelledOnRunner'])],
  ['main-red', 'newer main run without a runner over a failure', main(['starved', 'starved'], ['success', 'failure'], ['success', 'success'])],
  ['main-red', 'running main job over a failure', main(['success', 'running'], ['success', 'failure'])],
  ['main-red', 'failure listed after an older success', (w) => { w.mainRuns = [ciRun(9, 'success', 'success'), ciRun(10, 'success', 'failure')]; }],
  ['main-red', 'rerun without a runner over a failure on main', (w) => {
    main(['success', 'failure'])(w);
    w.mainRuns[0].jobs.push(attempt(200, 1, 'starved', 2));
  }],
  ['main-red', 'running rerun of a failure on main', (w) => {
    main(['success', 'failure'], ['success', 'success'])(w);
    w.mainRuns[0].jobs.push(attempt(200, 1, 'running', 2));
  }],
  ['main-red', 'cancelled on a runner on main while a newer run started', (w) => {
    main(['success', 'starved'], ['success', 'cancelledOnRunner'])(w);
    w.mainRuns[1].jobs[1].completed_at = minute(11);
  }],
  ['main-red', 'second job of the same name over a failure on main', (w) => {
    main(['success', 'failure'], ['success', 'success'])(w);
    w.mainRuns[0].jobs.push({ ...w.mainRuns[0].jobs[1], ...ATTEMPTS.success, id: 200 });
  }],
  ['main-red', 'green main run of a fork over a failure', (w) => {
    w.mainRuns = [{ ...ciRun(11, 'success', 'success'), event: 'pull_request' }, ciRun(10, 'success', 'failure')];
  }],
  ['main-red', 'fix for main without a runner', (w) => {
    run(w.io, [...withManifest(w), '--checks', FIXES_MAIN]);
    main(['success', 'failure'])(w);
    head('success', 'starved')(w);
  }],
  ['main-unknown', 'no macOS result on main', main(['starved', 'success'], ['queued', 'success'])],
  ['main-unknown', 'no runs on main', main()],
  ['results-unproven', 'suite listed at the head commit without a result', (w) => {
    w.suites.head = CAPTURE_SUITES;
  }],
  ['private-text', 'machine path in the title', (w) => { w.pr.title = `fix ${PRIVATE_PATH}`; }],
  ['private-text', 'email address in a commit message', (w) => { w.commits[0].commit.message += `\n${PRIVATE_EMAIL}`; }],
  ['commits-incomplete', 'commit list cut short', (w) => { w.pr.commits = 2; }],
  ['status-mismatch', 'app change behind a docs-only verdict', changes('core/a.rs'), 'docs'],
];

function selfTest() {
  const problems = [];
  const planted = new Set();
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'turnlilt-merge-gate-')));
  let count = 0;
  const test = (name, body) => {
    count += 1;
    try {
      body(fakeWorld(path.join(root, String(count))));
    } catch (error) {
      problems.push(`${name}: ${error.message}`);
    }
  };
  const expect = (ok, problem) => { if (!ok) throw new Error(problem); };
  const expectWrites = (world, ...calls) => expect(JSON.stringify(world.writes) === JSON.stringify(calls), 'wrote something else to GitHub');
  const saveManifest = (world) => {
    fs.writeFileSync(world.file('manifest.json'), JSON.stringify(world.manifest));
    for (const { file, manifest } of world.faultRuns) fs.writeFileSync(file, JSON.stringify(manifest));
  };
  const expectRefusal = (world, code, argv) => {
    planted.add(code);
    world.writes = [];
    let refusal;
    try {
      run(world.io, argv);
    } catch (error) {
      if (!(error instanceof Refusal)) throw error;
      refusal = error;
    }
    expect(refusal, 'was accepted');
    expect(refusal.code === code, `expected ${code}, got ${refusal.code}`);
    expect(!refusal.message.includes('someone'), 'the refusal repeats a private value');
    expectWrites(world);
  };
  const accept = (world, kind) => {
    if (kind === 'docs') docsChange(world);
    if (kind === 'normal') normalChange(world);
    if (kind === 'reused') earlierFaults([])(world);
    saveManifest(world);
    run(world.io, kind === 'docs' ? DOCS_ONLY : withManifest(world));
  };

  try {
    for (const [code, name, plant, argv = withManifest] of VERDICT_CASES) {
      test(`verdict, ${name}`, (world) => {
        plant(world);
        saveManifest(world);
        expectRefusal(world, code, argv(world));
        expect(!fs.existsSync(world.io.root), 'was refused after writing a record');
      });
    }
    for (const [code, name, plant, kind] of MERGE_CASES) {
      test(`merge, ${name}`, (world) => {
        accept(world, kind);
        plant(world);
        expectRefusal(world, code, MERGE);
      });
    }
    for (const kind of ['manifest', 'normal', 'docs']) {
      test(`accepted ${kind} control`, (world) => {
        accept(world, kind);
        const proof = kind === 'docs' ? 'documents only, no app change (documentation)'
          : `${kind === 'normal' ? 'normal' : 'high'} risk, manifest ${sha256(fs.readFileSync(world.file('manifest.json'))).slice(0, 16)}, screen locked${kind === 'normal' ? '' : ', faults 1+0, 4 at night'}`;
        expectWrites(world, ['api', '--method', 'POST', `repos/o/r/statuses/${HEAD}`,
          '-f', 'state=success', '-f', `context=${CONTEXT}`, '-f', `description=pass, ${proof}, checks launch quit`]);
        world.writes = [];
        run(world.io, [...MERGE, '--dry-run']);
        expectWrites(world);
        run(world.io, MERGE);
        expectWrites(world, ['pr', 'merge', '7', '--repo', 'o/r', '--squash', '--match-head-commit', HEAD,
          '--subject', 'test: sample (#7)', '--body', kind === 'manifest'
            ? 'Why.\n\nPlanted faults: 1 run, 0 reused, 4 left for the night.\nRisks tested: late-quit.' : 'Why.']);
      });
      const again = (world) => (kind === 'docs' ? DOCS_ONLY : withManifest(world));
      const finish = (world, time) => {
        world.manifest.finishedAt = new Date(time).toISOString();
        saveManifest(world);
      };
      for (const [name, forget] of [
        ['fail', () => {}],
        ['fail that was only recorded', (world) => { world.statuses = []; }],
        ['fail that was only posted', (world) => fs.rmSync(recordFile(world.io, 7))],
      ]) {
        test(`${kind} pass without --replace-fail after a ${name}`, (world) => {
          accept(world, kind);
          run(world.io, FAIL);
          forget(world);
          finish(world, Date.now() + 60_000);
          expectRefusal(world, 'fail-stands', again(world));
          expect(readRecord(world.io, 7)?.result !== 'pass', 'recorded the pass');
        });
        if (kind === 'docs') continue;
        test(`old manifest pass with --replace-fail after a ${name}`, (world) => {
          accept(world, kind);
          run(world.io, FAIL);
          forget(world);
          expectRefusal(world, 'fail-stands', [...again(world), '--replace-fail']);
        });
      }
      test(`accepted ${kind} pass that replaces a fail`, (world) => {
        accept(world, kind);
        run(world.io, FAIL);
        finish(world, Date.now() + 60_000);
        run(world.io, [...again(world), '--replace-fail']);
        run(world.io, MERGE);
      });
    }
    for (const [recorded, posted] of [['2021', '2023'], ['2023', '2021']]) {
      test(`manifest pass between a fail recorded in ${recorded} and posted in ${posted}`, (world) => {
        world.manifest.finishedAt = '2022-01-01T00:00:00.000Z';
        saveManifest(world);
        run(world.io, FAIL);
        editRecord(world, { recordedAt: `${recorded}-01-01T00:00:00.000Z` });
        setStatus(world, { created_at: `${posted}-01-01T00:00:00Z` });
        expectRefusal(world, 'fail-stands', [...withManifest(world), '--replace-fail']);
      });
    }
    for (const [name, kind, plant] of [
      ['both jobs without a runner and a manifest', 'manifest', head('starved', 'starved')],
      ['queued jobs and a manifest', 'manifest', head('queued', 'queued')],
      ['no runner and a documents change', 'docs', head('starved', 'queued')],
      ['macOS jobs that CI skipped for documents', 'docs', (w) => { head('skipped', 'skipped')(w); w.headRuns[0].jobs.shift(); }],
      ['documents run on main after a green run', 'manifest', main(['skipped', 'skipped'], ['success', 'success'])],
      ['complete run for a normal change without a runner', 'manifest', (w) => {
        normalChange(w);
        w.manifest.fullSet = true;
        saveManifest(w);
        run(w.io, withManifest(w));
        head('starved', 'starved')(w);
      }],
      ['macOS job without a runner that a rerun copied', 'manifest', (w) => {
        head('success', 'starved')(w);
        w.headRuns[0].jobs.push(attempt(300, 1, 'copied', 2));
      }],
      ['copied macOS job on main after a green run', 'manifest', (w) => {
        main(['success', 'starved'], ['success', 'success'])(w);
        w.mainRuns[0].jobs.push(attempt(300, 1, 'copied', 2));
      }],
      ['rerun without a runner after a success', 'manifest', (w) => { w.headRuns[0].jobs.push(attempt(300, 0, 'starved', 2)); }],
      ['hosted success after a failure in an earlier run', 'manifest', (w) => { w.earlierRuns = [ciRun(19, 'failure', 'failure')]; }],
      ['no runner after an earlier run fixed a failure', 'manifest', earlier(['success', 'success'], ['failure', 'success'])],
      ['no runner while the other job failed before', 'manifest', earlier(['success', 'failure'])],
      ['no runner after a push cancelled the earlier job', 'manifest', (w) => {
        earlier(['cancelledOnRunner', 'success'])(w);
        w.earlierRuns[0].jobs[0].completed_at = minute(20.1);
      }],
      ['no runner and a failure of an older pull request from the same branch', 'manifest', (w) => {
        earlier(['failure', 'success'])(w);
        w.earlierRuns[0].created_at = minute(1);
      }],
      ['no runner and a failure of another open pull request', 'manifest', (w) => {
        earlier(['failure', 'success'])(w);
        w.earlierRuns[0].pull_requests = [{ number: 8 }];
      }],
      ['no runner and a failure of a fork with the same branch name', 'manifest', (w) => {
        earlier(['failure', 'success'])(w);
        w.earlierRuns[0].head_repository = { id: 4 };
      }],
      ['green rerun of a failed macOS job', 'manifest', (w) => {
        head('failure', 'success')(w);
        w.headRuns[0].jobs.unshift(attempt(300, 0, 'success', 2));
      }],
      ['running rerun of a green job on main', 'manifest', (w) => { w.mainRuns[0].jobs.push(attempt(200, 1, 'running', 2)); }],
      ['running jobs on main after a green run', 'manifest', main(['running', 'queued'], ['success', 'success'])],
      ['older failure on main before a success', 'manifest', main(['starved', 'success'], ['success', 'failure'], ['failure', 'success'])],
      ['newest run on main without jobs yet', 'docs', main([], ['success', 'success'])],
      ...MACOS_JOBS.map((name) => [`starved ${name} that GitHub requires`, 'manifest', (w) => {
        w.required.push({ context: name, app_id: 5 });
        w.checkRuns.push({ id: 11, name, status: 'completed', conclusion: 'cancelled', app: { id: 5 } });
        head('starved', 'starved')(w);
      }]),
      ['fix for a red main', 'manifest', (w) => {
        run(w.io, [...withManifest(w), '--checks', FIXES_MAIN]);
        main(['failure', 'failure'])(w);
      }],
    ]) {
      test(`accepted ${name}`, (world) => {
        accept(world, kind);
        plant(world);
        world.writes = [];
        run(world.io, MERGE);
        expect(world.writes.length === 1 && world.writes[0][1] === 'merge', 'did not merge');
      });
    }
    for (const [name, plant, reruns] of [
      ['no runner', main(['success', 'starved'], ['success', 'success']), [101]],
      ['two jobs without a runner', main(['starved', 'starved']), [100, 101]],
      ['two attempts without a runner', (w) => { main(['success', 'starved'])(w); w.mainRuns[0].jobs.push(attempt(200, 1, 'starved', 2)); }, [200]],
      ['a job without a runner that a rerun copied', (w) => { main(['success', 'starved'])(w); w.mainRuns[0].jobs.push(attempt(200, 1, 'copied', 2)); }, [200]],
      ['a second rerun that GitHub refuses', (w) => { main(['starved', 'starved'])(w); w.refuseWrite = (args) => args.at(-1).includes('/101/'); }, [100]],
      ['only an older run without a runner', main(['success', 'success'], ['starved', 'starved']), []],
      ['no runner before a documents run', main(['skipped', 'skipped'], ['success', 'starved']), [91]],
      ['a failure', main(['success', 'failure']), []],
      ['an unfinished run', (w) => { main(['success', 'starved'])(w); w.mainRuns[0].status = 'in_progress'; }, []],
      ['no runner before an unfinished night run', (w) => {
        main(['success', 'starved'])(w);
        w.mainRuns.unshift({ ...ciRun(11), event: 'schedule', status: 'in_progress' });
      }, [101]],
    ]) {
      test(`rerun-main with ${name}`, (world) => {
        plant(world);
        run(world.io, ['rerun-main', '--dry-run']);
        expectWrites(world);
        run(world.io, ['rerun-main']);
        expectWrites(world, ...reruns.map((id) => ['api', '--method', 'POST', `repos/o/r/actions/jobs/${id}/rerun`]));
      });
    }
    test('rerun-main that GitHub refuses', (world) => {
      main(['starved', 'starved'])(world);
      world.refuseWrite = () => true;
      let error;
      try {
        run(world.io, ['rerun-main']);
      } catch (thrown) {
        error = thrown;
      }
      expect(error?.message === 'refused by GitHub', 'hid the refusal');
    });
    test('rerun-main without runs on main', (world) => {
      world.mainRuns = [];
      expectRefusal(world, 'main-unknown', ['rerun-main']);
    });
    test('rerun-main from a changed gate', (world) => {
      world.scripts[0].sha = MOVED;
      expectRefusal(world, 'not-from-main', ['rerun-main']);
    });
    test('accepted capture tests and lint', (world) => {
      withCapture(world);
      saveManifest(world);
      run(world.io, withManifest(world));
      head('starved', 'starved')(world);
      run(world.io, MERGE);
    });
    // A pull request that breaks the list fails here, before the gate on main refuses every manifest.
    test('suite list of this checkout', () => parseSuites(fs.readFileSync(path.join(REPOSITORY, SUITE_LIST), 'utf8')));
    test('manifest pass without a finish time after a fail', (world) => {
      delete world.manifest.finishedAt;
      saveManifest(world);
      run(world.io, FAIL);
      expectRefusal(world, 'fail-stands', [...withManifest(world), '--replace-fail']);
    });
    const inGuest = (world, checks = 'launch,quit') => {
      world.manifest.environment.machine = 'guest';
      saveManifest(world);
      return [...withManifest(world), '--checks', checks];
    };
    test('accepted run in a guest, which every public text names', (world) => {
      run(world.io, inGuest(world));
      expect(world.statuses[0].description.endsWith(', in a macOS guest, screen locked, faults 1+0, 4 at night, checks launch quit'), `posted ${world.statuses[0].description}`);
      world.writes = [];
      run(world.io, [...MERGE, '--dry-run']);
      run(world.io, MERGE);
      expect(world.writes[0].at(-1).startsWith('Why.\n\nVerified in a macOS guest.\nPlanted faults: 1 run,'), `wrote ${world.writes[0].at(-1)}`);
      expect(world.said.filter((line) => line.includes(', verified in a macOS guest')).length === 2, 'did not say so');
    });
    test('failed run in a guest', (world) => {
      inGuest(world);
      run(world.io, [...FAIL, '--manifest', world.file('manifest.json')]);
      expect(world.statuses[0].description.includes(', in a macOS guest,'), 'did not say so');
    });
    test('guest status of the longest length, and one character more', (world) => {
      run(world.io, inGuest(world, 'a'));
      const checks = 'a'.repeat(DESCRIPTION_LIMIT - world.statuses[0].description.length + 1);
      run(world.io, inGuest(world, checks));
      const { description } = world.statuses[0];
      expect(description.length === DESCRIPTION_LIMIT && description.includes('in a macOS guest') && description.endsWith(checks), `posted ${description}`);
      run(world.io, MERGE);
      expectRefusal(world, 'long-text', inGuest(world, `${checks}a`));
    });
    for (const [name, recorded] of [['a Mac', 'mac'], ['no machine, as from an older gate', undefined]]) {
      test(`guest run with a record and status for ${name}`, (world) => {
        run(world.io, inGuest(world));
        editRecord(world, { machine: recorded });
        setStatus(world, { description: world.statuses[0].description.replace(', in a macOS guest', '') });
        expectRefusal(world, 'status-mismatch', MERGE);
      });
    }
    test('accepted reviewed change to a check', (world) => {
      changes('core/a.rs', 'scripts/x.mjs')(world);
      saveManifest(world);
      run(world.io, REVIEWED(world));
      run(world.io, MERGE);
    });
    for (const [name, files, needed, older] of NEEDS) {
      test(`faults needed again after a change of ${name}`, (world) => {
        // main is far behind, so that the pull request itself needs every fault.
        changes(`${VERIFY}/verify.mjs`)(world);
        earlierFaults(files, older)(world);
        saveManifest(world);
        run(world.io, ['faults', ...faultOptions(world)]);
        expect(world.said.join(' ') === needed, `needs ${world.said.join(' ')}`);
        const isUnnamed = world.noted.some((line) => line === `Changed files that no rule names: ${files[0]}`);
        expect(isUnnamed === name.endsWith('which no rule names'), 'named the file wrongly');
      });
    }
    test('accepted result from before a change of shared code', (world) => {
      earlierFaults(['Cargo.lock', PATCHED['dock-icon']])(world);
      changes('apps/turnlilt/src/windows.rs', ...world.since)(world);
      world.faultRuns.push(world.faultRun('faults', HEAD, ['ignored-quit', 'dock-icon', 'failing-core']));
      saveManifest(world);
      run(world.io, withManifest(world));
      expect(world.said.some((line) => line === 'Faults reused from earlier commits: slow-quit'), 'did not name the reused fault');
      run(world.io, MERGE);
      expect(world.writes.at(-1).at(-1).includes(', 1 reused, '), 'did not say so');
    });
    test('sample fault that another fault makes unnecessary', (world) => {
      const listed = () => {
        saveManifest(world);
        world.said = [];
        run(world.io, ['faults', ...faultOptions(world)]);
        return world.said.join(' ');
      };
      // The files of slow-quit and lost-words, whose journey and suite the sample covers with a faster fault.
      changes('Cargo.lock', PATCHED['slow-quit'], PATCHED['lost-words'])(world);
      world.faultRuns = [];
      expect(listed() === 'dock-icon slow-quit lost-words', `lists ${listed()}`);
      world.faultRuns = [world.faultRun('faults', HEAD, ['dock-icon', 'slow-quit', 'lost-words'])];
      expect(listed() === '', `still lists ${listed()}`);
      run(world.io, withManifest(world));
      expect(world.said.some((line) => line === 'Faults left for the night: ignored-quit failing-core'), 'did not say what is left out');
      run(world.io, MERGE);
      // Reused results prove nothing about a later change of shared code.
      world.since = ['Cargo.lock'];
      world.faultRuns = [world.faultRun('earlier', EARLIER, ['dock-icon', 'slow-quit', 'lost-words'])];
      expect(listed() === SAMPLE, `lists ${listed()} after a change of shared code`);
      world.faultRuns.push(world.faultRun('faults', HEAD, ['dock-icon']));
      saveManifest(world);
      expectRefusal(world, 'faults-missing', withManifest(world));
    });
    test('sample fault that ends at another check than the one that runs', (world) => {
      changes('Cargo.lock', PATCHED['lost-words'])(world);
      Object.assign(world.sources, listOf({ 'failing-core': { suite: 'core', check: 'tests-ran' } }));
      world.faultRuns = [];
      saveManifest(world);
      run(world.io, ['faults']);
      expect(world.said.join(' ') === 'ignored-quit dock-icon failing-core lost-words', `lists ${world.said.join(' ')}`);
    });
    test('accepted change of a file that no rule names', (world) => {
      changes('new-place/a.rs')(world);
      saveManifest(world);
      run(world.io, withManifest(world));
      expect(world.said.some((line) => line === 'Changed files that no rule names: new-place/a.rs'), 'the verdict does not name it');
      run(world.io, MERGE);
      expect(world.writes.at(-1).at(-1).includes('\nNo rule names these files: new-place/a.rs\n'), 'the merge does not name it');
    });
    const on = 'the last run, at e5e5e5e,';
    for (const [name, plant, text] of [
      ['that caught every fault', () => {}],
      ['followed by a change of one file of the app', (w) => { w.sinceNight = ['apps/turnlilt/src/app.rs', 'docs/a.md']; }],
      ['that missed a fault', (w) => { w.issues = [nightIssue({ missed: ['slow-quit', 'dock-icon'] })]; }, `${on} missed slow-quit dock-icon`],
      ['that failed without a fault', (w) => { w.issues = [nightIssue({ failed: true })]; }, `${on} failed without a planted fault`],
      ['that did not finish', (w) => { w.issues = [nightIssue({ left: 9 })]; }, `${on} left 9 faults`],
      ['before a change of shared code', (w) => { w.sinceNight = ['docs/a.md', 'Cargo.lock']; }, `since ${on} shared code has changed on main: Cargo.lock`],
      ['of a commit that is not here', (w) => { w.sinceNight = null; }, `since ${on} something has changed on main that cannot be read here`],
      ['that never ran', (w) => { w.issues = []; }, 'no finished run is reported yet'],
      ['in an issue without a result', (w) => { w.issues[0].body = null; }, 'no finished run is reported yet'],
      ['in an issue of someone else', (w) => { w.issues[0].user.login = 'stranger'; }, 'no finished run is reported yet'],
      ['in a pull request', (w) => { w.issues[0].pull_request = {}; }, 'no finished run is reported yet'],
    ]) {
      test(`verdict after a night run ${name}`, (world) => {
        plant(world);
        accept(world);
        const line = text && `Night run: ${text}.`;
        const said = () => world.said.filter((it) => it.startsWith('Night run')).join();
        expect(said() === (line ?? ''), `said ${said()}`);
        run(world.io, MERGE);
        const written = world.writes.at(-1).at(-1);
        expect(line ? written.includes(`\n${line}\n`) : !written.includes('Night run'), `wrote ${written}`);
      });
    }
    test('accepted run that missed only a fault that this change does not touch', (world) => {
      const { manifest } = world.faultRuns[0];
      manifest.outcome = 'fail';
      Object.assign(manifest.faults[1], { outcome: 'missed', failedCheck: null });
      saveManifest(world);
      run(world.io, withManifest(world));
      run(world.io, MERGE);
    });
    test('list of the faults that a commit still needs', (world) => {
      changes('Cargo.lock')(world);
      saveManifest(world);
      const listed = (...options) => {
        world.said = [];
        run(world.io, ['faults', ...options]);
        return world.said.join(' ');
      };
      expect(listed() === SAMPLE, 'did not list the sample');
      world.faultRuns = [world.faultRun('faults', HEAD, ['dock-icon'])];
      saveManifest(world);
      expect(listed(...faultOptions(world)) === 'ignored-quit failing-core', 'did not leave out the result');
      docsChange(world);
      expect(listed() === '' && world.noted.at(-1).includes('needs no planted fault'), 'listed a fault for documents');
      expectWrites(world);
    });
    test('planted faults of this checkout', () => {
      const read = (file) => fs.readFileSync(path.join(REPOSITORY, file), 'utf8');
      const tracked = execute('git', ['-C', REPOSITORY, 'ls-files', '-z']).split('\0').filter(Boolean);
      const patches = fs.readdirSync(path.join(REPOSITORY, VERIFY, 'patches')).map((name) => `${VERIFY}/patches/${name}`);
      const now = readFaults(read, patches.flatMap((patch) => read(patch).split('\n').filter((line) => /^(?:--- a|\+\+\+ b)\/|^\+\s*fn /.test(line)).map((line) => [patch, line])),
        tracked.filter((file) => /^(?:apps|core)\/.*\.rs$/.test(file)).flatMap((file) => read(file).split('\n').filter((line) => /^\s*fn /.test(line)).map((line) => [file, line])));
      const reach = (file, before = now) => touchedFaults([file], before, now);
      const touched = (...args) => reach(...args).ids;
      const ids = [...now.faults.keys()];
      expect(ids.length > 100 && now.journeys.size > 30, 'found too few faults or journeys');
      for (const [id, { patch, breaks, testFiles, suite, journey }] of now.faults) {
        expect(touched(patch).includes(id) && breaks.size && [...breaks].every((file) => touched(file).includes(id)), `${id} ignores its patch or what it breaks`);
        const changedJourney = { ...now, journeys: new Map([...now.journeys, [journey, 'changed']]) };
        expect(suite || touched(`${VERIFY}/journeys.mjs`, changedJourney).includes(id), `${id} ignores its journey`);
        expect(testFiles.every((file) => touched(file).includes(id)), `${id} ignores its test`);
      }
      const crates = new Set(Object.values(now.suites).flatMap(({ tests }) => tests));
      for (const tests of crates) expect(tracked.some((file) => file === tests || file === `${tests}/Cargo.toml`), `${tests} is not a script or a crate`);
      const shared = tracked.filter((file) => /(?:^|\/)(?:Cargo\.(?:toml|lock)|build\.(?:rs|sh)|models\.json|rust-toolchain\.toml)$|\.swift$/.test(file) && !/^experiments\/|launch-check/.test(file));
      expect(shared.length > 12, 'found too few shared files');
      const sampled = ids.filter((id) => now.sample.has(id));
      const forJourneys = sampled.filter((id) => now.faults.get(id).journey);
      for (const file of shared) {
        expect(touched(file).join() === (file.endsWith('.swift') ? forJourneys : sampled).join(), `${file} does not need the sample`);
        expect(!reach(file).unnamed.length, `no rule names ${file}`);
      }
      for (const file of ['new.rs', 'core/new.rs']) expect(touched(file).join() === sampled.join() && reach(file).unnamed.join() === file, `${file} is not reported`);
      // Each suite and journey that has a fault, and each check that ends a suite, stays proven.
      const covered = (key) => (list) => new Set(list.map((id) => now.faults.get(id)[key]).filter(Boolean)).size;
      for (const key of ['suite', 'journey']) expect(covered(key)(sampled) === covered(key)(ids), `the sample leaves out a ${key}`);
      const checks = (list) => new Set(list.map((id) => now.faults.get(id)).filter(({ suite }) => suite).map(({ check }) => check)).size;
      expect(checks(sampled) === checks(ids) && sampled.length < ids.length / 2, 'the sample leaves out a check, or is no sample');
    });
    test('risk of what nobody has named', () => {
      const tracked = execute('git', ['-C', REPOSITORY, 'ls-files', '-z']).split('\0').filter(Boolean);
      const folders = new Set(tracked.map((file) => path.dirname(file)).filter((folder) => !DOCUMENTS.test(`${folder}/`)));
      expect(folders.size > 20, 'found no folders');
      for (const name of ['', ...[...folders].flatMap((folder) => [`${folder}/new.rs`, `${folder}/new/theme.rs`]), 'docs', 'docs.rs', 'plans.md', 'src/docs/a.md', 'AGENTS.md', '"docs/\\303.md"']) {
        expect(riskOf([name]).risk === 'high' && riskOf(['docs/a.md', ...Object.keys(NORMAL), name]).risk === 'high', `${name} is not high`);
      }
      expect(riskOf([]).risk === 'high' && riskOf(['docs/a.md', 'plans/b.md']).risk === 'documents', 'documents are wrong');
    });
    test('files and journeys of normal risk', () => {
      const verify = path.join(REPOSITORY, 'apps/macos/Verify');
      const journeys = fs.readFileSync(path.join(verify, 'journeys.mjs'), 'utf8');
      const patches = fs.readdirSync(path.join(verify, 'patches')).map((name) => fs.readFileSync(path.join(verify, 'patches', name), 'utf8')).join('\n');
      for (const [file, ids] of Object.entries(NORMAL)) {
        const code = fs.readFileSync(path.join(REPOSITORY, file), 'utf8');
        const found = /\b(?:unsafe|extern|include|Command|env|fs|net|process|thread)\b|\w+!\s*\{|#!?\[(?:path|allow)/.exec(code);
        expect(!found, `${file} does more than show something: ${found}`);
        expect(!patches.includes(`+++ b/${file}\n`), `a planted fault breaks ${file}, so it decides something`);
        expect(ids.length && ids.every((id) => new RegExp(`^  '?${id}'?: \\{$`, 'm').test(journeys)), `${file} names an unknown journey`);
      }
    });
    test('check IDs with a slash or an underscore', (world) => {
      for (const id of ['a/b', 'a_b']) {
        let error;
        try {
          run(world.io, ['verdict', '7', '--result', 'fail', '--checks', id]);
        } catch (thrown) {
          error = thrown;
        }
        expect(error instanceof UsageError, `accepted ${id}`);
      }
    });
    test('accepted green rerun of a red check', (world) => {
      accept(world);
      world.checkRuns.unshift({ ...world.checkRuns[0], id: 9, conclusion: 'failure' });
      run(world.io, MERGE);
    });
    test('accepted fail without a manifest', (world) => {
      run(world.io, FAIL);
      expect(world.statuses[0]?.state === 'failure', 'did not post a failure');
    });
    test('accepted dry-run verdict', (world) => {
      saveManifest(world);
      run(world.io, [...withManifest(world), '--dry-run']);
      expectWrites(world);
      expect(!fs.existsSync(world.io.root), 'wrote a record');
    });
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
  for (const code of Object.keys(REFUSALS)) if (!planted.has(code)) problems.push(`${code} has no planted case`);
  return { problems, count };
}

try {
  const argv = process.argv.slice(2);
  if (argv.length === 1 && (argv[0] === '--help' || argv[0] === '-h')) {
    say(USAGE);
  } else if (argv.length === 1 && argv[0] === 'risk') {
    const { risk, because, journeys } = riskOf(fs.readFileSync(0, 'utf8').split('\n').filter(Boolean));
    say([risk, because ?? journeys.join(' ')].filter(Boolean).join('\n'));
  } else if (argv.length === 1 && argv[0] === '--self-test') {
    const { problems, count } = selfTest();
    for (const problem of problems) say(`FAIL ${problem}`);
    if (problems.length) process.exit(1);
    say(`Merge gate self-test passed: ${count} cases, ${Object.keys(REFUSALS).length} refusals.`);
  } else {
    run(realIo(), argv);
  }
} catch (error) {
  // An uncaught error would print a stack with machine paths.
  const kind = error instanceof Refusal ? 'Refused' : error instanceof UsageError ? 'Wrong usage' : 'Merge gate stopped';
  say(`${kind}: ${error.message}`);
  if (error instanceof UsageError) say(USAGE);
  process.exit(error instanceof UsageError ? 64 : 1);
}
