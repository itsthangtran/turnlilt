// Tests the parts of the harness that no journey can: that cleanup stops only our processes, that
// empty captures are rejected, and that every journey has a planted fault that still applies.
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { deflateSync } from 'node:zlib';

import { FAULTS, JOURNEYS } from './journeys.mjs';
import { pointerInTheWay } from './pointer.mjs';
import { SESSION, capture, must, processes, removeSession, start, terminate } from './processes.mjs';
import { hasContent } from './screenshot.mjs';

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
  const inFolder = (folder) => fs.readdirSync(path.join(patches, folder), { withFileTypes: true })
    .filter((entry) => entry.isFile()).map((entry) => path.join(folder, path.parse(entry.name).name));
  const [files, rust] = [inFolder(''), inFolder('rust')];
  const used = ['mismatched-core', ...Object.keys(FAULTS)];
  report('every patch belongs to a fault', files.toSorted().join() === used.toSorted().join()
    && rust.every((file) => Object.hasOwn(FAULTS, path.basename(file))));
  for (const id of [...files, ...rust]) {
    report(`${id}.patch applies`, capture('/usr/bin/git', ['apply', '--check', path.join(patches, `${id}.patch`)],
      { cwd: path.join(import.meta.dirname, '../../..') }) !== null);
  }
}

function testPointer(report) {
  const display = { x: 100, y: 30, width: 1920, height: 1050 };
  for (const [name, pointer, expected] of [
    ['on the panel', { x: 1060, y: 60 }, true],
    ['on the lower edge of a long reply', { x: 850, y: 330 }, true],
    ['at an unknown place', undefined, true],
    ['beside the panel', { x: 700, y: 60 }, false],
    ['below the panel', { x: 1060, y: 500 }, false],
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
  for (const id of Object.keys(JOURNEYS)) {
    report(`${id} has a planted fault`, Object.values(FAULTS).some(({ journey }) => journey === id));
  }
  testPatches(report);
  testPointer(report);
  testCaptures(report);
  await testInterrupt(report);
  fs.mkdirSync(SESSION, { mode: 0o700 });
  await testCleanup(report, turnlilt);
  return passed;
}
