// The night run of every planted fault on main, and the one issue that a failed night opens or updates
// (docs/verification.md, "The night run"). Nothing here is scheduled: a person starts it.
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

import { isPrivate } from './check-repository-rules.mjs';

const USAGE = `usage:
  night.mjs faults --until <HH:MM>    in a macOS guest: plant every fault on main
  night.mjs report -                  read the result of "faults" and open or update the issue if it failed
  night.mjs report <title> <text>     open or update the issue with this title
  night.mjs --self-test

faults needs a checkout of its own with a detached HEAD, which it moves to the newest main. It does
nothing when that commit was done before. It starts no fault in the last 10 minutes before the set
hour. The next night goes on with the rest if main is still the same, and starts again if it is not. If
another session runs, it stops at once and leaves that session alone.

The guest needs no GitHub login. It writes one line of JSON, and everything else to standard error, so
pipe it to "report -" on a machine that has one.

Exit codes: 0 done or nothing to do, 1 a night that failed, 2 it could not run, 64 wrong usage.`;

const TITLE = 'Night run: planted faults on main';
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
    return `Missed planted faults:\n${missed.map(({ id, suite, journey, expectedCheck, failedCheck }) =>
      `- \`${id}\`: ${suite ?? journey} ${failedCheck ? `failed at \`${failedCheck}\`` : 'passed'}, expected a failure at \`${expectedCheck}\``).join('\n')}`;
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
  if (manifest.outcome !== 'environment') io.write(STATE, JSON.stringify({ commit, left: manifest.notRun ?? [] }));
  if (manifest.notRun?.length) io.note(`${manifest.notRun.length} faults are left for the next night`);
  const problem = problemOf(manifest);
  if (!problem) return quiet(`caught ${manifest.faults.length} faults at ${commit}`);
  const text = isPrivate(problem) ? 'The run failed. Its reason has a private value, so read the manifest in the guest.' : problem;
  return { failed: true, title: TITLE, text: `Commit ${commit}.\n\n${text}` };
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

function reportResult(io, input) {
  let result;
  try {
    result = JSON.parse(input);
  } catch {
    // Handled like any other text that is not a result.
  }
  if (typeof result?.failed !== 'boolean') throw new Stopped('the night run gave no result, so it is unknown what it found');
  if (!result.failed) return 0;
  report(io, result.title, result.text);
  return 1;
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
      return '';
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
    expect(!night(world).failed, 'failed');
    const [{ args, head }] = world.verified;
    expect(head === NEW, 'did not test the newest main');
    expect(args.join(' ') === `faults --until ${new Date(2026, 0, 2, 5, 50).toISOString()}`, `ran ${args.join(' ')}`);
    expect(!night(world).failed && world.verified.length === 1, 'ran again although main has not changed');
    world.main = OLD;
    world.runs = [PASSED];
    night(world);
    expect(world.verified.length === 2, 'did not run after main changed');
  });
  test('night that ends early', (world) => {
    world.runs = [{ ...PASSED, notRun: ['three', 'four'] }, PASSED];
    expect(!night(world).failed, 'called an early end a failure');
    night(world);
    expect(world.verified[1].args.slice(3).join() === 'three,four', 'did not go on with the rest');
    night(world);
    expect(world.verified.length === 2, 'ran again after the rest');
  });
  test('rest of an older main', (world) => {
    world.files[STATE] = JSON.stringify({ commit: OLD, left: ['three'] });
    world.runs = [PASSED];
    night(world);
    expect(world.verified[0].args.length === 3, 'did not start again with every fault');
  });
  test('missed fault', (world) => {
    world.runs = [{ outcome: 'fail', faults: [caught('one'), { ...caught('two'), outcome: 'missed', failedCheck: null }] }];
    const { failed, title, text } = night(world);
    expect(failed && title === TITLE && text.includes(NEW) && text.includes('`two`: launch passed') && !text.includes('`one`'), `reported ${text}`);
    expect(!night(world).failed && world.verified.length === 1, 'reported the same commit twice');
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
    expect(night(world).text.includes('x.patch no longer applies'), 'did not say why');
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

  const failure = JSON.stringify({ failed: true, title: 'A', text: 'B' });
  const issue = (number, title, login) => ({ number, title, author: { login } });
  test('first failure', (world) => {
    world.text = failure;
    world.issues = [issue(4, 'A stranger', 'owner'), issue(5, 'A', 'stranger')];
    expect(main(world.io, ['report', '-']) === 1, 'did not fail');
    expect(world.calls.join() === 'issue,create,--title,A,--body,B', `called ${world.calls}`);
  });
  for (const login of ['owner', 'app/github-actions']) {
    test(`next failure with an issue of ${login}`, (world) => {
      world.issues = [issue(5, 'A', 'stranger'), issue(6, 'A', login)];
      main(world.io, ['report', 'A', 'B']);
      expect(world.calls.join() === 'issue,comment,6,--body,B', `called ${world.calls}`);
    });
  }
  test('good night', (world) => {
    world.text = '{"failed":false}\n';
    expect(main(world.io, ['report', '-']) === 0 && !world.calls.length, 'wrote to GitHub');
  });
  for (const text of ['', 'null', '{}', 'ssh: lost']) {
    test(`result ${JSON.stringify(text)}`, (world) => stops(Object.assign(world, { text }), ['report', '-']));
  }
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
