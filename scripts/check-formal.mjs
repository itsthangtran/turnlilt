#!/usr/bin/env node
// Checks the TLA+ design model of the session coordinator (formal/SessionLifecycle.tla).
// 1. The design must satisfy every property, and every action in the model must be taken.
// 2. Each fault breaks one rule. TLC must reject it for the named property only.
// 3. Each situation the model claims never happens must turn out to be reachable.
// Fails closed: a TLC result that it cannot interpret is a failure.
//
//   node scripts/check-formal.mjs                  run everything
//   node scripts/check-formal.mjs --trace <name>   print the shortest trace for a fault or a Never... claim
//   node scripts/check-formal.mjs --mutate [text]  delete or invert each condition and effect in the actions, one at a
//                                                  time, and list the edits that no check notices. Slow; not in CI.
//   node scripts/check-formal.mjs --deep [part]    check the "eventually" properties with frames: `pair` and `chain` for
//                                                  the design at that bound, `faults` for each fault. Slow; not in CI.
import { spawn, spawnSync } from 'node:child_process';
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

const INVARIANTS = ['TypeOK', 'OneCapture', 'FreshIdentity', 'NoInheritedGrant', 'LateOpenNeverRecords',
  'StopCancelsPendingStart', 'RecordingCanSave', 'IndicatorIsHonest', 'SpeechRunsWhileRecording', 'SpeechEndsWithCommits',
  'SavedIsComplete', 'ResultsStayApart', 'OutcomeMatchesStore', 'CheckOnlyWhileRecording', 'DestinationWaitsForSave'];
const TEMPORAL = ['StartWaitsForCurrent', 'NewSessionNeedsClosedInputs', 'SetupSavedFirst', 'HandleUsedOnce',
  'RecordingStartsAnswered', 'SwitchNeedsEveryInput', 'StartUsesRemainingInput', 'LifecycleFollowsDiagram',
  'NoFrameAfterCutoff', 'CutoffIsFrozen', 'GapIsNotIncomplete', 'IncompleteStaysIncomplete', 'StoreReportsTruth',
  'SaveWaitsForSpeech', 'LateWordsIgnored', 'MissingWordsStayMissing', 'FinishedSessionIsFinal', 'SwitchKeepsItsOrder',
  'BlockedSwitchKeepsRecording', 'SwitchDroppedForAReason', 'DestinationRechecked',
  'PreparingEnds', 'StopTerminates', 'SwitchEnds', 'InputsEventuallyClose'];
const PROPERTIES = [...INVARIANTS, ...TEMPORAL];
const LIVENESS = ['PreparingEnds', 'StopTerminates', 'SwitchEnds', 'InputsEventuallyClose'];
const SAFETY = PROPERTIES.filter((p) => !LIVENESS.includes(p));

// Bounds. `pair` covers both inputs, `chain` covers effects that need a third session.
// Liveness is slow, so at those sizes it runs without frames. Faults run on the smallest
// bound that can show them.
const BOUNDS = {
  pair: { inputs: ['mic', 'system'], sessions: 2, frames: 1 },
  chain: { inputs: ['mic'], sessions: 3, frames: 1 },
  small: { inputs: ['mic'], sessions: 2, frames: 1 },
  single: { inputs: ['mic', 'system'], sessions: 1, frames: 1 },
  pairQuiet: { inputs: ['mic', 'system'], sessions: 2, frames: 0 },
  chainQuiet: { inputs: ['mic'], sessions: 3, frames: 0 },
};
// Runs of the design, cheap ones first. Every action must be taken where `complete` is set.
const DESIGN = [
  { name: 'small', properties: PROPERTIES },
  { name: 'single', properties: PROPERTIES },
  { name: 'pair', properties: SAFETY, complete: true },
  { name: 'chain', properties: SAFETY, complete: true },
  { name: 'pairQuiet', properties: LIVENESS },
  { name: 'chainQuiet', properties: LIVENESS },
];

// Fault in the module -> the property that must reject it, then any other rule that the fault breaks as well.
const FAULTS = {
  LateOpenNotAwaited: ['OneCapture'],
  UnconfirmedCloseIgnored: ['OneCapture'],
  CompetingStartAdmitted: ['StartWaitsForCurrent', 'GapIsNotIncomplete', 'PreparingEnds'],
  PossiblyOpenIgnored: ['NewSessionNeedsClosedInputs'],
  InputsBeforeSetup: ['SetupSavedFirst', 'LifecycleFollowsDiagram'],
  LateAnswerAccepted: ['HandleUsedOnce'],
  RecordingBeforeAnswers: ['RecordingStartsAnswered'],
  FailureReportedEarly: ['LifecycleFollowsDiagram'],
  FrameAfterCutoff: ['NoFrameAfterCutoff', 'CutoffIsFrozen'],
  StopNeverCutsOff: ['CutoffIsFrozen'],
  SwitchNeverCutsOff: ['CutoffIsFrozen'],
  WriteFailureKeepsRecording: ['RecordingCanSave', 'SpeechRunsWhileRecording'],
  RecoveryPromisedWithoutData: ['StoreReportsTruth', 'OutcomeMatchesStore'],
  CommitAfterDeadline: ['StoreReportsTruth'],
  LateCommitCompletesMeeting: ['StoreReportsTruth', 'IncompleteStaysIncomplete'],
  CommitClearsIncomplete: ['IncompleteStaysIncomplete'],
  LateCommitIgnored: ['OutcomeMatchesStore', 'StoreReportsTruth', 'FinishedSessionIsFinal'],
  SpeechTimeoutWhileRecording: ['SpeechRunsWhileRecording'],
  SpeechOutlivesCommits: ['SpeechEndsWithCommits'],
  FinalizeBeforeSpeech: ['SaveWaitsForSpeech'],
  LateWordsAccepted: ['LateWordsIgnored'],
  LateSpeechEndAccepted: ['MissingWordsStayMissing'],
  SpeechClearsIncomplete: ['IncompleteStaysIncomplete'],
  MissingWordsMarkIncomplete: ['GapIsNotIncomplete'],
  DrainIgnoresSavedAudio: ['GapIsNotIncomplete'],
  MissingWordsShownAsSaved: ['SavedIsComplete'],
  MissingWordsShownAsIncomplete: ['OutcomeMatchesStore'],
  IncompleteShownAsWordsMissing: ['ResultsStayApart'],
  MissingWordsBlockSwitch: ['SwitchDroppedForAReason'],
  CloseWaitsForSpeech: ['LateOpenNeverRecords', 'GapIsNotIncomplete'],
  RecoverableDataHidden: ['OutcomeMatchesStore'],
  LateCloseSpoilsNote: ['FinishedSessionIsFinal', 'GapIsNotIncomplete', 'ResultsStayApart'],
  CompetingSwitchAdmitted: ['SwitchKeepsItsOrder'],
  SwitchDroppedAfterSave: ['SwitchDroppedForAReason'],
  SwitchBeforeSave: ['DestinationWaitsForSave', 'NewSessionNeedsClosedInputs'],
  SwitchAfterPartialSave: ['DestinationWaitsForSave'],
  StopIgnoredWhileSaving: ['StopCancelsPendingStart', 'GapIsNotIncomplete'],
  LateOpenAccepted: ['LateOpenNeverRecords', 'LifecycleFollowsDiagram', 'FinishedSessionIsFinal'],
  PartialShownAsSaved: ['SavedIsComplete'],
  ResumeReusesSession: ['FreshIdentity'],
  SwitchKeepsNote: ['FreshIdentity'],
  GrantInherited: ['NoInheritedGrant'],
  BlockedSwitchStops: ['BlockedSwitchKeepsRecording'],
  StaleCheckAccepted: ['BlockedSwitchKeepsRecording'],
  FolderSwitchUnchecked: ['BlockedSwitchKeepsRecording'],
  RecheckSkipped: ['DestinationRechecked'],
  SwitchWhilePreparing: ['CheckOnlyWhileRecording', 'SwitchEnds'],
  FaultKeepsSwitch: ['CheckOnlyWhileRecording', 'SwitchEnds'],
  IndicatorOffAtDeadline: ['IndicatorIsHonest'],
  GapMarksIncomplete: ['GapIsNotIncomplete'],
  GapEndsRecording: ['GapIsNotIncomplete'],
  GapSpoilsMeetingAtStop: ['GapIsNotIncomplete'],
  GapSpoilsMeetingAtSwitch: ['GapIsNotIncomplete'],
  CloseTimeoutSpoilsMeeting: ['GapIsNotIncomplete'],
  LateAnswerSpoilsMeeting: ['GapIsNotIncomplete'],
  SwitchStartsPartly: ['SwitchNeedsEveryInput'],
  StartGivesUpOnOneInput: ['StartUsesRemainingInput'],
  NoOpenDeadline: ['PreparingEnds', 'InputsEventuallyClose'],
  NoInputHangs: ['PreparingEnds'],
  OpenInputHangsCheck: ['SwitchEnds'],
  NoDrainDeadline: ['StopTerminates', 'SwitchEnds'],
  NoSpeechDeadline: ['StopTerminates', 'SwitchEnds'],
  StopWaitsForClose: ['StopTerminates', 'SwitchEnds'],
  LateOpenLeaked: ['InputsEventuallyClose', 'PreparingEnds'],
};
// Faults about losing one input of several need two inputs. The others run on `small`.
const FAULT_BOUNDS = {
  GapMarksIncomplete: 'single',
  GapEndsRecording: 'single',
  GapSpoilsMeetingAtStop: 'single',
  GapSpoilsMeetingAtSwitch: 'pairQuiet',
  CloseTimeoutSpoilsMeeting: 'single',
  LateAnswerSpoilsMeeting: 'single',
  RecordingBeforeAnswers: 'single',
  StartGivesUpOnOneInput: 'single',
  SwitchStartsPartly: 'pairQuiet',
  OpenInputHangsCheck: 'pairQuiet',
};

// Claims to refute. Read from the module so that a new one cannot be forgotten here.
const CLAIMS = [...SOURCE.matchAll(/^(Never\w+) ==\n\s*(\S)/gm)].map(([, name, first]) => ({ name, temporal: first === '[' }));

const sha256 = (data) => createHash('sha256').update(data).digest('hex');

async function ensureJar() {
  if (!existsSync(JAR)) {
    mkdirSync(dirname(JAR), { recursive: true });
    const partial = `${JAR}.${process.pid}.partial`;
    try {
      const res = await fetch(JAR_URL);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      writeFileSync(partial, Buffer.from(await res.arrayBuffer()));
      renameSync(partial, JAR);
    } catch (err) {
      throw new Error(`could not download tla2tools.jar from ${JAR_URL} (${err.cause?.code ?? err.message}). `
        + 'Go online once, or put that file in .tools/ yourself.');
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

function checkJava() {
  const hint = 'Install Java 17 or later, or set JAVA_HOME.';
  const { error, status, stderr } = spawnSync(java, ['-version'], { encoding: 'utf8' });
  if (error || status !== 0) throw new Error(`Java does not run. ${hint}`);
  const major = Number(/version "(\d+)/.exec(stderr)?.[1]);
  if (!(major >= 17)) throw new Error(`Java 17 or later is needed, found ${major || 'an unknown version'}. ${hint}`);
}

/** Runs TLC once. Returns the exit code, the output and the state counts. */
async function tlc({ bounds, fault = 'none', invariants = [], temporal = [], workers = '1', coverage = false, source = SOURCE }) {
  const dir = join(scratch, String(runs += 1));
  mkdirSync(dir);
  writeFileSync(join(dir, `${MODULE}.tla`), source);
  writeFileSync(join(dir, `${MODULE}.cfg`), [
    'SPECIFICATION Spec',
    'CONSTANTS',
    `  Inputs = {${bounds.inputs.join(', ')}}`,
    `  MaxSessions = ${bounds.sessions}`,
    `  MaxFrames = ${bounds.frames}`,
    `  Fault = "${fault}"`,
    ...invariants.map((p) => `INVARIANT ${p}`),
    ...temporal.map((p) => `PROPERTY ${p}`),
    // Halves the states with two inputs. TLC allows it for safety only.
    ...(bounds.inputs.length > 1 && !temporal.some((p) => LIVENESS.includes(p)) ? ['SYMMETRY AnyInput'] : []),
    // A run ends when the session bound is used up. That is not a deadlock of the design.
    'CHECK_DEADLOCK FALSE',
    '',
  ].join('\n'));
  // A short run ends before Java's full optimization pays off. Without it the run needs about half the CPU time.
  const jvm = workers === '1' ? ['-XX:+UseSerialGC', '-XX:TieredStopAtLevel=1'] : ['-XX:+UseParallelGC'];
  const args = [...jvm, `-Djava.io.tmpdir=${dir}`, '-cp', JAR, 'tlc2.TLC', '-workers', workers,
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
const claimRun = ({ name, temporal }, source) => (
  tlc({ bounds: BOUNDS.pair, [temporal ? 'temporal' : 'invariants']: [name], source }));
/** Leaves out the frames where they only slow down a liveness property. A stuck drain needs one. */
function faultRun(fault, names, source, quiet = fault !== 'NoDrainDeadline' && names.every((p) => LIVENESS.includes(p))) {
  const name = FAULT_BOUNDS[fault] ?? 'small';
  const bounds = quiet ? { ...BOUNDS[name], frames: 0 } : BOUNDS[name];
  return tlc({ bounds, fault, ...only(names), workers: name === 'pairQuiet' ? 'auto' : '1', source });
}
/** The properties that a fault must leave intact. */
const intact = (fault, names) => names.filter((p) => !FAULTS[fault].includes(p));

/** Actions that a run with coverage never took. Lines read "<Action line ...>: distinct:generated".
 *  A run of over a minute also prints interim reports, so only the last line of each action counts. */
function idleActions(run) {
  const taken = new Map([...run.out.matchAll(/^<((\w+) line [^>]*)>: \d+:(\d+)$/gm)].map((m) => [m[1], m]));
  if (taken.size === 0) throw new Error('TLC reported no action coverage');
  return { count: taken.size - 1, idle: [...taken.values()].filter((m) => m[3] === '0').map((m) => m[2]) };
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
async function pooled(items, fn, size = Math.min(4, availableParallelism())) {
  const results = new Array(items.length);
  let next = 0;
  const worker = async () => { while (next < items.length) { const i = next++; results[i] = await fn(items[i]); } };
  await Promise.all(Array.from({ length: size }, worker));
  return results;
}

/** The tables above must match the module, or a fault or property could go unchecked. */
function checkTables() {
  const used = new Set([...SOURCE.matchAll(/Fault (?:=|#) "(\w+)"/g)].map((m) => m[1]));
  for (const f of used) if (!(f in FAULTS)) throw new Error(`fault ${f} is in the module but not in FAULTS`);
  for (const f of Object.keys(FAULTS)) if (!used.has(f)) throw new Error(`fault ${f} is not in the module`);
  for (const p of PROPERTIES) {
    if (p !== 'TypeOK' && !Object.values(FAULTS).some(([main]) => main === p)) throw new Error(`no fault breaks ${p}`);
  }
  if (CLAIMS.length === 0) throw new Error('no reachability claims found in the module');
}

async function trace(name) {
  const claim = CLAIMS.find((c) => c.name === name);
  if (!claim && !(name in FAULTS)) {
    throw new Error(`unknown name ${name}. Use one of: ${[...Object.keys(FAULTS), ...CLAIMS.map((c) => c.name)].join(', ')}`);
  }
  console.log(errorText((claim ? await claimRun(claim) : await faultRun(name, [FAULTS[name][0]])).out));
}

const header = () => row('', 'model', 'result', 'distinct', 'generated', 'time');

const DEEP = ['pair', 'chain', 'faults'];
async function checkDeep(part) {
  header();
  for (const name of ['pair', 'chain'].filter((n) => !part || n === part)) {
    const run = await tlc({ bounds: BOUNDS[name], ...only(LIVENESS), workers: 'auto' });
    report(notClean(run), `design, ${name}, with frames`, `${LIVENESS.length} properties hold`, run);
  }
  if (part && part !== 'faults') return;
  await pooled(Object.keys(FAULTS), async (fault) => [fault, await faultRun(fault, intact(fault, LIVENESS), SOURCE, false)])
    .then((all) => all.forEach(([fault, run]) => report(notClean(run), fault, 'other liveness holds', run)));
}

async function checkAll() {
  const started = Date.now();
  header();
  for (const { name, properties, complete } of DESIGN) {
    const run = await tlc({ bounds: BOUNDS[name], ...only(properties), workers: 'auto', coverage: complete });
    let problem = notClean(run);
    let result = `${properties.length} properties hold`;
    if (!problem && complete) {
      const { count, idle } = idleActions(run);
      if (idle.length) problem = `actions never taken: ${idle.join(', ')}`;
      result += `, ${count} actions`;
    }
    report(problem, `design, ${name}`, result, run);
  }

  console.log('\nFaults: rejected for each named property, all other safety properties still hold');
  await pooled(Object.entries(FAULTS), async ([fault, broken]) => ({
    fault,
    rejected: await pooled(broken, async (property) => [property, await faultRun(fault, [property])], 1),
    // Only --deep checks the other liveness properties. They would double the time of this check.
    others: await faultRun(fault, intact(fault, SAFETY)),
  })).then((all) => all.forEach(({ fault, rejected, others }) => {
    for (const [property, run] of rejected) report(notRejected(run, property), fault, property, run);
    const spill = notClean(others);
    if (spill) report(`also ${spill}`, fault, '', others);
  }));

  console.log('\nReachability: each claim is refuted');
  await pooled(CLAIMS, async (claim) => [claim, await claimRun(claim)])
    .then((all) => all.forEach(([claim, run]) => report(notRejected(run, claim.name), claim.name, 'refuted', run)));

  console.log(`\nFormal check ${failed ? 'failed' : 'passed'} in ${((Date.now() - started) / 1000).toFixed(0)}s `
    + `with ${runs} TLC runs. This checks the design, not Rust code.`);
}

const EFFECT_CALLS = {
  CloseOpenInputs: 'UNCHANGED dev', FreezeOffsets: 'UNCHANGED cut', DropSwitch: 'UNCHANGED switchVars',
  SwitchAnswered: 'UNCHANGED switchVars', EndSpeech: 'UNCHANGED speech', EndCapture: 'UNCHANGED <<st, bad, cut, switchVars>>',
};

/** Every single edit of a condition, effect or state set in the actions and their helpers. */
function mutants() {
  const lines = SOURCE.split('\n');
  const first = lines.findIndex((l) => l.startsWith('(* Helpers for the actions.'));
  const actions = lines.indexOf('(* Actions *)');
  const end = lines.findIndex((l, i) => i > actions && l.startsWith('-----'));
  if (first < 0 || actions < first || end < 0) throw new Error('the actions section was not found in the module');
  const found = [];
  let action = '';
  const add = (from, to, text, what) => found.push({
    name: `${action}: ${what}`, source: [...lines.slice(0, from), ...text, ...lines.slice(to)].join('\n'),
  });
  for (let i = first; i < end; i += 1) {
    const line = lines[i];
    if (/^\s*(\\\*|\(\*)/.test(line)) continue;
    action = /^(\w+)(\(.*\))? ==/.exec(line)?.[1] ?? action;
    // State sets, without one member at a time. Skips the sets that only a fault uses.
    const faultOnly = /Fault =/.test(line) || (/Fault =/.test(lines[i - 1]) && !/^\s*(\/\\|\\\/)/.test(line));
    for (const set of faultOnly ? [] : line.matchAll(/\{("\w+"(?:, "\w+")*)\}/g)) {
      const members = set[1].split(', ');
      for (const member of members) {
        const rest = `{${members.filter((m) => m !== member).join(', ')}}`;
        add(i, i + 1, [line.slice(0, set.index) + rest + line.slice(set.index + set[0].length)], `${set[0]} -> without ${member}`);
      }
    }
    // IF conditions, unless only a fault makes them true. A condition that is a list is edited item by item below.
    const branch = /\bIF (?!Fault =|\/\\|\\\/)(.+?)(?= THEN |$)/.exec(line);
    if (branch) {
      for (const value of ['TRUE', 'FALSE']) {
        const at = branch.index + 3;
        add(i, i + 1, [line.slice(0, at) + value + line.slice(at + branch[1].length)], `IF ${branch[1]} -> ${value}`);
      }
    }
    // List items: "/\ item" or "\/ item", with every more deeply indented line below.
    const lead = /^(\s*(?:\w+ == |(?:ELSE )?IF |THEN |ELSE )?)((?:(?:\/\\|\\\/) )+)/.exec(line);
    for (let at = lead?.[1].length ?? 0; lead && at < lead[0].length; at += 3) {
      let to = i + 1;
      while (to < end && lines[to].trim() && lines[to].search(/\S/) > at) to += 1;
      const text = [line.slice(at + 3), ...lines.slice(i + 1, to)].join('\n');
      const short = text.replace(/\s+/g, ' ').trim();
      const swap = (body, what) => add(i, to, [line.slice(0, at + 3) + body], `${short} -> ${what}`);
      const effect = /^(\w+)' (?:=|\\in) /.exec(text);
      const call = EFFECT_CALLS[/^(\w+)(?:\(\w+\))?$/.exec(short)?.[1]];
      if (action === 'Progress' || action === 'CheckAnswers') swap('FALSE', 'no fairness');
      else if (/^(UNCHANGED|Fault (=|#)|Begin\()|^[^()]* \/\\ Fault = /.test(short)) continue;
      else if (effect || call) {
        swap(call ?? `UNCHANGED ${effect[1]}`, 'no effect');
        const flip = { TRUE: 'FALSE', FALSE: 'TRUE' };
        if (effect && /= (TRUE|FALSE)\]?$/.test(short)) swap(short.replace(/(TRUE|FALSE)(\]?)$/, (_, v, b) => flip[v] + b), 'flipped');
      } else if (!/\w'|\b(Begin|DropSwitch|EndCapture|EndSpeech|CloseAfterSpeech|UNCHANGED)\b/.test(text)) {
        swap(line.slice(at, at + 2) === '/\\' ? 'TRUE' : 'FALSE', 'deleted');
        // Nested lists depend on their column, so keep the text where it was.
        swap(text.includes('\n') ? `~(\n${' '.repeat(at + 3)}${text})` : `~(${text})`, 'inverted');
        const parts = /[()]|\\[AE]|=>|\n/.test(text) ? [] : short.split(' /\\ ');
        if (parts.length > 1) parts.forEach((p, k) => { if (!p.startsWith('Fault')) swap(parts.filter((_, j) => j !== k).join(' /\\ '), `without ${p}`); });
      }
    }
  }
  return found;
}

/** How the checks notice an edited module, or null. Cheap runs come first. */
async function noticed(source, usualIdle) {
  const byDesign = async (part) => {
    for (const { name, properties } of part) {
      const run = await tlc({ bounds: BOUNDS[name], ...only(properties), workers: '2', coverage: true, source });
      const problem = notClean(run);
      if (problem?.startsWith('TLC exit')) return `INVALID EDIT, ${problem}`;
      if (problem) return `${name}: ${problem}`;
      const idle = idleActions(run).idle.filter((a) => !usualIdle[name].includes(a));
      if (idle.length) return `${name}: never takes ${idle.join(', ')}`;
    }
    return null;
  };
  const atSmall = await byDesign(DESIGN.slice(0, 2));
  if (atSmall) return atSmall;
  const claims = await pooled(CLAIMS, async (claim) => [claim.name, notRejected(await claimRun(claim, source), claim.name)]);
  const lost = claims.find(([, problem]) => problem);
  if (lost) return `claim ${lost[0]} holds`;
  const faults = await pooled(Object.entries(FAULTS), async ([f, [p]]) => [f, notRejected(await faultRun(f, [p], source), p)]);
  const blind = faults.find(([, problem]) => problem);
  return blind ? `fault ${blind[0]}: ${blind[1]}` : byDesign(DESIGN.slice(2));
}

async function mutate(filter = '') {
  const all = mutants().filter((m) => m.name.includes(filter));
  const usualIdle = {};
  for (const { name } of DESIGN) {
    usualIdle[name] = idleActions(await tlc({ bounds: BOUNDS[name], ...only(INVARIANTS), workers: 'auto', coverage: true })).idle;
  }
  const verdicts = await pooled(all, async ({ name, source }) => {
    const verdict = await noticed(source, usualIdle);
    console.log(`${verdict ? (verdict.startsWith('INVALID') ? 'INVALID ' : 'noticed ') : 'SURVIVED'} ${name}${verdict ? `  [${verdict}]` : ''}`);
    return verdict;
  });
  console.log(`\n${all.length} edits, ${verdicts.filter((v) => !v).length} survived. `
    + 'Compare the survivors with the list in the verify-session-model skill.');
}

try {
  const [flag, name, ...rest] = process.argv.slice(2);
  const valid = flag === undefined || (flag === '--trace' && name) || flag === '--mutate' || (flag === '--deep' && (!name || DEEP.includes(name)));
  if (!valid || rest.length) {
    throw new Error('usage: node scripts/check-formal.mjs [--trace <fault or Never... claim> | --mutate [text] | --deep [pair | chain | faults]]');
  }
  checkTables();
  checkJava();
  await ensureJar();
  if (flag === '--trace') await trace(name);
  else if (flag === '--mutate') await mutate(name);
  else if (flag === '--deep') await checkDeep(name);
  else await checkAll();
} catch (err) {
  failed = true;
  console.log(`FAIL ${err.message}`);
}
process.exit(failed ? 1 : 0);
