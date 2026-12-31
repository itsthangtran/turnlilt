// Runner behind apps/macos/scripts/verify.sh, which documents the commands and exit codes and
// takes the session lock. Builds the apps, runs journeys against a temporary profile, writes
// .evidence/<commit>/<run-id>/ and removes everything else it created.
import { createHash, randomBytes } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

import { ciChange, hiddenChange, macCommands, restoreCopy } from './checkout.mjs';
import { FAULTS } from './faults.mjs';
import { GROUPS, JOURNEYS, opensMicrophone } from './journeys.mjs';
import { MACHINE, SIGNER } from './machine.mjs';
import {
  EnvironmentProblem, Interrupted, LOCK, SESSION, appsInside, capture, handleSignals, must, processes, removeDir,
  removeSession, start, throwIfInterrupted,
} from './processes.mjs';
import { firstLineContrast, hasContent, isDark, topLineShare } from './screenshot.mjs';
import { pointerInTheWay } from './pointer.mjs';
import { selfTest } from './self-test.mjs';
import { CI_ENV, SUITES, cleanEnv, judge } from './suites.mjs';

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
const DRIVER_SOURCES = ['TurnliltApp.swift', 'TurnliltVerify.swift', 'TypingDesk.swift'].map((file) => path.join(VERIFY, file));
// Everything that decides what the two apps do.
// The scripts are those that a build or a suite runs.
const INPUTS = ['apps/macos', 'apps/turnlilt', 'core', 'scripts/check-app-dependencies.mjs', 'scripts/caption-memory.mjs', 'scripts/fetch-models.mjs', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'];

// How `faults` builds, also without a fault. Only `run` proves the app as it ships.
const LIGHT_BUILD = { CARGO_INCREMENTAL: '1', CARGO_PROFILE_RELEASE_INCREMENTAL: 'true', CARGO_PROFILE_RELEASE_LTO: 'off' };

/** The disposable copy of the source that `faults` patches, and its products. */
const COPY = path.join(SESSION, 'source');
const COPY_TARGET = path.join(ROOT, 'target/verify');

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
    const { code } = await start('cargo', ['clean', '--locked', ...profile, ...['turnlilt-core', 'turnlilt-speech', 'turnlilt-caption', 'turnlilt-capture-macos', 'turnlilt-app'].flatMap((name) => ['-p', name])],
      { cwd: root, env: { ...process.env, ...extraEnv } }).done;
    throwIfInterrupted();
    if (code !== 0) throw new EnvironmentProblem('cargo clean failed; check Cargo.toml and Cargo.lock');
  }
}

/** Runs one suite in `root` and returns its entry for `results`. Without `clean`, it reuses products. */
async function runSuite(id, root, evidence, extraEnv, clean) {
  const { command, log } = SUITES[id];
  const [name, ...args] = command;
  const file = path.join(evidence, log);
  const startedAt = Date.now();
  if (clean) await removeProducts(root, extraEnv);
  if (id === 'build') fs.rmSync(path.join(root, APP, '.build'), { recursive: true, force: true });
  // The fault in the ring shows only with every optimization of a release.
  const light = root === COPY && id !== 'ring-memory' ? LIGHT_BUILD : {};
  const code = await logged(name.includes('/') ? path.join(root, name) : name, args, file, { ...CI_ENV, ...light, ...extraEnv }, root);
  const result = judge(id, code, fs.readFileSync(file, 'utf8'));
  const counts = result.passed === undefined ? ''
    : ` (${result.passed} passed, ${result.failed} failed, ${result.skipped} skipped)`;
  if (!passes(result)) showEnd(file);
  console.log(`${passes(result) ? 'ok  ' : 'FAIL'} ${id} ${seconds(Date.now() - startedAt)}${counts}${passes(result) ? '' : ` at ${result.failedCheck}`}`);
  return result;
}

const passes = ({ outcome }) => outcome === 'pass';

/** Runs suites in order up to the first that fails, and returns their results by ID. */
async function runSuites(ids, root, evidence, extraEnv, clean = true) {
  fs.mkdirSync(evidence, { recursive: true });
  const results = {};
  for (const id of ids) {
    results[id] = await runSuite(id, root, evidence, extraEnv, clean);
    if (!passes(results[id])) break;
  }
  return results;
}

const binaryHashes = () => [TURNLILT, DRIVER].map((app) => sha256(fs.readFileSync(executable(app)))).join();

/** Builds both apps. Returns the result for Turnlilt, and stops there if that failed. */
async function buildApps(identity, evidence) {
  fs.rmSync(STAMP, { force: true });
  const source = sourceHash();
  const result = await runSuite('build', ROOT, evidence, { TURNLILT_SIGN_IDENTITY: identity }, true);
  if (!passes(result)) return result;
  const log = path.join(evidence, result.log);
  fs.rmSync(DRIVER, { recursive: true, force: true });
  fs.mkdirSync(path.dirname(executable(DRIVER)), { recursive: true });
  fs.copyFileSync(path.join(VERIFY, 'Info.plist'), path.join(DRIVER, 'Contents/Info.plist'));
  const target = `${process.arch === 'arm64' ? 'arm64' : 'x86_64'}-apple-macosx26.0`;
  await build('Turnlilt Verify', '/usr/bin/xcrun', ['swiftc', '-O', '-swift-version', '6', '-parse-as-library',
    '-warnings-as-errors', '-target', target, ...DRIVER_SOURCES, '-o', executable(DRIVER)], log);
  await build('The Turnlilt Verify signature', '/usr/bin/codesign',
    ['--force', '--options', 'runtime', '--timestamp=none', '--sign', identity, DRIVER], log);
  fs.writeFileSync(STAMP, JSON.stringify({ source, binaries: binaryHashes() }));
  return result;
}

/** Makes the disposable copy equal to the source, whatever the last fault left. Returns the environment to build it in. */
function prepareCopy(identity) {
  restoreCopy(ROOT, sourceFiles(), COPY);
  // The speech model, which Git ignores. The build checks its hash and copies it.
  fs.symlinkSync(path.join(ROOT, '.tools'), path.join(COPY, '.tools'));
  // The tests leave files in the temporary directory if they are stopped, so that goes with the session too.
  const tmp = path.join(SESSION, 'tmp');
  fs.mkdirSync(tmp, { recursive: true });
  return { TURNLILT_SIGN_IDENTITY: identity, CARGO_TARGET_DIR: COPY_TARGET, TMPDIR: `${tmp}/` };
}

function patchCopy(patch) {
  if (capture('/usr/bin/git', ['apply', path.join(VERIFY, 'patches', `${patch}.patch`)], { cwd: COPY }) === null) {
    throw new EnvironmentProblem(`${patch}.patch no longer applies; update it to match the source`);
  }
}

/** Builds the copy and returns its app. */
async function buildCopy(name, buildEnv, log) {
  await build(name, path.join(COPY, APP, 'scripts/build.sh'), [], log, { ...LIGHT_BUILD, ...buildEnv });
  const app = path.join(SESSION, 'apps', name, 'Turnlilt.app');
  fs.mkdirSync(path.dirname(app), { recursive: true });
  fs.renameSync(path.join(COPY, APP, '.build/Turnlilt.app'), app);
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

async function runJourney(id, app, evidence) {
  const startedAt = new Date();
  const journey = new Journey(id, app, evidence);
  let reason;
  try {
    await JOURNEYS[id].run(journey);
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

function checkBuild() {
  if (![executable(TURNLILT), executable(DRIVER), STAMP].every((file) => fs.existsSync(file))) {
    throw new EnvironmentProblem('the apps are not built; run: apps/macos/scripts/verify.sh build');
  }
  const stamp = JSON.parse(fs.readFileSync(STAMP, 'utf8'));
  if (stamp.source !== sourceHash() || stamp.binaries !== binaryHashes()) {
    throw new EnvironmentProblem('the build is stale; run: apps/macos/scripts/verify.sh build');
  }
  if (!isSigned(TURNLILT, 'com.itsthangtran.turnlilt') || !isSigned(DRIVER, 'com.itsthangtran.turnlilt.verify')) {
    throw new EnvironmentProblem(`an app is not signed with the ${SIGNER.title} identity`);
  }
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
  // Without a usable build there is no app to ask about the permission.
  if (await report('build', checkBuild)) {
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
    schemaVersion: 3,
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
  manifest.files = fs.readdirSync(evidence, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => path.join(entry.parentPath, entry.name)).sort()
    .map((file) => {
      const data = fs.readFileSync(file);
      return { path: path.relative(evidence, file), bytes: data.length, sha256: sha256(data) };
    });
  fs.writeFileSync(path.join(evidence, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`${manifest.outcome.toUpperCase()} in ${seconds(manifest.durationMs)}, evidence: ${path.relative(ROOT, evidence)}`);
  if (failure) throw failure;
  return manifest.outcome === 'pass' ? PASS : FAIL;
}

/** Fails before the first journey, not after minutes of work. A step also checks for a later lock. */
function checkScreen(ids) {
  const blocked = ids.filter((id) => JOURNEYS[id].unlocked);
  if (blocked.length && screen() !== 'unlocked') {
    throw new EnvironmentProblem(`the screen is locked, which blocks: ${blocked.join(', ')}. The others run with: verify.sh run @any-screen`);
  }
  if (blocked.length && pointerBlocks) {
    throw new EnvironmentProblem('the pointer rests at the top center of the screen, where the panel appears; move it away and run this again');
  }
}

/** Stops before minutes of work when the journeys cannot run. */
async function checkReady(ids) {
  checkBuild();
  checkOtherCopies();
  await checkPermission();
  checkScreen(ids);
}

/** Runs `ids` against `app` and records each result in the manifest. */
async function runJourneys(ids, app, manifest, evidence) {
  await checkReady(ids);
  manifest.journeys = [];
  for (const id of ids) {
    const result = await runJourney(id, app, path.join(evidence, id));
    manifest.journeys.push(result);
    console.log(result.outcome === 'pass'
      ? `ok   ${id} ${seconds(result.durationMs)}`
      : `FAIL ${id} ${seconds(result.durationMs)} at ${result.failedCheck}: ${result.reason}`);
  }
  return manifest.journeys.every((result) => result.outcome === 'pass');
}

const workflow = () => fs.readFileSync(path.join(ROOT, '.github/workflows/ci.yml'), 'utf8');

const run = (ids) => recorded('run', async (manifest, evidence) => {
  manifest.fullSet = ids.length === Object.keys(JOURNEYS).length;
  const problem = hiddenChange(ROOT, INPUTS)
    ?? (manifest.fullSet ? ciChange(workflow(), fs.readFileSync(path.join(VERIFY, 'ci-commands.txt'), 'utf8')) : null);
  if (problem) throw new EnvironmentProblem(problem);
  checkOtherCopies();
  const identity = signingIdentity();
  const results = { build: await buildApps(identity, evidence) };
  // Only a complete run may stand in for the hosted jobs, so no other manifest has `results`.
  if (manifest.fullSet) manifest.results = results;
  if (manifest.fullSet && passes(results.build)) {
    await checkReady(ids);
    Object.assign(results, await runSuites(Object.keys(SUITES).filter((id) => id !== 'build'), ROOT, evidence));
  }
  const failed = Object.keys(results).find((id) => !passes(results[id]));
  if (failed) {
    manifest.failedAt = `${failed}: ${results[failed].failedCheck}`;
    return false;
  }
  return runJourneys(ids, TURNLILT, manifest, evidence);
});

/** Runs the fault's journey against an app with the fault. Returns the check that failed, or null. */
async function failJourney(id, identity, evidence) {
  const { journey } = FAULTS[id];
  const buildEnv = prepareCopy(identity);
  patchCopy(id);
  const app = await buildCopy(id, buildEnv, path.join(evidence, SUITES.build.log));
  return (await runJourney(journey, app, path.join(evidence, id))).failedCheck ?? null;
}

/** Runs `suite` without the fault, then adds the fault with the old file times. */
async function patchBehindCargo(suite, patch, evidence, buildEnv) {
  if (!Object.values(await runSuites([suite], COPY, evidence, buildEnv)).every(passes)) {
    throw new EnvironmentProblem(`the unpatched ${suite} failed`);
  }
  const times = sourceFiles().map((file) => [path.join(COPY, file), fs.statSync(path.join(COPY, file))]);
  patchCopy(patch);
  for (const [file, { atime, mtime }] of times) fs.utimesSync(file, atime, mtime);
}

/** Runs the fault's suite in a copy with the fault. Returns the check that failed, or null. */
async function failSuite(id, identity, evidence) {
  const { suite, patch = id, stale = false } = FAULTS[id];
  const buildEnv = prepareCopy(identity);
  if (stale) await patchBehindCargo(suite, patch, path.join(evidence, id, 'unpatched'), buildEnv);
  else patchCopy(patch);
  const { needs } = SUITES[suite];
  // Only a stale fault needs the cleaning of a complete run: it is what that cleaning is for.
  const results = await runSuites(needs ? [needs, suite] : [suite], COPY, path.join(evidence, id), buildEnv, stale);
  if (!results[suite]) throw new EnvironmentProblem(`${needs} failed with ${patch}.patch, so ${suite} has nothing to check`);
  return results[suite].failedCheck ?? null;
}

/** Plants these faults. After the time `until`, it starts no other one, and the manifest names those left. */
const faults = (ids, until) => recorded('faults', async (manifest, evidence) => {
  // Never `fullSet` or `results`: this kind does not prove the real app.
  manifest.allFaults = ids.length === Object.keys(FAULTS).length;
  checkOtherCopies();
  const identity = signingIdentity();
  // What fails without a fault proves nothing, so the unpatched source goes first, built as the faults are.
  const targets = (kind, all) => Object.keys(all).filter((id) => ids.some((fault) => FAULTS[fault][kind] === id));
  const suites = targets('suite', SUITES).filter((id) => id !== 'build');
  const journeys = targets('journey', JOURNEYS);
  const buildLog = path.join(evidence, SUITES.build.log);
  if (!passes(await buildApps(identity, evidence))) return false;
  const buildEnv = prepareCopy(identity);
  await removeProducts(COPY, buildEnv);
  if (!Object.values(await runSuites(['build', ...suites], COPY, evidence, buildEnv, false)).every(passes)) return false;
  const unpatched = await buildCopy('unpatched', buildEnv, buildLog);
  const unpatchedHash = copyHash();
  if (journeys.length && !await runJourneys(journeys, unpatched, manifest, evidence)) return false;
  manifest.faults = [];
  for (const [index, id] of ids.entries()) {
    if (Date.now() >= until) {
      manifest.notRun = ids.slice(index);
      manifest.allFaults = false;
      console.log(`info the set time has come; ${manifest.notRun.length} faults are left`);
      break;
    }
    const { journey, suite, check } = FAULTS[id];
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
  if (!passes(await buildApps(signingIdentity(), SESSION))) return FAIL;
  console.log(`ok   build: ${checkBuild()}`);
  return PASS;
}

async function testHarness() {
  checkBuild();
  checkOtherCopies();
  return await selfTest(executable(TURNLILT), ROOT) ? PASS : FAIL;
}

function ciCommands() {
  process.stdout.write(macCommands(workflow()));
  return PASS;
}

function list() {
  console.log('Journeys:');
  for (const [id, { summary, unlocked }] of Object.entries(JOURNEYS)) {
    console.log(`  ${id.padEnd(24)} ${summary}${unlocked ? ' Needs an unlocked screen.' : ''}`);
  }
  console.log('Groups:');
  for (const [name, ids] of Object.entries(GROUPS)) console.log(`  ${name.padEnd(24)} ${ids.join(', ')}`);
  console.log('Faults:');
  for (const [id, { journey, suite, check }] of Object.entries(FAULTS)) {
    console.log(`  ${id.padEnd(24)} ${suite ?? journey} must fail at ${check}`);
  }
  return PASS;
}

function main([command, ...names]) {
  const known = { run: JOURNEYS, faults: FAULTS }[command];
  if (known) {
    let until;
    if (command === 'faults' && names[0] === '--until') {
      until = Date.parse(names[1]);
      names.splice(0, 2);
      if (Number.isNaN(until)) {
        console.error('--until needs a time with its zone, such as 2026-01-31T05:30:00Z');
        return USAGE;
      }
    }
    if (command === 'faults' && names.length === 1 && names[0] === '-') {
      names = fs.readFileSync(0, 'utf8').split(/\s+/).filter(Boolean);
      // No names mean every fault, and the command that wrote the list may have failed.
      if (!names.length) {
        console.error('the list of faults is empty; nothing was run');
        return USAGE;
      }
    }
    const unknown = names.filter((name) => ![known, JOURNEYS, GROUPS, command === 'faults' ? SUITES : {}].some((names) => Object.hasOwn(names, name)));
    if (unknown.length) {
      console.error(`unknown name: ${unknown.join(', ')}; see: verify.sh list`);
      return USAGE;
    }
    const wanted = names.flatMap((name) => GROUPS[name] ?? [name]);
    // For `faults`, a suite, journey or group stands for its faults.
    const ids = Object.keys(known).filter((id) => !names.length || names.includes(id)
      || wanted.includes(known[id].suite ?? known[id].journey ?? id));
    return session(command, () => (command === 'run' ? run(ids) : faults(ids, until)));
  }
  const body = { doctor, build: buildOnly, 'self-test': testHarness, list, 'ci-commands': ciCommands }[command];
  if (!body || names.length) {
    console.error('usage: verify.sh doctor | build | run [journey or group...] | faults [--until time] [- | fault, suite, journey or group...] | self-test | list | ci-commands');
    return USAGE;
  }
  return [list, ciCommands].includes(body) ? body() : session(command, body);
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
