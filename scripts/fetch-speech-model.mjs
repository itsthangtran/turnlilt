#!/usr/bin/env node
// Puts the pinned speech model and voice detector of core/crates/turnlilt-speech/models.json where
// the replay tool expects them: .tools/speech/speech.gguf and voice.gguf. This is a build step. The
// app itself never downloads anything, and no model belongs in Git.
//
//   node scripts/fetch-speech-model.mjs                  prints the folder
//   node scripts/fetch-speech-model.mjs --into <folder>  also copies the models and the licence texts
//                                                        there, for the app bundle, and checks the copies
//
// Files that already match their SHA-256 are not fetched again.
import { createHash } from 'node:crypto';
import { constants, copyFileSync, cpSync, createReadStream, createWriteStream, existsSync, mkdirSync, readFileSync, renameSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const CRATE = join(ROOT, 'core/crates/turnlilt-speech');
const FOLDER = join(ROOT, '.tools', 'speech');

async function matches(file, model) {
  const hash = createHash('sha256');
  await pipeline(createReadStream(file), hash);
  return hash.digest('hex') === model.sha256;
}

async function fetchModel(model, file) {
  if (existsSync(file) && await matches(file, model)) return;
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

const { into } = parseArgs({ options: { into: { type: 'string' } } }).values;
const models = Object.entries(JSON.parse(readFileSync(join(CRATE, 'models.json'), 'utf8')));
mkdirSync(FOLDER, { recursive: true });
for (const [name, model] of models) await fetchModel(model, join(FOLDER, `${name}.gguf`));
if (into !== undefined) {
  cpSync(join(CRATE, 'licenses'), join(into, 'licenses'), { recursive: true });
  for (const [name, model] of models) {
    const copy = join(into, `${name}.gguf`);
    copyFileSync(join(FOLDER, `${name}.gguf`), copy, constants.COPYFILE_FICLONE);
    if (!await matches(copy, model)) throw new Error(`${copy} does not match its SHA-256`);
  }
}
console.log(into ?? FOLDER);
