// Makes the synthetic recordings. `say` always writes to a file, so nothing is played.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { readSamples, spoken, turns } from './compare-text.mjs';

const RATE = 16000;
const VOICES = {
  en: ['Samantha', 'Daniel', 'Karen', 'Moira', 'Tessa'],
  'en-in': ['Rishi', 'Aman', 'Tara'],
};
const NOISE_SNR_DB = 10;
const LEAD = 0.5; // seconds of silence before speech
const CUT = 0.15; // seconds that Stop removes from the last word

/** Mulberry32, so that noise is the same in every run. */
function random(seed) {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
}

function power(pcm) {
  let sum = 0;
  for (const v of pcm) sum += v * v;
  return sum / pcm.length;
}

/** Pink noise with a mean power of 1 (Paul Kellet's economy filter). */
function pink(length, seed) {
  const next = random(seed);
  const out = new Float32Array(length);
  let b0 = 0;
  let b1 = 0;
  let b2 = 0;
  for (let i = 0; i < length; i++) {
    const white = next() * 2 - 1;
    b0 = 0.99765 * b0 + white * 0.099046;
    b1 = 0.963 * b1 + white * 0.2965164;
    b2 = 0.57 * b2 + white * 1.0526913;
    out[i] = b0 + b1 + b2 + white * 0.1848;
  }
  const scale = 1 / Math.sqrt(power(out));
  return out.map((v) => v * scale);
}

function join(...parts) {
  const out = new Float32Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

const silence = (seconds) => new Float32Array(Math.round(seconds * RATE));
const cutEnd = (pcm) => pcm.slice(0, pcm.length - Math.round(CUT * RATE));
const withoutLastWord = (text) => text.replace(/\s*\S+$/, '');

/** Speech without the quiet edges that `say` adds, so that times refer to speech. */
function say(dir, voice, rate, text) {
  const file = path.join(dir, 'say.wav');
  execFileSync('say', ['-v', voice, '-r', String(rate), '-o', file, `--data-format=LEI16@${RATE}`, text]);
  const wav = readFileSync(file);
  const at = wav.indexOf('data', 12, 'latin1') + 8;
  const pcm = new Float32Array((wav.length - at) >> 1);
  for (let i = 0; i < pcm.length; i++) pcm[i] = wav.readInt16LE(at + i * 2) / 32768;
  const loud = (v) => Math.abs(v) > 0.004;
  if (!pcm.some(loud)) throw new Error(`voice ${voice} gave silence. Is it installed?`);
  return pcm.slice(pcm.findIndex(loud), pcm.findLastIndex(loud) + 1);
}

function wavBytes(pcm) {
  const out = Buffer.alloc(44 + pcm.length * 2);
  out.write('RIFF', 0);
  out.writeUInt32LE(36 + pcm.length * 2, 4);
  out.write('WAVEfmt ', 8);
  out.writeUInt32LE(16, 16);
  out.writeUInt16LE(1, 20); // PCM
  out.writeUInt16LE(1, 22); // mono
  out.writeUInt32LE(RATE, 24);
  out.writeUInt32LE(RATE * 2, 28);
  out.writeUInt16LE(2, 32);
  out.writeUInt16LE(16, 34);
  out.write('data', 36);
  out.writeUInt32LE(pcm.length * 2, 40);
  pcm.forEach((v, i) => out.writeInt16LE(Math.max(-32768, Math.min(32767, Math.round(v * 32767))), 44 + i * 2));
  return out;
}

/** Writes the recordings and clips.json, which gives each reference text and when its speech starts and ends. */
export function makeSamples(textFile, dir) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const clips = [];
  const speech = new Map();
  const add = (clip, pcm) => {
    const file = `${clip.id}.wav`;
    writeFileSync(path.join(dir, file), wavBytes(pcm));
    clips.push({ ...clip, file, seconds: pcm.length / RATE });
  };
  /** Adds a clean clip and one with noise. */
  const addSpeech = (id, group, reference, pcm, seed) => {
    const clip = { id, group, language: group, reference, spans: [{ start: LEAD, end: LEAD + pcm.length / RATE, reference }] };
    const whole = join(silence(LEAD), pcm, silence(1.5));
    speech.set(id, { pcm, reference });
    add(clip, whole);
    const level = Math.sqrt(power(pcm) / 10 ** (NOISE_SNR_DB / 10));
    const noise = pink(whole.length, seed);
    add({ ...clip, id: `${id}-noise`, noise: true }, whole.map((v, i) => v + noise[i] * level));
  };

  const samples = readSamples(textFile);
  samples.forEach(({ group, id, text }, index) => {
    const n = Number(id);
    const seed = index * 4;
    const indian = VOICES['en-in'][n % 3];
    if (group === 'en') {
      for (const [k, set] of ['en', 'en-in'].entries()) {
        for (const turn of [0, 1]) {
          const voice = VOICES[set][(n + turn) % VOICES[set].length];
          addSpeech(`${set}-${id}-${turn}`, set, text, say(dir, voice, 175, spoken(text)), seed + k * 2 + turn);
        }
      }
    } else if (group === 'vi') {
      // macOS has one Vietnamese voice, so the second reading is faster instead.
      for (const [turn, rate] of [170, 215].entries()) {
        addSpeech(`vi-${id}-${turn}`, 'vi', text, say(dir, 'Linh', rate, spoken(text)), seed + turn);
      }
    } else if (group === 'mixed') {
      addSpeech(`mixed-${id}`, 'mixed', text, say(dir, 'Linh', 170, spoken(text)), seed);
    } else if (group === 'switch') {
      const parts = turns(text);
      if (parts.length !== 2) throw new Error(`switch ${id} needs two parts`);
      const [first, second] = parts.map((p) => say(dir, p.language === 'vi' ? 'Linh' : indian, 172, spoken(p.text)));
      addSpeech(`switch-${id}`, 'mixed', parts.map((p) => p.text).join(' '), join(first, silence(0.4), second), seed);
    } else if (group === 'cut-en' || group === 'cut-vi') {
      const vi = group === 'cut-vi';
      const pcm = cutEnd(say(dir, vi ? 'Linh' : indian, 172, spoken(text)));
      const reference = withoutLastWord(text);
      add({
        id: `${group}-${id}`, group: 'cut', language: vi ? 'vi' : 'en-in', openEnd: true, reference,
        spans: [{ start: LEAD, end: LEAD + pcm.length / RATE, reference }],
      }, join(silence(LEAD), pcm));
    } else throw new Error(`unknown group ${group}`);
  });

  for (const language of ['en', 'vi', 'mixed']) {
    const clip = { group: 'silence', language, reference: '', spans: [] };
    add({ ...clip, id: `silence-${language}` }, silence(60));
    add({ ...clip, id: `silence-${language}-noise`, noise: true }, pink(60 * RATE, 9001).map((v) => v * 0.01));
  }

  // Two sources that overlap for about 90 s. Stop cuts the last words of both at the same moment.
  const source = (id, language, offset, count, group, last, voice) => {
    const parts = [silence(offset)];
    const spans = [];
    let at = offset;
    for (let i = 1; i <= count; i++) {
      const { pcm, reference } = speech.get(`${group}-${String(i).padStart(2, '0')}-0`);
      const end = at + pcm.length / RATE;
      spans.push({ start: at, end, reference });
      parts.push(pcm, silence(1.4));
      at = end + 1.4;
    }
    const { text } = samples.find((s) => s.group === last && s.id === '01');
    return { id, language, body: join(...parts), spans, cut: cutEnd(say(dir, voice, 172, spoken(text))), reference: withoutLastWord(text) };
  };
  const sources = [
    source('live-system', 'en-in', 0.8, 16, 'en-in', 'cut-en', 'Rishi'),
    source('live-mic', 'vi', 2.1, 17, 'vi', 'cut-vi', 'Linh'),
  ];
  const end = Math.max(...sources.map((s) => s.body.length + s.cut.length));
  for (const { id, language, body, spans, cut, reference } of sources) {
    const start = end - cut.length;
    add({
      id, group: 'live', language, openEnd: true, reference: [...spans.map((s) => s.reference), reference].join(' '),
      spans: [...spans, { start: start / RATE, end: end / RATE, reference, cut: true }],
    }, join(body, new Float32Array(start - body.length), cut));
  }

  rmSync(path.join(dir, 'say.wav'));
  const audio = createHash('sha256');
  for (const c of clips) audio.update(readFileSync(path.join(dir, c.file)));
  writeFileSync(path.join(dir, 'clips.json'), JSON.stringify(clips, null, 1));
  return { clips, sha256: audio.digest('hex') };
}
