#!/usr/bin/env node
// Puts the pinned build inputs of the two model helpers into .tools/: the models of
// core/crates/turnlilt-speech/models.json and core/crates/turnlilt-caption/models.json, and the
// source of llama.cpp that core/crates/turnlilt-caption/engine/llama.json pins. This is a build
// step. The app itself never downloads anything, and no model belongs in Git.
//
//   node scripts/fetch-models.mjs speech                  prints .tools/speech, with speech.gguf and voice.gguf
//   node scripts/fetch-models.mjs caption                 prints .tools/caption, with translate.gguf (5.2 GB)
//   node scripts/fetch-models.mjs speech|caption --into <folder>
//                                                         also copies the models and the licence texts
//                                                         there, for the app bundle, and checks the copies
//   node scripts/fetch-models.mjs caption --into <folder> --licenses-only
//                                                         only the licence texts, for a build without the model
//   node scripts/fetch-models.mjs llama                   prints the folder of the llama.cpp source
//
// Files that already match their SHA-256 are not fetched again, and a model that another worktree
// of this checkout has is taken from there. Every copy is a clone where the disk can make one, so it
// takes no space.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { constants, copyFileSync, cpSync, createReadStream, createWriteStream, existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const TOOLS = join(ROOT, '.tools');
const CRATES = { speech: 'core/crates/turnlilt-speech', caption: 'core/crates/turnlilt-caption' };
const json = (file) => JSON.parse(readFileSync(join(ROOT, file), 'utf8'));

async function matches(file, model) {
  const hash = createHash('sha256');
  await pipeline(createReadStream(file), hash);
  return hash.digest('hex') === model.sha256;
}

/** Why `from` cannot be cloned to `to`, or `null` if it can. Only for macOS. */
function cannotClone(from, to) {
  const folder = dirname(to);
  if (statSync(from).dev !== statSync(folder).dev) return 'they are on different volumes';
  const type = execFileSync('/bin/df', ['-Y', folder], { encoding: 'utf8' }).split('\n')[1].split(/\s+/)[1];
  return type === 'apfs' ? null : `the volume is ${type}, not apfs`;
}

/** Puts a clone of `from` at `to`, in place of what is there. A full copy only where the disk cannot clone. */
function clone(from, to) {
  rmSync(to, { force: true });
  let reason;
  if (process.platform === 'darwin') {
    // Node copies every byte here, also with COPYFILE_FICLONE.
    reason = cannotClone(from, to);
    if (reason === null) return execFileSync('/bin/cp', ['-c', from, to], { stdio: ['ignore', 'ignore', 'inherit'] });
  } else {
    try {
      return copyFileSync(from, to, constants.COPYFILE_FICLONE_FORCE);
    } catch (error) {
      reason = error.code;
    }
  }
  console.error(`Cannot clone ${from} (${reason}): writing a full copy of ${statSync(from).size} bytes to ${to}`);
  copyFileSync(from, to);
}

/** The folders of the other worktrees of this checkout. None outside Git. */
function otherWorktrees() {
  try {
    const list = execFileSync('git', ['-C', ROOT, 'worktree', 'list', '--porcelain'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    return list.split('\n').filter((line) => line.startsWith('worktree ')).map((line) => line.slice(9)).filter((folder) => resolve(folder) !== resolve(ROOT));
  } catch {
    return [];
  }
}

/** Puts the model at `file`: it is there already, another worktree has it, or it is downloaded. */
async function fetchModel(model, file) {
  if (existsSync(file) && await matches(file, model)) return;
  for (const worktree of otherWorktrees()) {
    const there = join(worktree, relative(ROOT, file));
    if (!existsSync(there) || !await matches(there, model)) continue;
    clone(there, file);
    if (!await matches(file, model)) throw new Error(`${file} does not match its SHA-256`);
    return;
  }
  const response = await fetch(`https://huggingface.co/${model.repo}/resolve/${model.revision}/${model.file}`);
  if (!response.ok) throw new Error(`${model.file}: the server answered ${response.status}`);
  const part = `${file}.part`;
  try {
    await pipeline(Readable.fromWeb(response.body), createWriteStream(part));
    if (!await matches(part, model)) throw new Error(`${model.file} does not match its SHA-256`);
    renameSync(part, file);
  } finally {
    rmSync(part, { force: true });
  }
}

/** The llama.cpp source at exactly the pinned commit. Git checks every file against that commit. */
function fetchLlama() {
  const { repo, revision } = json(`${CRATES.caption}/engine/llama.json`);
  const folder = join(TOOLS, 'llama.cpp');
  const git = (...args) => execFileSync('git', ['-C', folder, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] }).trim();
  const pinned = () => existsSync(join(folder, '.git')) && git('rev-parse', 'HEAD') === revision && git('status', '--porcelain') === '';
  if (!pinned()) {
    rmSync(folder, { recursive: true, force: true });
    mkdirSync(folder, { recursive: true });
    git('init', '--quiet');
    git('fetch', '--quiet', '--depth', '1', repo, revision);
    git('checkout', '--quiet', 'FETCH_HEAD');
    if (!pinned()) throw new Error(`${repo} did not give the commit ${revision}`);
  }
  return folder;
}

const { values: { into, 'licenses-only': licensesOnly }, positionals: [what] } = parseArgs({
  allowPositionals: true,
  options: { into: { type: 'string' }, 'licenses-only': { type: 'boolean' } },
});
if (what === 'llama') {
  console.log(fetchLlama());
} else if (Object.hasOwn(CRATES, what)) {
  const crate = join(ROOT, CRATES[what]);
  const folder = join(TOOLS, what);
  const models = licensesOnly ? [] : Object.entries(json(`${CRATES[what]}/models.json`));
  if (!licensesOnly) mkdirSync(folder, { recursive: true });
  for (const [name, model] of models) await fetchModel(model, join(folder, `${name}.gguf`));
  if (into !== undefined) {
    cpSync(join(crate, 'licenses'), join(into, 'licenses'), { recursive: true });
    for (const [name, model] of models) {
      const copy = join(into, `${name}.gguf`);
      clone(join(folder, `${name}.gguf`), copy);
      if (!await matches(copy, model)) throw new Error(`${copy} does not match its SHA-256`);
    }
  }
  console.log(into ?? folder);
} else {
  console.error('usage: node scripts/fetch-models.mjs speech|caption|llama [--into <folder>] [--licenses-only]');
  process.exit(64);
}
