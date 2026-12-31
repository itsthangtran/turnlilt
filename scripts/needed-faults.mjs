// Which planted faults a change touches (docs/verification.md, "Which faults a change needs"). The merge
// gate asks it twice: from main to the head commit, which faults a merge needs, and from the commit of
// earlier evidence to the head commit, which of its results no longer count.
//
// It only reads text and JSON of the commits, and never runs their code. Shared code needs a sample: the
// fastest fault of every suite and journey, which proves that each can still fail. The other faults then
// run at night. A file that no rule here names needs the sample too, and the gate names the file.
//
//   node scripts/needed-faults.mjs times <manifest>   take the times for the sample from a full round
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const VERIFY = 'apps/macos/Verify';
const PATCHES = `${VERIFY}/patches`;
const JOURNEYS = `${VERIFY}/journeys.mjs`;
const FAULT_LIST = `${VERIFY}/faults.json`;
const SUITE_LIST = `${VERIFY}/suites.json`;
const TIMES = `${VERIFY}/fault-times.json`;

/** The one issue with the result of the last night run. night.mjs writes this line, and the gate reads it. */
export const NIGHT_TITLE = 'Night run: planted faults on main';
export const nightLine = ({ commit, failed, missed, left }) =>
  `Commit ${commit}: ${failed || missed.length ? 'failed' : 'passed'}, missed: ${missed.join(' ') || 'none'}, not run: ${left}`;
export function readNightLine(text) {
  const [, commit, outcome, missed, left] = /^Commit ([0-9a-f]{40}): (passed|failed), missed: ([a-z0-9 -]+), not run: (\d+)\r?$/m.exec(text ?? '') ?? [];
  return commit && { commit, failed: outcome === 'failed', missed: missed === 'none' ? [] : missed.split(' '), left: Number(left) };
}

// No build, suite or journey of a planted fault reads these. Name each script: a new one may be read.
const UNRELATED = [
  /^(?:docs|plans|formal|experiments|core\/mutations|\.claude|\.github)\//,
  /^(?:AGENTS|CLAUDE|README)\.md$/,
  /^scripts\/(?:check-core-dependencies|check-formal|check-mutations|check-repository-rules|design-snapshot|merge-gate|needed-faults|night)\.mjs$/,
  /^apps\/macos\/Verify\/(?:self-test\.mjs|ci-commands\.txt|fault-times\.json)$/, // for self-test, a complete run and the sample
];
/** How a fault is planted, built and judged. A mistake here can call any fault caught, so every fault runs. */
const MECHANISM = /^apps\/macos\/(?:scripts\/verify\.sh|Verify\/(?:verify|checkout|suites|faults)\.mjs)$/;
/** What only the journeys use. The sample meeting is what they expect to hear, at the times they expect it. */
const FOR_JOURNEYS = [
  /^apps\/macos\/Verify\/(?:[^/]+\.swift|Info\.plist|(?:drive|screenshot|pointer)\.mjs)$/,
  /^apps\/turnlilt\/src\/sample(?:_\w+)?\.rs$/,
];
/** What both use, besides the files of a crate that are not its source. */
const SHARED = /^(?:Cargo\.(?:toml|lock)|rust-toolchain\.toml|scripts\/fetch-models\.mjs|apps\/macos\/Verify\/(?:processes|machine)\.mjs)$/;
/** Source of one crate. Any other file of a crate can change how everything is built. */
const SOURCE = /(?:^|\/)(?!build\.rs$)[^/]+\.(?:rs|cpp|md)$/;

export class Unreadable extends Error {}

/** The journeys by name, and the rest of the file. Text that is not surely in one journey is in the rest. */
function splitJourneys(text) {
  const start = text.indexOf('\nexport const JOURNEYS = {\n');
  const end = text.indexOf('\n};\n', start);
  if (start < 0 || end < 0) throw new Unreadable(JOURNEYS);
  const journeys = new Map();
  const left = text.slice(start, end + 1).replace(/^ {2}'?([a-z][a-z0-9-]*)'?: \{\n[^]*?^ {2}\},\n/gm, (entry, id) => {
    journeys.set(id, (journeys.get(id) ?? '') + entry);
    return '';
  });
  return { journeys, rest: text.slice(0, start) + left + text.slice(end + 1) };
}

function parseList(file, text) {
  try {
    const list = JSON.parse(text);
    if (list && typeof list === 'object' && !Array.isArray(list)) return list;
  } catch {
    // Handled like a list of another shape.
  }
  throw new Unreadable(file);
}

/**
 * The fastest fault of every suite and journey, and of every check that ends a suite. A fault without a
 * time is slower than any other, so a new one is in the sample only if nothing else covers its target.
 */
function chooseSample(faults, times) {
  const seconds = (id) => (Object.hasOwn(times, id) ? times[id] : Infinity);
  const fastest = new Map();
  for (const [id, { suite, journey, check }] of faults) {
    for (const key of suite ? [`suite ${suite}`, `check ${check}`] : [`journey ${journey}`]) {
      if (!fastest.has(key) || seconds(id) < seconds(fastest.get(key))) fastest.set(key, id);
    }
  }
  return new Set(fastest.values());
}

/**
 * What decides the faults of one commit. `read` returns the text of a file. `patchHeads` has the lines of
 * the patches that name a file or add a function, as [patch file, line], and `functions` the lines of the
 * crates that begin one, as [file, line].
 */
export function readFaults(read, patchHeads, functions) {
  const suites = parseList(SUITE_LIST, read(SUITE_LIST));
  const { journeys, rest } = splitJourneys(read(JOURNEYS));
  const { seconds } = parseList(TIMES, read(TIMES));
  if (!seconds || !Object.values(seconds).every(Number.isFinite)) throw new Unreadable(TIMES);
  const nameOf = (line) => /\bfn ([a-z0-9_]+)\(/.exec(line)?.[1];
  const [broken, planted, places] = [new Map(), new Set(), new Map()];
  for (const [patch, line] of patchHeads) {
    const file = /^(?:--- a|\+\+\+ b)\/(\S+)$/.exec(line)?.[1];
    if (file) broken.set(patch, (broken.get(patch) ?? new Set()).add(file));
    else planted.add(`${patch} ${nameOf(line)}`);
  }
  for (const [file, line] of functions) places.set(nameOf(line), [...places.get(nameOf(line)) ?? [], file]);
  /** The files that can hold the test a fault names. Null if there is no such test. */
  const testFiles = ({ suite, check, test }, patch) => {
    if (check !== 'none-failed' || !suite) return test === undefined ? [] : null;
    if (typeof test !== 'string' || !/^[a-z0-9_]+(?:::[a-z0-9_]+)*$/.test(test)) return null;
    const name = test.split('::').at(-1);
    const files = (places.get(name) ?? []).filter((file) => suites[suite].tests.some((tests) => inside(file, tests)));
    return files.length || planted.has(`${patch} ${name}`) ? files : null;
  };
  const faults = new Map(Object.entries(parseList(FAULT_LIST, read(FAULT_LIST))).map(([id, fault]) => {
    const patch = `${PATCHES}/${fault?.patch ?? id}.patch`;
    const known = fault?.suite ? Array.isArray(suites[fault.suite]?.tests) : journeys.has(fault?.journey);
    if (!/^[a-z0-9][a-z0-9-]*$/.test(id) || !known || typeof fault.check !== 'string' || !broken.has(patch)) {
      throw new Unreadable(`${FAULT_LIST}, ${id}`);
    }
    const files = testFiles(fault, patch);
    if (!files) throw new Unreadable(`${FAULT_LIST}, ${id}: a fault with the check none-failed of a suite names a test that is there, and no other fault does`);
    return [id, { ...fault, patch, breaks: broken.get(patch), testFiles: files }];
  }));
  return { faults, journeys, rest, suites, sample: chooseSample(faults, seconds) };
}

const inside = (file, folder) => file === folder || file.startsWith(`${folder}/`);
const entryOf = (fault) => fault && JSON.stringify([fault.suite, fault.journey, fault.check, fault.test, fault.patch, fault.stale]);

/**
 * What these changed files touch: the `ids` of the faults of `after`, those of them that are `onlySample`,
 * the files that are `shared` code, and those that no rule names. `before` is null when its lists cannot
 * be read.
 */
export function touchedFaults(changed, before, after) {
  const all = [...after.faults.keys()];
  const where = (test) => all.filter((id) => test(after.faults.get(id), id));
  const touched = new Set(where(({ breaks, testFiles }) => changed.some((file) => breaks.has(file) || testFiles.includes(file))));
  const [sampled, shared, unnamed] = [new Set(), new Set(), new Set()];
  const add = (ids) => { for (const id of ids) touched.add(id); };
  const sample = (test) => { for (const id of where((fault, id) => after.sample.has(id) && test(fault))) sampled.add(id); };
  /** For code that every fault passes through, or every fault of a journey. */
  const addSample = (file, test = () => true) => {
    shared.add(file);
    sample(test);
  };
  const ofJourney = ({ journey }) => Boolean(journey);

  for (const file of changed) {
    if (UNRELATED.some((pattern) => pattern.test(file))) continue;
    const isList = [JOURNEYS, FAULT_LIST, SUITE_LIST].includes(file);
    if (MECHANISM.test(file) || (isList && !before)) {
      shared.add(file);
      add(all);
    } else if (inside(file, PATCHES)) {
      add(where(({ patch }) => patch === file));
    } else if (file === FAULT_LIST) {
      add(where((fault, id) => entryOf(before.faults.get(id)) !== entryOf(fault)));
    } else if (file === SUITE_LIST) {
      add(where(({ suite }) => suite && JSON.stringify(before.suites[suite]) !== JSON.stringify(after.suites[suite])));
    } else if (file === JOURNEYS) {
      add(where(({ journey }) => journey && before.journeys.get(journey) !== after.journeys.get(journey)));
      if (before.rest !== after.rest) addSample(file, ofJourney);
    } else {
      const suites = Object.keys(after.suites).filter((id) => after.suites[id].tests?.some((tests) => inside(file, tests)));
      const isScript = suites.some((id) => after.suites[id].tests.includes(file));
      const isTested = suites.length > 0 && (isScript || SOURCE.test(file));
      // A script is the check itself. Source of a crate can hold what its tests share, so its suites give their sample.
      if (isScript) add(where(({ suite }) => suites.includes(suite)));
      else if (isTested) sample(({ suite }) => suites.includes(suite));
      if (FOR_JOURNEYS.some((pattern) => pattern.test(file))) addSample(file, ofJourney);
      else if (!isTested) {
        addSample(file);
        if (!suites.length && !SHARED.test(file)) unnamed.add(file);
      }
    }
  }
  return {
    ids: all.filter((id) => touched.has(id) || sampled.has(id)), onlySample: all.filter((id) => sampled.has(id) && !touched.has(id)),
    shared: [...shared], unnamed: [...unnamed],
  };
}

/** The same for two commits. `git` runs Git with these arguments and returns its output. */
export function faultsBetween(git) {
  /** The lines of a commit that match, as [file, line]. */
  const search = (commit, pattern, ...files) => git(['grep', '-E', pattern, commit, '--', ...files]).split('\n').filter(Boolean)
    .map((line) => line.split(':').slice(1)).map(([file, ...text]) => [file, text.join(':')]);
  const read = (commit) => readFaults((file) => git(['show', `${commit}:${file}`]),
    search(commit, '^((--- a|[+]{3} b)/|[+][[:space:]]*fn )', PATCHES),
    search(commit, '^[[:space:]]*fn [a-z0-9_]+[(]', 'apps', 'core'));
  const known = new Map();
  const at = (commit) => {
    if (!known.has(commit)) known.set(commit, read(commit));
    return known.get(commit);
  };
  return {
    all: (commit) => at(commit).faults,
    touched(from, to) {
      const changed = git(['diff', '--name-only', '--no-renames', '-z', from, to, '--']).split('\0').filter(Boolean);
      let before = null;
      if ([JOURNEYS, FAULT_LIST, SUITE_LIST].some((file) => changed.includes(file))) {
        try {
          before = at(from);
        } catch {
          // A commit from before the lists. These files then touch every fault.
        }
      }
      return touchedFaults(changed, before, at(to));
    },
  };
}

/** The times of a round that planted every fault. A run of some of them could make a slow fault look fast. */
function writeTimes(file) {
  const { kind, allFaults, outcome, commit, faults } = JSON.parse(readFileSync(file, 'utf8'));
  if (kind !== 'faults' || allFaults !== true || !['pass', 'fail'].includes(outcome)) throw new Error('this is not a finished round of every planted fault');
  const rows = faults.map(({ id, durationMs }) => `    ${JSON.stringify(id)}: ${Math.round(durationMs / 1000)}`);
  writeFileSync(path.join(import.meta.dirname, '..', TIMES), `{\n  "commit": ${JSON.stringify(commit)},\n  "seconds": {\n${rows.join(',\n')}\n  }\n}\n`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) {
  const [command, file, ...rest] = process.argv.slice(2);
  if (command !== 'times' || !file || rest.length) {
    console.error('usage: needed-faults.mjs times <manifest of a full round>');
    process.exit(64);
  }
  writeTimes(file);
}
