// Shows that the caption helper reads its model from the mapped file and copies no weight into memory
// of its own. It needs no real model: it loads a made-up one that has the tensors of Gemma 4 with a
// few layers and only zeros, which take no space on the disk, and reads the memory of the helper.
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { closeSync, ftruncateSync, mkdtempSync, openSync, rmSync, writeSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

const MB = 1e6;
// The first load of a new helper took up to 45 s on an M1 Max. As long as LOAD_LIMIT in worker.rs.
const PATIENCE = 300_000;
const READING = 60_000;

// Two layers are the fewest that llama.cpp takes. The layers and each of the two tables have more than
// 100 MB, so that the limits below notice a copy of any of them.
const LAYERS = 2;
const WORDS = 65536;
const WIDTH = 1024;
const HEAD = 64;
const LAYER_WIDTH = 2048;
const FORWARD = 8192;
const F32 = { id: 0, bytes: 4 };
const F16 = { id: 1, bytes: 2 };

const TENSORS = [
  ['token_embd.weight', F16, WIDTH, WORDS],
  ['per_layer_token_embd.weight', F16, LAYER_WIDTH * LAYERS, WORDS],
  ['per_layer_model_proj.weight', F16, WIDTH, LAYER_WIDTH * LAYERS],
  ['per_layer_proj_norm.weight', F32, LAYER_WIDTH],
  ['output_norm.weight', F32, WIDTH],
  ['rope_freqs.weight', F32, HEAD / 2],
  ...Array.from({ length: LAYERS }, (_, layer) => [
    ['attn_norm', F32, WIDTH], ['attn_q', F16, WIDTH, HEAD], ['attn_k', F16, WIDTH, HEAD], ['attn_v', F16, WIDTH, HEAD],
    ['attn_output', F16, HEAD, WIDTH], ['attn_q_norm', F32, HEAD], ['attn_k_norm', F32, HEAD], ['post_attention_norm', F32, WIDTH],
    ['ffn_norm', F32, WIDTH], ['ffn_gate', F16, WIDTH, FORWARD], ['ffn_up', F16, WIDTH, FORWARD], ['ffn_down', F16, FORWARD, WIDTH],
    ['post_ffw_norm', F32, WIDTH], ['inp_gate', F16, WIDTH, LAYER_WIDTH], ['proj', F16, LAYER_WIDTH, WIDTH], ['post_norm', F32, WIDTH],
  ].map(([name, ...rest]) => [`blk.${layer}.${name}.weight`, ...rest])).flat(),
];
const size = ([, type, ...shape]) => shape.reduce((product, n) => product * n, type.bytes);
const total = (tensors) => tensors.reduce((sum, tensor) => sum + size(tensor), 0);
const WORD_TABLE = size(TENSORS[0]);
/** Read a few rows at a time. */
const TABLE = size(TENSORS[1]);
const IN_LAYERS = total(TENSORS.filter(([name]) => name.startsWith('blk.')));
/** Read by the GPU for every word, so these pages stay in memory, but as pages of the file. */
const WEIGHTS = total(TENSORS) - TABLE;
// What the helper takes besides the model: its cache and the buffers of the GPU. It was 57 to 61 MB.
const USUAL = 61 * MB;
const MOST_OWN = 120 * MB;
// The resident size also counts its code and the libraries.
const MOST_RESIDENT = WEIGHTS + 200 * MB;

/** Writes the GGUF header. The weights after it are a hole in the file, which reads as zeros. */
function writeModel(file) {
  const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
  const u64 = (n) => { const b = Buffer.alloc(8); b.writeBigUInt64LE(BigInt(n)); return b; };
  const f32 = (n) => { const b = Buffer.alloc(4); b.writeFloatLE(n); return b; };
  const text = (s) => Buffer.concat([u64(Buffer.byteLength(s)), Buffer.from(s)]);
  const number = (key, n) => [text(key), u32(4), u32(n)];
  const values = [
    [text('general.architecture'), u32(8), text('gemma4')],
    [text('tokenizer.ggml.model'), u32(8), text('none')],
    [text('gemma4.attention.layer_norm_rms_epsilon'), u32(6), f32(1e-6)],
    [text('gemma4.attention.sliding_window_pattern'), u32(9), u32(7), u64(LAYERS), Buffer.from([1, 0])],
    ...Object.entries({
      vocab_size: WORDS, block_count: LAYERS, context_length: 131072, embedding_length: WIDTH, feed_forward_length: FORWARD,
      embedding_length_per_layer_input: LAYER_WIDTH, 'attention.head_count': 1, 'attention.head_count_kv': 1,
      'attention.key_length': HEAD, 'attention.value_length': HEAD, 'attention.key_length_swa': HEAD,
      'attention.value_length_swa': HEAD, 'attention.sliding_window': 512, 'rope.dimension_count': HEAD,
      'rope.dimension_count_swa': HEAD,
    }).map(([key, n]) => number(`gemma4.${key}`, n)),
  ];
  const aligned = (n) => Math.ceil(n / 32) * 32;
  let offset = 0;
  const tensors = TENSORS.flatMap((tensor) => {
    const [name, type, ...shape] = tensor;
    const entry = [text(name), u32(shape.length), ...shape.map(u64), u32(type.id), u64(offset)];
    offset += aligned(size(tensor));
    return entry;
  });
  const header = Buffer.concat([Buffer.from('GGUF'), u32(3), u64(TENSORS.length), u64(values.length), ...values.flat(), ...tensors]);
  const out = openSync(file, 'wx');
  try {
    writeSync(out, header);
    ftruncateSync(out, aligned(header.length) + offset);
  } finally {
    closeSync(out);
  }
}

/** What is wrong with the memory of a helper that has loaded the made-up model. In bytes. */
export function memoryProblems({ footprint, resident }) {
  const mb = (n) => `${Math.round(n / MB)} MB`;
  // The footprint leaves mapped pages of a file out, so weights show in it only as a copy.
  if (!(footprint > 0 && footprint < MOST_OWN)) return [`has ${mb(footprint)} of its own, expected less than ${mb(MOST_OWN)}: it copies the model into memory`];
  // The resident size counts them, so it shows a table that is read as a whole.
  if (!(resident > 0 && resident < MOST_RESIDENT)) return [`has ${mb(resident)} in memory, expected less than ${mb(MOST_RESIDENT)}: it reads the whole table of the layers`];
  return [];
}

/** Each plant must be reported, or the check is not detecting anything. */
export const memoryPlants = [
  ...[WORD_TABLE, TABLE, IN_LAYERS, WEIGHTS].map((copied) => ({ footprint: USUAL + copied, resident: WEIGHTS })),
  { footprint: USUAL, resident: WEIGHTS + TABLE }, { footprint: 0, resident: 0 }, { footprint: NaN, resident: NaN },
];
export const memoryClean = { footprint: USUAL, resident: WEIGHTS + 110 * MB };

/** Waits for the empty answer that says the model is loaded. It can come in pieces. */
const loaded = (output) => new Promise((resolve) => {
  let got = Buffer.alloc(0);
  output.on('data', (data) => {
    got = Buffer.concat([got, data]);
    if (got.length >= 5) resolve(got.equals(Buffer.from([1, 0, 0, 0, 0])) ? null : 'sent something else');
  });
});

/** Starts the helper with the made-up model and reads its memory once it has loaded. */
export async function inspectMemory(helper) {
  const folder = mkdtempSync(path.join(tmpdir(), 'turnlilt-caption-memory-'));
  let child;
  try {
    const model = path.join(folder, 'translate.gguf');
    writeModel(model);
    child = spawn(helper, [model], { env: {}, stdio: ['pipe', 'pipe', 'ignore'] });
    const ended = once(child, 'exit').then(([code, signal]) => `ended with ${signal ?? code}`);
    const late = new Promise((resolve) => { setTimeout(resolve, PATIENCE, 'did not answer').unref(); });
    const problem = await Promise.race([loaded(child.stdout), ended, late]);
    if (problem) return { problems: [`did not load the made-up model: it ${problem}`] };
    const read = (command, ...args) => execFileSync(command, [...args, String(child.pid)], { encoding: 'utf8', timeout: READING });
    const footprint = Number(/phys_footprint: (\d+) B/.exec(read('/usr/bin/footprint', '-f', 'bytes', '-p'))?.[1]);
    const resident = Number(read('/bin/ps', '-o', 'rss=', '-p')) * 1024;
    return { footprint, resident, problems: memoryProblems({ footprint, resident }) };
  } finally {
    child?.kill('SIGKILL');
    rmSync(folder, { recursive: true, force: true });
  }
}
