#!/usr/bin/env node
// Makes a fluent call of two sides from voices of macOS, with the exact end of each sentence.
// `say -o` writes files and plays nothing.
//
//   node experiments/s04-captions/make-call.mjs <folder> [--pauses]
//
// With --pauses, two of three long sentences have a pause of 0.6 to 1.2 s inside, as people make who
// think while they speak. pauses.tsv then has the end of each sentence and the length of its pause.
//
// apps/turnlilt/examples/caption_times.rs plays the folder.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
const [out, option] = process.argv.slice(2);
if (!out || (option && option !== '--pauses')) throw new Error('usage: make-call.mjs <folder> [--pauses]');
const RATE = 16000;
fs.mkdirSync(out, { recursive: true });
const PASSAGES = [
  `Thanks everyone for joining on such short notice. I want to go through the delivery numbers first, because they are the reason we moved this meeting. Last week we shipped about nine hundred orders, which is a good result, but one in ten arrived late. The late ones were almost all in the northern region, where we changed the carrier in October. I spoke with their manager yesterday and he told me that two of their vans were in the workshop. He expects them back on Monday, and I will ask the drivers to confirm that before we promise anything to customers. Until then we should send the urgent orders through the old carrier, even if that costs us a little more. I would also like somebody to write to the customers who waited longer than five days. A short message is enough, as long as it says what happened and when the parcel will come. Does anyone have a different view on this?`,
  `Let me explain how the new login works, since a few of you asked about it. When a person opens the application for the first time, we show one page with a single field for the email address. We then send a code that is valid for ten minutes, and the person types it on the same page. There is no password any more, so nobody can forget it or use the same one everywhere. The difficult part was the old accounts. Some of them have no email address at all, because we only asked for a phone number until two years ago. For those people we keep the old page until the end of March, and we remind them each time they sign in. The support team already has a list of the accounts, and they will call the biggest customers themselves. If this goes well, we can remove the old code in April and close a whole group of security problems.`,
  `I looked at the budget again over the weekend and I think we have to choose. We can hire two more engineers now, or we can keep the marketing campaign as it is, but the money is not there for both. My own preference is to hire, because the team has been carrying the work of three missing people since the summer. On the other hand, the campaign brought us most of our new customers this quarter, and stopping it in the middle would waste what we already paid. One way out might be to move the campaign to a cheaper channel and to hire one person in January and the second one in spring. That would give us time to see whether the sales hold up. I made a small table with the three options and I will share it after this call. Please read it before Thursday so that we can decide then and do not need another meeting.`,
  `The outage on Tuesday started with something very small. A certificate expired at two in the morning, and the service that renews it had been switched off during the last upgrade. For about twenty minutes nobody noticed, because the monitoring only checks the main page and that page was still in the cache. Then the payment requests began to fail, one after another, and the queue grew until the database had no free connections left. The engineer on call restarted the payment service twice, which helped for a moment but did not solve the real problem. We found the certificate at about half past three and replaced it by hand. Everything was back to normal before four. I propose three changes. First, we watch the expiry dates of all certificates and send a warning two weeks ahead. Second, the monitoring must also test a real payment. Third, we write down who is allowed to switch off a service during an upgrade.`,
];
const VOICES = [['Samantha', 185], ['Daniel', 195], ['Rishi', 190], ['Tara', 195]];
const next = ((a) => () => { a = (a * 1103515245 + 12345) >>> 0; return a / 2 ** 32; })(11);
const sentences = (text) => text.replace(/\s+/g, ' ').trim().match(/[^.?!]+[.?!]+/g).map((it) => it.trim());

function read(file) {
  const wav = fs.readFileSync(file);
  const at = wav.indexOf('data', 12, 'latin1') + 8;
  const pcm = new Float32Array((wav.length - at) >> 1);
  for (let i = 0; i < pcm.length; i++) pcm[i] = wav.readInt16LE(at + i * 2) / 32768;
  return pcm;
}
function trimmed(pcm) {
  const step = 160;
  const loud = (i) => pcm.subarray(i, i + step).some((v) => Math.abs(v) > 0.004);
  let [a, b] = [0, pcm.length - (pcm.length % step) - step];
  while (a < b && !loud(a)) a += step;
  while (b > a && !loud(b)) b -= step;
  return pcm.subarray(a, b + step);
}
function write(file, parts, total) {
  let power = 0; let count = 0;
  for (const { pcm } of parts) { for (const v of pcm) power += v * v; count += pcm.length; }
  const a = Math.sqrt(power / count / 10 ** 2); // noise at 20 dB below the voice
  const all = new Float32Array(total);
  let b = 0;
  for (let i = 0; i < total; i++) { b = 0.9 * b + (next() * 2 - 1) * 0.75; all[i] = a * b; }
  for (const { pcm, at } of parts) pcm.forEach((v, i) => { all[at + i] += v; });
  const head = Buffer.alloc(44);
  head.write('RIFF', 0); head.writeUInt32LE(36 + total * 2, 4); head.write('WAVEfmt ', 8);
  head.writeUInt32LE(16, 16); head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22);
  head.writeUInt32LE(RATE, 24); head.writeUInt32LE(RATE * 2, 28); head.writeUInt16LE(2, 32); head.writeUInt16LE(16, 34);
  head.write('data', 36); head.writeUInt32LE(total * 2, 40);
  const body = Buffer.alloc(total * 2);
  all.forEach((v, i) => body.writeInt16LE(Math.round(Math.max(-1, Math.min(1, v)) * 32767), i * 2));
  fs.writeFileSync(file, Buffer.concat([head, body]));
}
function speak(text, [voice, rate]) {
  const file = `${out}/raw.wav`;
  execFileSync('say', ['-v', voice, '-r', String(rate), '-o', file, `--data-format=LEI16@${RATE}`, text]);
  return trimmed(read(file));
}

/** A pause where people make one: at a comma, before a joining word, or in the middle. */
const pauses = ((a) => () => { a = (a * 1103515245 + 12345) >>> 0; return a / 2 ** 32; })(5);
let long = 0;
function hesitant(sentence) {
  const words = sentence.split(' ');
  if (words.length < 9 || long++ % 3 === 2) return { text: sentence, pause: 0 };
  const middle = words.length / 2;
  const cost = (i) => Math.abs(i - middle) - (words[i - 1].endsWith(',') ? 6 : /^(and|but|because|so|where|which|when|that|if|until|to)$/.test(words[i]) ? 4 : 0);
  let place = 3;
  for (let i = 3; i <= words.length - 3; i++) if (cost(i) < cost(place)) place = i;
  const pause = 0.6 + pauses() * 0.6;
  words.splice(place, 0, `[[slnc ${Math.round(pause * 1000)}]]`);
  return { text: words.join(' '), pause };
}

const call = []; const times = []; let at = RATE;
for (const [v, voice] of VOICES.slice(0, 3).entries()) {
  PASSAGES.forEach((text, p) => {
    sentences(text).forEach((sentence, i) => {
      const said = option ? hesitant(sentence) : { text: sentence, pause: 0 };
      const pcm = speak(said.text, VOICES[(v + p) % VOICES.length]);
      call.push({ pcm, at });
      times.push({ text: sentence, end: (at + pcm.length) / RATE, pause: said.pause });
      // Fluent: 0.12 to 0.45 s. About every sixth sentence ends with a real pause.
      const pause = i % 6 === 5 ? 0.8 + next() * 0.8 : 0.12 + next() * 0.33;
      at += pcm.length + Math.round(pause * RATE);
    });
    at += 2 * RATE;
  });
}
const total = at + 2 * RATE;
// The user answers now and then, so the engine hears both sides.
const mine = []; let m = 6 * RATE;
const replies = sentences(PASSAGES.join(' '));
for (let i = 0; ; i++) {
  const pcm = speak(replies[(i * 7) % replies.length], ['Karen', 190]);
  if (m + pcm.length > total - 3 * RATE) break;
  mine.push({ pcm, at: m });
  m += pcm.length + Math.round((9 + next() * 8) * RATE);
}
write(`${out}/mic.wav`, mine, total);
write(`${out}/call.wav`, call, total);
fs.rmSync(`${out}/raw.wav`);
fs.writeFileSync(`${out}/sentences.tsv`, times.map(({ end, text }) => `${end.toFixed(3)}\t${text}\n`).join(''));
if (option) fs.writeFileSync(`${out}/pauses.tsv`, times.map(({ end, pause }) => `${end.toFixed(3)}\t${pause.toFixed(2)}\n`).join(''));
console.log(`${times.length} sentences, ${(total / RATE / 60).toFixed(1)} min, ${mine.length} replies`);
