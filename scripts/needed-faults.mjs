// Which planted faults a change touches (docs/verification.md, "Which faults a change needs"). The merge
// gate asks it twice: from main to the head commit, which faults a merge needs, and from the commit of
// earlier evidence to the head commit, which of its results no longer count.
//
// It only reads text and JSON of the commits, and never runs their code. A file that no rule here names
// touches every fault, so forgetting one costs time and not a check.

const VERIFY = 'apps/macos/Verify';
const PATCHES = `${VERIFY}/patches`;
const JOURNEYS = `${VERIFY}/journeys.mjs`;
const FAULT_LIST = `${VERIFY}/faults.json`;
const SUITE_LIST = `${VERIFY}/suites.json`;

// No build, suite or journey of a planted fault reads these. Name each script: a new one may be read.
const UNRELATED = [
  /^(?:docs|plans|formal|experiments|core\/mutations|\.claude|\.github)\//,
  /^(?:AGENTS|CLAUDE|README)\.md$/,
  /^scripts\/(?:check-core-dependencies|check-formal|check-mutations|check-repository-rules|design-snapshot|merge-gate|needed-faults|night)\.mjs$/,
  /^apps\/macos\/Verify\/(?:self-test\.mjs|ci-commands\.txt)$/, // for self-test and a complete run only
];
/** What the made-up meeting says. The journeys expect these words at these times. */
const SAMPLE_MEETING = /^apps\/turnlilt\/src\/sample(?:_\w+)?\.rs$/;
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
 * What decides the faults of one commit. `read` returns the text of a file. `patchHeads` has the lines of
 * the patches that name a file, as [patch file, line].
 */
export function readFaults(read, patchHeads) {
  const suites = parseList(SUITE_LIST, read(SUITE_LIST));
  const { journeys, rest } = splitJourneys(read(JOURNEYS));
  const broken = new Map();
  for (const [patch, line] of patchHeads) {
    const file = /^(?:--- a|\+\+\+ b)\/(\S+)$/.exec(line)?.[1];
    if (file) broken.set(patch, (broken.get(patch) ?? new Set()).add(file));
  }
  const faults = new Map(Object.entries(parseList(FAULT_LIST, read(FAULT_LIST))).map(([id, fault]) => {
    const patch = `${PATCHES}/${fault?.patch ?? id}.patch`;
    const known = fault?.suite ? Array.isArray(suites[fault.suite]?.tests) : journeys.has(fault?.journey);
    if (!/^[a-z0-9][a-z0-9-]*$/.test(id) || !known || typeof fault.check !== 'string' || !broken.has(patch)) {
      throw new Unreadable(`${FAULT_LIST}, ${id}`);
    }
    return [id, { ...fault, patch, breaks: broken.get(patch) }];
  }));
  return { faults, journeys, rest, suites };
}

const inside = (file, folder) => file === folder || file.startsWith(`${folder}/`);
const entryOf = (fault) => fault && JSON.stringify([fault.suite, fault.journey, fault.check, fault.patch, fault.stale]);

/** The faults of `after` that these changed files touch. `before` is null when its list cannot be read. */
export function touchedFaults(changed, before, after) {
  const ids = [...after.faults.keys()];
  const where = (test) => ids.filter((id) => test(after.faults.get(id), id));

  const touchedBy = (file) => {
    if (UNRELATED.some((pattern) => pattern.test(file))) return [];
    if (inside(file, PATCHES)) return where((fault) => fault.patch === file);
    if (file === FAULT_LIST && before) return where((fault, id) => entryOf(before.faults.get(id)) !== entryOf(fault));
    if (file === JOURNEYS && before) {
      return where(({ journey }) => journey
        && (before.rest !== after.rest || before.journeys.get(journey) !== after.journeys.get(journey)));
    }
    const suites = Object.keys(after.suites).filter((id) => after.suites[id].tests?.some((tests) => inside(file, tests)));
    const isScript = suites.some((id) => after.suites[id].tests.includes(file));
    if (!suites.length || !(isScript || SOURCE.test(file))) return ids;
    return where(({ suite, journey }) => suites.includes(suite) || (journey && SAMPLE_MEETING.test(file)));
  };

  const touched = new Set(changed.flatMap(touchedBy));
  for (const id of where(({ breaks }) => changed.some((file) => breaks.has(file)))) touched.add(id);
  return ids.filter((id) => touched.has(id));
}

/** The same for two commits. `git` runs Git with these arguments and returns its output. */
export function faultsBetween(git) {
  const read = (commit) => {
    const heads = git(['grep', '-E', '^(--- a|[+]{3} b)/', commit, '--', PATCHES]).split('\n').filter(Boolean)
      .map((line) => line.split(':').slice(1)).map(([patch, ...text]) => [patch, text.join(':')]);
    return readFaults((file) => git(['show', `${commit}:${file}`]), heads);
  };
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
      if (changed.includes(JOURNEYS) || changed.includes(FAULT_LIST)) {
        try {
          before = at(from);
        } catch {
          // A commit from before the list. These two files then touch every fault.
        }
      }
      return touchedFaults(changed, before, at(to));
    },
  };
}
