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

const USAGE = `usage:
  merge-gate.mjs verdict <pr> --result pass --manifest <path> --checks <ids> [--dry-run]
  merge-gate.mjs verdict <pr> --result pass --no-app-change <reason> --checks <ids> [--dry-run]
  merge-gate.mjs verdict <pr> --result fail --checks <ids> [--manifest <path>] [--dry-run]
  merge-gate.mjs merge <pr> [--dry-run]
  merge-gate.mjs --self-test

verdict  Run by the verifying session, never by the author of the change. A pass needs the
         manifest.json of a full, clean, passing "verify.sh run" at the pull request's head commit.
         --no-app-change is for pull requests whose files the app journeys cannot observe. The
         script decides that from the changed files. Run it in a clean checkout of the head commit.
         It posts the commit status verify/mac-local and keeps a record in .evidence/verdicts/ of
         the main checkout, which every worktree shares.
merge    Squashes the exact commit that has a passing verdict and green required checks.

--checks lists comma-separated IDs of what the verifier checked. --dry-run checks everything, but
posts, records and merges nothing.

What the status proves: the author and the verifier use one GitHub account, so verify/mac-local
binds a result to a commit and its evidence. It does not prove who verified.

Exit codes: 0 done, 1 refused or stopped, 64 wrong usage.`;

const CONTEXT = 'verify/mac-local';
const BASE = 'main';
const DESCRIPTION_LIMIT = 140; // GitHub rejects longer status descriptions.

// Paths that cannot change what the app journeys see. Anything else needs a journey run. Never add
// .gitignore: it decides what counts as a clean tree. Remove an entry if the app build starts to read it.
const NOT_OBSERVABLE = [
  /^(?:docs|plans|formal|scripts)\//,
  /^\.claude\/skills\//,
  /^\.github\/workflows\//,
  /^(?:AGENTS|CLAUDE|README)\.md$/,
];

const REFUSALS = {
  'not-open': 'the pull request is not open',
  'wrong-base': `the pull request does not target ${BASE}; retarget it first`,
  'manifest-unreadable': 'the manifest is missing or is not a version 1 verify.sh manifest',
  'stale-head': 'the manifest is for another commit; run verify.sh at the pull request head',
  'wrong-kind': 'the manifest is not from "verify.sh run"',
  'failed-run': 'the run or one of its journeys did not pass',
  'dirty-tree': 'the run did not start from a clean tree',
  'partial-set': 'the run did not cover every journey; run verify.sh run without names',
  'missing-file': 'an evidence file is missing',
  'outside-evidence': 'an evidence path leaves the run directory',
  'tampered-evidence': 'an evidence file no longer matches its recorded size and SHA-256',
  'files-incomplete': 'GitHub did not list every changed file',
  'app-change': 'the journeys may observe this change; verify it with a manifest',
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
const getPages = (io, url) => JSON.parse(io.gh(['api', '--paginate', '--slurp', `${url}?per_page=100`]));

function readPullRequest(io, number) {
  const repo = get(io, 'repos/{owner}/{repo}');
  const api = `repos/${repo.full_name}`;
  const pr = get(io, `${api}/pulls/${number}`);
  if (pr.state !== 'open') refuse('not-open');
  return { number, api, repo: repo.full_name, ownerId: repo.owner.id, data: pr, head: pr.head.sha };
}

/** Requires that the journeys cannot observe any changed file. A rename counts at both paths. */
function requireNoAppChange(io, pr) {
  // The changed files depend on the base, and the status stays on the commit if the base changes.
  if (pr.data.base.ref !== BASE) refuse('wrong-base');
  const files = getPages(io, `${pr.api}/pulls/${pr.number}/files`).flat();
  if (files.length === 0 || files.length !== pr.data.changed_files) refuse('files-incomplete');
  const observable = files.flatMap((file) => [file.filename, file.previous_filename ?? file.filename])
    .find((file) => !NOT_OBSERVABLE.some((pattern) => pattern.test(file)));
  if (observable) refuse('app-change', observable);
}

// --- Verdict

/** Reads the manifest once, so its hash and its checked content are the same bytes. */
function readManifest(file) {
  let bytes, manifest;
  try {
    bytes = fs.readFileSync(file);
    manifest = JSON.parse(bytes);
  } catch {
    refuse('manifest-unreadable');
  }
  if (manifest?.schemaVersion !== 1) refuse('manifest-unreadable');
  return { manifest, dir: path.dirname(fs.realpathSync(file)), hash: sha256(bytes) };
}

function requireProof({ manifest, dir }) {
  if (manifest.kind !== 'run') refuse('wrong-kind');
  if (manifest.outcome !== 'pass') refuse('failed-run');
  if (manifest.cleanTree !== true) refuse('dirty-tree');
  const { journeys, files } = manifest;
  if (manifest.fullSet !== true || !Array.isArray(journeys) || journeys.length === 0) refuse('partial-set');
  if (journeys.some((journey) => journey.outcome !== 'pass')) refuse('failed-run');
  if (!Array.isArray(files)) refuse('manifest-unreadable');
  for (const { id } of journeys) {
    if (!files.some((file) => file.path === `${id}/journey.json`)) refuse('missing-file', `${id}/journey.json is not listed`);
  }
  for (const { path: name, bytes, sha256: hash } of files) {
    const file = path.resolve(dir, name);
    if (name.startsWith('..') || path.relative(dir, file) !== name) refuse('outside-evidence');
    if (!fs.existsSync(file)) refuse('missing-file', name);
    if (fs.realpathSync(file) !== file) refuse('outside-evidence', name); // a symlink
    const data = fs.readFileSync(file);
    if (data.length !== bytes || sha256(data) !== hash) refuse('tampered-evidence', name);
  }
}

/** The status for a record. merge derives it again, so a changed record or status does not match. */
function statusFor({ result, manifestSha256, noAppChange, checks }) {
  const description = postable([
    result,
    ...(manifestSha256 ? [`manifest ${manifestSha256.slice(0, 16)}`] : []),
    ...(noAppChange ? [`no app change (${noAppChange})`] : []),
    `checks ${checks.join(' ')}`,
  ].join(', '));
  if (description.length > DESCRIPTION_LIMIT) refuse('long-text');
  return { state: result === 'pass' ? 'success' : 'failure', context: CONTEXT, description };
}

const recordFile = (io, number) => path.join(io.verdicts, `pr-${number}.json`);

function verdict(io, number, { result, manifest: manifestFile, noAppChange, checks, dryRun }) {
  const pr = readPullRequest(io, number);
  const proof = manifestFile && readManifest(manifestFile);
  if (proof && proof.manifest.commit !== pr.head) refuse('stale-head');
  if (result === 'pass') {
    if (proof) {
      requireProof(proof);
    } else {
      requireNoAppChange(io, pr);
      // Without a manifest, the checkout is what ties the verifier's work to this commit.
      if (io.git(['rev-parse', 'HEAD']).trim() !== pr.head
        || io.git(['status', '--porcelain', '--untracked-files=all']) !== '') refuse('wrong-checkout');
    }
  }
  const record = {
    schemaVersion: 1, pr: number, commit: pr.head, result, checks,
    manifestSha256: proof?.hash, noAppChange, recordedAt: new Date().toISOString(),
  };
  const status = statusFor(record);
  if (dryRun) {
    io.say(`Dry run: would post ${status.state} on ${pr.head}: ${status.description}`);
    return;
  }
  // The record goes first: if posting fails, the two differ and merge refuses.
  fs.mkdirSync(io.verdicts, { recursive: true });
  fs.writeFileSync(recordFile(io, number), `${JSON.stringify(record, null, 2)}\n`);
  io.gh(['api', '--method', 'POST', `${pr.api}/statuses/${pr.head}`,
    ...Object.entries(status).flatMap(([key, value]) => ['-f', `${key}=${value}`])]);
  io.say(`Posted ${status.state} on ${pr.head}: ${status.description}`);
}

// --- Merge

function readRecord(io, number) {
  try {
    const record = JSON.parse(fs.readFileSync(recordFile(io, number), 'utf8'));
    if (record.schemaVersion === 1 && record.pr === number && Array.isArray(record.checks)) return record;
  } catch {
    // Refused below, like a record of another shape.
  }
  return refuse('no-verdict');
}

function requireGreenChecks(io, pr, statuses) {
  const required = get(io, `${pr.api}/branches/${BASE}/protection/required_status_checks`).checks;
  if (!required.length) refuse('check-missing');
  const runs = getPages(io, `${pr.api}/commits/${pr.head}/check-runs`).flatMap((page) => page.check_runs);
  for (const { context, app_id: app } of required) {
    const fromApp = app > 0; // otherwise any source may report it
    // A rerun replaces the earlier run, so only the newest one counts.
    const run = runs.filter(({ name, app: source }) => name === context && (!fromApp || source.id === app))
      .reduce((newest, next) => (newest && newest.id > next.id ? newest : next), undefined);
    const status = fromApp ? undefined : statuses.find((posted) => posted.context === context);
    if (!run && !status) refuse('check-missing', context);
    if ((run && run.conclusion !== 'success') || (status && status.state !== 'success')) refuse('check-not-green', context);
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
  if (pr.data.base.ref !== BASE) refuse('wrong-base');
  if (pr.data.user.id !== pr.ownerId) refuse('not-owner');
  const record = readRecord(io, number);
  if (record.commit !== pr.head) refuse('head-moved');
  if (record.result !== 'pass') refuse('verdict-failed');
  if (!record.manifestSha256) requireNoAppChange(io, pr);
  const statuses = getPages(io, `${pr.api}/commits/${pr.head}/status`).flatMap((page) => page.statuses);
  const posted = statuses.find(({ context }) => context === CONTEXT);
  const expected = statusFor(record);
  if (posted?.state !== expected.state || posted.description !== expected.description) refuse('status-mismatch');
  requireGreenChecks(io, pr, statuses);
  const { subject, body } = squashMessage(io, pr);
  if (dryRun) {
    io.say(`Dry run: would squash #${number} at ${pr.head}: ${subject}`);
    return;
  }
  io.gh(['pr', 'merge', String(number), '--repo', pr.repo, '--squash', '--match-head-commit', pr.head,
    '--subject', subject, '--body', body]);
  io.say(`Merged #${number} at ${pr.head}.`);
}

// --- Commands

const CHECK_ID = /^[A-Za-z0-9][\w./-]*$/;

function run(io, argv) {
  let parsed;
  try {
    parsed = parseArgs({
      args: argv,
      allowPositionals: true,
      options: {
        manifest: { type: 'string' }, result: { type: 'string' }, checks: { type: 'string' },
        'no-app-change': { type: 'string' }, 'dry-run': { type: 'boolean', default: false },
      },
    });
  } catch (error) {
    throw new UsageError(error.message);
  }
  const { manifest, result, checks, 'no-app-change': noAppChange, 'dry-run': dryRun } = parsed.values;
  const [command, pr, ...extra] = parsed.positionals;
  if (!['verdict', 'merge'].includes(command) || !/^[1-9]\d*$/.test(pr ?? '') || extra.length) {
    throw new UsageError('name a command and a pull request number');
  }
  if (command === 'merge') {
    if ([manifest, result, checks, noAppChange].some((value) => value !== undefined)) throw new UsageError('merge takes only --dry-run');
    return merge(io, Number(pr), { dryRun });
  }
  const ids = (checks ?? '').split(',').map((id) => id.trim());
  if (!ids.every((id) => CHECK_ID.test(id))) throw new UsageError('--checks needs comma-separated IDs, such as launch,toggle');
  if (result !== 'pass' && result !== 'fail') throw new UsageError('--result must be pass or fail');
  if (manifest === '' || noAppChange?.trim() === '') throw new UsageError('--manifest and --no-app-change need a value');
  if (result === 'pass' && (manifest === undefined) === (noAppChange === undefined)) {
    throw new UsageError('a pass needs either --manifest or --no-app-change');
  }
  if (result === 'fail' && noAppChange !== undefined) throw new UsageError('a fail does not take --no-app-change');
  return verdict(io, Number(pr), { result, manifest, noAppChange: noAppChange?.trim(), checks: ids, dryRun });
}

/** Prints a line, unless it holds a private value. */
const say = (line) => console.log(isPrivate(line) ? 'A message was withheld because it contains a private value.' : line);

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
  return { gh: (args) => execute('gh', args), git, say, verdicts: path.join(path.dirname(common), '.evidence/verdicts') };
}

// --- Self-test

const HEAD = 'a1'.repeat(20);
const MOVED = 'b2'.repeat(20);
const PRIVATE_PATH = ['', 'Users', 'someone', 'notes'].join('/');
const PRIVATE_EMAIL = ['someone', 'corp.com'].join('@');
const JOURNEY_IDS = ['launch', 'quit'];
const PASS = ['verdict', '7', '--result', 'pass', '--checks', 'launch,quit'];
const DOCS_ONLY = [...PASS, '--no-app-change', 'documentation'];
const MERGE = ['merge', '7'];

/** An acceptable pull request, its evidence and a fake gh and git. A case then breaks one thing. */
function fakeWorld(dir) {
  const evidence = path.join(dir, 'run');
  const world = {
    file: (name) => path.join(evidence, name),
    pr: { state: 'open', title: 'test: sample', base: { ref: 'main' }, head: { sha: HEAD }, user: { id: 1 }, changed_files: 1, commits: 1 },
    files: [{ filename: 'apps/macos/Sources/Turnlilt/main.swift' }],
    commits: [{ commit: { message: 'test: sample\n\nWhy.' } }],
    required: [{ context: 'Core', app_id: 5 }, { context: CONTEXT, app_id: null }],
    checkRuns: [{ id: 10, name: 'Core', status: 'completed', conclusion: 'success', app: { id: 5 } }],
    statuses: [],
    checkout: { head: HEAD, changes: '' },
    writes: [],
  };
  const files = ['build.log', ...JOURNEY_IDS.map((id) => `${id}/journey.json`)].map((name) => {
    const data = `evidence for ${name}\n`;
    fs.mkdirSync(path.dirname(world.file(name)), { recursive: true });
    fs.writeFileSync(world.file(name), data);
    return { path: name, bytes: data.length, sha256: sha256(data) };
  });
  world.manifest = {
    schemaVersion: 1, kind: 'run', commit: HEAD, cleanTree: true, fullSet: true, outcome: 'pass',
    journeys: JOURNEY_IDS.map((id) => ({ id, outcome: 'pass' })), files,
  };
  const answers = {
    'repos/{owner}/{repo}': () => ({ full_name: 'o/r', owner: { id: 1 } }),
    'repos/o/r/pulls/7': () => world.pr,
    'repos/o/r/branches/main/protection/required_status_checks': () => ({ checks: world.required }),
  };
  // Two pages each, so that reading only the first page is noticed.
  const pages = {
    'repos/o/r/pulls/7/files': () => [[], world.files],
    'repos/o/r/pulls/7/commits': () => [[], world.commits],
    [`repos/o/r/commits/${HEAD}/check-runs`]: () => [{ check_runs: [] }, { check_runs: world.checkRuns }],
    [`repos/o/r/commits/${HEAD}/status`]: () => [{ statuses: [] }, { statuses: world.statuses }],
  };
  world.io = {
    verdicts: path.join(dir, 'verdicts'),
    say() {},
    git: ([command]) => (command === 'rev-parse' ? `${world.checkout.head}\n` : world.checkout.changes),
    gh(args) {
      if (args[0] === 'pr') {
        world.writes.push(args);
        return '';
      }
      if (args.includes('POST')) {
        world.writes.push(args);
        const fields = args.filter((_, i) => args[i - 1] === '-f').map((field) => /^(\w+)=(.*)$/s.exec(field).slice(1));
        world.statuses = [Object.fromEntries(fields)];
        return '';
      }
      const url = args.at(-1);
      const answer = args.includes('--paginate') ? pages[url.replace('?per_page=100', '')] : answers[url];
      if (!answer) throw new Error(`the fake gh has no answer for ${url}`);
      return JSON.stringify(answer());
    },
  };
  return world;
}

const withManifest = (world) => [...PASS, '--manifest', world.file('manifest.json')];
const docsChange = (world) => { world.files = [{ filename: 'docs/README.md' }]; };

// [refusal code, what is planted, how, arguments when not a pass with the manifest]
const VERDICT_CASES = [
  ['not-open', 'closed pull request', (w) => { w.pr.state = 'closed'; }],
  ['stale-head', 'manifest for an older commit', (w) => { w.pr.head.sha = MOVED; }],
  ['stale-head', 'fail with a manifest for another commit', (w) => { w.manifest.commit = MOVED; },
    (w) => ['verdict', '7', '--result', 'fail', '--checks', 'launch', '--manifest', w.file('manifest.json')]],
  ['wrong-kind', 'faults manifest', (w) => { w.manifest.kind = 'faults'; }],
  ['failed-run', 'failed run', (w) => { w.manifest.outcome = 'fail'; }],
  ['failed-run', 'failed journey in a passing run', (w) => { w.manifest.journeys[1].outcome = 'fail'; }],
  ['dirty-tree', 'dirty tree', (w) => { w.manifest.cleanTree = false; }],
  ['partial-set', 'partial journey set', (w) => { w.manifest.fullSet = false; }],
  ['partial-set', 'no journeys', (w) => { w.manifest.journeys = []; }],
  ['manifest-unreadable', 'missing manifest', () => {}, (w) => [...PASS, '--manifest', w.file('none.json')]],
  ['manifest-unreadable', 'unknown manifest version', (w) => { w.manifest.schemaVersion = 2; }],
  ['manifest-unreadable', 'manifest without files', (w) => { delete w.manifest.files; }],
  ['missing-file', 'deleted evidence', (w) => fs.rmSync(w.file('build.log'))],
  ['missing-file', 'journey without evidence', (w) => { w.manifest.files.pop(); }],
  ['tampered-evidence', 'changed evidence of the same size', (w) => fs.writeFileSync(w.file('build.log'), 'Evidence for build.log\n')],
  ['tampered-evidence', 'wrong recorded size', (w) => { w.manifest.files[0].bytes += 1; }],
  ['outside-evidence', 'path outside the run', (w) => { w.manifest.files[0].path = '../run/build.log'; }],
  ['outside-evidence', 'symlinked evidence', (w) => {
    fs.renameSync(w.file('build.log'), w.file('../elsewhere.log'));
    fs.symlinkSync('../elsewhere.log', w.file('build.log'));
  }],
  ['app-change', 'docs-only claim on an app change', () => {}, () => DOCS_ONLY],
  ['app-change', 'docs-only claim on an unknown path', (w) => { w.files = [{ filename: 'new-place/readme.md' }]; }, () => DOCS_ONLY],
  ['app-change', 'app file among documents', (w) => { w.files.unshift({ filename: 'docs/README.md' }); w.pr.changed_files = 2; }, () => DOCS_ONLY],
  ['app-change', 'app file renamed into docs', (w) => { w.files = [{ filename: 'docs/a.md', previous_filename: 'core/a.md' }]; }, () => DOCS_ONLY],
  ['files-incomplete', 'file list cut short', (w) => { docsChange(w); w.pr.changed_files = 2; }, () => DOCS_ONLY],
  ['wrong-base', 'docs-only claim against another branch', (w) => { docsChange(w); w.pr.base.ref = 'other'; }, () => DOCS_ONLY],
  ['wrong-checkout', 'docs-only claim from another commit', (w) => { docsChange(w); w.checkout.head = MOVED; }, () => DOCS_ONLY],
  ['wrong-checkout', 'docs-only claim from a changed checkout', (w) => { docsChange(w); w.checkout.changes = '?? x\n'; }, () => DOCS_ONLY],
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

// Planted after an accepted verdict. `docs` makes that a docs-only verdict.
const MERGE_CASES = [
  ['not-open', 'closed pull request', (w) => { w.pr.state = 'closed'; }],
  ['wrong-base', 'another base branch', (w) => { w.pr.base.ref = 'other'; }],
  ['not-owner', 'pull request from someone else', (w) => { w.pr.user.id = 2; }],
  ['no-verdict', 'no local record', (w) => fs.rmSync(recordFile(w.io, 7))],
  ['no-verdict', 'record of another pull request', (w) => editRecord(w, { pr: 8 })],
  ['head-moved', 'commit pushed after the verdict', (w) => { w.pr.head.sha = MOVED; }],
  ['verdict-failed', 'fail after a pass', (w) => run(w.io, ['verdict', '7', '--result', 'fail', '--checks', 'launch'])],
  ['status-mismatch', 'no posted status', (w) => { w.statuses = []; }],
  ['status-mismatch', 'status for another manifest', (w) => setStatus(w, { description: `pass, manifest ${'0'.repeat(16)}, checks launch quit` })],
  ['status-mismatch', 'record for another manifest', (w) => editRecord(w, { manifestSha256: '0'.repeat(64) })],
  ['status-mismatch', 'failed status', (w) => setStatus(w, { state: 'failure' })],
  ['check-missing', 'required check without a result', (w) => { w.checkRuns = []; }],
  ['check-missing', 'required check from another app', (w) => { w.checkRuns[0].app.id = 6; }],
  ['check-missing', 'no required checks', (w) => { w.required = []; }],
  ['check-not-green', 'red required check', (w) => { w.checkRuns[0].conclusion = 'failure'; }],
  ['check-not-green', 'red rerun of a green check', (w) => { w.checkRuns.unshift({ ...w.checkRuns[0], id: 11, conclusion: 'failure' }); }],
  ['check-not-green', 'unfinished required check', (w) => Object.assign(w.checkRuns[0], { status: 'in_progress', conclusion: null })],
  ['check-not-green', 'pending required status', (w) => {
    w.required.push({ context: 'other', app_id: null });
    w.statuses.push({ context: 'other', state: 'pending' });
  }],
  ['private-text', 'machine path in the title', (w) => { w.pr.title = `fix ${PRIVATE_PATH}`; }],
  ['private-text', 'email address in a commit message', (w) => { w.commits[0].commit.message += `\n${PRIVATE_EMAIL}`; }],
  ['commits-incomplete', 'commit list cut short', (w) => { w.pr.commits = 2; }],
  ['app-change', 'app change behind a docs-only verdict', (w) => { w.files = [{ filename: 'core/a.rs' }]; }, 'docs'],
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
  const saveManifest = (world) => fs.writeFileSync(world.file('manifest.json'), JSON.stringify(world.manifest));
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
    saveManifest(world);
    run(world.io, kind === 'docs' ? DOCS_ONLY : withManifest(world));
  };

  try {
    for (const [code, name, plant, argv = withManifest] of VERDICT_CASES) {
      test(`verdict, ${name}`, (world) => {
        plant(world);
        saveManifest(world);
        expectRefusal(world, code, argv(world));
        expect(!fs.existsSync(world.io.verdicts), 'was refused after writing a record');
      });
    }
    for (const [code, name, plant, kind] of MERGE_CASES) {
      test(`merge, ${name}`, (world) => {
        accept(world, kind);
        plant(world);
        expectRefusal(world, code, MERGE);
      });
    }
    for (const kind of ['manifest', 'docs']) {
      test(`accepted ${kind} control`, (world) => {
        accept(world, kind);
        const proof = kind === 'docs' ? 'no app change (documentation)'
          : `manifest ${sha256(fs.readFileSync(world.file('manifest.json'))).slice(0, 16)}`;
        expectWrites(world, ['api', '--method', 'POST', `repos/o/r/statuses/${HEAD}`,
          '-f', 'state=success', '-f', `context=${CONTEXT}`, '-f', `description=pass, ${proof}, checks launch quit`]);
        world.writes = [];
        run(world.io, [...MERGE, '--dry-run']);
        expectWrites(world);
        run(world.io, MERGE);
        expectWrites(world, ['pr', 'merge', '7', '--repo', 'o/r', '--squash', '--match-head-commit', HEAD,
          '--subject', 'test: sample (#7)', '--body', 'Why.']);
      });
    }
    test('accepted green rerun of a red check', (world) => {
      accept(world);
      world.checkRuns.unshift({ ...world.checkRuns[0], id: 9, conclusion: 'failure' });
      run(world.io, MERGE);
    });
    test('accepted fail without a manifest', (world) => {
      run(world.io, ['verdict', '7', '--result', 'fail', '--checks', 'launch']);
      expect(world.statuses[0]?.state === 'failure', 'did not post a failure');
    });
    test('accepted dry-run verdict', (world) => {
      saveManifest(world);
      run(world.io, [...withManifest(world), '--dry-run']);
      expectWrites(world);
      expect(!fs.existsSync(world.io.verdicts), 'wrote a record');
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
