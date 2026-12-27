// Finds what makes a complete run prove something else than the commit in CI: a file that Git hides, a
// setting from outside the repository, or a macOS job that no longer runs what we repeat.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { capture, must } from './processes.mjs';
import { CI_ENV, SUITES } from './suites.mjs';

const IGNORED_PRODUCTS = /^apps\/(?:macos|turnlilt)\/\.build\/|(?:^|\/)\.DS_Store$/;

/** Why a clean `git status` in `root` does not mean that the files are those of the commit, or null. */
export function hiddenChange(root, inputs) {
  const list = (...args) => must('/usr/bin/git', ['-C', root, 'ls-files', '-z', ...args]).split('\0').filter(Boolean);
  // `H` is a normal file. Lower case means assume-unchanged, and `S` means skip-worktree.
  const marked = list('-v').filter((line) => !line.startsWith('H ')).length;
  if (marked) {
    return `Git hides changes to ${marked} files marked skip-worktree or assume-unchanged; list them with: git ls-files -v | grep -v '^H'`;
  }
  const ignored = list('--others', '--ignored', '--exclude-standard', '--', ...inputs)
    .filter((file) => !IGNORED_PRODUCTS.test(file)).length;
  if (ignored) {
    return `${ignored} ignored files are among the sources; list them with: git ls-files --others --ignored --exclude-standard`;
  }
  // Cargo merges the settings of every parent directory. Only a committed file is part of the proof.
  const tracked = new Set(list('--cached', '--', '.cargo'));
  const directories = [os.homedir()];
  for (let dir = root; !directories.includes(dir); dir = path.dirname(dir)) directories.push(dir);
  const outside = directories.flatMap((dir) => ['config', 'config.toml'].map((name) => path.join(dir, '.cargo', name)))
    .some((file) => fs.existsSync(file) && !tracked.has(path.relative(root, file)));
  return outside ? 'a Cargo configuration outside the commit changes the build; look for .cargo/config.toml in your home and parent directories' : null;
}

/**
 * Makes `copy` hold exactly these files of `root`. Cargo compares file times, so only a file that differs
 * is written, which gives it a new time: Cargo then rebuilds what it is in, and nothing else.
 */
export function restoreCopy(root, files, copy) {
  fs.mkdirSync(copy, { recursive: true });
  const wanted = new Set(files);
  // Not readdir, which follows the link to the speech model.
  for (const file of must('/usr/bin/find', [copy, '!', '-type', 'd', '-print0']).split('\0').filter(Boolean)) {
    if (!wanted.has(path.relative(copy, file))) fs.rmSync(file);
  }
  for (const file of files) {
    const [from, to] = [path.join(root, file), path.join(copy, file)];
    const good = fs.readFileSync(from);
    if (fs.existsSync(to) && good.equals(fs.readFileSync(to))) continue;
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.writeFileSync(to, good, { mode: fs.statSync(from).mode });
  }
}

const indentOf = (line) => line.search(/\S/);

/** The lines of `key` at `indent` and everything below it, or null unless there is exactly one. */
function section(lines, key, indent) {
  const starts = lines.flatMap((line, i) => (indentOf(line) === indent && line.trimStart().startsWith(`${key}:`) ? [i] : []));
  if (starts.length !== 1) return null;
  const length = lines.slice(starts[0] + 1).findIndex((line) => indentOf(line) <= indent);
  return lines.slice(starts[0], length < 0 ? undefined : starts[0] + 1 + length);
}

const COMMAND_KEY = /^\s*(?:- )?(?:env|run|shell|working-directory|defaults):/;
// `key: value` or `- value`, without the YAML forms that could hold a command in one line.
const PLAIN = /^\s*(?:- )?[A-Za-z_-]+:(?: (?![{&*!]|\[\s*\{).*)?$|^\s*- [^\s{[&*!"'?:][^:]*$/;

/** The commands and environment of one job. A line in a form that this does not know is kept too. */
function commands(job) {
  const kept = [];
  for (let i = 1; i < job.length;) {
    const line = job[i];
    const isCommand = COMMAND_KEY.test(line);
    let end = i + 1;
    if (isCommand || /: [|>][-+\d]*$/.test(line)) {
      const column = line.search(/[^\s-]/);
      while (end < job.length && indentOf(job[end]) > column) end += 1;
    }
    if (isCommand || !PLAIN.test(line)) kept.push(...job.slice(i, end));
    i = end;
  }
  return kept;
}

/**
 * What ci.yml runs on a Mac: the environment and defaults of the workflow, and every command and
 * environment of the jobs `core` and `macos-app`. Other jobs, actions and comments are left out.
 */
export function macCommands(workflow) {
  const lines = workflow.split('\n').map((line) => line.trimEnd()).filter((line) => line && !line.trimStart().startsWith('#'));
  const jobs = section(lines, 'jobs', 0) ?? [];
  return [
    ...['env', 'defaults'].flatMap((key) => section(lines, key, 0) ?? [`${key}: not found once`]),
    ...['core', 'macos-app'].flatMap((id) => {
      const job = section(jobs, id, 2);
      return job ? [`${id}:`, ...commands(job)] : [`${id}: not found once`];
    }),
  ].map((line) => `${line}\n`).join('');
}

/** Whether the workflow parses, by the YAML reader that comes with macOS. */
const parses = (workflow) => capture('/usr/bin/ruby', ['-ryaml', '-e', 'YAML.parse(ARGV[0]) or exit 1', workflow]) !== null;

const PINNED = 'apps/macos/Verify/ci-commands.txt';

/** Why a complete run no longer repeats the macOS jobs, or null. `pinned` is the reviewed copy. */
export function ciChange(workflow, pinned) {
  if (!parses(workflow)) return 'ci.yml is not valid YAML, so GitHub runs no job';
  const [now, before] = [macCommands(workflow), pinned].map((text) => text.split('\n'));
  const at = now.findIndex((line, i) => line !== before[i]);
  if (at >= 0 || now.length !== before.length) {
    const line = (now[at] || before[at < 0 ? now.length : at] || 'the end').trim();
    return `ci.yml changed what the jobs core and macos-app run, at "${line}". Check that suites.json and CI_ENV in `
      + `suites.mjs, both in apps/macos/Verify, still repeat it, then update ${PINNED} with: apps/macos/scripts/verify.sh ci-commands`;
  }
  const env = Object.entries(CI_ENV).map(([name, value]) => `  ${name}: ${/^\d+$/.test(value) ? `"${value}"` : value}\n`).join('');
  const expected = [
    `cmd=(${SUITES.core.command.join(' ')})`,
    `run: ${SUITES.build.command.join(' ')} 2>&1 | tee ci-logs/app-build.txt`,
    `${SUITES.capture.command.join(' ')} 2>&1 | tee ci-logs/capture-test.txt`,
    `${SUITES['ring-memory'].command.join(' ')} 2>&1 | tee ci-logs/ring-memory-test.txt`,
    ...['capture-lint', 'speech-lint', 'app-lint'].map((id) => `run: ${SUITES[id].command.join(' ')}`),
    `${SUITES.speech.command.join(' ')} 2>&1 | tee ci-logs/speech-test.txt`,
    `${SUITES.app.command.join(' ')} 2>&1 | tee ci-logs/app-test.txt`,
    ...['app-gate', 'app-program'].map((id) => `run: ${SUITES[id].command.join(' ')} 2>&1 | tee ci-logs/${id}.txt`),
  ];
  const trimmed = before.map((line) => line.trim().replace(/^- /, ''));
  return pinned.startsWith(`env:\n${env}defaults:\n`) && expected.every((line) => trimmed.includes(line)) ? null
    : `suites.json or CI_ENV in suites.mjs, both in apps/macos/Verify, differ from ${PINNED}; make them repeat its commands and environment`;
}
