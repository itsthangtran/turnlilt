// Runner behind apps/macos/scripts/verify.sh, which documents the commands and exit codes and
// takes the session lock. Builds the apps, runs journeys against a temporary profile, writes
// .evidence/<commit>/<run-id>/ and removes everything else it created, but the copy and products of `try`.
import { createHash, randomBytes } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

import { needsUnlocked, parseActions } from './actions.mjs';
import { checkDark } from './appearance.mjs';
import { linkTools, restoreCopy } from './checkout.mjs';
import { FAULTS, GROUPS, JOURNEYS, opensMicrophone } from './journeys.mjs';
import { MACHINE, SIGNER } from './machine.mjs';
import {
  EnvironmentProblem, Interrupted, LOCK, SESSION, appsInside, capture, handleSignals, must, processes, removeDir,
  removeSession, start, throwIfInterrupted,
} from './processes.mjs';
import { firstLineContrast, hasContent, isDark, topLineShare } from './screenshot.mjs';
import { pointerInTheWay } from './pointer.mjs';
import { selfTest } from './self-test.mjs';
import { CI_ENV, SUITES, SUITE_FAULTS, cleanEnv } from './suites.mjs';

const { TURNLILT_SIGN_IDENTITY, TURNLILT_VERIFY_TMP } = process.env;
// Before anything starts, so that Git, the compilers, the tests and the apps all get this one.
process.env = cleanEnv(process.env);

const VERIFY = path.dirname(fileURLToPath(import.meta.url));
const PACKAGE = path.dirname(VERIFY);
const ROOT = path.resolve(PACKAGE, '../..');
const APP = 'apps/turnlilt';
const TURNLILT = path.join(ROOT, APP, '.build/Turnlilt.app');
const DRIVER = path.join(PACKAGE, '.build/Turnlilt Verify.app');
const STAMP = path.join(PACKAGE, '.build/verify-build.json');
const DRIVER_STAMP = path.join(PACKAGE, '.build/verify-driver.json');
const DRIVER_SOURCES = ['TurnliltApp.swift', 'TurnliltVerify.swift', 'TypingDesk.swift'].map((file) => path.join(VERIFY, file));
// Everything that decides what the two apps do.
// The scripts are those that a build or a suite runs.
const INPUTS = ['apps/macos', 'apps/turnlilt', 'core', 'scripts/check-app-dependencies.mjs', 'scripts/caption-memory.mjs', 'scripts/fetch-models.mjs', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'];

const ALL_FAULTS = { ...SUITE_FAULTS, ...FAULTS };

// How `faults` and `try` build. Only `run` proves the app as it ships.
const LIGHT_BUILD = { CARGO_INCREMENTAL: '1', CARGO_PROFILE_RELEASE_INCREMENTAL: 'true', CARGO_PROFILE_RELEASE_LTO: 'off' };

/** The disposable copy of the source that `faults` patches, and its products. */
const COPY = path.join(SESSION, 'source');
const COPY_TARGET = path.join(ROOT, 'target/verify');

/** The copy that `try` builds and its products, which both stay for the next one. */
const TRY_COPY = path.join(ROOT, 'target/try/source');
const TRY_TARGET = path.join(ROOT, 'target/try/products');

const STORE = 'turnlilt.sqlite3';

const PASS = 0;
const FAIL = 1;
const ENVIRONMENT = 2;
const USAGE = 64;
// Deadlines only catch a hang. A busy Mac can be ten times slower, and no journey checks speed.
const QUIT_SECONDS = 30;
const STEP_SECONDS = 600;

class JourneyFailed extends Error {}

const executable = (app) => path.join(app, 'Contents/MacOS', app === DRIVER ? 'TurnliltVerify' : 'Turnlilt');
const sha256 = (data) => createHash('sha256').update(data).digest('hex');
const seconds = (ms) => `${(ms / 1000).toFixed(1)}s`;

// --- Source and builds

const git = (...args) => must('/usr/bin/git', ['-C', ROOT, ...args]);

function sourceFiles() {
  return git('ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', ...INPUTS)
    .split('\0').filter((file) => file && fs.existsSync(path.join(ROOT, file))).sort();
}

function sourceHash() {
  const hash = createHash('sha256');
  for (const file of sourceFiles()) hash.update(`${file}\0${sha256(fs.readFileSync(path.join(ROOT, file)))}\n`);
  return hash.digest('hex');
}

function sourceState() {
  return {
    commit: git('rev-parse', 'HEAD').trim(),
    cleanTree: git('status', '--porcelain', '--untracked-files=all') === '',
    source: sourceHash(),
  };
}

/** The certificate SHA-1. Never print it or write it anywhere. */
function signingIdentity() {
  const found = must('/usr/bin/security', ['find-identity', '-v', '-p', 'codesigning'])
    .split('\n').filter((line) => line.includes(SIGNER.name)).map((line) => /[0-9A-F]{40}/.exec(line)[0]);
  if (TURNLILT_SIGN_IDENTITY) {
    if (found.includes(TURNLILT_SIGN_IDENTITY.toUpperCase())) return TURNLILT_SIGN_IDENTITY;
    throw new EnvironmentProblem(`TURNLILT_SIGN_IDENTITY is not the SHA-1 of an available ${SIGNER.title} identity`);
  }
  if (found.length === 1) return found[0];
  throw new EnvironmentProblem(found.length
    ? `several ${SIGNER.title} identities found; set TURNLILT_SIGN_IDENTITY to the one that holds the permission`
    : `no ${SIGNER.title} signing identity found`);
}

/** Runs a command with its output added to `log`, and returns its exit code. */
async function logged(command, args, log, extraEnv, cwd = ROOT) {
  const output = fs.openSync(log, 'a');
  const { code } = await start(command, args, { cwd, stdio: ['ignore', output, output], env: { ...process.env, ...extraEnv } })
    .done.finally(() => fs.closeSync(output));
  throwIfInterrupted();
  return code;
}

const showEnd = (log) => console.error(fs.readFileSync(log, 'utf8').split('\n').slice(-30).join('\n'));

async function build(label, command, args, log, extraEnv) {
  if (await logged(command, args, log, extraEnv) !== 0) {
    showEnd(log);
    throw new EnvironmentProblem(`${label} did not build`);
  }
}

/**
 * Removes what earlier builds of our own code left. Cargo compares file times, so a restored file with
 * an old time would pass with the products of another source. Third-party crates stay.
 */
async function removeProducts(root, extraEnv) {
  // Without `--release`, Cargo cleans the debug products only.
  for (const profile of [[], ['--release']]) {
    const { code } = await start('cargo', ['clean', '--locked', ...profile, ...['turnlilt-core', 'turnlilt-helper', 'turnlilt-speech', 'turnlilt-caption', 'turnlilt-capture-macos', 'turnlilt-app'].flatMap((name) => ['-p', name])],
      { cwd: root, env: { ...process.env, ...extraEnv } }).done;
    throwIfInterrupted();
    if (code !== 0) throw new EnvironmentProblem('cargo clean failed; check Cargo.toml and Cargo.lock');
  }
}

const suiteLog = (evidence, id) => path.join(evidence, `${id}.log`);

/** Runs one suite in `root`, with its output in `evidence`. Returns whether it passed. */
async function runSuite(id, root, evidence, extraEnv) {
  const [name, ...args] = SUITES[id].command;
  const log = suiteLog(evidence, id);
  const startedAt = Date.now();
  fs.mkdirSync(evidence, { recursive: true });
  if (id === 'build') fs.rmSync(path.join(root, APP, '.build'), { recursive: true, force: true });
  const light = root === COPY ? LIGHT_BUILD : {};
  const passed = await logged(name.includes('/') ? path.join(root, name) : name, args, log, { ...CI_ENV, ...light, ...extraEnv }, root) === 0;
  if (!passed) showEnd(log);
  console.log(`${passed ? 'ok  ' : 'FAIL'} ${id} ${seconds(Date.now() - startedAt)}`);
  return passed;
}

const binaryHashes = () => [TURNLILT, DRIVER].map((app) => sha256(fs.readFileSync(executable(app)))).join();

const driverState = () => JSON.stringify({
  source: [path.join(VERIFY, 'Info.plist'), ...DRIVER_SOURCES].map((file) => sha256(fs.readFileSync(file))),
  binary: sha256(fs.readFileSync(executable(DRIVER))),
});

/** Whether the driver is the one that was last built from these sources. */
const driverIsCurrent = () => [DRIVER_STAMP, executable(DRIVER)].every((file) => fs.existsSync(file))
  && fs.readFileSync(DRIVER_STAMP, 'utf8') === driverState();

async function buildDriver(identity, log) {
  fs.rmSync(DRIVER_STAMP, { force: true });
  fs.rmSync(DRIVER, { recursive: true, force: true });
  fs.mkdirSync(path.dirname(executable(DRIVER)), { recursive: true });
  fs.copyFileSync(path.join(VERIFY, 'Info.plist'), path.join(DRIVER, 'Contents/Info.plist'));
  const target = `${process.arch === 'arm64' ? 'arm64' : 'x86_64'}-apple-macosx26.0`;
  await build('Turnlilt Verify', '/usr/bin/xcrun', ['swiftc', '-O', '-swift-version', '6', '-parse-as-library',
    '-warnings-as-errors', '-target', target, ...DRIVER_SOURCES, '-o', executable(DRIVER)], log);
  await build('The Turnlilt Verify signature', '/usr/bin/codesign',
    ['--force', '--options', 'runtime', '--timestamp=none', '--sign', identity, DRIVER], log);
  fs.writeFileSync(DRIVER_STAMP, driverState());
}

/** Builds both apps. Returns whether Turnlilt did build, and stops there if not. */
async function buildApps(identity, evidence) {
  fs.rmSync(STAMP, { force: true });
  const source = sourceHash();
  const buildEnv = { TURNLILT_SIGN_IDENTITY: identity };
  await removeProducts(ROOT, buildEnv);
  if (!await runSuite('build', ROOT, evidence, buildEnv)) return false;
  await buildDriver(identity, suiteLog(evidence, 'build'));
  fs.writeFileSync(STAMP, JSON.stringify({ source, binaries: binaryHashes() }));
  return true;
}

/** Makes `copy` equal to the source, whatever was left in it. Returns the environment to build it in. */
function prepareCopy(identity, copy = COPY, target = COPY_TARGET) {
  restoreCopy(ROOT, sourceFiles(), copy);
  linkTools(ROOT, copy); // The build checks the hash of each model and copies it.
  // The tests leave files in the temporary directory if they are stopped, so that goes with the session too.
  const tmp = path.join(SESSION, 'tmp');
  fs.mkdirSync(tmp, { recursive: true });
  return { TURNLILT_SIGN_IDENTITY: identity, CARGO_TARGET_DIR: target, TMPDIR: `${tmp}/` };
}

function patchCopy(patch) {
  if (capture('/usr/bin/git', ['apply', path.join(VERIFY, 'patches', `${patch}.patch`)], { cwd: COPY }) === null) {
    throw new EnvironmentProblem(`${patch}.patch no longer applies; update it to match the source`);
  }
}

/** Builds a copy of the source and returns its app, which the next build in it replaces. */
async function buildIn(copy, name, buildEnv, log) {
  await build(name, path.join(copy, APP, 'scripts/build.sh'), [], log, { ...LIGHT_BUILD, ...buildEnv });
  return path.join(copy, APP, '.build/Turnlilt.app');
}

/** Builds the disposable copy and keeps its app under `name`. */
async function buildCopy(name, buildEnv, log) {
  const built = await buildIn(COPY, name, buildEnv, log);
  const app = path.join(SESSION, 'apps', name, 'Turnlilt.app');
  fs.mkdirSync(path.dirname(app), { recursive: true });
  fs.renameSync(built, app);
  return app;
}

/** The programs as Cargo left them, before they are signed. */
const copyHash = () => ['Turnlilt', 'turnlilt-speech-engine'].map((name) => sha256(fs.readFileSync(path.join(COPY_TARGET, 'release', name)))).join();

// --- Driving

/** Every lock state that a step saw during this command. */
const screens = new Set();
const screen = () => (screens.size > 1 ? 'changed' : [...screens][0] ?? 'unknown');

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
async function drive(step, dir, { pid, actions, pictures, ready, whenReady } = {}) {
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
class Journey {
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
  /** Pauses the speech and the caption helper as soon as they start, so that they surely still load. */
  async holdHelpers(app) {
    const held = new Map();
    for (let tries = 0; tries < 200 && held.size < 2; tries += 1) {
      for (const helper of this.engines(app).filter(({ command }) => !held.has(command))) {
        process.kill(helper.pid, 'SIGSTOP');
        held.set(helper.command, helper);
      }
      await this.wait(0.05);
    }
    return [...held.values()];
  }
  /** SIGCONT lets held helpers go on. */
  signal(helpers, name) {
    for (const helper of helpers) if (this.anyRuns([helper])) process.kill(helper.pid, name);
  }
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

  /** macOS records a corner of 16 by 16 points, without any window, until `body` ends. */
  async whileScreenIsRecorded(body) {
    const file = path.join(this.dir, 'corner.mov');
    const recorder = start('/usr/sbin/screencapture', ['-v', '-x', '-R0,0,16,16', file]);
    let ended = false;
    const done = recorder.done.then(() => { ended = true; });
    try {
      await this.wait(2);
      if (ended) throw new EnvironmentProblem('the screen could not be recorded; check Screen Recording for this terminal');
      await body();
    } finally {
      recorder.kill('SIGINT');
      await done;
      fs.rmSync(file, { force: true });
    }
  }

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
    const chosen = await this.step(app, 'quit');
    const exit = await Promise.race([app.done, sleep(QUIT_SECONDS * 1000, null, { ref: false })]);
    throwIfInterrupted();
    this.log.push({ exit });
    this.check(`${String(this.steps).padStart(2, '0')}-process-ended`, exit?.code === 0,
      `the process ends normally within ${QUIT_SECONDS} seconds`);
    return chosen;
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

async function runJourney(id, app, evidence, run = JOURNEYS[id].run) {
  const startedAt = new Date();
  const journey = new Journey(id, app, evidence);
  let reason;
  try {
    await run(journey);
  } catch (error) {
    if (!(error instanceof JourneyFailed)) throw error;
    reason = error.message;
  } finally {
    fs.writeFileSync(path.join(evidence, 'journey.json'),
      `${JSON.stringify({ id, checks: journey.checks, log: journey.log }, null, 2)}\n`);
  }
  // A failed journey can leave its app open. The next one starts without it.
  for (const app of journey.apps) app.kill('SIGKILL');
  await Promise.all(journey.apps.map((app) => app.done));
  return {
    id,
    outcome: reason ? 'fail' : 'pass',
    startedAt: startedAt.toISOString(),
    durationMs: Date.now() - startedAt,
    ...(reason && { failedCheck: journey.checks.at(-1).id, reason }),
    checks: journey.checks.map((check) => ({ id: check.id, outcome: check.outcome })),
  };
}

// --- Doctor

function toolVersions() {
  const first = (pattern, output) => pattern.exec(output)?.[1] ?? 'unknown';
  const rust = first(/^rustc (\S+)/, must('rustc', ['-V'], { cwd: ROOT }));
  const pinned = first(/^channel = "(.+)"$/m, fs.readFileSync(path.join(ROOT, 'rust-toolchain.toml'), 'utf8'));
  if (rust !== pinned || first(/^cargo (\S+)/, must('cargo', ['-V'], { cwd: ROOT })) !== pinned) {
    throw new EnvironmentProblem(`rustc and cargo must be ${pinned}, as rust-toolchain.toml says; look for a rustup override or another Rust in PATH`);
  }
  // The repository pins no Xcode, so its version is recorded. PATH must not lead to another Swift.
  const swift = must('/usr/bin/xcrun', ['swift', '--version']);
  if (must('swift', ['--version']) !== swift) throw new EnvironmentProblem('the swift in PATH is not the one of the selected Xcode');
  return {
    machine: MACHINE,
    macos: `${must('/usr/bin/sw_vers', ['-productVersion']).trim()} (${must('/usr/bin/sw_vers', ['-buildVersion']).trim()})`,
    xcode: must('/usr/bin/xcodebuild', ['-version']).trim().replace(/^Xcode (\S+)\nBuild version (\S+)$/, '$1 ($2)'),
    swift: first(/Swift version (\S+)/, swift),
    rust,
    architecture: process.arch,
  };
}

/** Signed with the certificate for this machine, under the ID that the permission names. */
const isSigned = (app, id) => capture('/usr/bin/codesign',
  ['--verify', '--strict', `-R=identifier "${id}" and ${SIGNER.rule}`, app]) !== null;

function checkSigned(turnlilt) {
  if (!isSigned(turnlilt, 'com.itsthangtran.turnlilt') || !isSigned(DRIVER, 'com.itsthangtran.turnlilt.verify')) {
    throw new EnvironmentProblem(`an app is not signed with the ${SIGNER.title} identity`);
  }
}

function checkBuild() {
  if (![executable(TURNLILT), executable(DRIVER), STAMP].every((file) => fs.existsSync(file))) {
    throw new EnvironmentProblem('the apps are not built; run: apps/macos/scripts/verify.sh build');
  }
  const stamp = JSON.parse(fs.readFileSync(STAMP, 'utf8'));
  if (stamp.source !== sourceHash() || stamp.binaries !== binaryHashes()) {
    throw new EnvironmentProblem('the build is stale; run: apps/macos/scripts/verify.sh build');
  }
  checkSigned(TURNLILT);
  return 'both apps match the source and are signed';
}

function checkOtherCopies() {
  const others = processes().filter(({ command }) => /\/Contents\/MacOS\/Turnlilt( |$)/.test(command));
  if (others.length) {
    throw new EnvironmentProblem(`Turnlilt is already running (pid ${others.map(({ pid }) => pid).join(', ')}); quit it first`);
  }
  return 'no other Turnlilt is running';
}

/** Whether the user's pointer rests where the panel appears, which would show its buttons. */
let pointerBlocks = false;

async function checkPermission() {
  const { trusted, pointer, display } = await drive('doctor', path.join(SESSION, 'doctor'));
  pointerBlocks = pointerInTheWay(pointer, display);
  if (!trusted) throw new EnvironmentProblem('Turnlilt Verify may not control Turnlilt; ask the owner to grant it');
  return 'Turnlilt Verify holds a control permission';
}

async function doctor() {
  let status = PASS;
  const report = async (name, check) => {
    try {
      console.log(`ok   ${name}: ${await check()}`);
      return true;
    } catch (error) {
      if (!(error instanceof EnvironmentProblem)) throw error;
      console.log(`FAIL ${name}: ${error.message}`);
      status = ENVIRONMENT;
      return false;
    }
  };
  await report('tools', () => Object.entries(toolVersions()).map(([tool, version]) => `${tool} ${version}`).join(', '));
  await report('identity', () => signingIdentity() && 'a signing identity is available');
  await report('copies', checkOtherCopies);
  const inDark = await report('appearance', () => checkDark());
  // Without a usable build there is no app to ask about the permission. In Light nothing is launched.
  if (await report('build', checkBuild) && inDark) {
    await report('permission', checkPermission);
    // Both states can be verified, but evidence from one says nothing about the other.
    console.log(`info screen: ${screen()}`);
    const names = GROUPS['@unlocked'].join(', ');
    console.log(screen() === 'locked'
      ? `info blocked until the screen is unlocked: ${names}. Then run: apps/macos/scripts/verify.sh run @unlocked`
      : `info needs the screen to stay unlocked: ${names}`);
    if (pointerBlocks) console.log('info the pointer rests where the panel appears; move it away before you run @unlocked');
  }
  return status;
}

// --- Evidence

/** Calls `work` with a new .evidence/<commit>/<run-id>/, cleans up, then writes the manifest. */
async function recorded(kind, work) {
  const before = sourceState();
  const startedAt = new Date();
  const runId = `${startedAt.toISOString().replace(/[-:]|\.\d+/g, '')}-${randomBytes(3).toString('hex')}`;
  const evidence = path.join(ROOT, '.evidence', before.commit, runId);
  const manifest = {
    kind,
    runId,
    commit: before.commit,
    cleanTree: before.cleanTree,
    startedAt: startedAt.toISOString(),
    environment: toolVersions(),
  };
  fs.mkdirSync(evidence, { recursive: true });
  let failure;
  const record = (error) => {
    failure ??= error;
    manifest.outcome = failure instanceof Interrupted ? 'interrupted' : 'environment';
    manifest.reason = failure instanceof EnvironmentProblem || failure instanceof Interrupted
      ? failure.message : 'unexpected runner error';
  };
  try {
    const passed = await work(manifest, evidence);
    throwIfInterrupted();
    const after = sourceState();
    if (Object.keys(before).some((key) => before[key] !== after[key])) {
      throw new EnvironmentProblem('the source changed during the run');
    }
    manifest.outcome = passed ? 'pass' : 'fail';
  } catch (error) {
    record(error);
  }
  await removeSession().catch(record);
  manifest.environment.screen = screen();
  const finishedAt = new Date();
  manifest.finishedAt = finishedAt.toISOString();
  manifest.durationMs = finishedAt - startedAt;
  fs.writeFileSync(path.join(evidence, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`${manifest.outcome.toUpperCase()} in ${seconds(manifest.durationMs)}${kind === 'try' ? ' (a try, not a proof)' : ''}, evidence: ${path.relative(ROOT, evidence)}`);
  if (failure) throw failure;
  return manifest.outcome === 'pass' ? PASS : FAIL;
}

/** Fails before the first journey, not after minutes of work. A step also checks for a later lock. */
function checkScreen(blocked) {
  if (blocked.length && screen() !== 'unlocked') {
    throw new EnvironmentProblem(`the screen is locked, which blocks: ${blocked.join(', ')}. Journeys that need no unlocked screen are in the group @any-screen`);
  }
  if (blocked.length && pointerBlocks) {
    throw new EnvironmentProblem('the pointer rests at the top center of the screen, where the panel appears; move it away and run this again');
  }
}

/** Stops before minutes of work when the journeys cannot run. */
async function checkReady(blocked, checkApps = checkBuild) {
  checkApps();
  checkOtherCopies();
  await checkPermission();
  checkScreen(blocked);
}

const report = (result) => console.log(result.outcome === 'pass'
  ? `ok   ${result.id} ${seconds(result.durationMs)}`
  : `FAIL ${result.id} ${seconds(result.durationMs)} at ${result.failedCheck}: ${result.reason}`);

/** Runs `ids` against `app` and records each result in the manifest. */
async function runJourneys(ids, app, manifest, evidence, checkApps) {
  await checkReady(ids.filter((id) => JOURNEYS[id].unlocked), checkApps);
  manifest.journeys = [];
  for (const id of ids) {
    const result = await runJourney(id, app, path.join(evidence, id));
    manifest.journeys.push(result);
    report(result);
  }
  return manifest.journeys.every((result) => result.outcome === 'pass');
}

const run = (ids) => recorded('run', async (manifest, evidence) => {
  checkOtherCopies();
  checkDark();
  return await buildApps(signingIdentity(), evidence) && runJourneys(ids, TURNLILT, manifest, evidence);
});

/** Does what a file of actions asks for in the sample meeting, then says where that left the app. */
async function runActions(steps, app, manifest, evidence, checkApps) {
  await checkReady(needsUnlocked(steps), checkApps);
  let state;
  const result = await runJourney('actions', app, path.join(evidence, 'actions'), async (t) => {
    const running = t.launch(t.profile('profile'), { sample: true });
    for (const { name, actions } of steps) {
      if (name === 'act') {
        state = (await t.act(running, ...actions)).now;
      } else if (name === 'inspect') {
        const { menu, windowTitles } = await t.step(running, name);
        state = { menu, windowTitles };
      } else {
        const { menu } = await t.quit(running);
        state ??= { menu };
      }
    }
  });
  manifest.journeys = [result];
  report(result);
  if (result.outcome === 'pass') console.log(`final state:\n${JSON.stringify(state, null, 2)}`);
  return result.outcome === 'pass';
}

/** A quick look at a change: a light build that keeps its products. Its manifest is never a proof. */
const tryOut = (ids, steps) => recorded('try', async (manifest, evidence) => {
  checkOtherCopies();
  checkDark();
  const identity = signingIdentity();
  const log = suiteLog(evidence, 'build');
  const startedAt = Date.now();
  const app = await buildIn(TRY_COPY, 'The try build', prepareCopy(identity, TRY_COPY, TRY_TARGET), log);
  if (!driverIsCurrent()) await buildDriver(identity, log);
  console.log(`ok   build ${seconds(Date.now() - startedAt)}`);
  const checkApps = () => checkSigned(app);
  const passed = steps
    ? await runActions(steps, app, manifest, evidence, checkApps)
    : await runJourneys(ids, app, manifest, evidence, checkApps);
  console.log('pictures and states:');
  for (const file of fs.readdirSync(evidence, { recursive: true }).filter((name) => /\.(png|json)$/.test(name)).sort()) {
    console.log(`  ${path.relative(ROOT, path.join(evidence, file))}`);
  }
  return passed;
});

/** Runs the fault's journey against an app with the fault. Returns the check that failed, or null. */
async function failJourney(id, identity, evidence) {
  const { journey } = FAULTS[id];
  const buildEnv = prepareCopy(identity);
  patchCopy(id);
  const app = await buildCopy(id, buildEnv, suiteLog(evidence, 'build'));
  return (await runJourney(journey, app, path.join(evidence, id))).failedCheck ?? null;
}

/** Runs the fault's suite in a copy with the fault. Returns the line that the fault must cause, another text, or null. */
async function failSuite(id, identity, evidence) {
  const { suite, check } = SUITE_FAULTS[id];
  const logs = path.join(evidence, id);
  const buildEnv = prepareCopy(identity);
  patchCopy(id);
  const { needs } = SUITES[suite];
  if (needs && !await runSuite(needs, COPY, logs, buildEnv)) {
    throw new EnvironmentProblem(`${needs} failed with ${id}.patch, so ${suite} has nothing to check`);
  }
  if (await runSuite(suite, COPY, logs, buildEnv)) return null;
  return fs.readFileSync(suiteLog(logs, suite), 'utf8').split('\n').includes(check) ? check : 'something else';
}

const faults = (ids) => recorded('faults', async (manifest, evidence) => {
  checkOtherCopies();
  const identity = signingIdentity();
  // What fails without a fault proves nothing, so the unpatched source goes first, built as the faults are.
  const targets = (kind, all) => Object.keys(all).filter((id) => ids.some((fault) => ALL_FAULTS[fault][kind] === id));
  const journeys = targets('journey', JOURNEYS);
  if (journeys.length) checkDark();
  const buildLog = suiteLog(evidence, 'build');
  if (!await buildApps(identity, evidence)) return false;
  const buildEnv = prepareCopy(identity);
  await removeProducts(COPY, buildEnv);
  for (const id of ['build', ...targets('suite', SUITES)]) {
    if (!await runSuite(id, COPY, evidence, buildEnv)) return false;
  }
  const unpatched = await buildCopy('unpatched', buildEnv, buildLog);
  const unpatchedHash = copyHash();
  if (journeys.length && !await runJourneys(journeys, unpatched, manifest, evidence)) return false;
  manifest.faults = [];
  for (const id of ids) {
    const { journey, suite, check } = ALL_FAULTS[id];
    const target = suite ?? journey;
    const startedAt = Date.now();
    const failedCheck = await (suite ? failSuite : failJourney)(id, identity, evidence);
    const caught = failedCheck === check;
    manifest.faults.push({ id, outcome: caught ? 'caught' : 'missed', ...(suite ? { suite } : { journey }),
      expectedCheck: check, failedCheck, durationMs: Date.now() - startedAt });
    console.log(caught
      ? `ok   ${id} caught: ${target} failed at ${check}`
      : `FAIL ${id} missed: ${target} ${failedCheck ? `failed at ${failedCheck}` : 'passed'}, expected a failure at ${check}`);
  }
  // Products stay between faults. If one fault had reached the next, this would not be the first program again.
  await buildCopy('unpatched-again', prepareCopy(identity), buildLog);
  if (copyHash() !== unpatchedHash) throw new EnvironmentProblem('the unpatched source builds another program after the faults, so a fault may have reached the next one');
  return manifest.faults.every((fault) => fault.outcome === 'caught');
});

// --- Commands

/** Runs `body` with an empty session directory. verify.sh already holds the lock. */
async function session(command, body) {
  if (!TURNLILT_VERIFY_TMP || fs.statSync(LOCK, { throwIfNoEntry: false })?.ino !== fs.fstatSync(9).ino) {
    throw new EnvironmentProblem('the session lock changed while starting; run the command again');
  }
  try {
    if (fs.existsSync(SESSION) || appsInside(SESSION).length) {
      if (command === 'doctor') {
        console.log('FAIL session: a killed run left files or processes behind; the next build or run removes them');
        return ENVIRONMENT;
      }
      await removeSession();
    }
    fs.mkdirSync(SESSION, { mode: 0o700 });
    try {
      return await body();
    } finally {
      await removeSession();
    }
  } finally {
    fs.rmSync(LOCK, { force: true });
  }
}

async function buildOnly() {
  if (!await buildApps(signingIdentity(), SESSION)) return FAIL;
  console.log(`ok   build: ${checkBuild()}`);
  return PASS;
}

async function testHarness() {
  checkBuild();
  checkOtherCopies();
  return await selfTest(executable(TURNLILT)) ? PASS : FAIL;
}

function list() {
  console.log('Journeys:');
  for (const [id, { summary, unlocked }] of Object.entries(JOURNEYS)) {
    console.log(`  ${id.padEnd(24)} ${summary}${unlocked ? ' Needs an unlocked screen.' : ''}`);
  }
  console.log('Groups:');
  for (const [name, ids] of Object.entries(GROUPS)) console.log(`  ${name.padEnd(24)} ${ids.join(', ')}`);
  console.log('Faults:');
  for (const [id, { journey, suite, check }] of Object.entries(ALL_FAULTS)) {
    console.log(`  ${id.padEnd(24)} ${suite ?? journey} must fail at ${check}`);
  }
  return PASS;
}

const USAGE_TEXT = 'usage: verify.sh doctor | build | run [journey or group...] | try <journey or group...> | try --actions <file.json> | faults [fault, suite, journey or group...] | self-test | list';

function tryCommand(names) {
  if (names[0] === '--actions' && names.length === 2) {
    let steps;
    try {
      steps = parseActions(fs.readFileSync(names[1], 'utf8'));
    } catch (error) {
      console.error(`${names[1]}: ${error.message}`);
      return USAGE;
    }
    return session('try', () => tryOut([], steps));
  }
  const unknown = names.filter((name) => !Object.hasOwn(JOURNEYS, name) && !Object.hasOwn(GROUPS, name));
  if (!names.length || unknown.length) {
    console.error(unknown.length ? `unknown name: ${unknown.join(', ')}; see: verify.sh list` : USAGE_TEXT);
    return USAGE;
  }
  const wanted = new Set(names.flatMap((name) => GROUPS[name] ?? [name]));
  return session('try', () => tryOut(Object.keys(JOURNEYS).filter((id) => wanted.has(id))));
}

function main([command, ...names]) {
  if (command === 'try') return tryCommand(names);
  const known = { run: JOURNEYS, faults: ALL_FAULTS }[command];
  if (known) {
    const unknown = names.filter((name) => ![known, JOURNEYS, GROUPS, command === 'faults' ? SUITES : {}].some((names) => Object.hasOwn(names, name)));
    if (unknown.length) {
      console.error(`unknown name: ${unknown.join(', ')}; see: verify.sh list`);
      return USAGE;
    }
    const wanted = names.flatMap((name) => GROUPS[name] ?? [name]);
    // For `faults`, a suite, journey or group stands for its faults.
    const ids = Object.keys(known).filter((id) => !names.length || names.includes(id)
      || wanted.includes(known[id].suite ?? known[id].journey ?? id));
    return session(command, () => (command === 'run' ? run(ids) : faults(ids)));
  }
  const body = { doctor, build: buildOnly, 'self-test': testHarness, list }[command];
  if (!body || names.length) {
    console.error(USAGE_TEXT);
    return USAGE;
  }
  return body === list ? body() : session(command, body);
}

handleSignals();
let status;
try {
  status = await main(process.argv.slice(2));
} catch (error) {
  status = error instanceof Interrupted ? error.exitCode : ENVIRONMENT;
  const known = error instanceof Interrupted || error instanceof EnvironmentProblem;
  console.error(`${error instanceof Interrupted ? 'INTERRUPTED' : 'ENVIRONMENT'}: ${known ? error.message : error.stack}`);
}
process.exit(status);
