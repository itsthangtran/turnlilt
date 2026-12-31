// Tests the parts of the harness that no journey can: that cleanup stops only our processes, that
// empty captures are rejected, that test output is counted correctly, and that every journey and
// suite has a planted fault that still applies.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { deflateSync } from 'node:zlib';

import { FAULTS, judgeFault } from './faults.mjs';
import { JOURNEYS, opensMicrophone } from './journeys.mjs';
import { MACHINE, SIGNERS, machineFrom } from './machine.mjs';
import { pointerInTheWay } from './pointer.mjs';
import { SESSION, capture, must, processes, removeSession, start, terminate } from './processes.mjs';
import { ciChange, hiddenChange, restoreCopy } from './checkout.mjs';
import { hasContent, topLineShare } from './screenshot.mjs';
import { SUITES, cleanEnv, judge } from './suites.mjs';

/** A PNG without checksums, which screenshot.mjs does not read. `color` returns [r, g, b, a]. */
function png(width, height, color) {
  const rows = [];
  for (let y = 0; y < height; y += 1) {
    rows.push(0);
    for (let x = 0; x < width; x += 1) rows.push(...color(x, y));
  }
  const chunk = (type, body) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(body.length);
    return Buffer.concat([length, Buffer.from(type), body, Buffer.alloc(4)]);
  };
  const header = Buffer.from([0, 0, width >> 8, width & 255, 0, 0, height >> 8, height & 255, 8, 6, 0, 0, 0]);
  return Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), chunk('IHDR', header),
    chunk('IDAT', deflateSync(Buffer.from(rows))), chunk('IEND', Buffer.alloc(0))]);
}

/** A fault whose journey cannot run on this screen would otherwise go stale unnoticed. */
function testPatches(report) {
  const patches = path.join(import.meta.dirname, 'patches');
  const files = fs.readdirSync(patches).map((file) => path.parse(file).name);
  const used = new Set(Object.entries(FAULTS).map(([id, { patch = id }]) => patch));
  report('every patch belongs to a fault', files.toSorted().join() === [...used].toSorted().join());
  for (const id of files) {
    report(`${id}.patch applies`, capture('/usr/bin/git', ['apply', '--check', path.join(patches, `${id}.patch`)],
      { cwd: path.join(import.meta.dirname, '../../..') }) !== null);
  }
}

/** A fault of a suite counts only when the test that it names failed. */
function testFaultVerdicts(report) {
  const fault = { suite: 'core', check: 'none-failed', test: 'store::tests::keeps_words' };
  const output = (...names) => `running 3 tests\n${names.map((name) => `test ${name} ... FAILED\n`).join('')}test store::tests::opens ... ok\n`
    + `test result: FAILED. ${3 - names.length} passed; ${names.length} failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n`;
  const inSuite = (...names) => judgeFault('lost-words', fault, judge('core', 101, output(...names)));
  report('a fault is caught by the test that it names', inSuite(fault.test).caught);
  report('a fault is caught when other tests fail too', inSuite('store::tests::flaky', fault.test).caught);
  const other = inSuite('store::tests::flaky');
  report('a fault is missed when only another test fails, and the line names it', !other.caught && other.line.includes('in store::tests::flaky, expected'));
  report('a fault is missed when the test fails in another module', !inSuite('other::tests::keeps_words').caught);
  report('a fault is missed when its suite passes', !judgeFault('lost-words', fault, { outcome: 'pass' }).caught);
  report('a fault is missed at another check', !judgeFault('lost-words', fault, { failedCheck: 'tests-ran', failedTests: [fault.test] }).caught);
  const inJourney = (failedCheck) => judgeFault('icon', { journey: 'launch', check: 'no-icon' }, { failedCheck }).caught;
  report('a fault of a journey needs only its check', inJourney('no-icon') && !inJourney('menu'));
}

/** Without names, every fault runs. A list that got lost must not mean that, and must not pass. */
function testFaultList(report) {
  const status = (input, ...args) => spawnSync(process.execPath, [path.join(import.meta.dirname, 'verify.mjs'), 'faults', ...args], { input }).status;
  report('an empty list of faults is refused', status(' \n', '-') === 64);
  report('a list with an unknown fault is refused', status(`${Object.keys(FAULTS)[0]}\nother-fault\n`, '-') === 64);
  report('a deadline that is not a time is refused', status('', '--until', 'morning') === 64);
}

/** Start Meeting in an ordinary launch would record whoever is near the Mac. */
function testMicrophone(report) {
  const start = { do: 'menu', title: 'Start Meeting' };
  report('Start in an ordinary launch is refused', opensMicrophone(false, [{ do: 'inFront' }, start]));
  report('Start in the sample meeting is allowed', !opensMicrophone(true, [start]));
  report('other items of an ordinary launch are allowed', !opensMicrophone(false, [{ do: 'menu', title: 'Open Note' }]));
}

/** A manifest must never call a guest a Mac, and neither may accept the other's signature. */
function testMachine(report, turnlilt) {
  const unclear = (answer) => { try { machineFrom(answer); return false; } catch { return true; } };
  report('macOS decides what the manifest calls this machine', machineFrom('0\n') === 'mac' && machineFrom('1\n') === 'guest');
  report('any other answer stops the run', ['', '2', 'unknown oid'].every(unclear));
  for (const [machine, { rule }] of Object.entries(SIGNERS)) {
    const accepted = capture('/usr/bin/codesign', ['--verify', `-R=${rule}`, turnlilt]) !== null;
    report(`the signature for a ${machine} is ${machine === MACHINE ? 'accepted' : 'refused'} here`, accepted === (machine === MACHINE));
  }
}

function testCounts(report) {
  const cargo = (counts, tests = 3) => `running ${tests} tests\ntest result: ok. ${counts}; finished in 0.00s\n`;
  const clean = cargo('3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out');
  // Each row: name, suite, output, then the failed check with passed, failed and skipped, and the exit code.
  for (const [name, id, output, expected, code = 0] of [
    ['clean core output', 'core', clean + clean, [undefined, 6, 0, 0]],
    ['a filtered core test', 'core', cargo('3 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out'), ['none-skipped', 3, 0, 1]],
    ['an ignored test in one of two core suites', 'core', clean + cargo('2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out'), ['none-skipped', 5, 0, 1]],
    ['a core suite that ended without a summary', 'core', `${clean}running 5 tests\n`, ['summary-readable']],
    ['a core summary that does not add up', 'core', cargo('3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out', 4), ['summary-readable']],
    ['a core summary in another format', 'core', 'running 3 tests\ntest result: ok. all 3 passed\n', ['summary-readable']],
    ['core suites without tests', 'core', cargo('0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out', 0), ['tests-ran', 0, 0, 0]],
    ['a core command that fails after its tests', 'core', clean, ['command-succeeded', 3, 0, 0], 101],
    ['an ignored capture test', 'capture', cargo('2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out'), ['none-skipped', 2, 0, 1]],
    ['the one ring test', 'ring-memory', cargo('1 passed; 0 failed; 0 ignored; 0 measured; 70 filtered out', 1), [undefined, 1, 0, 0]],
    ['a ring test that nothing matches', 'ring-memory', cargo('0 passed; 0 failed; 0 ignored; 0 measured; 71 filtered out', 0), ['tests-ran', 0, 0, 0]],
    ['an ignored ring test', 'ring-memory', cargo('0 passed; 0 failed; 1 ignored; 0 measured; 70 filtered out', 1), ['none-skipped', 0, 0, 1]],
    ['a second ring test', 'ring-memory', cargo('2 passed; 0 failed; 0 ignored; 0 measured; 69 filtered out', 2), ['summary-readable']],
    ['an ignored speech test', 'speech', cargo('2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out'), ['none-skipped', 2, 0, 1]],
    ['a failed app test', 'app', clean + cargo('2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out'), ['none-failed', 5, 1, 0]],
    ['an app suite that prints no summary', 'app', `${clean}the live panel: ok\nrunning 1 test\n`, ['summary-readable']],
    ['a failed build', 'build', 'error', ['command-succeeded'], 1],
    ['a build without output', 'build', '', ['log-written']],
    ['a clean lint, which has no counts', 'capture-lint', 'Finished', [undefined]],
  ]) {
    const { failedCheck, passed, failed, skipped } = judge(id, code, output);
    report(`${name}: ${expected[0] ?? 'passes'}`, [failedCheck, passed, failed, skipped].every((value, i) => value === expected[i]));
  }
}

function testCiCommands(report, root) {
  const workflow = fs.readFileSync(path.join(root, '.github/workflows/ci.yml'), 'utf8');
  const pinned = fs.readFileSync(path.join(import.meta.dirname, 'ci-commands.txt'), 'utf8');
  report('ci.yml runs the commands that a complete run repeats', ciChange(workflow, pinned) === null);
  const mac = '      - name: Build and sign app\n';
  const step = (text) => [mac, `      - ${text}\n${mac}`];
  const action = 'actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1';
  for (const [name, noticed, [from, to]] of [
    ['another core command', true, ['-p turnlilt-core)', '--workspace)']],
    ['another argument where the core command runs', true, ['"${cmd[@]}" 2>&1', '"${cmd[@]}" --all-features 2>&1']],
    ['another capture command', true, ['-p turnlilt-capture-macos 2>&1', '-p turnlilt-capture-macos --lib 2>&1']],
    ['another ring command', true, ['--exact acceptance::the_ring_is_in_memory_before_the_first_callback', '--exact acceptance::another']],
    ['another app lint command', true, ['-p turnlilt-app --all-targets', '-p turnlilt-app']],
    ['another check of the program', true, ['--bundle apps/turnlilt', '--bundle apps/other']],
    ['another lint command', true, ['-p turnlilt-capture-macos --all-targets', '-p turnlilt-capture-macos']],
    ['another app test command', true, ['-p turnlilt-app 2>&1 | tee ci-logs/app-test', '-p turnlilt-app --lib 2>&1 | tee ci-logs/app-test']],
    ['another build command', true, ['build.sh 2>&1', 'build.sh --release 2>&1']],
    ['another speech command', true, ['-p turnlilt-speech 2>&1', '-p turnlilt-speech --lib 2>&1']],
    ['another speech lint command', true, ['-p turnlilt-speech --all-targets', '-p turnlilt-speech']],
    ['another value in the environment', true, ['CARGO_INCREMENTAL: "0"', 'CARGO_INCREMENTAL: "1"']],
    ['a new variable in the environment', true, ['\nenv:\n', '\nenv:\n  RUSTFLAGS: -Dwarnings\n']],
    ['another shell', true, ['shell: bash', 'shell: sh']],
    ['an environment for the Mac job', true, ['    runs-on: macos-26\n', '    runs-on: macos-26\n    env:\n      SDKROOT: x\n']],
    ['a new step with cargo run', true, step('run: cargo run -p turnlilt-app')],
    ['a new step with node', true, step('run: node scripts/check.mjs')],
    ['a new step with swift build', true, step('run: swift build --package-path apps/other')],
    ['a new step with cargo +nightly test', true, step('run: cargo +nightly test')],
    ['a new named step', true, step('name: More\n        run: |\n          true')],
    ['a new step in braces', true, step('{ run: "true" }')],
    ['a new step with a quoted key', true, step('"run": "true"')],
    ['a renamed job', true, ['  macos-app:\n', '  macos:\n']],
    ['a test in a Linux job', false, ['  lint:\n', '  more:\n    runs-on: ubuntu-24.04\n    steps:\n      - run: cargo test -p turnlilt-core\n\n  lint:\n']],
    ['a script in a Linux job', false, ['        run: cargo fmt', '        run: scripts/lint.sh && cargo fmt']],
    ['an action update', false, [action, 'actions/checkout@0000000000000000000000000000000000000000 # v8.0.0']],
    ['a new action with a list', false, step('uses: actions/cache@0 # v9\n        with:\n          path: |\n            a: b\n            c')],
    ['a comment', false, step('name: Same\n        # run: true')],
  ]) {
    // A function, because replaceAll gives `$` in a plain replacement a special meaning.
    const problem = ciChange(workflow.replaceAll(from, () => to), pinned);
    report(`${name} in ci.yml ${noticed ? 'stops a complete run' : 'is accepted'}`, workflow.includes(from)
      && (noticed ? /suites\.mjs.*ci-commands\.txt/.test(problem) : problem === null));
  }
  report('a workflow that does not parse stops a complete run',
    /not valid YAML/.test(ciChange(workflow.replace('run: cargo fmt --all --check', 'run: cargo fmt a::'), pinned)));
  const updated = pinned.replace('--no-fail-fast', '--workspace');
  report('a pinned copy that suites.json does not repeat stops a complete run',
    /^suites\.json or CI_ENV/.test(ciChange(workflow.replace('--no-fail-fast', '--workspace'), updated)));
}

function testEnvironment(report) {
  const hostile = ['RUSTFLAGS', 'RUSTUP_TOOLCHAIN', 'CARGO_PROFILE_DEV_OVERFLOW_CHECKS', 'DEVELOPER_DIR', 'TOOLCHAINS', 'SDKROOT', 'GIT_DIR', 'BASH_ENV'];
  const kept = cleanEnv({ PATH: 'p', HOME: 'h', ...Object.fromEntries(hostile.map((name) => [name, 'x'])) });
  report('a hostile variable does not reach a build or test', Object.keys(kept).join() === 'PATH,HOME');
  const child = must('/usr/bin/env', []).split('\n').filter(Boolean).map((line) => line.split('=')[0]);
  report('a process gets no other variable from the caller', child.length > 0 && child.toSorted().join() === Object.keys(cleanEnv(process.env)).toSorted().join());
}

function testHiddenChanges(report) {
  const root = path.join(SESSION, 'repository');
  const git = (...args) => must('/usr/bin/git', ['-C', root, ...args]);
  const check = (name, expected) => {
    const problem = hiddenChange(root, ['core']);
    report(`${name} ${expected ? 'stops a complete run' : 'is accepted'}`, expected ? expected.test(problem) : problem === null);
  };
  fs.mkdirSync(path.join(root, 'core'), { recursive: true });
  fs.writeFileSync(path.join(root, 'core/lib.rs'), '');
  fs.writeFileSync(path.join(root, '.gitignore'), '*.ignored\n.DS_Store\n');
  must('/usr/bin/git', ['init', '-q', root]);
  git('add', '.');
  fs.writeFileSync(path.join(root, 'core/.DS_Store'), '');
  check('a plain checkout', null);
  for (const flag of ['skip-worktree', 'assume-unchanged']) {
    git('update-index', `--${flag}`, 'core/lib.rs');
    check(`a file marked ${flag}`, /hides changes to 1 files/);
    git('update-index', `--no-${flag}`, 'core/lib.rs');
  }
  fs.writeFileSync(path.join(root, 'core/a.ignored'), '');
  check('an ignored source file', /1 ignored files/);
  fs.rmSync(path.join(root, 'core/a.ignored'));
  fs.mkdirSync(path.join(root, '.cargo'));
  fs.writeFileSync(path.join(root, '.cargo/config.toml'), '');
  check('a Cargo configuration outside the commit', /Cargo configuration/);
  git('add', '.cargo');
  check('a committed Cargo configuration', null);
}

/** What one fault leaves in the copy must not reach the next, and Cargo must see each file that changed. */
function testRestoredCopy(report) {
  const [root, copy, outside] = ['original', 'copy', 'outside'].map((name) => path.join(SESSION, name));
  const write = (dir, file, text) => {
    fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
    fs.writeFileSync(path.join(dir, file), text);
  };
  const files = ['build.sh', 'src/changed.rs', 'src/removed.rs', 'src/same.rs'];
  for (const file of files) write(root, file, file);
  fs.chmodSync(path.join(root, 'build.sh'), 0o755);
  restoreCopy(root, files, copy);
  const old = new Date(1000);
  for (const file of files) fs.utimesSync(path.join(copy, file), old, old);
  write(copy, 'src/changed.rs', 'fault');
  fs.utimesSync(path.join(copy, 'src/changed.rs'), old, old);
  fs.rmSync(path.join(copy, 'src/removed.rs'));
  write(copy, 'tests/planted.rs', 'fault');
  write(outside, 'model', 'model');
  fs.symlinkSync(outside, path.join(copy, '.tools'));
  restoreCopy(root, files, copy);
  const left = fs.readdirSync(copy, { recursive: true, withFileTypes: true }).filter((entry) => !entry.isDirectory())
    .map((entry) => path.relative(copy, path.join(entry.parentPath, entry.name)));
  report('a restored copy has the files of the source and no others', left.toSorted().join() === files.join()
    && files.every((file) => fs.readFileSync(path.join(copy, file), 'utf8') === file));
  const written = files.filter((file) => fs.statSync(path.join(copy, file)).mtimeMs > 1000);
  report('only a file that a fault changed gets a new time', written.join() === 'src/changed.rs,src/removed.rs');
  report('a restored script can still run', (fs.statSync(path.join(copy, 'build.sh')).mode & 0o111) !== 0);
  report('restoring a copy leaves the speech model alone', fs.existsSync(path.join(outside, 'model')));
}

function testPointer(report) {
  const display = { x: 100, y: 30, width: 1920, height: 1050 };
  for (const [name, pointer, expected] of [
    ['on the panel', { x: 1060, y: 60 }, true],
    ['on the lower edge of a long reply', { x: 850, y: 535 }, true],
    ['at an unknown place', undefined, true],
    ['beside the panel', { x: 700, y: 60 }, false],
    ['below the panel', { x: 1060, y: 590 }, false],
  ]) report(`a pointer ${name} ${expected ? 'stops' : 'allows'} an unlocked run`, pointerInTheWay(pointer, display) === expected);
}

function testCaptures(report) {
  const [dark, light, border, clear] = [[30, 30, 30, 255], [230, 230, 230, 255], [120, 120, 120, 255], [0, 0, 0, 0]];
  const inWindow = (x, y) => x >= 40 && x < 260 && y >= 30 && y < 100;
  const onBorder = (x, y) => inWindow(x, y) && !(x > 40 && x < 259 && y > 30 && y < 99);
  const window = (inside) => (x, y) => (onBorder(x, y) ? border : inWindow(x, y) ? inside(x, y) : clear);
  const cases = [
    ['transparent', false, () => clear],
    ['one color', false, () => dark],
    ['an empty window', false, window(() => dark)],
    ['only a separator', false, window((x, y) => (y === 65 ? light : dark))],
    ['lines of text', true, window((x, y) => (y % 20 < 8 && x % 4 === 0 && x > 55 ? light : dark))],
  ];
  for (const [name, expected, color] of cases) {
    report(`capture with ${name} is ${expected ? 'accepted' : 'rejected'}`, hasContent(png(300, 130, color)) === expected);
  }
  const menu = (words) => png(600, 300, (x, y) => (y % 75 === 40 || (words && y % 25 < 10 && x > 19 && x < 84 && x % 2 === 0) ? light : dark));
  report('a wide menu with few words is accepted', hasContent(menu(true)));
  report('a wide menu with only separators is rejected', !hasContent(menu(false)));
  const large = (words) => png(1200, 820, (x, y) => ((y > 19 && y < 33 && x > 18 && x < 78 && x % 23 < 14) || x === 232 || (words && y > 60 && y < 200 && y % 40 < 14 && x > 416 && x < 860 && x % 2 === 0) ? light : dark));
  report('a large window with a title and a line is accepted', hasContent(large(true), true));
  report('a large window without words is rejected', !hasContent(large(false), true));
  const panel = (drawn) => topLineShare(png(440, 142, (x, y) => (drawn(x, y) ? [0, 0, 0, 255] : [250, 250, 248, 255])), 440);
  report('a caption is not in the top line of the panel', panel((x, y) => y > 46 && y < 120 && x % 2 === 0) === 0);
  report('buttons are in the top line of the panel', panel((x, y) => y > 20 && y < 36 && x > 240 && x % 4 === 0) > 0.05);
}

/** Starts a process that does not descend from this runner, as after a killed run. */
function orphan(command, ...args) {
  const pid = Number(must('/bin/sh', ['-c', '"$@" >/dev/null 2>&1 & echo $!', 'sh', command, ...args]));
  const { id } = processes().find((row) => row.pid === pid);
  return { pid, id };
}

const isRunning = ({ id }) => processes().some((row) => row.id === id);

/** After an interrupt the shell that ran a build dies first, and its children are on their own. */
async function testInterrupt(report) {
  // One child takes three seconds to stop. The other leaves a new process behind as it stops.
  start('/bin/sh', ['-c', `
    (trap '/bin/sleep 3; exit' TERM; while :; do /bin/sleep 0.1; done; : slow-child) &
    (trap '/bin/sleep 6117 & exit' TERM; while :; do /bin/sleep 0.1; done; : late-child) &
    wait`]);
  await sleep(500);
  const running = () => processes().filter(({ command }) => /slow-child|^\/bin\/sleep 6117$/.test(command));
  const parents = new Set(running().map(({ pid }) => pid));
  report('the slow build runs before the interrupt', parents.size === 3);
  terminate();
  await sleep(500);
  report('a slow child outlives the shell that started it', running().some(({ ppid }) => !parents.has(ppid)));
  await removeSession();
  const left = running();
  report('cleanup waits for a slow child and stops one started during the interrupt', left.length === 0);
  for (const { pid } of left) process.kill(pid, 'SIGKILL');
}

async function testCleanup(report, turnlilt) {
  const near = `${SESSION}-notes`;
  fs.mkdirSync(near, { recursive: true });
  for (const file of [path.join(near, 'n'), path.join(SESSION, 'open-in-editor')]) fs.writeFileSync(file, '');
  const records = path.join(SESSION, 'processes');
  const started = [];
  const add = (name, command, ...args) => {
    const process = { name, ...orphan(command, ...args) };
    started.push(process);
    return process;
  };
  try {
    const foreign = [
      add('an editor with a near-miss path', '/usr/bin/tail', '-f', path.join(near, 'n')),
      add('an editor with a session file open', '/usr/bin/tail', '-f', path.join(SESSION, 'open-in-editor')),
      add('another program with our arguments', '/usr/bin/perl', '-e', 'sleep 600', '/x/Contents/MacOS/Turnlilt', '--profile', `${SESSION}/p`),
      add('Turnlilt on a near-miss profile', turnlilt, '--profile', path.join(near, 'p')),
    ];
    const reused = add('a process that reuses a recorded PID', '/bin/sleep', '600');
    foreign.push(reused);
    fs.appendFileSync(records, `${reused.pid} Thu Jan 1 00:00:00 1970\n`);

    const ours = [add('Turnlilt on a session profile', turnlilt, '--profile', path.join(SESSION, 'p'))];
    const build = add('a recorded build', '/bin/sh', '-c', '/bin/sleep 600; :');
    fs.appendFileSync(records, `${build.id}\n`);
    const tool = processes().find(({ ppid }) => ppid === build.pid);
    ours.push(build, { name: 'a tool that a recorded build started', ...tool });
    started.push(ours.at(-1));
    report('every test process runs before cleanup', started.every(isRunning));

    await removeSession();
    for (const process of ours) report(`cleanup stops ${process.name}`, !isRunning(process));
    for (const process of foreign) report(`cleanup leaves ${process.name}`, isRunning(process));
  } finally {
    for (const { pid } of started.filter(isRunning)) process.kill(pid, 'SIGKILL');
    fs.rmSync(near, { recursive: true, force: true });
  }
}

export async function selfTest(turnlilt, root) {
  let passed = true;
  const report = (name, ok) => {
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}`);
    passed &&= ok;
  };
  for (const id of Object.keys(JOURNEYS)) {
    report(`${id} has a planted fault`, Object.values(FAULTS).some(({ journey }) => journey === id));
  }
  for (const id of Object.keys(SUITES)) {
    report(`${id} has a planted fault`, Object.values(FAULTS).some(({ suite }) => suite === id));
  }
  testPatches(report);
  testFaultVerdicts(report);
  testFaultList(report);
  testMicrophone(report);
  testMachine(report, turnlilt);
  testCounts(report);
  testCiCommands(report, root);
  testEnvironment(report);
  testHiddenChanges(report);
  testRestoredCopy(report);
  testPointer(report);
  testCaptures(report);
  await testInterrupt(report);
  fs.mkdirSync(SESSION, { mode: 0o700 });
  await testCleanup(report, turnlilt);
  return passed;
}
