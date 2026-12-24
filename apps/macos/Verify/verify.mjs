// Runner behind apps/macos/scripts/verify.sh, which documents the commands and exit codes and
// takes the session lock. Builds the apps, runs journeys against a temporary profile, writes
// .evidence/<commit>/<run-id>/ and removes everything else it created.
import { spawn, spawnSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

import { FAULTS, JOURNEYS } from './journeys.mjs';

const VERIFY = path.dirname(fileURLToPath(import.meta.url));
const PACKAGE = path.dirname(VERIFY);
const ROOT = path.resolve(PACKAGE, '../..');
const TURNLILT = path.join(PACKAGE, '.build/Turnlilt.app');
const DRIVER = path.join(PACKAGE, '.build/Turnlilt Verify.app');
const STAMP = path.join(PACKAGE, '.build/verify-build.json');
// Everything that decides what the two apps do.
const INPUTS = ['apps/macos', 'core', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'];
// Fixed names are safe because the lock allows one session. They also let the next run find
// what a killed run left behind.
const TMP = process.env.TURNLILT_VERIFY_TMP ?? '';
const LOCK = path.join(TMP, 'turnlilt-verify.lock');
const SESSION = path.join(TMP, 'turnlilt-verify-session');

const PASS = 0;
const FAIL = 1;
const ENVIRONMENT = 2;
const USAGE = 64;
// Deadlines only catch a hang. A busy Mac can be ten times slower, and no journey checks speed.
const QUIT_SECONDS = 60;
const STEP_SECONDS = 600;
const SIGNALS = { SIGHUP: 1, SIGINT: 2, SIGTERM: 15 };

/** Its message goes into the manifest, so it must not hold a path, a name or signing data. */
class EnvironmentProblem extends Error {}
class JourneyFailed extends Error {}
class Interrupted extends Error {}

const executable = (app) => path.join(app, 'Contents/MacOS', app === DRIVER ? 'TurnliltVerify' : 'Turnlilt');
const sha256 = (data) => createHash('sha256').update(data).digest('hex');
const seconds = (ms) => `${(ms / 1000).toFixed(1)}s`;

// --- Processes and cleanup

let interrupted = null;
const children = new Set();

function throwIfInterrupted() {
  if (interrupted) throw interrupted;
}

/** Starts a child in its own process group, so a Ctrl-C reaches this runner only. */
function start(command, args, options) {
  throwIfInterrupted();
  const child = spawn(command, args, { detached: true, stdio: 'ignore', ...options });
  children.add(child);
  child.done = new Promise((resolve) => {
    child.once('error', () => resolve({ code: null, signal: null }));
    child.once('exit', (code, signal) => resolve({ code, signal }));
  }).finally(() => children.delete(child));
  return child;
}

/** Runs a short command. Returns its output, or null when it fails. */
function capture(command, args, options) {
  const result = spawnSync(command, args, { encoding: 'utf8', maxBuffer: 64 << 20, ...options });
  return result.status === 0 ? result.stdout : null;
}

function must(command, args, options) {
  const output = capture(command, args, options);
  if (output === null) throw new EnvironmentProblem(`${path.basename(command)} failed`);
  return output;
}

function processes() {
  return must('/bin/ps', ['-axww', '-o', 'pid=,command=']).split('\n').flatMap((line) => {
    const match = /^\s*(\d+) (.*)$/.exec(line);
    return match ? [{ pid: Number(match[1]), command: match[2] }] : [];
  });
}

/** Exact, because the session path is ours alone and both apps carry it in their arguments. */
const processesUsing = (dir) => processes().filter(({ command }) => command.includes(dir)).map(({ pid }) => pid);

/** Callers check afterwards that the processes are gone, so a refused signal is not lost. */
function signalAll(pids, signal) {
  for (const pid of pids) {
    try {
      process.kill(pid, signal);
    } catch (error) {
      // macOS answers EPERM for a group whose last process has ended but is not reaped yet.
      if (error.code !== 'ESRCH' && error.code !== 'EPERM') throw error;
    }
  }
}

const childGroups = () => [...children].filter((child) => child.pid).map((child) => -child.pid);

/** Stops only what this session, or a killed session before it, started. Then removes its files. */
async function removeSession() {
  const live = () => [...childGroups(), ...processesUsing(SESSION)];
  for (const signal of ['SIGTERM', 'SIGKILL']) {
    if (live().length) signalAll(live(), signal);
    for (let i = 0; i < 60 && live().length; i += 1) await sleep(50);
  }
  if (live().length) throw new EnvironmentProblem('a process from this session did not stop');
  fs.rmSync(SESSION, { recursive: true, force: true, maxRetries: 5 });
}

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
    .split('\n').filter((line) => line.includes('"Apple Development:')).map((line) => /[0-9A-F]{40}/.exec(line)[0]);
  const chosen = process.env.TURNLILT_SIGN_IDENTITY;
  if (chosen) {
    if (found.includes(chosen.toUpperCase())) return chosen;
    throw new EnvironmentProblem('TURNLILT_SIGN_IDENTITY is not the SHA-1 of an available Apple Development identity');
  }
  if (found.length === 1) return found[0];
  throw new EnvironmentProblem(found.length
    ? 'several Apple Development identities found; set TURNLILT_SIGN_IDENTITY to the one that holds the permission'
    : 'no Apple Development signing identity found');
}

async function build(label, command, args, log, env) {
  const output = fs.openSync(log, 'a');
  const { code } = await start(command, args, { stdio: ['ignore', output, output], env: { ...process.env, ...env } })
    .done.finally(() => fs.closeSync(output));
  throwIfInterrupted();
  if (code !== 0) {
    console.error(fs.readFileSync(log, 'utf8').split('\n').slice(-30).join('\n'));
    throw new EnvironmentProblem(`${label} did not build`);
  }
}

const binaryHashes = () => [TURNLILT, DRIVER].map((app) => sha256(fs.readFileSync(executable(app)))).join();

async function buildApps(identity, log) {
  fs.rmSync(STAMP, { force: true });
  const source = sourceHash();
  await build('Turnlilt', path.join(PACKAGE, 'scripts/build.sh'), [], log, { TURNLILT_SIGN_IDENTITY: identity });
  fs.rmSync(DRIVER, { recursive: true, force: true });
  fs.mkdirSync(path.dirname(executable(DRIVER)), { recursive: true });
  fs.copyFileSync(path.join(VERIFY, 'Info.plist'), path.join(DRIVER, 'Contents/Info.plist'));
  const target = `${process.arch === 'arm64' ? 'arm64' : 'x86_64'}-apple-macosx14.0`;
  await build('Turnlilt Verify', '/usr/bin/xcrun', ['swiftc', '-O', '-swift-version', '6', '-parse-as-library',
    '-warnings-as-errors', '-target', target, path.join(VERIFY, 'TurnliltVerify.swift'), '-o', executable(DRIVER)], log);
  await build('The Turnlilt Verify signature', '/usr/bin/codesign',
    ['--force', '--options', 'runtime', '--timestamp=none', '--sign', identity, DRIVER], log);
  fs.writeFileSync(STAMP, JSON.stringify({ source, binaries: binaryHashes() }));
}

/** Builds a disposable copy of the source with patches applied, and returns its app. */
async function buildPatched(name, patches, identity, log) {
  const copy = path.join(SESSION, 'source');
  fs.rmSync(copy, { recursive: true, force: true });
  for (const file of sourceFiles()) {
    const from = path.join(ROOT, file);
    const to = path.join(copy, file);
    fs.mkdirSync(path.dirname(to), { recursive: true });
    // Written, not copied: Cargo compares times, so an old time would reuse the last patched core.
    fs.writeFileSync(to, fs.readFileSync(from), { mode: fs.statSync(from).mode });
  }
  for (const patch of patches) {
    if (capture('/usr/bin/git', ['apply', path.join(VERIFY, 'patches', `${patch}.patch`)], { cwd: copy }) === null) {
      throw new EnvironmentProblem(`${patch}.patch no longer applies; update it to match the source`);
    }
  }
  // The cache is for third-party crates. Turnlilt's own crates are newer each time and rebuild.
  // SwiftPM leaves lock files in the temporary directory, so that goes with the session too.
  const tmp = path.join(SESSION, 'tmp');
  fs.mkdirSync(tmp, { recursive: true });
  await build(name, path.join(copy, 'apps/macos/scripts/build.sh'), [], log,
    { TURNLILT_SIGN_IDENTITY: identity, CARGO_TARGET_DIR: path.join(ROOT, 'target/verify'), TMPDIR: `${tmp}/` });
  const app = path.join(SESSION, 'apps', name, 'Turnlilt.app');
  fs.mkdirSync(path.dirname(app), { recursive: true });
  fs.renameSync(path.join(copy, 'apps/macos/.build/Turnlilt.app'), app);
  return app;
}

// --- Driving

/** Runs one step of Turnlilt Verify. `open` makes macOS apply that app's own permission. */
async function drive(step, dir, pid, screenshot) {
  fs.mkdirSync(dir, { recursive: true });
  const args = ['-W', '-n', DRIVER, '--args', '--step', step, '--dir', dir, '--owner', String(process.pid)];
  let running = true;
  start('/usr/bin/open', pid ? [...args, '--pid', String(pid)] : args).done.then(() => { running = false; });
  const deadline = Date.now() + STEP_SECONDS * 1000;
  const window = path.join(dir, 'window.json');
  let captured = false;
  while (running) {
    throwIfInterrupted();
    if (Date.now() > deadline) throw new EnvironmentProblem(`step ${step} did not finish`);
    if (!captured && fs.existsSync(window)) {
      await sleep(250); // the menu fades in
      throwIfInterrupted();
      const { windowID } = JSON.parse(fs.readFileSync(window, 'utf8'));
      if (capture('/usr/sbin/screencapture', ['-x', '-o', `-l${windowID}`, screenshot]) === null || !fs.existsSync(screenshot)) {
        throw new EnvironmentProblem('the menu could not be captured; check Screen Recording for this terminal');
      }
      fs.writeFileSync(path.join(dir, 'captured'), '');
      captured = true;
    }
    await sleep(20);
  }
  throwIfInterrupted();
  const file = path.join(dir, 'result.json');
  if (!fs.existsSync(file)) throw new EnvironmentProblem(`Turnlilt Verify gave no result for step ${step}`);
  const result = JSON.parse(fs.readFileSync(file, 'utf8'));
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
    fs.rmSync(this.dir, { recursive: true, force: true });
    fs.mkdirSync(this.dir, { recursive: true });
    fs.mkdirSync(evidence, { recursive: true });
  }

  profile(name) { return path.join(this.dir, name); }
  exists(file) { return fs.existsSync(file); }
  readFile(file) { return fs.readFileSync(file, 'utf8'); }
  writeFile(file, text) { fs.writeFileSync(file, text); }
  processesUsing(dir) { return processesUsing(dir); }

  check(id, ok, expected) {
    this.checks.push({ id, outcome: ok ? 'pass' : 'fail', expected });
    if (!ok) throw new JourneyFailed(`expected: ${expected}`);
  }

  launch(profile) {
    const child = start(executable(this.app), ['--profile', profile]);
    if (!child.pid) throw new EnvironmentProblem('Turnlilt could not be started');
    this.apps.push(child);
    return child;
  }

  async step(app, name) {
    this.steps += 1;
    const label = `${String(this.steps).padStart(2, '0')}-${name}`;
    const startedAt = Date.now();
    const result = await drive(name, path.join(this.dir, label), app.pid, path.join(this.evidence, `${label}.png`));
    this.log.push({ step: label, durationMs: Date.now() - startedAt, result });
    this.check(`${label}-driven`, result.outcome === 'done', result.reason ?? 'the menu can be used');
    return result;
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

  plant(profile, sql) {
    must('/usr/bin/sqlite3', ['-bail', path.join(profile, 'turnlilt.sqlite3'), sql]);
  }

  /** A second reader confirms what is on disk after the app has quit. */
  checkStore(id, profile, expected) {
    const query = 'SELECT keep_suggestions_floating AS value, revision FROM preferences';
    const output = capture('/usr/bin/sqlite3', ['-readonly', '-json', path.join(profile, 'turnlilt.sqlite3'), query]);
    const rows = output ? JSON.parse(output) : [];
    this.log.push({ store: rows });
    this.check(id, rows.length === 1 && rows[0].value === expected.value && rows[0].revision === expected.revision,
      `the store holds value ${expected.value} at revision ${expected.revision}`);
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
  return {
    macos: `${must('/usr/bin/sw_vers', ['-productVersion']).trim()} (${must('/usr/bin/sw_vers', ['-buildVersion']).trim()})`,
    xcode: must('/usr/bin/xcodebuild', ['-version']).trim().replace(/^Xcode (\S+)\nBuild version (\S+)$/, '$1 ($2)'),
    swift: first(/Swift version (\S+)/, must('/usr/bin/xcrun', ['swift', '--version'])),
    rust: first(/^rustc (\S+)/, must('rustc', ['-V'], { cwd: ROOT })),
    architecture: process.arch,
  };
}

/** Signed with an Apple certificate, under the ID that the owner's permission names. */
const isSigned = (app, id) => capture('/usr/bin/codesign',
  ['--verify', '--strict', `-R=identifier "${id}" and anchor apple generic`, app]) !== null;

function checkBuild() {
  if (![executable(TURNLILT), executable(DRIVER), STAMP].every((file) => fs.existsSync(file))) {
    throw new EnvironmentProblem('the apps are not built; run: apps/macos/scripts/verify.sh build');
  }
  const stamp = JSON.parse(fs.readFileSync(STAMP, 'utf8'));
  if (stamp.source !== sourceHash() || stamp.binaries !== binaryHashes()) {
    throw new EnvironmentProblem('the build is stale; run: apps/macos/scripts/verify.sh build');
  }
  if (!isSigned(TURNLILT, 'com.itsthangtran.turnlilt') || !isSigned(DRIVER, 'com.itsthangtran.turnlilt.verify')) {
    throw new EnvironmentProblem('an app is not signed with the Apple Development identity');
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

async function checkPermission() {
  const { trusted, screenLocked } = await drive('doctor', path.join(SESSION, 'doctor'));
  if (!trusted) throw new EnvironmentProblem('Turnlilt Verify may not control Turnlilt; ask the owner to grant it');
  return `Turnlilt Verify holds a control permission; the screen is ${screenLocked ? 'locked' : 'unlocked'}`;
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
  if (await report('build', checkBuild)) await report('permission', checkPermission);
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
    schemaVersion: 1,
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

/** Builds the apps, runs `ids` against them and records each result in the manifest. */
async function runJourneys(ids, manifest, evidence, identity) {
  const log = path.join(evidence, 'build.log');
  await buildApps(identity, log);
  checkBuild();
  checkOtherCopies();
  await checkPermission();
  const mismatched = ids.some((id) => JOURNEYS[id].mismatched)
    && await buildPatched('mismatched-core', ['mismatched-core'], identity, log);
  manifest.journeys = [];
  for (const id of ids) {
    const result = await runJourney(id, JOURNEYS[id].mismatched ? mismatched : TURNLILT, path.join(evidence, id));
    manifest.journeys.push(result);
    console.log(result.outcome === 'pass'
      ? `ok   ${id} ${seconds(result.durationMs)}`
      : `FAIL ${id} ${seconds(result.durationMs)} at ${result.failedCheck}: ${result.reason}`);
  }
  return manifest.journeys.every((result) => result.outcome === 'pass');
}

const run = (ids) => recorded('run', (manifest, evidence) => {
  manifest.fullSet = ids.length === Object.keys(JOURNEYS).length;
  checkOtherCopies();
  return runJourneys(ids, manifest, evidence, signingIdentity());
});

const faults = (ids) => recorded('faults', async (manifest, evidence) => {
  manifest.fullSet = ids.length === Object.keys(FAULTS).length;
  checkOtherCopies();
  const identity = signingIdentity();
  // A journey that fails without a fault proves nothing, so the unpatched source goes first.
  const control = Object.keys(JOURNEYS).filter((id) => ids.some((fault) => FAULTS[fault].journey === id));
  if (!await runJourneys(control, manifest, evidence, identity)) return false;
  manifest.faults = [];
  for (const id of ids) {
    const { journey, check } = FAULTS[id];
    const patches = JOURNEYS[journey].mismatched ? ['mismatched-core', id] : [id];
    const app = await buildPatched(id, patches, identity, path.join(evidence, 'build.log'));
    const { failedCheck = null, durationMs } = await runJourney(journey, app, path.join(evidence, id));
    const caught = failedCheck === check;
    manifest.faults.push({ id, outcome: caught ? 'caught' : 'missed', journey, expectedCheck: check, failedCheck, durationMs });
    console.log(caught
      ? `ok   ${id} caught: ${journey} failed at ${check}`
      : `FAIL ${id} missed: ${journey} ${failedCheck ? `failed at ${failedCheck}` : 'passed'}, expected a failure at ${check}`);
  }
  return manifest.faults.every((fault) => fault.outcome === 'caught');
});

// --- Commands

/** Runs `body` with an empty session directory. verify.sh already holds the lock. */
async function session(command, body) {
  if (!TMP || fs.statSync(LOCK, { throwIfNoEntry: false })?.ino !== fs.fstatSync(9).ino) {
    throw new EnvironmentProblem('the session lock changed while starting; run the command again');
  }
  try {
    if (fs.existsSync(SESSION) || processesUsing(SESSION).length) {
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
  await buildApps(signingIdentity(), path.join(SESSION, 'build.log'));
  console.log(`ok   build: ${checkBuild()}`);
  return PASS;
}

function list() {
  console.log('Journeys:');
  for (const [id, { summary }] of Object.entries(JOURNEYS)) console.log(`  ${id.padEnd(24)} ${summary}`);
  console.log('Faults:');
  for (const [id, { journey, check }] of Object.entries(FAULTS)) console.log(`  ${id.padEnd(24)} ${journey} must fail at ${check}`);
  return PASS;
}

function main([command, ...names]) {
  const known = { run: JOURNEYS, faults: FAULTS }[command];
  if (known) {
    const unknown = names.filter((name) => !Object.hasOwn(known, name));
    if (unknown.length) {
      console.error(`unknown name: ${unknown.join(', ')}; see: verify.sh list`);
      return USAGE;
    }
    const ids = Object.keys(known).filter((id) => !names.length || names.includes(id));
    return session(command, () => (command === 'run' ? run(ids) : faults(ids)));
  }
  const body = { doctor, build: buildOnly, list }[command];
  if (!body || names.length) {
    console.error('usage: verify.sh doctor | build | run [journey...] | faults [fault...] | list');
    return USAGE;
  }
  return command === 'list' ? list() : session(command, body);
}

for (const signal of Object.keys(SIGNALS)) {
  process.on(signal, () => {
    interrupted ??= Object.assign(new Interrupted(`interrupted by ${signal}`), { exitCode: 128 + SIGNALS[signal] });
    signalAll(childGroups(), 'SIGTERM'); // every wait below then ends and sees `interrupted`
  });
}

let status;
try {
  status = await main(process.argv.slice(2));
} catch (error) {
  status = error instanceof Interrupted ? error.exitCode : ENVIRONMENT;
  const known = error instanceof Interrupted || error instanceof EnvironmentProblem;
  console.error(`${error instanceof Interrupted ? 'INTERRUPTED' : 'ENVIRONMENT'}: ${known ? error.message : error.stack}`);
}
process.exit(status);
