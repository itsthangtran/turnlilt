// S03 comparison of local speech engines. Criteria and results are in
// plans/261215-1455-turnlilt/phase-01-s03-transcript.md. Not part of the app.
//
//   node compare-engines.mjs setup              fetch the pinned runtime and models, build the runner
//   node compare-engines.mjs samples            make the synthetic recordings
//   node compare-engines.mjs accuracy <engine>  recognize every clip as fast as possible
//   node compare-engines.mjs vocabulary <engine>  the same with every name and term given in advance
//   node compare-engines.mjs live <engine> <n>  round n of two sources at the speed of the clock
//   node compare-engines.mjs memory <engine>    three rounds of the same, only for memory
//   node compare-engines.mjs when-quiet [start] wait for a quiet Mac and time one round, until each engine
//                                               has three or 24 hours are over. Ctrl-C or SIGTERM ends it.
//                                               After a restart, give the first start as an ISO time.
//                                               Logs every 10 minutes why no round starts. Without three
//                                               rounds of each tied engine it goes on with `fallback`.
//                                               `[start] <from> <to>` reserves a time: no round before it,
//                                               and both locks held during it until every round is done.
//                                               Runs .evidence/s03-asr/guest.json first, if there is one:
//                                               {"program": "/path", "args": [], "rounds": 3}. A round of it
//                                               counts if it prints counts=true. Output goes to guest.log.
//   node compare-engines.mjs fallback [trial]   nine blocks of the tied engines under the load at hand.
//                                               Goes on where it stopped. A trial is one block that never counts.
//   node compare-engines.mjs score [vocabulary]  print the tables
//   node compare-engines.mjs clean <engine>...  delete models
//   node compare-engines.mjs self-test          show that the scorer catches planted errors
//
// Downloads go to .tools/asr and recordings and raw results to .evidence/s03-asr. Git ignores both.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { appendFileSync, createReadStream, existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';
import { CATEGORIES, compare, parse, readSamples, spoken, turns, words } from './compare-text.mjs';
import { makeSamples } from './make-samples.mjs';

const HERE = import.meta.dirname;
const ROOT = path.resolve(HERE, '../..');
const TOOLS = path.join(ROOT, '.tools/asr');
const EVIDENCE = path.join(ROOT, '.evidence/s03-asr');
const AUDIO = path.join(EVIDENCE, 'audio');
const RUNNER = path.join(TOOLS, 'SpeechRunner');
const TEXTS = path.join(HERE, 'samples.txt');
const { runtime, vad, engines } = JSON.parse(readFileSync(path.join(HERE, 'engines.json'), 'utf8'));

const GROUPS = ['en', 'en-in', 'vi', 'mixed'];
const BUSY_LIMIT = 15; // percent, from the measurement rule in plan.md
// Every engine that the accuracy limits left. Only qwen-0.6b is missing: it is no tie with the first
// and adds nothing over qwen-1.7b. Each block has its own order, so heat or drift favors none.
const BLOCKS = [
  ['cohere-nano', 'apple', 'qwen-1.7b', 'nemotron', 'whisper-turbo'],
  ['whisper-turbo', 'nemotron', 'apple', 'cohere-nano', 'qwen-1.7b'],
  ['qwen-1.7b', 'whisper-turbo', 'cohere-nano', 'apple', 'nemotron'],
];
// The tie rules put them in this order. Changing it after a round would change the choice.
const TIED = ['cohere-nano', 'whisper-turbo', 'qwen-1.7b'];
const FALLBACK_BLOCKS = 9;
const FALLBACK_LOSES_AT = 6;
const TIMING_LIMITS = { first: 2, final: 2, missing: 0, lag: 2, drain: 10 };
const QUIET_MS = 120_000;
const LOG_MS = 600_000;
const SLEPT_SECONDS = 20;
const ROUND_LIMIT_MS = 300_000; // a round takes about 90 s
const FAILURES = 3; // after so many, the others go first
const GIVE_UP_MS = 24 * 3_600_000;
// Other Turnlilt work on this Mac takes the same locks. The first one lets a waiting exclusive user pass.
const LOCKS = ['/tmp/turnlilt-turn.lock', '/tmp/turnlilt-host.lock'];
// The programs that work for a round.
const OURS = new Set(['SpeechRunner', 'localspeechrecognition', 'MTLCompilerService', 'node', 'ps', 'top']);
const run = (command, args, options) => execFileSync(command, args, { stdio: 'inherit', ...options });
const modelPath = (m) => path.join(TOOLS, 'models', m.file);

// --- Setup

async function sha256(file) {
  const hash = createHash('sha256');
  await pipeline(createReadStream(file), hash);
  return hash.digest('hex');
}

async function fetchModel(model) {
  const file = modelPath(model);
  if (!existsSync(file)) {
    run('curl', ['-fL', '--retry', '3', '-o', `${file}.part`, `https://huggingface.co/${model.repo}/resolve/${model.revision}/${model.file}`]);
    renameSync(`${file}.part`, file);
  }
  if (await sha256(file) !== model.sha256) throw new Error(`${model.file} does not match its SHA-256`);
}

async function setup() {
  mkdirSync(path.join(TOOLS, 'models'), { recursive: true });
  const source = path.join(TOOLS, 'transcribe.cpp');
  if (!existsSync(source)) run('git', ['clone', '-q', '--depth', '1', '--branch', runtime.tag, runtime.repo, source]);
  const head = execFileSync('git', ['-C', source, 'rev-parse', 'HEAD'], { encoding: 'utf8' }).trim();
  if (head !== runtime.commit) throw new Error('the runtime is not at the pinned commit');
  const out = path.join(source, 'out-release');
  run('cmake', ['-S', source, '-B', out, '-DCMAKE_BUILD_TYPE=Release', '-DCMAKE_OSX_DEPLOYMENT_TARGET=14.0', '-DBUILD_SHARED_LIBS=OFF']);
  run('cmake', ['--build', out, '--target', 'transcribe', '-j4']);
  const libraries = readdirSync(out, { recursive: true }).filter((f) => /^(src|ggml)\/.*\.a$/.test(f)).map((f) => path.join(out, f));
  run('swiftc', ['-O', '-swift-version', '5', '-parse-as-library', '-target', 'arm64-apple-macos14.0', '-o', RUNNER,
    '-import-objc-header', path.join(HERE, 'runner/transcribe-bridge.h'), '-I', path.join(source, 'include'),
    path.join(HERE, 'runner/SpeechRunner.swift'), ...libraries, '-lc++',
    ...['Metal', 'MetalKit', 'Accelerate', 'Foundation'].flatMap((f) => ['-framework', f])]);
  for (const model of [vad, ...Object.values(engines).filter((e) => e.repo)]) await fetchModel(model);
  // Apple's documentation says that these modules need no speech recognition permission.
  run(RUNNER, ['install', 'speech:en-US', 'speech:en-IN', 'dictation:en-US', 'dictation:en-IN', 'dictation:vi-VN']);
}

// --- Runs

const clips = () => JSON.parse(readFileSync(path.join(AUDIO, 'clips.json'), 'utf8'));
const LOCALES = { en: 'en-US', 'en-in': 'en-IN', vi: 'vi-VN', mixed: 'vi-VN' };

function sourceFor(engine, clip) {
  const source = { id: clip.id, file: path.join(AUDIO, clip.file) };
  if (engine.kind !== 'apple') return { ...source, language: engine.languages[clip.language] };
  return { ...source, language: LOCALES[clip.language], module: engine.modules[clip.language] };
}

function start(name, jobs, live, result, vocabulary, signal) {
  const engine = engines[name];
  if (!engine) throw new Error(`unknown engine ${name}`);
  const config = path.join(EVIDENCE, `${result}.config.json`);
  writeFileSync(config, JSON.stringify({ kind: engine.kind, model: engine.repo && modelPath(engine), vad: modelPath(vad), live, vocabulary, jobs }));
  const output = path.join(EVIDENCE, `${result}.jsonl`);
  const child = spawn(RUNNER, ['run', config, `${output}.part`], { stdio: 'inherit', signal });
  return new Promise((resolve, reject) => {
    child.on('error', reject);
    child.on('exit', (code) => {
      rmSync(config);
      if (code !== 0) reject(new Error(`${name} failed with ${code}`));
      else resolve(renameSync(`${output}.part`, output));
    });
  });
}

const allClips = (name) => clips().filter((c) => c.group !== 'live').map((c) => [sourceFor(engines[name], c)]);
const accuracy = (name) => start(name, allClips(name), false, `accuracy-${name}`);

/** Added after the ranking and not part of it: the most that a perfect glossary could help. */
function withVocabulary(name) {
  const parts = readSamples(TEXTS).flatMap(({ text }) => parse(text)).filter((p) => p.category === 'name' || p.category === 'term');
  return start(name, allClips(name), false, `vocabulary-${name}`, [...new Set(parts.map((p) => p.notations[0]))]);
}

/** Percent of all cores in use, over two seconds. */
function busy() {
  const top = execFileSync('top', ['-l', '2', '-n', '0', '-s', '2'], { encoding: 'utf8' });
  return 100 - Number([...top.matchAll(/([\d.]+)% idle/g)].at(-1)[1]);
}

/** Resident memory by process name in MB. Apple's engine may work outside the runner. */
function memory() {
  const sizes = {};
  for (const line of execFileSync('ps', ['-axo', 'rss=,comm='], { encoding: 'utf8' }).split('\n')) {
    const [, size, command] = /^\s*(\d+)\s+(.*)$/.exec(line) ?? [];
    if (command) sizes[path.basename(command)] = (sizes[path.basename(command)] ?? 0) + Number(size) / 1024;
  }
  return sizes;
}

const sleep = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

/** CPU seconds used so far by each process that does not work for a round. */
function otherWork() {
  const used = new Map();
  for (const line of execFileSync('ps', ['-axo', 'pid=,time=,comm='], { encoding: 'utf8' }).split('\n')) {
    const [, pid, time, command] = /^\s*(\d+)\s+(\S+)\s+(.*)$/.exec(line) ?? [];
    if (command && !OURS.has(path.basename(command))) used.set(pid, time.split(':').reduce((total, part) => total * 60 + Number(part), 0));
  }
  return used;
}

/** Reports every five seconds how much of all cores other programs used. Returns its own end. */
function watchLoad(report) {
  let last = { at: Date.now(), used: otherWork() };
  const timer = setInterval(() => {
    const now = { at: Date.now(), used: otherWork() };
    const seconds = (now.at - last.at) / 1000;
    const work = [...now.used].reduce((total, [pid, used]) => total + used - (last.used.get(pid) ?? 0), 0);
    const percent = (100 * work) / seconds / availableParallelism();
    report({ slept: seconds > SLEPT_SECONDS, percent });
    last = now;
  }, 5000);
  return () => clearInterval(timer);
}

const livePair = (name) => [clips().filter((c) => c.group === 'live').map((c) => sourceFor(engines[name], c))];

async function measureMemory(name) {
  for (const round of [1, 2, 3]) {
    const before = memory();
    let grown = {};
    const timer = setTimeout(() => { grown = growth(before); }, 60_000);
    await start(name, livePair(name), true, `memory-${name}-${round}`).finally(() => clearTimeout(timer));
    const { peakFootprintBytes, peakResidentBytes } = readRecords(path.join(EVIDENCE, `memory-${name}-${round}.jsonl`)).find((r) => r.type === 'process');
    const mib = (bytes) => Math.round(bytes / 2 ** 20);
    console.log(name, round, JSON.stringify({ footprint: mib(peakFootprintBytes), resident: mib(peakResidentBytes), grown }));
  }
}

/** Processes that grew by 30 MB or more. */
const growth = (before) => Object.fromEntries(Object.entries(memory())
  .map(([k, v]) => [k, Math.round(v - (before[k] ?? 0))]).filter(([, v]) => v >= 30));

/** True if the round counts. Gives up early once `signal` aborts. */
async function live(name, round, signal) {
  const before = busy();
  const sizes = memory();
  const running = start(name, livePair(name), true, `live-${name}-${round}`, undefined, signal);
  let grown = {};
  const timer = setTimeout(() => { grown = growth(sizes); }, 60_000);
  try {
    await running;
    await sleep(3000);
  } catch (err) {
    if (!signal?.aborted) throw err;
  } finally {
    clearTimeout(timer);
  }
  const after = busy();
  const load = { at: new Date().toISOString(), before, after, stopped: signal?.reason, counts: !signal?.aborted && before <= BUSY_LIMIT && after <= BUSY_LIMIT, grown };
  writeFileSync(path.join(EVIDENCE, `live-${name}-${round}.load.json`), JSON.stringify(load));
  console.log(name, round, JSON.stringify(load));
  return load.counts;
}

/** Rounds of this engine on disk: how many there are and how many count. */
function roundsOf(name) {
  const files = readdirSync(EVIDENCE).filter((f) => f.startsWith(`live-${name}-`) && f.endsWith('.load.json'));
  return { made: files.length, counted: files.filter((f) => JSON.parse(readFileSync(path.join(EVIDENCE, f), 'utf8')).counts).length };
}

/** Takes the locks and returns their release, or null if one is in use and `wait` is false. A lock ends with this process. */
async function takeLocks({ wait = false, locks = LOCKS, signal } = {}) {
  const code = 'my $how = shift; for (@ARGV) { open my $f, ">>", $_ or exit 1; flock $f, $how or exit 1; push @f, $f } $| = 1; print "locked"; <STDIN>';
  const holder = spawn('/usr/bin/perl', ['-e', code, wait ? '2' : '6', ...locks], { stdio: ['pipe', 'pipe', 'inherit'] });
  const giveUp = () => holder.kill();
  signal?.addEventListener('abort', giveUp);
  const locked = await new Promise((resolve) => {
    holder.stdout.once('data', () => resolve(true));
    holder.once('exit', () => resolve(false));
  });
  signal?.removeEventListener('abort', giveUp);
  return locked ? () => holder.stdin.end() : null;
}

const GUEST = path.join(EVIDENCE, 'guest.json');
const GUEST_LOG = path.join(EVIDENCE, 'guest.log');

/** Another timed program that still needs rounds. It must not take the locks itself. */
function nextGuest() {
  if (!existsSync(GUEST)) return null;
  const guest = JSON.parse(readFileSync(GUEST, 'utf8'));
  const log = existsSync(GUEST_LOG) ? readFileSync(GUEST_LOG, 'utf8') : '';
  return log.split('counts=true').length - 1 < guest.rounds ? guest : null;
}

function runGuest({ program, args }, signal) {
  OURS.add(path.basename(program));
  const child = spawn(program, args, { stdio: ['ignore', 'pipe', 'inherit'], signal });
  let output = '';
  child.stdout.on('data', (data) => { output += data; });
  return new Promise((resolve) => {
    child.on('error', () => {});
    child.on('close', () => {
      const counts = !signal.aborted && output.includes('counts=true');
      // An ended round must not count, whatever it printed.
      appendFileSync(GUEST_LOG, signal.aborted ? `ended early: ${signal.reason}\n` : output);
      resolve(counts);
    });
  });
}

/** CPU seconds and kind of each process. The kind says whose work it is without naming a program. */
function processes() {
  const all = new Map();
  for (const line of execFileSync('ps', ['-axo', 'pid=,ppid=,time=,command='], { encoding: 'utf8', maxBuffer: 2 ** 26 }).split('\n')) {
    const [, pid, parent, time, command] = /^\s*(\d+)\s+(\d+)\s+(\S+)\s+(.*)$/.exec(line) ?? [];
    if (pid) all.set(pid, { parent, command, used: time.split(':').reduce((total, part) => total * 60 + Number(part), 0) });
  }
  for (const [pid, entry] of all) entry.kind = kindOf(pid, all);
  return all;
}

/** A process belongs to Turnlilt if its command, or that of a process above it, names the project. */
export function kindOf(pid, all) {
  for (let id = pid; all.has(id); id = all.get(id).parent) {
    if (id === String(process.pid) || /turnlilt/i.test(all.get(id).command)) return 'turnlilt';
  }
  return /com\.apple\.Virtualization|qemu-system|prl_vm_app|vmware-vmx/i.test(all.get(pid).command) ? 'machines' : 'other';
}

/** Collects the load of each check and says every ten minutes why no round started. */
function loadLog(say) {
  let last = { at: Date.now(), all: processes() };
  let since = Date.now();
  let [seconds, used, checks] = [0, { turnlilt: 0, machines: 0, other: 0 }, []];
  return async (total) => {
    const now = { at: Date.now(), all: processes() };
    const passed = (now.at - last.at) / 1000;
    if (passed <= SLEPT_SECONDS) {
      seconds += passed;
      for (const [pid, { kind, used: cpu }] of now.all) used[kind] += Math.max(0, cpu - (last.all.get(pid)?.used ?? 0));
    }
    last = now;
    checks.push(total);
    if (now.at - since < LOG_MS) return;
    const locks = [];
    for (const lock of LOCKS) {
      const release = await takeLocks({ locks: [lock] });
      release?.();
      locks.push(`${path.basename(lock)} ${release ? 'free' : 'in use'}`);
    }
    const share = (kind) => `${((100 * used[kind]) / seconds / availableParallelism()).toFixed(0)}%`;
    say(`no round: ${checks.filter((c) => c <= BUSY_LIMIT).length} of ${checks.length} checks were quiet, busy ${mean(checks).toFixed(0)}% on average `
      + `and ${Math.min(...checks).toFixed(0)}% at least; Turnlilt ${share('turnlilt')}, virtual machines ${share('machines')}, `
      + `other long-running programs ${share('other')}; ${locks.join(', ')}`);
    since = now.at;
    [seconds, used, checks] = [0, { turnlilt: 0, machines: 0, other: 0 }, []];
  };
}

/** The round that runs now. */
let current;

function stopOnSignal() {
  for (const name of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
    process.once(name, () => {
      current?.abort('the command was stopped');
      process.exit(0);
    });
  }
}

const say = (text) => console.log(new Date().toISOString(), text);

/** Needs no screen, input device or answer, and does not keep the Mac awake. */
async function whenQuiet(start = new Date().toISOString(), from, to) {
  const giveUp = Date.parse(start) + GIVE_UP_MS;
  if (!(giveUp > Date.now() && giveUp <= Date.now() + GIVE_UP_MS)) throw new Error(`${start} is not a time in the last 24 hours`);
  const reserved = from === undefined ? null : { from: Date.parse(from), to: Date.parse(to) };
  if (reserved && !(reserved.from < reserved.to && reserved.to > Date.now() && reserved.to <= giveUp)) throw new Error('the reserved time is not valid');
  checkTied();
  stopOnSignal();
  const log = loadLog(say);
  const failures = {};
  let held = null;
  const giveBack = () => {
    held?.();
    held = null;
  };
  say(`waiting for a quiet Mac until ${new Date(giveUp).toISOString()}`);
  let quietSince = null;
  let last = Date.now();
  while (Date.now() < giveUp) {
    if (reserved && Date.now() >= reserved.to && held) {
      giveBack();
      say('the reserved time is over, both locks are free');
    }
    if (reserved && !held && Date.now() >= reserved.from && Date.now() < reserved.to) {
      held = await takeLocks({ wait: true, signal: AbortSignal.timeout(reserved.to - Date.now()) });
      say(held ? 'holds both locks' : 'got no locks in the reserved time');
      quietSince = null;
      last = Date.now();
      continue;
    }
    const missing = BLOCKS.flatMap((names, i) => names.map((n) => [n, i])).filter(([n, i]) => roundsOf(n).counted <= i);
    const [name, block] = missing.find(([n]) => !(failures[n] >= FAILURES)) ?? [];
    const waiting = nextGuest();
    if (!missing.length && !waiting) {
      giveBack();
      return say('done, every engine has three rounds');
    }
    const guest = !(failures.guest >= FAILURES && name) && waiting;
    if (!name && !guest) {
      if (reserved) reserved.to = 0;
      giveBack();
      await sleep(60_000);
      continue;
    }
    const total = busy();
    await log(total);
    const quiet = total <= BUSY_LIMIT;
    if (!quiet || Date.now() - last > 30_000) quietSince = null;
    else quietSince ??= Date.now();
    last = Date.now();
    if (Date.now() < (reserved?.from ?? 0) || quietSince === null || Date.now() - quietSince < QUIET_MS) {
      await sleep(8000);
      continue;
    }
    quietSince = null;
    const release = held ? () => {} : await takeLocks();
    if (!release) continue;
    const round = new AbortController();
    const end = held && setTimeout(() => round.abort('the reserved time is over'), reserved.to - Date.now());
    current = round;
    const unwatch = watchLoad(({ slept, percent }) => {
      if (slept) round.abort('the Mac slept');
      else if (percent > BUSY_LIMIT) round.abort(`other programs used ${percent.toFixed(0)}%`);
    });
    try {
      const counts = guest ? await runGuest(guest, round.signal) : await live(name, roundsOf(name).made + 1, round.signal);
      say(`${guest ? path.basename(guest.program) : `${name}, block ${block + 1}`}: ${counts ? 'counted' : 'discarded'}`);
      if (guest && !counts) failures.guest = (failures.guest ?? 0) + 1;
    } catch (err) {
      // One broken engine must not end the night for the others.
      failures[name] = (failures[name] ?? 0) + 1;
      say(`${name}, block ${block + 1}: failed, ${err.message}`);
    } finally {
      clearTimeout(end);
      unwatch();
      release();
    }
  }
  giveBack();
  say('gave up after 24 hours');
  if (TIED.some((name) => roundsOf(name).counted < BLOCKS.length)) await fallback();
}

// --- Fallback under load

/** Fails now and not after the wait. */
function checkTied() {
  for (const file of [RUNNER, modelPath(vad), path.join(AUDIO, 'clips.json'), ...TIED.map((n) => modelPath(engines[n]))]) {
    if (!existsSync(file)) throw new Error(`${path.basename(file)} is missing; run setup and samples`);
  }
}

/** The engines of a block, counted from 1. Every second block is reversed, so drift favors none. */
export const blockOrder = (block) => (block % 2 ? TIED : [...TIED].reverse());

const fallbackFile = (kind, name, block, end) => path.join(EVIDENCE, `${kind}-${name}-${block}.${end}`);

/** One round under any load. False if the Mac slept, because then it has to be repeated. */
async function loadedRound(kind, name, block) {
  const stop = new AbortController();
  current = stop;
  const others = [];
  let slept = false;
  const before = busy();
  const unwatch = watchLoad((load) => {
    others.push(Math.round(load.percent));
    if (load.slept) {
      slept = true;
      stop.abort('the Mac slept');
    }
  });
  const timer = setTimeout(() => stop.abort('no end after five minutes'), ROUND_LIMIT_MS);
  let failed;
  try {
    await start(name, livePair(name), true, `${kind}-${name}-${block}`, undefined, stop.signal);
  } catch (err) {
    failed = String(stop.signal.reason ?? err.message);
  } finally {
    clearTimeout(timer);
    unwatch();
  }
  if (slept) return false;
  writeFileSync(fallbackFile(kind, name, block, 'load.json'), JSON.stringify({ at: new Date().toISOString(), before, others, failed }));
  say(`${kind}, block ${block}, ${name}: ${failed ?? 'measured'}, other programs used ${Math.round(mean(others.length ? others : [before]))}%`);
  return true;
}

/** Holds the locks for one round at a time, so other Turnlilt work waits and adds no load. */
async function fallback(trial) {
  if (trial !== undefined && trial !== 'trial') throw new Error('the only argument is trial');
  checkTied();
  const kind = trial ?? 'fallback';
  say(`${kind} starts`);
  for (let block = 1; block <= (trial ? 1 : FALLBACK_BLOCKS); block++) {
    for (const name of blockOrder(block)) {
      while (!existsSync(fallbackFile(kind, name, block, 'load.json'))) {
        const release = await takeLocks({ wait: true });
        if (!release) throw new Error('the locks cannot be taken');
        try {
          await loadedRound(kind, name, block);
        } finally {
          release();
        }
      }
    }
  }
  say(`${kind} is done`);
  scoreFallback(kind);
}

/** The timing of one round by limit. An engine that failed breaks every limit. */
function roundTiming(kind, name, block) {
  if (JSON.parse(readFileSync(fallbackFile(kind, name, block, 'load.json'), 'utf8')).failed) {
    return Object.fromEntries(Object.keys(TIMING_LIMITS).map((limit) => [limit, Infinity]));
  }
  const records = readRecords(fallbackFile(kind, name, block, 'jsonl'));
  const all = clips().filter((c) => c.group === 'live')
    .flatMap((c) => latencies(c.spans, records.filter((r) => r.source === c.id && r.type === 'result')));
  const p95 = (key) => percentile(all.map((l) => l[key]).filter((x) => !Number.isNaN(x)), 0.95) ?? Infinity;
  const sources = records.filter((r) => r.type === 'source');
  return { first: p95('first'), final: p95('final'), missing: all.filter((l) => Number.isNaN(l.final)).length,
    lag: Math.max(...sources.map((s) => s.maxLag)), drain: Math.max(...sources.map((s) => s.drain)) };
}

const broken = (timing, limit) => timing[limit] > TIMING_LIMITS[limit];

/**
 * The first engine keeps its place unless it breaks one limit in six blocks where the next engine keeps
 * that limit. Then the next one is compared with the one after it. `blocks` has a timing by engine.
 */
export function orderUnderLoad(blocks) {
  let first = 0;
  for (let next = 1; next < TIED.length; next++) {
    const loses = Object.keys(TIMING_LIMITS).some((limit) => blocks
      .filter((b) => broken(b[TIED[first]], limit) && !broken(b[TIED[next]], limit)).length >= FALLBACK_LOSES_AT);
    if (!loses) break;
    first = next;
  }
  return TIED[first];
}

function scoreFallback(kind = 'fallback') {
  const numbers = Array.from({ length: FALLBACK_BLOCKS }, (_, i) => i + 1)
    .filter((block) => TIED.every((n) => existsSync(fallbackFile(kind, n, block, 'load.json'))));
  if (!numbers.length) return;
  const blocks = numbers.map((block) => Object.fromEntries(TIED.map((n) => [n, roundTiming(kind, n, block)])));
  const limits = Object.keys(TIMING_LIMITS);
  console.log(`${kind}: ${blocks.length} blocks under load. Median and worst value, and blocks above the limit`);
  table(['Engine', ...limits.map((l) => `${l} (${TIMING_LIMITS[l]})`), 'Other programs'], TIED.map((n) => {
    const loads = numbers.flatMap((b) => JSON.parse(readFileSync(fallbackFile(kind, n, b, 'load.json'), 'utf8')).others);
    return [n, ...limits.map((l) => {
      const values = blocks.map((b) => b[n][l]);
      return `${percentile(values, 0.5).toFixed(2)}, ${Math.max(...values).toFixed(2)}, ${blocks.filter((b) => broken(b[n], l)).length}`;
    }), loads.length ? `${Math.min(...loads)}% to ${Math.max(...loads)}%, mean ${mean(loads).toFixed(0)}%` : '–'];
  }));
  if (kind === 'fallback' && blocks.length === FALLBACK_BLOCKS) console.log(`First under load: ${orderUnderLoad(blocks)}. This proves no timing limit.`);
}

// --- Scoring

const readRecords = (file) => readFileSync(file, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));

/** Finals in the order of their start. A segment may become final once and never change after that. */
export function finals(records) {
  let end = 0;
  let broken = 0;
  const out = [];
  for (const r of records) {
    // 50 ms covers rounding of times at a boundary.
    if (r.end <= end + 0.05 && r.text.trim()) broken += 1;
    else if (r.final && r.text.trim()) {
      out.push(r);
      end = r.end;
    }
  }
  return { out, broken };
}

/** Per clip: word edits, wrong tagged parts, words in silence and broken finals. */
function scoreClips(records) {
  const bySource = Map.groupBy(records.filter((r) => r.type === 'result'), (r) => r.source);
  const failed = new Set(records.filter((r) => r.type === 'failure').map((r) => r.source));
  return clips().filter((c) => c.group !== 'live').map((clip) => {
    const { out, broken } = finals(bySource.get(clip.id) ?? []);
    const text = out.map((r) => r.text).join(' ');
    return { ...clip, text, broken, failed: failed.has(clip.id), count: words(text).length, ...compare(clip.reference, text, { openEnd: clip.openEnd }) };
  });
}

const sum = (list, f) => list.reduce((n, x) => n + f(x), 0);
const wer = (rows) => sum(rows, (r) => r.edits) / sum(rows, (r) => r.length);
const tagError = (rows, c) => sum(rows, (r) => r.tags[c].wrong) / sum(rows, (r) => r.tags[c].total);
const mean = (list) => sum(list, (x) => x) / list.length;
/** The ranking number: share of wrong names, numbers, negations and terms, each category and group with equal weight. */
const meaning = (rows) => mean(GROUPS.map((g) => {
  const group = rows.filter((r) => r.group === g);
  return mean(CATEGORIES.map((c) => tagError(group, c)));
}));

function percentile(list, p) {
  const sorted = [...list].sort((a, b) => a - b);
  return sorted[Math.max(0, Math.ceil(sorted.length * p) - 1)];
}

/** 95% interval of the difference in `meaning`, drawing sentences again with all their readings. */
function interval(a, b) {
  let seed = 7;
  const random = () => { seed = (Math.imul(seed, 48271) >>> 0) % 2147483647; return seed / 2147483647; };
  const sentence = (r) => r.id.split('-').slice(0, r.group === 'en-in' ? 3 : 2).join('-');
  const index = (rows) => GROUPS.map((g) => Map.groupBy(rows.filter((r) => r.group === g), sentence));
  const [left, right] = [index(a), index(b)];
  const differences = Array.from({ length: 2000 }, () => {
    const drawn = [[], []];
    left.forEach((group, g) => {
      const keys = [...group.keys()];
      for (let i = 0; i < keys.length; i++) {
        const key = keys[Math.floor(random() * keys.length)];
        drawn[0].push(...group.get(key));
        drawn[1].push(...right[g].get(key));
      }
    });
    return meaning(drawn[0]) - meaning(drawn[1]);
  });
  return [percentile(differences, 0.025), percentile(differences, 0.975)];
}

const percent = (x) => (Number.isNaN(x) ? '–' : (x * 100).toFixed(1));
const table = (head, rows) => console.log([head, head.map(() => '---'), ...rows].map((r) => `| ${r.join(' | ')} |`).join('\n') + '\n');

/** Seconds from the start of speech to the first text and from its end to the final that covers the end. */
export function latencies(spans, records) {
  const text = records.filter((r) => r.text.trim());
  return spans.map((s) => {
    const inside = text.filter((r) => r.start < s.end && r.end > s.start + 0.05 && r.at > s.start);
    const last = inside.filter((r) => r.final && r.end >= s.end - 0.5);
    return { first: inside.length ? Math.min(...inside.map((r) => r.at)) - s.start : NaN, final: last.length ? Math.min(...last.map((r) => r.at)) - s.end : NaN };
  });
}

function score(kind = 'accuracy') {
  const names = Object.keys(engines).filter((n) => existsSync(path.join(EVIDENCE, `${kind}-${n}.jsonl`)));
  const scored = new Map(names.map((n) => [n, scoreClips(readRecords(path.join(EVIDENCE, `${kind}-${n}.jsonl`)))]));
  for (const noise of [false, true]) {
    console.log(noise ? 'Word error rate with noise, percent' : 'Word error rate, percent');
    table(['Engine', ...GROUPS, ...(noise ? [] : ['cut'])], names.map((n) => [n, ...[...GROUPS, ...(noise ? [] : ['cut'])]
      .map((g) => percent(wer(scored.get(n).filter((r) => r.group === g && Boolean(r.noise) === noise))))]));
  }
  console.log('Tagged parts that are wrong, percent, clean and noisy together');
  table(['Engine', 'Group', ...CATEGORIES], names.flatMap((n) => GROUPS.map((g) => [n, g, ...CATEGORIES
    .map((c) => percent(tagError(scored.get(n).filter((r) => r.group === g), c)))])));
  console.log('Ranking number, words recognized in silence and in noise alone, finals that changed or repeated, clips where the engine gave up');
  const ranked = [...names].sort((a, b) => meaning(scored.get(a)) - meaning(scored.get(b)));
  table(['Engine', 'Meaning error', 'Difference from first (95%)', 'Silence', 'Noise', 'Broken', 'Failed'], ranked.map((n) => {
    const rows = scored.get(n);
    const quiet = (noise) => sum(rows.filter((r) => r.group === 'silence' && Boolean(r.noise) === noise), (r) => r.count);
    const range = n === ranked[0] ? '' : interval(rows, scored.get(ranked[0])).map(percent).join(' to ');
    return [n, percent(meaning(rows)), range, quiet(false), quiet(true), sum(rows, (r) => r.broken), rows.filter((r) => r.failed).length];
  }));

  const liveClips = existsSync(path.join(AUDIO, 'clips.json')) ? clips().filter((c) => c.group === 'live') : [];
  const rounds = readdirSync(EVIDENCE).map((f) => /^live-(.+)-(\d+)\.load\.json$/.exec(f)).filter(Boolean);
  const rows = Object.keys(engines).flatMap((n) => {
    const mine = rounds.filter((r) => r[1] === n).map((r) => JSON.parse(readFileSync(path.join(EVIDENCE, r[0]), 'utf8')).counts && r[2]);
    const counted = mine.filter(Boolean).map((r) => readRecords(path.join(EVIDENCE, `live-${n}-${r}.jsonl`)));
    if (!mine.length) return [];
    if (!counted.length) return [[n, `0 (${mine.length} discarded)`, ...Array(9).fill('–')]];
    const all = counted.flatMap((records) => liveClips.flatMap((c) => latencies(c.spans, records.filter((r) => r.source === c.id && r.type === 'result'))));
    const sources = counted.flat().filter((r) => r.type === 'source');
    const processes = counted.flat().filter((r) => r.type === 'process');
    const errors = counted.flatMap((records) => liveClips.map((c) => compare(c.reference,
      finals(records.filter((r) => r.source === c.id && r.type === 'result')).out.map((r) => r.text).join(' '), { openEnd: true })));
    const s = (x) => x.toFixed(2);
    const found = (key) => all.map((l) => l[key]).filter((x) => !Number.isNaN(x));
    return [[n, `${counted.length} (${mine.length - counted.length} discarded)`,
      s(percentile(found('first'), 0.5)), s(percentile(found('first'), 0.95)), s(percentile(found('final'), 0.5)), s(percentile(found('final'), 0.95)),
      all.filter((l) => Number.isNaN(l.final)).length, s(Math.max(...sources.map((x) => x.maxLag))), s(Math.max(...sources.map((x) => x.drain))),
      Math.round(Math.max(...processes.map((p) => Math.max(p.peakFootprintBytes, p.peakResidentBytes))) / 2 ** 20), percent(wer(errors))]];
  });
  console.log('Two live sources, seconds and MiB');
  table(['Engine', 'Rounds', 'First text p50', 'p95', 'Final p50', 'p95', 'No final', 'Most lag', 'Longest drain', 'Memory', 'WER'], rows);
  scoreFallback();
}

// --- Self-test

function selfTest() {
  for (const { group, text } of readSamples(TEXTS)) {
    const reference = group === 'switch' ? turns(text).map((t) => t.text).join(' ') : text;
    assert.equal(compare(reference, spoken(reference)).edits, 0, text);
    // Every other notation is as good as the spoken one.
    const parts = parse(reference);
    for (const part of parts.filter((p) => p.category)) {
      for (const other of part.notations) {
        const said = parts.map((p) => (p === part ? other : p.notations?.[0] ?? p.text)).join('');
        assert.equal(compare(reference, said).edits, 0, said);
      }
    }
  }
  const reference = "We {neg:can't|cannot} pay {num:sixty thousand|60000} to {name:Priya} for the {term:audit log}.";
  const wrong = (heard, options) => {
    const { edits, tags } = compare(reference, heard, options);
    return [edits, ...CATEGORIES.map((c) => tags[c].wrong)];
  };
  assert.deepEqual(wrong('we cannot pay 60,000 to Priya for the audit log'), [0, 0, 0, 0, 0]);
  assert.deepEqual(wrong('We can pay 60,000 to Priya for the audit log.'), [1, 0, 0, 1, 0], 'a lost negation');
  assert.deepEqual(wrong("We can't pay 16,000 to Priya for the audit log."), [1, 0, 1, 0, 0], 'a wrong number');
  assert.deepEqual(wrong("We can't pay 60,000 to Maria for the audit log."), [1, 1, 0, 0, 0], 'a wrong name');
  assert.deepEqual(wrong("We can't pay 60,000 to Priya for the order log."), [1, 0, 0, 0, 1], 'a wrong term');
  assert.deepEqual(wrong(''), [10, 1, 1, 1, 1], 'nothing recognized');
  assert.deepEqual(wrong("We can't pay 60,000 to Priya for the audit log. Thank you."), [2, 0, 0, 0, 0], 'invented words');
  assert.deepEqual(wrong("We can't pay 60,000 to Priya for the audit log. Thank", { openEnd: true }), [0, 0, 0, 0, 0], 'a cut word');
  assert.deepEqual(words('Hoà 4.200 $4,200 2,5% 3:30 quý thuý don’t 503.'), ['hòa', '4200', '4200', 'dollars', '2.5', '%', '3', '30', 'quý', 'thúy', "don't", '503']);

  assert.deepEqual(words('trước 06h, lúc 09.15, 3h30, 0.5'), ['trước', '6', 'giờ', 'lúc', '9.15', '3h30', '0.5']);
  const r = (start, end, final, text, at = end) => ({ start, end, final, text, at });
  assert.equal(finals([r(0, 1, false, 'a'), r(0, 1, true, 'b'), r(1, 2, true, 'c')]).broken, 0);
  assert.equal(finals([r(0, 1, true, 'b'), r(0, 1, true, 'c')]).broken, 1, 'a second final');
  assert.equal(finals([r(0, 1, true, 'b'), r(0, 1, false, 'c')]).broken, 1, 'a change after the final');
  const [timing, missing] = latencies([{ start: 1, end: 3 }, { start: 5, end: 6 }], [r(0.8, 2, false, 'a', 2.5), r(0.8, 3.4, true, 'a b', 4)]);
  assert.deepEqual([timing.first, timing.final, missing.final], [1.5, 1, NaN]);

  assert.deepEqual([1, 2, 3].map((b) => blockOrder(b)[0]), [TIED[0], TIED[2], TIED[0]]);
  const good = { first: 2, final: 2, missing: 0, lag: 2, drain: 10 };
  /** Nine blocks where each engine breaks the given limit in the given blocks. */
  const under = (...breaks) => Array.from({ length: FALLBACK_BLOCKS }, (_, b) => Object.fromEntries(TIED.map((n, i) => {
    const [limit, from, to] = breaks[i] ?? [];
    return [n, b >= from && b < to ? { ...good, [limit]: 99 } : good];
  })));
  assert.equal(orderUnderLoad(under()), TIED[0], 'a value at the limit keeps it');
  assert.equal(orderUnderLoad(under(['final', 0, 5])), TIED[0], 'five blocks are too few');
  for (const limit of Object.keys(TIMING_LIMITS)) assert.equal(orderUnderLoad(under([limit, 0, 6])), TIED[1], limit);
  assert.equal(orderUnderLoad(under(['final', 0, 9], ['final', 0, 9])), TIED[0], 'the load stops both');
  assert.equal(orderUnderLoad(under(['final', 0, 9], ['final', 5, 9])), TIED[0], 'the next one keeps it in only five');
  assert.equal(orderUnderLoad(under(['final', 0, 9], ['lag', 0, 9])), TIED[2], 'the next one loses too');
  const mixed = under(['final', 0, 3]).map((b, i) => (i < 6 && i >= 3 ? { ...b, [TIED[0]]: { ...good, lag: 99 } } : b));
  assert.equal(orderUnderLoad(mixed), TIED[0], 'two limits do not add up');

  const tree = new Map([['1', { parent: '0', command: '/sbin/launchd' }], ['2', { parent: '1', command: 'cargo test -p turnlilt-core' }],
    ['3', { parent: '2', command: 'rustc' }], ['4', { parent: '1', command: 'rustc' }],
    ['5', { parent: '1', command: '/x/com.apple.Virtualization.VirtualMachine.xpc/y' }]]);
  assert.deepEqual([...tree.keys()].map((pid) => kindOf(pid, tree)), ['other', 'turnlilt', 'turnlilt', 'other', 'machines']);
  console.log('ok');
}

const [command, ...args] = process.argv.slice(2);
const commands = {
  setup,
  samples: () => {
    const { clips: made, sha256: hash } = makeSamples(TEXTS, AUDIO);
    console.log(`${made.length} recordings, ${Math.round(sum(made, (c) => c.seconds) / 60)} min, SHA-256 ${hash}`);
  },
  accuracy: () => accuracy(args[0]),
  vocabulary: () => withVocabulary(args[0]),
  live: () => live(args[0], Number(args[1])),
  memory: () => measureMemory(args[0]),
  'when-quiet': () => whenQuiet(...args),
  fallback: () => {
    stopOnSignal();
    return fallback(args[0]);
  },
  score: () => score(args[0]),
  clean: () => args.forEach((n) => rmSync(modelPath(engines[n]))),
  'self-test': selfTest,
};
if (!Object.hasOwn(commands, command)) {
  console.error(`usage: node compare-engines.mjs ${Object.keys(commands).join(' | ')}`);
  process.exit(2);
}
await commands[command]();
