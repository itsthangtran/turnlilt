// Starts processes and stops them again, and nothing else. A process is ours only when one of
// these holds, and a command line that merely names our files is never enough:
//   - it descends from this runner, or from a process that a killed runner recorded;
//   - it is in a process group that such a process leads, which covers a child whose parent died;
//   - it runs Turnlilt or Turnlilt Verify by code signature, on a path inside the session.
// Once found it is tracked by PID and start time, so a reused PID is never signalled.
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

import { SIGNER } from './machine.mjs';

const TMP = process.env.TURNLILT_VERIFY_TMP ?? '';
export const LOCK = path.join(TMP, 'turnlilt-verify.lock');
// Fixed names are safe because the lock allows one session. They also let the next run find
// what a killed run left behind.
export const SESSION = path.join(TMP, 'turnlilt-verify-session');
const RECORDS = path.join(SESSION, 'processes');

/** Its message goes into the manifest, so it must not hold a path, a name or signing data. */
export class EnvironmentProblem extends Error {}
export class Interrupted extends Error {}

const SIGNALS = { SIGHUP: 1, SIGINT: 2, SIGTERM: 15 };
let interrupted = null;

export function throwIfInterrupted() {
  if (interrupted) throw interrupted;
}

export function handleSignals() {
  for (const signal of Object.keys(SIGNALS)) {
    process.on(signal, () => {
      interrupted ??= Object.assign(new Interrupted(`interrupted by ${signal}`), { exitCode: 128 + SIGNALS[signal] });
      // Every wait on a child then ends and sees `interrupted`. removeSession does the rest.
      terminate();
    });
  }
}

/** Runs a short command. Returns its output, or null when it fails. */
export function capture(command, args, options) {
  const result = spawnSync(command, args, { encoding: 'utf8', maxBuffer: 64 << 20, ...options });
  return result.status === 0 ? result.stdout : null;
}

export function must(command, args, options) {
  const output = capture(command, args, options);
  if (output === null) throw new EnvironmentProblem(`${path.basename(command)} failed`);
  return output;
}

/** Every process but the `ps` that lists them. `id` is the PID and start time. */
export function processes() {
  const ps = spawnSync('/bin/ps', ['-axww', '-o', 'pid=,ppid=,pgid=,lstart=,command='],
    { encoding: 'utf8', maxBuffer: 64 << 20, env: { LC_ALL: 'C' } });
  if (ps.status !== 0) throw new EnvironmentProblem('ps failed');
  return ps.stdout.split('\n').flatMap((line) => {
    const match = /^\s*(\d+)\s+(\d+)\s+(\d+)\s+(\S+\s+\S+\s+\d+\s+\S+\s+\d+)\s+(.*)$/.exec(line);
    if (!match || Number(match[1]) === ps.pid) return [];
    const pid = Number(match[1]);
    const id = `${pid} ${match[4].replace(/\s+/g, ' ')}`;
    return [{ pid, ppid: Number(match[2]), pgid: Number(match[3]), command: match[5], id }];
  });
}

function descendants(all, roots) {
  const found = [];
  let parents = new Set(roots);
  while (parents.size) {
    const next = all.filter(({ ppid }) => parents.has(ppid));
    found.push(...next);
    parents = new Set(next.map(({ pid }) => pid));
  }
  return found;
}

/** The IDs of every process found to be ours. Remembered, because a parent can die first. */
const tracked = new Set();
/** Our process groups: the group's number and the ID of the process that leads it. */
const groups = new Map();

function track(rows) {
  for (const { pid, pgid, id } of rows) {
    tracked.add(id);
    if (pid === pgid) groups.set(pgid, id);
  }
}

/** Finds and remembers our processes, starting from `roots` and everything tracked before. */
function findOurs(all, roots = []) {
  // A leader with another ID means that the number was reused for someone else's group.
  for (const { pid, id } of all) if (groups.has(pid) && groups.get(pid) !== id) groups.delete(pid);
  track(roots);
  for (let before = -1; tracked.size + groups.size !== before;) {
    before = tracked.size + groups.size;
    const known = all.filter(({ id, pgid }) => tracked.has(id) || groups.has(pgid));
    track([...known, ...descendants(all, [process.pid, ...known.map(({ pid }) => pid)])]);
  }
  return all.filter(({ id }) => tracked.has(id));
}

/** Asks everything this runner started to stop, and remembers it for removeSession. */
export function terminate() {
  for (const { pid } of findOurs(processes())) kill(pid, 'SIGTERM');
}

function kill(pid, signal) {
  try {
    process.kill(pid, signal);
  } catch (error) {
    if (error.code !== 'ESRCH') throw error;
  }
}

/** Starts a child in its own process group, so a Ctrl-C reaches this runner only. */
export function start(command, args, options) {
  throwIfInterrupted();
  const child = spawn(command, args, { detached: true, stdio: 'ignore', ...options });
  child.done = new Promise((resolve) => {
    child.once('error', () => resolve({ code: null, signal: null }));
    child.once('exit', (code, signal) => resolve({ code, signal }));
  });
  const row = processes().find(({ pid }) => pid === child.pid);
  if (row) {
    track([row]);
    fs.appendFileSync(RECORDS, `${row.id}\n`);
  }
  return child;
}

const APPS = [
  { id: 'com.itsthangtran.turnlilt', start: /^\/.*\/Contents\/MacOS\/Turnlilt --profile (.*)$/ },
  { id: 'com.itsthangtran.turnlilt.verify', start: /^\/.*\/Contents\/MacOS\/TurnliltVerify --step \S+ --dir (.*)$/ },
];

/** Running copies of our two apps that work inside `dir`. The code signature decides. */
export function appsInside(dir, all = processes()) {
  return all.filter(({ pid, command }) => APPS.some((app) => app.start.exec(command)?.[1].startsWith(`${dir}/`)
    && capture('/usr/bin/codesign', ['--verify', `-R=identifier "${app.id}" and ${SIGNER.rule}`, String(pid)]) !== null));
}

/** Removes a session directory, also when a journey left a read-only profile in it. */
export function removeDir(dir) {
  if (!fs.existsSync(dir)) return;
  must('/bin/chmod', ['-R', 'u+rwX', dir]);
  fs.rmSync(dir, { recursive: true, maxRetries: 5 });
}

/** Stops only what this session, or a killed session before it, started. Then removes its files. */
export async function removeSession() {
  const recorded = new Set(fs.existsSync(RECORDS) ? fs.readFileSync(RECORDS, 'utf8').split('\n') : []);
  const live = () => {
    const all = processes();
    return findOurs(all, [...all.filter(({ id }) => recorded.has(id)), ...appsInside(SESSION, all)]);
  };
  let left = [];
  for (const signal of ['SIGTERM', 'SIGKILL']) {
    const signalled = new Set();
    const deadline = Date.now() + 5000;
    // Two empty looks in a row, in case a process started another one during the first.
    for (let empty = 0; empty < 2 && Date.now() < deadline;) {
      left = live();
      empty = left.length ? 0 : empty + 1;
      for (const { pid, id } of left) {
        if (!signalled.has(id)) kill(pid, signal);
        signalled.add(id);
      }
      await sleep(50);
    }
  }
  if (left.length) throw new EnvironmentProblem('a process from this session did not stop');
  removeDir(SESSION);
}
