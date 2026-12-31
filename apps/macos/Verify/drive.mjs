// Drives the two apps for a journey: starts them, runs one step at a time through Turnlilt Verify, captures
// windows and records checks. verify.mjs builds the apps, plants faults and judges what a journey found.
// No test suite uses this file, so a change here needs only the sample of the journeys
// (scripts/needed-faults.mjs).
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

import { opensMicrophone } from './journeys.mjs';
import {
  EnvironmentProblem, SESSION, appsInside, capture, must, processes, removeDir, start, throwIfInterrupted,
} from './processes.mjs';
import { firstLineContrast, hasContent, isDark, topLineShare } from './screenshot.mjs';

export const DRIVER = path.join(import.meta.dirname, '../.build/Turnlilt Verify.app');
const STORE = 'turnlilt.sqlite3';
// Deadlines only catch a hang. A busy Mac can be ten times slower, and no journey checks speed.
const QUIT_SECONDS = 30;
const STEP_SECONDS = 600;

export class JourneyFailed extends Error {}

export const executable = (app) => path.join(app, 'Contents/MacOS', app === DRIVER ? 'TurnliltVerify' : 'Turnlilt');
export const sha256 = (data) => createHash('sha256').update(data).digest('hex');

/** Every lock state that a step saw during this command. */
const screens = new Set();
export const screen = () => (screens.size > 1 ? 'changed' : [...screens][0] ?? 'unknown');

/** Captures one window. Waits for it to fade in, and rejects a capture that stays empty. */
async function captureWindow(windowID, screenshot, mayBeSparse) {
  const deadline = Date.now() + 10_000;
  do {
    await sleep(250);
    throwIfInterrupted();
    if (capture('/usr/sbin/screencapture', ['-x', '-o', `-l${windowID}`, screenshot]) === null || !fs.existsSync(screenshot)) {
      throw new EnvironmentProblem('a window could not be captured; check Screen Recording for this terminal');
    }
    if (hasContent(fs.readFileSync(screenshot), mayBeSparse)) return;
  } while (Date.now() < deadline);
  throw new EnvironmentProblem('the capture of a window is blank');
}

/**
 * Whether screen shares may show the window. Asked here, because macOS answers "no" for every
 * window to an app without the Screen Recording permission, which Turnlilt Verify does not have.
 */
function isShareable(windowID) {
  const script = `ObjC.import('CoreGraphics');
    ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(8, ${Number(windowID)})))[0].kCGWindowSharingState`;
  return must('/usr/bin/osascript', ['-l', 'JavaScript', '-e', script]).trim() !== '0';
}

/**
 * Runs one step of Turnlilt Verify. `open` makes macOS apply that app's own permission.
 * `pictures` is the path prefix for its captures. `whenReady` runs once the file `ready` exists.
 */
export async function drive(step, dir, { pid, actions, pictures, ready, whenReady } = {}) {
  fs.mkdirSync(dir, { recursive: true });
  if (actions) fs.writeFileSync(path.join(dir, 'actions.json'), JSON.stringify(actions));
  const args = ['-W', '-n', DRIVER, '--args', '--step', step, '--dir', dir, '--owner', String(process.pid)];
  let running = true;
  start('/usr/bin/open', pid ? [...args, '--pid', String(pid)] : args).done.then(() => { running = false; });
  const deadline = Date.now() + STEP_SECONDS * 1000;
  const request = path.join(dir, 'capture.json');
  const captured = {};
  while (running) {
    throwIfInterrupted();
    if (Date.now() > deadline) throw new EnvironmentProblem(`step ${step} did not finish`);
    if (fs.existsSync(request)) {
      const { windowID, name, mayBeSparse } = JSON.parse(fs.readFileSync(request, 'utf8'));
      const picture = `${pictures}-${name}.png`;
      captured[name] = { shareable: isShareable(windowID) };
      if (captured[name].shareable) { // macOS refuses to capture one that is not
        await captureWindow(windowID, picture, mayBeSparse);
        const png = fs.readFileSync(picture);
        captured[name].dark = isDark(png);
        captured[name].firstLineContrast = Number(firstLineContrast(png).toFixed(1));
        captured[name].topLine = Number(topLineShare(png, 440).toFixed(3)); // of a panel at its usual size
      }
      fs.rmSync(request);
    }
    if (whenReady && fs.existsSync(path.join(dir, ready))) {
      whenReady(dir);
      whenReady = null;
    }
    await sleep(20);
  }
  throwIfInterrupted();
  const file = path.join(dir, 'result.json');
  if (!fs.existsSync(file)) throw new EnvironmentProblem(`Turnlilt Verify gave no result for step ${step}`);
  const result = { ...JSON.parse(fs.readFileSync(file, 'utf8')), captured };
  if (result.screenLocked !== undefined) screens.add(result.screenLocked ? 'locked' : 'unlocked');
  if (result.outcome === 'environment') throw new EnvironmentProblem(result.reason);
  return result;
}

/** The `t` that journeys.mjs uses. */
export class Journey {
  constructor(id, app, evidence) {
    this.app = app;
    this.evidence = evidence;
    this.dir = path.join(SESSION, 'journeys', id);
    this.checks = [];
    this.log = [];
    this.steps = 0;
    this.apps = [];
    removeDir(this.dir);
    fs.mkdirSync(this.dir, { recursive: true });
    fs.mkdirSync(evidence, { recursive: true });
  }

  profile(name) { return path.join(this.dir, name); }
  exists(file) { return fs.existsSync(file); }
  readFile(file) { return fs.readFileSync(file, 'utf8'); }
  makeDir(dir) { fs.mkdirSync(dir, { recursive: true }); }
  removeDir(dir) { removeDir(dir); }
  hash(profile) { return sha256(fs.readFileSync(path.join(profile, STORE))); }
  writeFile(file, text) { fs.writeFileSync(file, text); }
  copyFile(profile, from, to) { fs.copyFileSync(path.join(profile, from), path.join(profile, to)); }
  /** The files of the profile, also in its folders, that have this text anywhere. */
  filesWith(profile, text) {
    const files = fs.readdirSync(profile, { recursive: true, withFileTypes: true }).filter((it) => it.isFile());
    const names = files.map((it) => path.relative(profile, path.join(it.parentPath, it.name)));
    const found = names.filter((name) => fs.readFileSync(path.join(profile, name)).includes(text));
    this.log.push({ filesWithWords: found });
    return found;
  }
  setWritable(dir, writable) { fs.chmodSync(dir, writable ? 0o755 : 0o555); }
  runningApps() { return appsInside(this.dir); }
  /** The processes of the speech engine that this app started. */
  engines(app) { return processes().filter(({ ppid, command }) => ppid === app.pid && command.includes('/Contents/Helpers/')); }
  anyRuns(engines) { return processes().some(({ id }) => engines.some((engine) => engine.id === id)); }
  /** When the store file last changed, in milliseconds since 1970. */
  savedAt(profile) { return fs.statSync(path.join(profile, STORE)).mtimeMs; }

  check(id, ok, expected) {
    this.checks.push({ id, outcome: ok ? 'pass' : 'fail', expected });
    if (!ok) throw new JourneyFailed(`expected: ${expected}`);
  }

  /** `sample` shows the made-up meeting. `args` go to AppKit, for example to force Dark. */
  launch(profile, { sample = false, args = [] } = {}) {
    const child = start(executable(this.app), ['--profile', profile, ...(sample ? ['--sample-meeting'] : []), ...args]);
    if (!child.pid) throw new EnvironmentProblem('Turnlilt could not be started');
    child.sample = sample;
    this.apps.push(child);
    return child;
  }

  async #step(name, options) {
    this.steps += 1;
    const label = `${String(this.steps).padStart(2, '0')}-${name}`;
    const startedAt = Date.now();
    const result = await drive(name, path.join(this.dir, label), { pictures: path.join(this.evidence, label), ...options });
    this.log.push({ step: label, durationMs: Date.now() - startedAt, result });
    this.check(`${label}-driven`, result.outcome === 'done', result.reason ?? 'Turnlilt can be used');
    return result;
  }

  step(app, name) { return this.#step(name, { pid: app.pid }); }

  /**
   * Runs actions and requires each one to settle. `after` has the state after each action, `now`
   * the last of them, and `seen` every state in between, so that a brief one is not missed.
   */
  async act(app, ...actions) {
    if (opensMicrophone(app.sample, actions)) throw new Error('a journey may start only the sample meeting');
    return this.#acted(await this.#step('act', { pid: app.pid, actions }));
  }

  /** Launches Turnlilt while Turnlilt Verify types in a fullscreen window, then runs actions. */
  async actWhileTyping(profile, ...actions) {
    let app;
    const whenReady = (dir) => {
      app = this.launch(profile, { sample: true });
      fs.writeFileSync(path.join(dir, 'app.tmp'), JSON.stringify([app.pid]));
      fs.renameSync(path.join(dir, 'app.tmp'), path.join(dir, 'app.json'));
    };
    const result = await this.#step('focus', { actions, ready: 'ready.json', whenReady });
    return { app, typing: result.typing, ...this.#acted(result) };
  }

  #acted(result) {
    const states = ({ samples }) => samples.map(({ state }) => state);
    this.check(`${String(this.steps).padStart(2, '0')}-settled`,
      result.settled && result.actions.every(({ settled, action }) => settled || /^waitFor/.test(action.do)),
      'Turnlilt settles after every action');
    const after = result.actions.map((action) => states(action).at(-1));
    return { display: result.display, captured: result.captured, before: result.before, actions: result.actions, after, now: after.at(-1),
      seen: result.actions.flatMap(states) };
  }

  /** Another app holds Control-Shift-Command with this letter until `body` ends. */
  whileHolding(letter, body) { return this.#during('hold', [{ do: 'hold', title: letter }], body); }

  /** Another app with a window runs until `body` ends. */
  whileOtherAppRuns(body) { return this.#during('other', [], body); }

  async #during(name, actions, body) {
    const dir = path.join(this.dir, name);
    let held;
    const holding = new Promise((resolve) => { held = resolve; });
    const step = drive(name, dir, { actions, ready: 'holding.json', whenReady: held });
    await Promise.race([holding, step]);
    try {
      return await body();
    } finally {
      fs.writeFileSync(path.join(dir, 'release'), '');
      await step;
      removeDir(dir);
    }
  }

  async wait(seconds) {
    await sleep(seconds * 1000);
    throwIfInterrupted();
  }

  /** Ends the process at once, as a crash does. */
  async kill(app) {
    app.kill('SIGKILL');
    await app.done;
  }

  /** Quits from the menu. A crash, a signal or a hang is a failure. */
  async quit(app) {
    await this.step(app, 'quit');
    const exit = await Promise.race([app.done, sleep(QUIT_SECONDS * 1000, null, { ref: false })]);
    throwIfInterrupted();
    this.log.push({ exit });
    this.check(`${String(this.steps).padStart(2, '0')}-process-ended`, exit?.code === 0,
      `the process ends normally within ${QUIT_SECONDS} seconds`);
  }

  plant(profile, sql, store = STORE) {
    must('/usr/bin/sqlite3', ['-bail', path.join(profile, store), sql]);
  }

  /** A second reader sees what is on disk after the app has quit. */
  query(profile, sql, store = STORE) {
    const output = capture('/usr/bin/sqlite3', ['-readonly', '-json', path.join(profile, store), sql]);
    const rows = output ? JSON.parse(output) : [];
    this.log.push({ store: rows });
    return rows;
  }

  /** Copies the store first, because the running app holds the lock on the original. */
  checkStoreWhileOpen(id, profile, expected) {
    const copy = this.profile('store-copy');
    fs.mkdirSync(copy);
    fs.copyFileSync(path.join(profile, STORE), path.join(copy, STORE));
    this.checkStore(id, copy, expected);
  }

  /** `moved` says whether a panel position is stored. */
  checkStore(id, profile, { shortcut = 'control+shift+command+H', moved = false, revision }) {
    const rows = this.query(profile, `SELECT hide_shortcut AS shortcut, revision,
      (SELECT count(*) FROM panel_bounds WHERE display = preferred_display) AS moved FROM preferences`);
    this.check(id, rows.length === 1 && rows[0].shortcut === shortcut && rows[0].moved === Number(moved) && rows[0].revision === revision,
      `the store holds the shortcut ${shortcut}, ${moved ? 'a' : 'no'} panel position and revision ${revision}`);
  }
}
