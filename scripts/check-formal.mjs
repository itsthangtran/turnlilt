#!/usr/bin/env node
// Checks the TLA+ design model of the session coordinator (formal/SessionLifecycle.tla).
// 1. The design must satisfy every property, and every action in the model must be taken.
// 2. Each fault breaks one rule. TLC must reject it for the named property only.
// 3. Each situation the model claims never happens must turn out to be reachable.
// Fails closed: a TLC result that it cannot interpret is a failure.
//
//   node scripts/check-formal.mjs                  run everything
//   node scripts/check-formal.mjs --trace <name>   print the shortest trace for a fault or a Never... claim
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const JAR = join(ROOT, '.tools', 'tla2tools.jar');
const JAR_URL = 'https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar';
const JAR_SHA256 = '936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88';

const MODULE = 'SessionLifecycle';
const SOURCE = readFileSync(join(ROOT, 'formal', `${MODULE}.tla`), 'utf8');

const INVARIANTS = ['TypeOK', 'OneCapture', 'NoFrameAfterCutoff', 'DestinationWaitsForSave', 'StopCancelsPendingStart',
  'LateOpenNeverRecords', 'SavedIsComplete', 'FreshIdentity', 'NoInheritedGrant', 'IndicatorStaysOn',
  'GapIsNotIncomplete', 'CheckOnlyWhileRecording'];
const TEMPORAL = ['BlockedSwitchKeepsRecording', 'DestinationRechecked', 'StartWaitsForCurrent', 'SwitchNeedsEveryInput',
  'StartUsesRemainingInput', 'StopTerminates', 'InputsEventuallyClose'];
const PROPERTIES = [...INVARIANTS, ...TEMPORAL];

// Bounds. `pair` covers both inputs, `chain` covers effects that need a third session.
// Faults run on the smallest bound that can show them.
const BOUNDS = {
  pair: { inputs: ['mic', 'system'], sessions: 2 },
  chain: { inputs: ['mic'], sessions: 3 },
  small: { inputs: ['mic'], sessions: 2 },
  single: { inputs: ['mic', 'system'], sessions: 1 },
};

// Fault in the module -> the one property that must reject it.
const FAULTS = {
  LateOpenNotAwaited: 'OneCapture',
  UnconfirmedCloseIgnored: 'OneCapture',
  CompetingStartAdmitted: 'StartWaitsForCurrent',
  FrameAfterCutoff: 'NoFrameAfterCutoff',
  SwitchBeforeSave: 'DestinationWaitsForSave',
  SwitchAfterPartialSave: 'DestinationWaitsForSave',
  StopIgnoredWhileSaving: 'StopCancelsPendingStart',
  LateOpenAccepted: 'LateOpenNeverRecords',
  PartialShownAsSaved: 'SavedIsComplete',
  ResumeReusesSession: 'FreshIdentity',
  SwitchKeepsNote: 'FreshIdentity',
  GrantInherited: 'NoInheritedGrant',
  BlockedSwitchStops: 'BlockedSwitchKeepsRecording',
  StaleCheckAccepted: 'BlockedSwitchKeepsRecording',
  FolderSwitchUnchecked: 'BlockedSwitchKeepsRecording',
  RecheckSkipped: 'DestinationRechecked',
  SwitchWhilePreparing: 'CheckOnlyWhileRecording',
  FaultKeepsSwitch: 'CheckOnlyWhileRecording',
  IndicatorOffAtDeadline: 'IndicatorStaysOn',
  GapMarksIncomplete: 'GapIsNotIncomplete',
  SwitchStartsPartly: 'SwitchNeedsEveryInput',
  StartGivesUpOnOneInput: 'StartUsesRemainingInput',
  NoDrainDeadline: 'StopTerminates',
  StopWaitsForClose: 'StopTerminates',
  LateOpenLeaked: 'InputsEventuallyClose',
};
// Faults about losing one input of several need two inputs. The others run on `small`.
const FAULT_BOUNDS = { GapMarksIncomplete: 'single', StartGivesUpOnOneInput: 'single', SwitchStartsPartly: 'pair' };

// Claims to refute. Read from the module so that a new one cannot be forgotten here.
const CLAIMS = [...SOURCE.matchAll(/^(Never\w+) ==\n\s*(\S)/gm)].map(([, name, first]) => ({ name, temporal: first === '[' }));

const sha256 = (data) => createHash('sha256').update(data).digest('hex');

async function ensureJar() {
  if (!existsSync(JAR)) {
    mkdirSync(dirname(JAR), { recursive: true });
    const res = await fetch(JAR_URL);
    if (!res.ok) throw new Error(`download of tla2tools.jar failed: HTTP ${res.status}`);
    const partial = `${JAR}.${process.pid}.partial`;
    try {
      writeFileSync(partial, Buffer.from(await res.arrayBuffer()));
      renameSync(partial, JAR);
    } finally {
      rmSync(partial, { force: true });
    }
  }
  const actual = sha256(readFileSync(JAR));
  if (actual !== JAR_SHA256) {
    rmSync(JAR);
    throw new Error(`tla2tools.jar has SHA-256 ${actual}, expected ${JAR_SHA256}. Deleted it without running it. `
      + 'If a fresh download fails too, the release file changed: review it before changing the pin.');
  }
}

const scratch = mkdtempSync(join(tmpdir(), 'turnlilt-formal-'));
const children = new Set();
process.on('exit', () => {
  for (const child of children) child.kill('SIGKILL');
  rmSync(scratch, { recursive: true, force: true });
});
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => process.exit(130));

const java = process.env.JAVA_HOME ? join(process.env.JAVA_HOME, 'bin', 'java') : 'java';
let runs = 0;

/** Runs TLC once. Returns the exit code, the output and the state counts. */
async function tlc({ bounds, fault = 'none', invariants = [], temporal = [], workers = '1', coverage = false }) {
  const dir = join(scratch, String(runs += 1));
  mkdirSync(dir);
  writeFileSync(join(dir, `${MODULE}.tla`), SOURCE);
  writeFileSync(join(dir, `${MODULE}.cfg`), [
    'SPECIFICATION Spec',
    'CONSTANTS',
    `  Inputs = {${bounds.inputs.map((i) => `"${i}"`).join(', ')}}`,
    `  MaxSessions = ${bounds.sessions}`,
    '  MaxFrames = 1',
    `  Fault = "${fault}"`,
    ...invariants.map((p) => `INVARIANT ${p}`),
    ...temporal.map((p) => `PROPERTY ${p}`),
    // A run ends when the session bound is used up. That is not a deadlock of the design.
    'CHECK_DEADLOCK FALSE',
    '',
  ].join('\n'));
  const args = ['-XX:+UseParallelGC', `-Djava.io.tmpdir=${dir}`, '-cp', JAR, 'tlc2.TLC', '-workers', workers,
    '-metadir', join(dir, 'states'), '-lncheck', 'final', ...(coverage ? ['-coverage', '1'] : []), MODULE];
  const started = Date.now();
  let out = '';
  const code = await new Promise((resolve, reject) => {
    const child = spawn(java, args, { cwd: dir, stdio: ['ignore', 'pipe', 'pipe'] });
    children.add(child);
    child.stdout.on('data', (d) => { out += d; });
    child.stderr.on('data', (d) => { out += d; });
    child.on('error', reject);
    child.on('close', (c) => { children.delete(child); resolve(c); });
  });
  rmSync(dir, { recursive: true, force: true });
  const counts = [...out.matchAll(/([\d,]+) states generated.*?, ([\d,]+) distinct states found/g)].at(-1);
  return {
    code,
    out,
    properties: [...invariants, ...temporal],
    seconds: (Date.now() - started) / 1000,
    generated: counts?.[1].replaceAll(',', '') ?? '?',
    distinct: counts?.[2].replaceAll(',', '') ?? '?',
  };
}

/** Names of the violated properties. TLC does not name a liveness property, so that needs a run with only one. */
function violations({ out, properties }) {
  const names = [...out.matchAll(/^Error: (?:Invariant|Action property) (\w+) is violated\.$/gm)].map((m) => m[1]);
  if (/^Error: Temporal properties were violated\.$/m.test(out)) {
    names.push(properties.length === 1 ? properties[0] : 'a liveness property');
  }
  return names;
}

const PASSED = 'Model checking completed. No error has been found.';

/** Null when TLC finished and found nothing, else the reason. */
function notClean(run) {
  if (run.code === 0 && run.out.includes(PASSED)) return null;
  const names = violations(run);
  return names.length ? `violates ${names.join(', ')}` : `TLC exit ${run.code} without a result`;
}

/** Null when TLC rejected the model for exactly this property, else the reason. */
function notRejected(run, property) {
  if (run.code === 0) return `accepted, but ${property} must fail`;
  const names = violations(run);
  if ((run.code === 12 || run.code === 13) && names.length === 1 && names[0] === property) return null;
  return names.length ? `rejected for ${names.join(', ')}, not ${property}` : `TLC exit ${run.code} without a result`;
}

/** The trace or error text, without TLC's path-laden preamble. */
const errorText = (out) => {
  const at = out.search(/^(Error|\*\*\*)/m);
  return (at < 0 ? out : out.slice(at)).trimEnd();
};

const only = (names) => ({
  invariants: INVARIANTS.filter((p) => names.includes(p)),
  temporal: TEMPORAL.filter((p) => names.includes(p)),
});
const claimRun = ({ name, temporal }) => tlc({ bounds: BOUNDS.pair, [temporal ? 'temporal' : 'invariants']: [name] });
function faultRun(fault, names) {
  const bounds = FAULT_BOUNDS[fault] ?? 'small';
  return tlc({ bounds: BOUNDS[bounds], fault, ...only(names), workers: bounds === 'pair' ? 'auto' : '1' });
}

let failed = false;
const row = (...cells) => console.log(cells.map((c, i) => String(c).padEnd([5, 34, 28, 10, 10, 0][i])).join(' ').trimEnd());
function report(problem, name, result, run) {
  row(problem ? 'FAIL' : 'ok', name, problem ?? result, run.distinct, run.generated, `${run.seconds.toFixed(1)}s`);
  if (!problem) return;
  failed = true;
  console.log(errorText(run.out).split('\n').slice(0, 400).join('\n'));
}

/** Maps with a small worker pool and keeps the order. */
async function pooled(items, fn) {
  const results = new Array(items.length);
  let next = 0;
  const worker = async () => { while (next < items.length) { const i = next++; results[i] = await fn(items[i]); } };
  await Promise.all(Array.from({ length: Math.min(4, availableParallelism()) }, worker));
  return results;
}

/** The tables above must match the module, or a fault or property could go unchecked. */
function checkTables() {
  const used = new Set([...SOURCE.matchAll(/Fault (?:=|#) "(\w+)"/g)].map((m) => m[1]));
  for (const f of used) if (!(f in FAULTS)) throw new Error(`fault ${f} is in the module but not in FAULTS`);
  for (const f of Object.keys(FAULTS)) if (!used.has(f)) throw new Error(`fault ${f} is not in the module`);
  for (const p of PROPERTIES) {
    if (p !== 'TypeOK' && !Object.values(FAULTS).includes(p)) throw new Error(`no fault breaks ${p}`);
  }
  if (CLAIMS.length === 0) throw new Error('no reachability claims found in the module');
}

async function trace(name) {
  const claim = CLAIMS.find((c) => c.name === name);
  if (!claim && !(name in FAULTS)) {
    throw new Error(`unknown name ${name}. Use one of: ${[...Object.keys(FAULTS), ...CLAIMS.map((c) => c.name)].join(', ')}`);
  }
  console.log(errorText((claim ? await claimRun(claim) : await faultRun(name, [FAULTS[name]])).out));
}

async function checkAll() {
  const started = Date.now();
  row('', 'model', 'result', 'distinct', 'generated', 'time');
  for (const name of ['pair', 'chain']) {
    const bounds = BOUNDS[name];
    const run = await tlc({ bounds, ...only(PROPERTIES), workers: 'auto', coverage: true });
    // Coverage lines read "<Action line ...>: distinct:generated".
    const actions = [...run.out.matchAll(/^<(\w+) line [^>]*>: \d+:(\d+)$/gm)];
    const idle = actions.filter((m) => m[2] === '0').map((m) => m[1]);
    const problem = notClean(run) ?? (actions.length === 0 ? 'no action coverage reported'
      : idle.length ? `actions never taken: ${idle.join(', ')}` : null);
    report(problem, `design, ${name}`, `all ${PROPERTIES.length} hold, ${actions.length - 1} actions`, run);
  }

  console.log('\nFaults: rejected for the named property, all other properties still hold');
  await pooled(Object.entries(FAULTS), async ([fault, property]) => [
    fault, property, await faultRun(fault, [property]), await faultRun(fault, PROPERTIES.filter((p) => p !== property)),
  ]).then((all) => all.forEach(([fault, property, broken, others]) => {
    report(notRejected(broken, property), fault, property, broken);
    const spill = notClean(others);
    if (spill) report(`also ${spill}`, fault, '', others);
  }));

  console.log('\nReachability: each claim is refuted');
  await pooled(CLAIMS, async (claim) => [claim, await claimRun(claim)])
    .then((all) => all.forEach(([claim, run]) => report(notRejected(run, claim.name), claim.name, 'refuted', run)));

  console.log(`\nFormal check ${failed ? 'failed' : 'passed'} in ${((Date.now() - started) / 1000).toFixed(0)}s `
    + `with ${runs} TLC runs. This checks the design, not Rust code.`);
}

try {
  const [flag, name, ...rest] = process.argv.slice(2);
  if (flag !== undefined && (flag !== '--trace' || !name || rest.length)) {
    throw new Error('usage: node scripts/check-formal.mjs [--trace <fault or Never... claim>]');
  }
  checkTables();
  await ensureJar();
  execFileSync(java, ['-version'], { stdio: 'ignore' });
  await (flag ? trace(name) : checkAll());
} catch (err) {
  failed = true;
  console.log(`FAIL ${err.code === 'ENOENT' ? 'Java was not found. Install Java 17 or set JAVA_HOME.' : err.message}`);
}
process.exit(failed ? 1 : 0);
