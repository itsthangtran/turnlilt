#!/usr/bin/env node
// Shows that the generated event orders of the session coordinator can fail. Each patch in
// core/mutations/ breaks one rule. The test must then report the property that the patch names.
// It also compares core/mutations/README.md with the design model, so that no action, property,
// fault or reachability claim is left without code and a test.
// Works on a copy under target/. Never edits the working tree.
//
//   node scripts/check-mutations.mjs                 check the map, then every patch
//   node scripts/check-mutations.mjs --map           check only the map. Needs no Rust.
//   node scripts/check-mutations.mjs <name>...       check these patches and print their shortest failing steps
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const PATCHES = join(ROOT, 'core', 'mutations');
const SESSION = 'core/crates/turnlilt-core/src/session';
const WORK = join(ROOT, 'target', 'mutations');
const COPY = join(WORK, 'source');
const TEST = 'session::tests::orders::generated_orders_keep_every_property';

const read = (path) => readFileSync(join(ROOT, path), 'utf8');
const names = (text, pattern) => [...text.matchAll(pattern)].map((m) => m[1]);

/** The part of `text` from `start` to the next match of `end`. Fails if either is missing. */
function between(text, start, end, what) {
  const from = text.search(start);
  const length = from < 0 ? -1 : text.slice(from).search(end);
  if (length < 0) throw new Error(`${what} was not found`);
  return text.slice(from, from + length);
}

/** Fails closed: a pattern that finds nothing means that a file changed its form. */
function some(list, what) {
  if (list.length === 0) throw new Error(`no ${what} found`);
  return list;
}

function loadPatches() {
  const files = readdirSync(PATCHES).filter((file) => file.endsWith('.patch')).sort();
  return some(files, 'patch').map((file) => {
    const text = readFileSync(join(PATCHES, file), 'utf8');
    const property = /^Property: (\w+)\n\S/.exec(text)?.[1];
    if (!property) throw new Error(`${file} must begin with "Property: <name>" and a line that says what it breaks`);
    const paths = names(text, /^\+\+\+ b\/(\S+)$/gm);
    if (paths.length === 0 || paths.some((path) => !path.startsWith(`${SESSION}/`) || path.includes('/tests'))) {
      throw new Error(`${file} may change only the coordinator in ${SESSION}, never its tests`);
    }
    return { name: file.replace(/\.patch$/, ''), file: join(PATCHES, file), property, paths };
  });
}

/** Everything in the model without a counterpart here, and everything here that proves nothing. */
function mapProblems(patches) {
  const model = read('formal/SessionLifecycle.tla');
  const formal = read('scripts/check-formal.mjs');
  const map = read('core/mutations/README.md');
  const properties = read(`${SESSION}/tests/properties.rs`);
  const reached = read(`${SESSION}/tests/reachability.rs`);
  const code = ['coordinator.rs', 'tests.rs'].map((file) => read(`${SESSION}/${file}`)).join('\n');

  // Every definition that Next uses is an action.
  const defined = new Set(names(model, /^([A-Z]\w+)(?:\([\w, ]+\))? ==/gm));
  const next = between(model, /^Next ==/m, /\n\n/, 'Next in the model').replace('Next ==', '');
  const actions = some(names(next, /\b([A-Z]\w+)\b/g).filter((name) => defined.has(name) && name !== 'Sessions'), 'model action');
  const modelProperties = ['INVARIANTS', 'TEMPORAL'].flatMap((list) => (
    some(names(between(formal, new RegExp(`^const ${list} = `, 'm'), /\];/, list), /'(\w+)'/g), list)));
  const faults = some(names(between(formal, /^const FAULTS = \{/m, /^\};/m, 'FAULTS'), /^ {2}(\w+): \[/gm), 'model fault');
  const claims = some(names(model, /^(Never\w+) ==/gm), 'reachability claim');
  const checked = ['SAFETY', 'LIVENESS'].flatMap((list) => (
    some(names(between(properties, new RegExp(`^pub const ${list}`, 'm'), /^\];/m, list), /"(\w+)"/g), list)));

  const firstColumn = map.split('\n').filter((line) => line.startsWith('| ')).map((line) => line.split('|')[1]).join('\n');
  const listed = new Set(names(firstColumn, /`(\w+)`/g));
  const mentioned = new Set(names(map, /`(\w+)`/g));
  const patched = new Set(patches.map((patch) => patch.name));
  const broken = [...new Set(patches.map((patch) => patch.property))];
  const problems = [];
  const each = (list, holds, problem) => new Set(list).forEach((name) => { if (!holds(name)) problems.push(`${name}: ${problem}`); });
  each(actions, (name) => listed.has(name), 'action of the model without a row in core/mutations/README.md');
  each([...modelProperties, ...checked], (name) => listed.has(name), 'property without a row in core/mutations/README.md');
  each(modelProperties, (name) => name === 'TypeOK' || checked.includes(name), 'property of the model that no test checks');
  each(faults, (name) => patched.has(name), 'fault of the model without a patch in core/mutations');
  each(claims, (name) => reached.includes(`"${name}"`), 'claim of the model that the generated orders do not count');
  each(checked, (name) => broken.includes(name), 'checked property that no patch breaks');
  each(broken, (name) => checked.includes(name), 'named by a patch, but not a checked property');
  each(patched, (name) => mentioned.has(name), 'patch that core/mutations/README.md does not list');
  each(names(map, /`(\w+)\(\)`/g), (name) => new RegExp(`fn ${name}\\b`).test(code), 'function in the map that does not exist');
  return {
    problems,
    summary: `${actions.length} actions, ${checked.length} properties, ${faults.length} model faults, ${claims.length} claims`,
  };
}

function run(command, args, options) {
  const result = spawnSync(command, args, { encoding: 'utf8', maxBuffer: 1 << 26, ...options });
  if (result.error) throw new Error(`${command} does not run: ${result.error.message}`);
  return { status: result.status, out: `${result.stdout}${result.stderr}` };
}

function copySources() {
  rmSync(COPY, { recursive: true, force: true });
  mkdirSync(COPY, { recursive: true });
  const members = some(names(between(read('Cargo.toml'), /^members = \[/m, /\]/, 'members in Cargo.toml'), /"([^"]+)"/g), 'workspace member');
  for (const path of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', ...members]) {
    // Without the built app.
    cpSync(join(ROOT, path), join(COPY, path), { recursive: true, filter: (file) => basename(file) !== '.build' });
  }
}

/** Runs the generated orders in the copy and checks all properties, or only one. */
function test(property) {
  const env = { ...process.env, CARGO_TARGET_DIR: join(WORK, 'build'), CARGO_TERM_COLOR: 'never', RUST_BACKTRACE: '0' };
  for (const name of ['TURNLILT_SEED', 'TURNLILT_SEEDS', 'TURNLILT_PROPERTY']) delete env[name];
  if (property) env.TURNLILT_PROPERTY = property;
  return run('cargo', ['test', '--locked', '-p', 'turnlilt-core', '--lib', '--', '--exact', TEST], { cwd: COPY, env });
}

const passed = ({ status, out }) => status === 0 && /\b1 passed\b/.test(out);

/** Null when the test failed for the named property, else the reason. */
function notCaught(result, property) {
  if (passed(result)) return `survived, but ${property} must fail`;
  if (/could not compile/.test(result.out)) return 'the patched code does not compile';
  const violated = /^violated (\w+) with TURNLILT_SEED=\d+$/m.exec(result.out)?.[1];
  if (violated === property) return null;
  return violated ? `failed for ${violated}, not ${property}` : 'the test failed without naming a property';
}

function check(patch) {
  // Outside a repository, git apply cannot skip a path without saying so.
  const env = { ...process.env, GIT_CEILING_DIRECTORIES: WORK };
  const applied = run('git', ['apply', patch.file], { cwd: COPY, env });
  try {
    if (applied.status !== 0) return { problem: 'the patch no longer applies. Plant the same fault in the current code.', out: applied.out };
    if (patch.paths.every((path) => read(path) === readFileSync(join(COPY, path), 'utf8'))) {
      return { problem: 'the patch changed nothing', out: applied.out };
    }
    const result = test(patch.property);
    return { problem: notCaught(result, patch.property), out: result.out };
  } finally {
    // A fresh write, so that cargo sees the change by its time.
    for (const path of patch.paths) writeFileSync(join(COPY, path), read(path));
  }
}

/** The violation and its steps, or everything if there is none. */
const failingSteps = (out) => {
  const at = out.search(/^violated /m);
  return at < 0 ? out.trimEnd() : out.slice(at).split('\n').slice(0, 4).join('\n');
};

let failed = false;
try {
  const wanted = process.argv.slice(2);
  const mapOnly = wanted.length === 1 && wanted[0] === '--map';
  if (!mapOnly && wanted.some((name) => name.startsWith('-'))) {
    throw new Error('usage: node scripts/check-mutations.mjs [--map | <patch name>...]');
  }
  const patches = loadPatches();
  const named = wanted.length > 0 && !mapOnly;
  const unknown = named ? wanted.filter((name) => !patches.some((patch) => patch.name === name)) : [];
  if (unknown.length > 0) throw new Error(`no patch is called ${unknown.join(' or ')}. Use one of: ${patches.map((p) => p.name).join(', ')}`);
  const chosen = named ? patches.filter((patch) => wanted.includes(patch.name)) : patches;

  if (!named) {
    const { problems, summary } = mapProblems(patches);
    problems.forEach((problem) => console.log(`FAIL ${problem}`));
    failed = problems.length > 0;
    if (!failed) console.log(`ok   map: ${summary}`);
  }
  if (!mapOnly) {
    const started = Date.now();
    copySources();
    const usual = test();
    if (!passed(usual)) throw new Error(`the unchanged code must pass first\n${usual.out}`);
    let missed = 0;
    for (const patch of chosen) {
      const { problem, out } = check(patch);
      console.log(`${problem ? 'FAIL' : 'ok  '} ${patch.name.padEnd(28)} ${problem ?? patch.property}`);
      if (problem || named) console.log(failingSteps(out));
      missed += problem ? 1 : 0;
    }
    failed ||= missed > 0;
    console.log(`\n${chosen.length - missed} of ${chosen.length} planted faults caught in ${((Date.now() - started) / 1000).toFixed(0)}s`);
  }
} catch (err) {
  failed = true;
  console.log(`FAIL ${err.message}`);
}
process.exit(failed ? 1 : 0);
