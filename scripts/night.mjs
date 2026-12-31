// The night run of every planted fault on main, and the one issue with its last result, which the merge gate
// reads (docs/verification.md, "The night run"). Nothing here is scheduled: a person starts it.
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

import { isPrivate } from './check-repository-rules.mjs';
import { NIGHT_TITLE, nightLine, readNightLine } from './needed-faults.mjs';

const USAGE = `usage:
  night.mjs faults --until <HH:MM>    in a macOS guest: plant every fault on main
  night.mjs report -                  read the result of "faults" and write it to the issue of the night run
  night.mjs report <title> <text>     open or update the issue with this title
  night.mjs --self-test

faults needs a checkout of its own with a detached HEAD, which it moves to the newest main. It does
nothing when that commit was done before. It starts no fault in the last 10 minutes before the set
hour. The next night goes on with the rest if main is still the same, and starts again if it is not. If
another session runs, it stops at once and leaves that session alone.

The guest needs no GitHub login. It writes one line of JSON, and everything else to standard error, so
pipe it to "report -" on a machine that has the login of the repository owner. The issue is open while
something is wrong, and closed after a night that caught every fault.

Exit codes: 0 done or nothing to do, 1 a night that failed, 2 it could not run, 64 wrong usage.`;

const STATE = '.evidence/night.json';
const MINUTE = 60_000;
const LAST_FAULT = 10 * MINUTE; // The longest fault took 7 minutes.
const SHORTEST_NIGHT = 60 * MINUTE; // The builds before the first fault take up to half of it.

class Stopped extends Error {}
class UsageError extends Error {}

/** The next time that a clock on this machine shows `clock`. */
function nextTime(clock, now) {
  const [, hours, minutes] = /^([01]\d|2[0-3]):([0-5]\d)$/.exec(clock ?? '') ?? [];
  if (!hours) throw new UsageError('--until needs a time such as 06:00');
  const time = new Date(now);
  time.setHours(Number(hours), Number(minutes), 0, 0);
  if (time <= now) time.setDate(time.getDate() + 1);
  return time.getTime();
}

function readJson(io, file) {
  const text = io.read(file);
  try {
    return text === null ? null : JSON.parse(text);
  } catch {
    return null;
  }
}

/** What a finished run found, for people. Null when it caught every fault that it planted. */
function problemOf(manifest) {
  const { outcome, reason, journeys = [], faults } = manifest;
  if (outcome === 'pass') return null;
  if (outcome === 'environment') return `The run stopped: ${reason}.`;
  const missed = (faults ?? []).filter((fault) => fault.outcome !== 'caught');
  if (missed.length) {
    return `Missed planted faults:\n${missed.map(({ id, suite, journey, expectedCheck, expectedTest, failedCheck, failedTests }) => {
      const place = (check, tests) => `\`${check}\`${tests?.length ? ` in ${tests.map((name) => `\`${name}\``).join(', ')}` : ''}`;
      return `- \`${id}\`: ${suite ?? journey} ${failedCheck ? `failed at ${place(failedCheck, failedTests)}` : 'passed'}, expected a failure at ${place(expectedCheck, expectedTest && [expectedTest])}`;
    }).join('\n')}`;
  }
  const failed = journeys.filter((journey) => journey.outcome !== 'pass');
  return failed.length ? `Without any fault, these failed: ${failed.map(({ id, failedCheck }) => `${id} at ${failedCheck}`).join(', ')}.`
    : 'Without any fault, a build or a test suite failed. The log in the guest names it.';
}

/** Plants what is left of the faults on the newest main, and returns the result for `report`. */
function faults(io, until) {
  const end = nextTime(until, io.now());
  const quiet = (text) => {
    io.note(text);
    return { failed: false };
  };
  if (!io.isGuest()) throw new Stopped('this is not a macOS guest, and the run would take over the screen');
  if (io.git('status', '--porcelain', '--untracked-files=all') !== '') throw new Stopped('the checkout is not clean');
  if (io.git('branch', '--show-current').trim() !== '') throw new Stopped('the checkout is on a branch; the night run needs one of its own with a detached HEAD');
  io.git('fetch', '--quiet', 'origin', '+refs/heads/main:refs/remotes/origin/main');
  const commit = io.git('rev-parse', 'origin/main').trim();
  const state = readJson(io, STATE);
  const left = state?.commit === commit ? state.left : [];
  if (state?.commit === commit && !left.length) return quiet(`main has not changed since the last night run, at ${commit}`);
  if (end - io.now() < SHORTEST_NIGHT) return quiet(`less than an hour is left until ${until}, so nothing was started`);

  io.git('checkout', '--quiet', '--detach', commit);
  const known = new Set(io.manifests(commit));
  const code = io.verify(['faults', '--until', new Date(end - LAST_FAULT).toISOString(), ...left]);
  const file = io.manifests(commit).find((name) => !known.has(name));
  const manifest = file && readJson(io, file);
  // Without a manifest the run did not begin, for example because another session holds the lock.
  if (!manifest) return quiet(`verify.sh did not start a run and ended with ${code}, so nothing was tested`);
  if (manifest.outcome === 'interrupted') return quiet('the run was interrupted, so it counts for nothing');
  let record;
  if (manifest.outcome !== 'environment') {
    // The second half of a round must not hide what the first one missed.
    const before = state?.commit === commit ? state : { missed: [], failed: false };
    const missed = [...before.missed, ...(manifest.faults ?? []).filter((fault) => fault.outcome !== 'caught').map(({ id }) => id)];
    const next = { commit, left: manifest.notRun ?? [], missed, failed: before.failed || manifest.outcome === 'fail' };
    io.write(STATE, JSON.stringify(next));
    record = { ...next, left: next.left.length };
  }
  if (manifest.notRun?.length) io.note(`${manifest.notRun.length} faults are left for the next night`);
  const problem = problemOf(manifest);
  if (!problem) return { ...quiet(`caught ${manifest.faults.length} faults at ${commit}`), record };
  const text = isPrivate(problem) ? 'The run failed. Its reason has a private value, so read the manifest in the guest.' : problem;
  return { failed: true, record, text: `Commit ${commit}.\n\n${text}` };
}

/** Opens one issue for each title. Only an issue of the owner or of the CI counts: anybody can open one here. */
function report(io, title, text) {
  if (isPrivate(`${title}\n${text}`)) throw new Stopped('the report has a private value');
  const { owner } = JSON.parse(io.gh('repo', 'view', '--json', 'owner'));
  const ours = [owner.login, 'app/github-actions', 'github-actions[bot]'];
  const open = JSON.parse(io.gh('issue', 'list', '--state', 'open', '--limit', '1000', '--json', 'number,title,author'))
    .find((issue) => issue.title === title && ours.includes(issue.author.login));
  if (open) io.gh('issue', 'comment', String(open.number), '--body', text);
  else io.gh('issue', 'create', '--title', title, '--body', text);
  io.note(open ? `updated issue #${open.number}` : 'opened an issue');
}

/** Writes the result of a night to its issue. The merge gate believes only an issue of the owner. */
function reportNight(io, { failed, record, text = '' }) {
  if (!failed && !record) return;
  const body = record ? `The last night run of the planted faults on \`main\`. \`scripts/night.mjs\` writes this text, and the merge gate reads the next line.\n\n${nightLine(record)}`
    : 'No night run of the planted faults has finished yet.';
  if (isPrivate(`${body}\n${text}`)) throw new Stopped('the report has a private value');
  const { owner } = JSON.parse(io.gh('repo', 'view', '--json', 'owner'));
  let issue = JSON.parse(io.gh('issue', 'list', '--state', 'all', '--limit', '1000', '--json', 'number,title,author,state'))
    .find(({ title, author }) => title === NIGHT_TITLE && author.login === owner.login);
  if (!issue) {
    const [, number] = /\/issues\/(\d+)\s*$/.exec(io.gh('issue', 'create', '--title', NIGHT_TITLE, '--body', body)) ?? [];
    if (!number) throw new Error('GitHub did not name the new issue');
    issue = { number, state: 'OPEN' };
  } else if (record) io.gh('issue', 'edit', String(issue.number), '--body', body);
  if (text) io.gh('issue', 'comment', String(issue.number), '--body', text);
  const isBad = failed || record.failed;
  if (isBad && issue.state !== 'OPEN') io.gh('issue', 'reopen', String(issue.number));
  if (!isBad && !record.left && issue.state === 'OPEN') io.gh('issue', 'close', String(issue.number));
  io.note(`updated issue #${issue.number}`);
}

function reportResult(io, input) {
  let result;
  try {
    result = JSON.parse(input);
  } catch {
    // Handled like any other text that is not a result.
  }
  const isRecord = result?.record === undefined || (Array.isArray(result.record?.missed) && readNightLine(nightLine(result.record)));
  if (typeof result?.failed !== 'boolean' || !isRecord) throw new Stopped('the night run gave no result, so it is unknown what it found');
  reportNight(io, result);
  return result.failed ? 1 : 0;
}

function main(io, [command, ...args]) {
  if (command === 'faults' && args.length === 2 && args[0] === '--until') {
    const result = faults(io, args[1]);
    io.print(JSON.stringify(result));
    return result.failed ? 1 : 0;
  }
  if (command === 'report' && args.length === 1 && args[0] === '-') return reportResult(io, io.input());
  if (command === 'report' && args.length === 2 && args.every((text) => text.trim())) {
    report(io, ...args);
    return 0;
  }
  throw new UsageError('name a command');
}

function realIo() {
  const root = path.join(import.meta.dirname, '..');
  const run = (command) => (...args) => execFileSync(command, args, { cwd: root, encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'inherit'] });
  const inRoot = (file) => path.join(root, file);
  return {
    now: Date.now,
    isGuest: () => process.platform === 'darwin' && run('/usr/sbin/sysctl')('-n', 'kern.hv_vmm_present').trim() === '1',
    git: run('git'),
    gh: run('gh'),
    read: (file) => (fs.existsSync(inRoot(file)) ? fs.readFileSync(inRoot(file), 'utf8') : null),
    write: (file, text) => fs.writeFileSync(inRoot(file), text),
    manifests: (commit) => {
      const folder = `.evidence/${commit}`;
      const runs = fs.existsSync(inRoot(folder)) ? fs.readdirSync(inRoot(folder)) : [];
      return runs.map((name) => `${folder}/${name}/manifest.json`).filter((file) => fs.existsSync(inRoot(file)));
    },
    // Standard output is only for the result.
    verify: (args) => spawnSync(inRoot('apps/macos/scripts/verify.sh'), args, { cwd: root, stdio: ['ignore', 2, 2] }).status,
    input: () => fs.readFileSync(0, 'utf8'),
    print: (text) => console.log(text),
    note: (text) => console.error(text),
  };
}

// --- Self-test

const [OLD, NEW] = ['a1'.repeat(20), 'b2'.repeat(20)];

/** A guest at 22:00 with a new commit on main. `runs` has what each call of verify.sh leaves, or null for nothing. */
function fakeWorld() {
  const world = {
    files: {}, runs: [], verified: [], calls: [], notes: [], printed: [], issues: [],
    guest: true, changes: '', branch: '', main: NEW, head: OLD, time: new Date(2026, 0, 1, 22, 0).getTime(), text: '',
  };
  world.io = {
    now: () => world.time,
    isGuest: () => world.guest,
    git: (...args) => {
      if (args[0] === 'checkout') world.head = args.at(-1);
      return { status: world.changes, branch: world.branch, 'rev-parse': `${world.main}\n` }[args[0]] ?? '';
    },
    gh: (...args) => {
      if (args[0] === 'repo') return JSON.stringify({ owner: { login: 'owner' } });
      if (args[1] === 'list') return JSON.stringify(world.issues);
      world.calls.push(args);
      return args[1] === 'create' ? 'https://github.com/o/r/issues/9\n' : '';
    },
    read: (file) => world.files[file] ?? null,
    write: (file, text) => { world.files[file] = text; },
    manifests: (commit) => Object.keys(world.files).filter((file) => file.startsWith(`.evidence/${commit}/`)),
    verify: (args) => {
      world.verified.push({ args, head: world.head });
      const manifest = world.runs.shift();
      if (manifest) world.files[`.evidence/${world.head}/${world.verified.length}/manifest.json`] = JSON.stringify(manifest);
      return manifest?.outcome === 'pass' ? 0 : 2;
    },
    input: () => world.text,
    print: (text) => world.printed.push(text),
    note: (text) => world.notes.push(text),
  };
  return world;
}

const caught = (id) => ({ id, outcome: 'caught', journey: 'launch', expectedCheck: 'a', failedCheck: 'a' });
const PASSED = { outcome: 'pass', faults: [caught('one'), caught('two')] };

function selfTest() {
  const problems = [];
  let count = 0;
  const test = (name, body) => {
    count += 1;
    try {
      body(fakeWorld());
    } catch (error) {
      problems.push(`${name}: ${error.message}`);
    }
  };
  const expect = (ok, problem) => { if (!ok) throw new Error(problem); };
  const night = (world) => {
    const code = main(world.io, ['faults', '--until', '06:00']);
    const result = JSON.parse(world.printed.at(-1));
    expect(world.printed.length === 1 && result.failed === (code === 1), 'printed something else than one result');
    world.printed = [];
    return result;
  };
  const stops = (world, args, kind = Stopped) => {
    let error;
    try {
      main(world.io, args);
    } catch (thrown) {
      error = thrown;
    }
    expect(error instanceof kind, `did not stop: ${error?.message}`);
    expect(!world.verified.length && !world.calls.length, 'did something before it stopped');
  };
  const FAULTS = ['faults', '--until', '06:00'];

  test('new main', (world) => {
    world.runs = [PASSED];
    const { failed, record } = night(world);
    expect(!failed && JSON.stringify(record) === JSON.stringify({ commit: NEW, left: 0, missed: [], failed: false }), `recorded ${JSON.stringify(record)}`);
    const [{ args, head }] = world.verified;
    expect(head === NEW, 'did not test the newest main');
    expect(args.join(' ') === `faults --until ${new Date(2026, 0, 2, 5, 50).toISOString()}`, `ran ${args.join(' ')}`);
    const again = night(world);
    expect(!again.failed && !again.record && world.verified.length === 1, 'ran again although main has not changed');
    world.main = OLD;
    world.runs = [PASSED];
    night(world);
    expect(world.verified.length === 2, 'did not run after main changed');
  });
  test('night that ends early', (world) => {
    world.runs = [{ ...PASSED, notRun: ['three', 'four'] }, PASSED];
    const first = night(world);
    expect(!first.failed && first.record.left === 2, 'called an early end a failure, or did not say what is left');
    expect(night(world).record.left === 0, 'did not finish the round');
    expect(world.verified[1].args.slice(3).join() === 'three,four', 'did not go on with the rest');
    night(world);
    expect(world.verified.length === 2, 'ran again after the rest');
  });
  test('fault missed in the first half of a round', (world) => {
    world.runs = [{ outcome: 'fail', faults: [{ ...caught('one'), outcome: 'missed', failedCheck: null }], notRun: ['two'] }, PASSED];
    night(world);
    const { failed, record } = night(world);
    expect(!failed && record.failed && record.missed.join() === 'one' && record.left === 0, 'the second half hides it');
  });
  test('rest of an older main', (world) => {
    world.files[STATE] = JSON.stringify({ commit: OLD, left: ['three'], missed: ['three'], failed: true });
    world.runs = [PASSED];
    const { record } = night(world);
    expect(world.verified[0].args.length === 3 && !record.failed && !record.missed.length, 'did not start again with every fault');
  });
  test('missed fault', (world) => {
    world.runs = [{ outcome: 'fail', faults: [caught('one'), { ...caught('two'), outcome: 'missed', failedCheck: null }] }];
    const { failed, record, text } = night(world);
    expect(failed && record.missed.join() === 'two' && text.includes(NEW) && text.includes('`two`: launch passed') && !text.includes('`one`'), `reported ${text}`);
    expect(!night(world).failed && world.verified.length === 1, 'reported the same commit twice');
  });
  test('fault of a suite where another test failed', (world) => {
    world.runs = [{ outcome: 'fail', faults: [{ id: 'one', outcome: 'missed', suite: 'core', expectedCheck: 'none-failed', expectedTest: 'a::b', failedCheck: 'none-failed', failedTests: ['c::d'] }] }];
    expect(night(world).text.includes('core failed at `none-failed` in `c::d`, expected a failure at `none-failed` in `a::b`'), 'did not name both tests');
  });
  test('failure without a fault', (world) => {
    world.runs = [{ outcome: 'fail', journeys: [{ id: 'launch', outcome: 'fail', failedCheck: 'icon' }] }];
    expect(night(world).text.includes('launch at icon'), 'did not name the journey');
  });
  test('failed build', (world) => {
    world.runs = [{ outcome: 'fail' }];
    expect(night(world).failed, 'did not fail');
  });
  test('run that the environment stopped', (world) => {
    world.runs = [{ outcome: 'environment', reason: 'x.patch no longer applies' }, PASSED];
    const { text, record } = night(world);
    expect(text.includes('x.patch no longer applies') && !record, 'did not say why, or recorded a result');
    night(world);
    expect(world.verified.length === 2, 'did not try again');
  });
  test('private value in the reason', (world) => {
    world.runs = [{ outcome: 'environment', reason: `see ${['', 'Users', 'someone', 'a'].join('/')}` }];
    const { failed, text } = night(world);
    expect(failed && !text.includes('someone'), 'published it');
  });
  for (const [name, manifest] of [['another session holds the lock', null], ['interrupted run', { outcome: 'interrupted' }]]) {
    test(name, (world) => {
      world.runs = [manifest, PASSED];
      expect(!night(world).failed && world.notes.length, 'called it a failure or said nothing');
      night(world);
      expect(world.verified.length === 2, 'counted it as done');
    });
  }
  test('hour before the set time', (world) => {
    world.time = new Date(2026, 0, 2, 5, 1).getTime();
    expect(!night(world).failed && !world.verified.length, 'started a run');
  });
  for (const [name, change] of [['a Mac', { guest: false }], ['a changed checkout', { changes: '?? a\n' }], ['a branch', { branch: 'topic\n' }]]) {
    test(name, (world) => stops(Object.assign(world, change), FAULTS));
  }
  for (const args of [[], ['faults'], ['faults', '--until', '6'], ['faults', '--until', '24:00'], ['report'], ['report', 'a', ''], ['other']]) {
    test(`arguments ${args.join(' ')}`, (world) => stops(world, args, UsageError));
  }

  const issue = (number, title, login, state = 'OPEN') => ({ number, title, author: { login }, state });
  const [GOOD, BAD] = [{ commit: NEW, left: 0, missed: [], failed: false }, { commit: NEW, left: 0, missed: ['one'], failed: true }];
  const theirs = issue(5, NIGHT_TITLE, 'stranger');
  for (const [name, issues, result, calls] of [
    ['first good night', [theirs], { failed: false, record: GOOD }, ['create', 'close 9']],
    ['first failed night', [theirs, issue(4, 'Other', 'owner')], { failed: true, record: BAD, text: 'B' }, ['create', 'comment 9']],
    ['good night after a failed one', [issue(6, NIGHT_TITLE, 'owner')], { failed: false, record: GOOD }, ['edit 6', 'close 6']],
    ['next good night', [theirs, issue(6, NIGHT_TITLE, 'owner', 'CLOSED')], { failed: false, record: GOOD }, ['edit 6']],
    ['failed night after a good one', [issue(6, NIGHT_TITLE, 'owner', 'CLOSED')], { failed: true, record: BAD, text: 'B' }, ['edit 6', 'comment 6', 'reopen 6']],
    ['good second half after a missed fault', [issue(6, NIGHT_TITLE, 'owner')], { failed: false, record: BAD }, ['edit 6']],
    ['unfinished night', [issue(6, NIGHT_TITLE, 'owner')], { failed: false, record: { ...GOOD, left: 3 } }, ['edit 6']],
    ['night that the environment stopped', [issue(6, NIGHT_TITLE, 'owner', 'CLOSED')], { failed: true, text: 'B' }, ['comment 6', 'reopen 6']],
    ['night without anything to do', [], { failed: false }, []],
  ]) {
    test(`report of a ${name}`, (world) => {
      Object.assign(world, { text: `${JSON.stringify(result)}\n`, issues });
      expect(main(world.io, ['report', '-']) === Number(result.failed), 'ended with the wrong code');
      const made = world.calls.map(([, verb, number]) => (verb === 'create' ? verb : `${verb} ${number}`));
      expect(made.join() === calls.join(), `called ${made}`);
      const body = world.calls.find(([, verb]) => ['create', 'edit'].includes(verb))?.at(-1);
      expect(!result.record || JSON.stringify(readNightLine(body)) === JSON.stringify({ commit: NEW, failed: result.record.failed, missed: result.record.missed, left: result.record.left }), `wrote ${body}`);
      expect(!result.text || world.calls.some((call) => call[1] === 'comment' && call.at(-1) === 'B'), 'left out the text');
    });
  }
  for (const [title, login, call] of [['A stranger', 'owner', 'issue,create,--title,A,--body,B'], ['A', 'owner', 'issue,comment,6,--body,B'], ['A', 'app/github-actions', 'issue,comment,6,--body,B']]) {
    test(`report of a text with the issue "${title}" of ${login}`, (world) => {
      world.issues = [issue(5, 'A', 'stranger'), issue(6, title, login)];
      main(world.io, ['report', 'A', 'B']);
      expect(world.calls.join() === call, `called ${world.calls}`);
    });
  }
  for (const text of ['', 'null', '{}', 'ssh: lost', '{"failed":false,"record":{"commit":"x","missed":[]}}']) {
    test(`result ${JSON.stringify(text)}`, (world) => stops(Object.assign(world, { text }), ['report', '-']));
  }
  test('private text of a night', (world) => {
    const text = JSON.stringify({ failed: true, record: BAD, text: ['', 'Users', 'someone', 'a'].join('/') });
    stops(Object.assign(world, { text }), ['report', '-']);
  });
  test('private report', (world) => stops(world, ['report', 'A', ['', 'Users', 'someone', 'a'].join('/')]));
  return { problems, count };
}

try {
  const argv = process.argv.slice(2);
  if (argv.length === 1 && ['--help', '-h'].includes(argv[0])) console.log(USAGE);
  else if (argv.length === 1 && argv[0] === '--self-test') {
    const { problems, count } = selfTest();
    for (const problem of problems) console.log(`FAIL ${problem}`);
    if (problems.length) process.exit(1);
    console.log(`Night run self-test passed: ${count} cases.`);
  } else process.exitCode = main(realIo(), argv);
} catch (error) {
  console.error(error instanceof UsageError ? `${error.message}\n\n${USAGE}` : `The night run stopped: ${error.message}`);
  process.exitCode = error instanceof UsageError ? 64 : 2;
}
