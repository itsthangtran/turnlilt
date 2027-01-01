// Tests the parts of the harness that no journey can: that cleanup stops only our processes, that
// empty captures are rejected, and that every planted fault still applies.
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { deflateSync } from 'node:zlib';

import { needsUnlocked, parseActions } from './actions.mjs';
import { checkDark } from './appearance.mjs';
import { FAULTS, opensMicrophone } from './journeys.mjs';
import { MACHINE, SIGNERS, machineFrom } from './machine.mjs';
import { pointerInTheWay } from './pointer.mjs';
import { EnvironmentProblem, SESSION, capture, must, processes, removeSession, start, terminate } from './processes.mjs';
import { linkTools, restoreCopy } from './checkout.mjs';
import { hasContent, topLineShare } from './screenshot.mjs';
import { SUITE_FAULTS, cleanEnv } from './suites.mjs';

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
  report('every patch belongs to a fault', files.toSorted().join() === Object.keys({ ...FAULTS, ...SUITE_FAULTS }).toSorted().join());
  for (const id of files) {
    report(`${id}.patch applies`, capture('/usr/bin/git', ['apply', '--check', path.join(patches, `${id}.patch`)],
      { cwd: path.join(import.meta.dirname, '../../..') }) !== null);
  }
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

function testEnvironment(report) {
  const hostile = ['RUSTFLAGS', 'RUSTUP_TOOLCHAIN', 'CARGO_PROFILE_DEV_OVERFLOW_CHECKS', 'DEVELOPER_DIR', 'TOOLCHAINS', 'SDKROOT', 'GIT_DIR', 'BASH_ENV'];
  const kept = cleanEnv({ PATH: 'p', HOME: 'h', ...Object.fromEntries(hostile.map((name) => [name, 'x'])) });
  report('a hostile variable does not reach a build or test', Object.keys(kept).join() === 'PATH,HOME');
  const child = must('/usr/bin/env', []).split('\n').filter(Boolean).map((line) => line.split('=')[0]);
  report('a process gets no other variable from the caller', child.length > 0 && child.toSorted().join() === Object.keys(cleanEnv(process.env)).toSorted().join());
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
  // `try` keeps its copy, so a change and then its revert must each look new, however old the source says it is.
  for (const [name, text] of [['changed', 'changed'], ['reverted', 'src/same.rs']]) {
    fs.utimesSync(path.join(copy, 'src/same.rs'), old, old);
    write(root, 'src/same.rs', text);
    fs.utimesSync(path.join(root, 'src/same.rs'), old, old);
    restoreCopy(root, files, copy);
    report(`a ${name} source file with an old time reaches the copy with a new one`,
      fs.readFileSync(path.join(copy, 'src/same.rs'), 'utf8') === text && fs.statSync(path.join(copy, 'src/same.rs')).mtimeMs > 1000);
  }
}

function testChangedKinds(report) {
  const [root, copy] = ['kinds', 'kinds-copy'].map((name) => path.join(SESSION, name));
  fs.mkdirSync(path.join(root, 'was-folder'), { recursive: true });
  fs.writeFileSync(path.join(root, 'was-folder/inside'), 'inside');
  fs.writeFileSync(path.join(root, 'script'), 'script', { mode: 0o644 });
  restoreCopy(root, ['was-folder/inside', 'script'], copy);
  fs.rmSync(path.join(root, 'was-folder'), { recursive: true });
  fs.writeFileSync(path.join(root, 'was-folder'), 'a file now');
  fs.chmodSync(path.join(root, 'script'), 0o755);
  restoreCopy(root, ['was-folder', 'script'], copy);
  report('a folder that became a file is a file in the copy', fs.readFileSync(path.join(copy, 'was-folder'), 'utf8') === 'a file now');
  report('a changed file mode reaches the copy', (fs.statSync(path.join(copy, 'script')).mode & 0o111) !== 0);
  linkTools(root, copy);
  fs.mkdirSync(path.join(copy, '.tools/speech'), { recursive: true });
  report('a checkout without .tools can fetch into its copy', fs.existsSync(path.join(root, '.tools/speech')));
}

function testActions(report) {
  const steps = parseActions('["inspect", {"do": "menu", "title": "Hide Captions"}, {"do": "capture", "title": "panel"}, "quit"]');
  report('a file of actions becomes the steps of the driver', steps.map(({ name }) => name).join() === 'inspect,act,quit' && steps[1].actions.length === 2);
  report('only an action that reads a window needs an unlocked screen', needsUnlocked(steps).join() === 'capture');
  const refused = (text, say) => { try { parseActions(text); return false; } catch (error) { return error.message.includes(say); } };
  for (const [name, text, say] of [
    ['that is not JSON', '[', 'not JSON'],
    ['with an unknown action', '[{"do": "click"}]', 'one of: menu, button'],
    ['with an unknown step', '["open"]', '"inspect", "quit"'],
    ['without a field', '[{"do": "menu"}]', 'title'],
    ['with a path as a picture name', '[{"do": "capture", "title": "../panel"}]', 'names a picture'],
    ['with a step after quit', '["quit", "inspect"]', 'nothing can follow'],
    ['with a list as the name of an action', '[{"do": ["menu"], "title": "a"}]', 'one of: menu, button'],
    ['that presses Export', '[{"do": "pick", "window": "Meeting Note", "title": "Export…", "path": ["Plain Text…"]}]', 'file dialog'],
    ['that presses Save', '[{"do": "press", "window": "Meeting Note", "title": "Save"}]', 'file dialog'],
  ]) report(`a file ${name} is refused`, refused(text, say));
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

function testAppearance(report) {
  const stops = (style) => {
    try { checkDark(style); return false; } catch (error) { return error instanceof EnvironmentProblem && error.message === 'macOS must be in Dark'; }
  };
  report('macOS in Dark allows a run', !stops('Dark\n'));
  // `defaults` fails in Light, because there is no value.
  for (const [name, style] of [['in Light', null], ['that says Light', 'Light\n'], ['with an answer that cannot be read', '']]) {
    report(`macOS ${name} stops a run`, stops(style));
  }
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

export async function selfTest(turnlilt) {
  let passed = true;
  const report = (name, ok) => {
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}`);
    passed &&= ok;
  };
  testPatches(report);
  testMicrophone(report);
  testMachine(report, turnlilt);
  testEnvironment(report);
  testRestoredCopy(report);
  testChangedKinds(report);
  testActions(report);
  testPointer(report);
  testAppearance(report);
  testCaptures(report);
  await testInterrupt(report);
  fs.mkdirSync(SESSION, { mode: 0o700 });
  await testCleanup(report, turnlilt);
  return passed;
}
