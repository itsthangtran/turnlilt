#!/usr/bin/env node
// Splits the delay of each sentence into its parts, from a trace of the example caption_times.
//
//   node apps/turnlilt/examples/caption_times/score-trace.mjs <folder of the call> <trace.jsonl> [<n> times]
import fs from 'node:fs';
const [folder, file, times = '1'] = process.argv.slice(2);
if (!file) throw new Error('usage: score-trace.mjs <folder> <trace.jsonl> [<times>]');
const rows = fs.readFileSync(file, 'utf8').trim().split('\n').map((line) => JSON.parse(line));
const zero = rows.findLast((it) => it.kind === 'began').at;
for (const it of rows) it.at -= zero;
const of = (kind) => rows.filter((it) => it.kind === kind);
const length = (fs.statSync(`${folder}/call.wav`).size - 44) / 2 / 16000;
const lines = (name) => fs.readFileSync(`${folder}/${name}`, 'utf8').trim().split('\n').map((it) => it.split('\t'));
const pauses = fs.existsSync(`${folder}/pauses.tsv`) ? lines('pauses.tsv').map((it) => Number(it[1])) : [];
const words = (text) => text.toLowerCase().split(/[^\p{L}\p{N}']+/u).filter(Boolean);
const spoken = Array.from({ length: Number(times) }, (_, round) => lines('sentences.tsv').map(([end, text], i) => (
  { round, end: Number(end) + round * length, text, words: words(text), pause: pauses[i] ?? 0 }))).flat();
spoken.forEach((it, i) => { it.before = i ? spoken[i - 1].end : 0; });

/** Pairs of equal words, in order. */
function common(a, b) {
  const t = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1));
  for (let i = 1; i <= a.length; i++) for (let j = 1; j <= b.length; j++) t[i][j] = a[i - 1] === b[j - 1] ? t[i - 1][j - 1] + 1 : Math.max(t[i - 1][j], t[i][j - 1]);
  return t[a.length][b.length];
}
const quantile = (values, q) => { const s = [...values].sort((a, b) => a - b); return s.length ? s[Math.round((s.length - 1) * q)] : NaN; };
const three = (values) => `median ${quantile(values, 0.5).toFixed(2)}, p95 ${quantile(values, 0.95).toFixed(2)}, most ${quantile(values, 1).toFixed(2)}`;
const percent = (n, all) => `${Math.round(100 * n / Math.max(1, all))}%`;

// Which sentence each translated line is about: the one that has most of its words.
const translated = of('translate').map((it) => ({ ...it, line: it.user.split('\nLINE: ').at(-1) }));
const asked = of('ask').map((it) => {
  const done = translated.find((t) => t.line === it.text.replace(/\s+/g, ' ').trim() && t.at >= it.at - 0.01);
  return { ...it, words: words(it.text), translation: done };
});
for (const it of asked) {
  let best = 0;
  for (const sentence of spoken) {
    if (sentence.before > it.at + 0.5 || sentence.end < it.at - 25) continue;
    const share = common(sentence.words, it.words) / Math.min(sentence.words.length, it.words.length);
    const size = common(sentence.words, it.words);
    // The same passage comes again, but not within so short a time.
    if (share >= 0.6 && size >= best) { best = size; it.sentence = sentence; }
  }
  // Every sentence of which it has most words.
  it.covers = spoken.filter((s) => s.before <= it.at + 0.5 && s.end >= it.at - 25 && common(s.words, it.words) >= 0.6 * s.words.length);
}
const recognized = of('recognize');
const views = of('view');
/** When this Vietnamese came on the screen after a time, and for how long it stayed. */
function onScreen(vietnamese, after) {
  // It can be a part of a paragraph, without its full stop.
  const line = words(vietnamese).join(' ');
  const has = (it) => ` ${words(it.vietnamese).join(' ')} `.includes(` ${line} `);
  const i = line ? views.findIndex((it) => has(it) && it.at >= after - 0.05) : -1;
  if (i < 0) return null;
  let j = i;
  while (j < views.length && has(views[j])) j++;
  return { from: views[i].at, stays: (views[j]?.at ?? views[i].at) - views[i].at };
}
for (const s of spoken) {
  s.lines = asked.filter((it) => it.sentence === s || it.covers.includes(s));
  // The first line on the screen that has the end of the sentence, by the same rule as caption_times.
  const tail = s.words.slice(-6);
  for (const line of asked) {
    if (line.at < s.end - 2 || line.at > s.end + 20 || !line.translation) continue;
    if (common(tail, line.words) < 0.66 * tail.length) continue;
    const t = line.translation;
    const shown = onScreen(t.answer.trim().split('\n')[0].trim(), t.at + t.took);
    // The same line in a later round of the call is not this one.
    if (!shown || shown.from < s.end - 1 || shown.from > t.at + t.took + 10) continue;
    const text = recognized.findLast((it) => it.at + it.took <= line.at + 0.05 && common(tail, words(it.text)) >= 0.66 * tail.length);
    s.parts = { text: text ? text.at - s.end : NaN, recognition: text?.took ?? NaN, turn: text ? t.at - text.at - text.took : NaN, translation: t.took, shown: shown.from - t.at - t.took };
    s.delay = shown.from - s.end;
    s.stays = shown.stays;
    break;
  }
}
function tell(name, some) {
  const with_ = some.filter((it) => it.delay !== undefined);
  const delays = with_.map((it) => it.delay);
  console.log(`\n== ${name}: ${some.length} sentences, Vietnamese for ${with_.length}`);
  if (!with_.length) return;
  console.log(`delay: ${three(delays)}; within 2 s ${percent(delays.filter((it) => it <= 2).length, some.length)}, within 3 s ${percent(delays.filter((it) => it <= 3).length, some.length)}`);
  for (const [key, label] of [['text', 'waiting for the text to begin'], ['recognition', 'recognition'], ['turn', 'waiting for the translator'], ['translation', 'translation'], ['shown', 'until it shows']]) {
    const values = with_.map((it) => it.parts[key]).filter(Number.isFinite);
    console.log(`   ${label}: ${three(values)}, mean ${(values.reduce((a, b) => a + b, 0) / values.length).toFixed(2)}`);
  }
  console.log(`translated in more than one line ${percent(some.filter((it) => it.lines.length > 1).length, some.length)}, of these in pieces ${percent(some.filter((it) => it.lines.some((l) => l.words.length < 0.8 * it.words.length)).length, some.length)}, never ${percent(some.length - with_.length, some.length)}, shown under 1.2 s ${percent(with_.filter((it) => it.stays < 1.2).length, some.length)}`);
}
if (translated.length) {
  tell('all', spoken);
  if (Number(times) > 1) for (let round = 0; round < Number(times); round++) tell(`round ${round + 1}`, spoken.filter((it) => it.round === round));
  if (pauses.length) { tell('with a pause inside', spoken.filter((it) => it.pause)); tell('without', spoken.filter((it) => !it.pause)); }
}
const total = Number(times) * length;
const busy = (some) => some.filter((it) => it.at > 0 && it.at < total).reduce((sum, it) => sum + it.took, 0) / total;
console.log(`\nbusy: recognition ${percent(busy(recognized), 1)}, finding speech ${percent(busy(of('detect')), 1)}, translation ${percent(busy(translated), 1)}`);
for (let third = 0; third < 3; third++) {
  const some = recognized.filter((it) => it.at >= third * total / 3 && it.at < (third + 1) * total / 3);
  const kinds = [[1, 2], [2, 4], [4, 8], [8, 16]].map(([a, b]) => `${a}-${b} s ${quantile(some.filter((it) => it.seconds >= a && it.seconds < b).map((it) => it.took), 0.5).toFixed(2)}`);
  console.log(`part ${third + 1} of the time: ${some.length} recognitions, median by length ${kinds.join(', ')}; translation ${quantile(translated.filter((it) => it.at >= third * total / 3 && it.at < (third + 1) * total / 3).map((it) => it.took), 0.5).toFixed(2)}`);
}
if (process.env.LIST) for (const s of spoken) console.log(`${s.end.toFixed(1)}\t${s.delay?.toFixed(2) ?? 'never'}\t${s.lines.length}\t${s.pause}\t${s.text}\t| ${s.lines.map((it) => it.text).join(' | ')}`);
