// Reads samples.txt and compares recognized text with it.
import { readFileSync } from 'node:fs';

export const CATEGORIES = ['name', 'num', 'neg', 'term'];

/** Splits a line into literal and tagged parts. The first notation of a tag is the spoken one. */
export function parse(text) {
  const parts = [];
  let at = 0;
  for (const m of text.matchAll(/\{(\w+):([^}]+)\}/g)) {
    if (!CATEGORIES.includes(m[1])) throw new Error(`unknown category ${m[1]}`);
    parts.push({ text: text.slice(at, m.index) }, { category: m[1], notations: m[2].split('|') });
    at = m.index + m[0].length;
  }
  parts.push({ text: text.slice(at) });
  return parts.filter((p) => p.category || p.text);
}

export const spoken = (text) => parse(text).map((p) => (p.category ? p.notations[0] : p.text)).join('');

export function readSamples(file) {
  return readFileSync(file, 'utf8').split('\n').filter((l) => l && !l.startsWith('#')).map((l) => {
    const [group, id, ...rest] = l.split('|');
    return { group, id, text: rest.join('|') };
  });
}

/** Parts of a sentence that two voices share: `vi:...` and `en:...`. */
export function turns(text) {
  return text.split(/(?:^| )(?=(?:vi|en):)/).filter(Boolean).map((t) => ({ language: t.slice(0, 2), text: t.slice(3).trim() }));
}

// Vietnamese has two accepted places for the tone mark in these syllables.
const TONES = {
  oà: 'òa', oá: 'óa', oả: 'ỏa', oã: 'õa', oạ: 'ọa', oè: 'òe', oé: 'óe', oẻ: 'ỏe', oẽ: 'õe', oẹ: 'ọe',
  uỳ: 'ùy', uý: 'úy', uỷ: 'ủy', uỹ: 'ũy', uỵ: 'ụy',
};

/** Lower case words without punctuation. Thousands separators, percent and currency get one form. */
export function words(text) {
  return text.normalize('NFC').toLowerCase()
    .replace(/<[^>]*>/g, ' ')
    .replace(/[’‘`]/g, "'")
    .replace(/(\d)[.,](?=\d{3}(?!\d))/g, '$1')
    .replace(/(\d),(?=\d)/g, '$1.')
    .replace(/\$\s*(\d+(?:\.\d+)?)/g, '$1 dollars')
    // Vietnamese hours, as in 06h.
    .replace(/(?<!\d)0(?=\d)/g, '').replace(/(\d)h(?![\p{L}\d])/gu, '$1 giờ')
    .replace(/per ?cent(?!\p{L})|phần trăm/gu, '%').replace(/%/g, ' % ')
    .replace(/(?<!\d)\.|\.(?!\d)/g, ' ')
    .replace(/[^\p{L}\p{M}\p{N}'.%]+/gu, ' ')
    .replace(/(?<!\p{L})'|'(?!\p{L})/gu, ' ')
    .replace(/(?<!q)(?:o[àáảãạèéẻẽẹ]|u[ỳýỷỹỵ])(?!\p{L})/gu, (s) => TONES[s])
    .split(/\s+/).filter(Boolean);
}

/**
 * Aligns recognized words with the reference at the lowest number of word edits. Each tagged part
 * may match any of its notations. Returns the edits, the reference length in spoken words and, per
 * category, the number of tagged parts and how many of them are not exactly right.
 * With `openEnd`, extra words after the end cost nothing, because Stop cut a word there.
 */
export function compare(reference, recognized, { openEnd = false } = {}) {
  const heard = words(recognized);
  const slots = parse(reference).flatMap((p) => (p.category
    ? [{ category: p.category, options: p.notations.map(words) }]
    : words(p.text).map((w) => ({ options: [[w]] }))));
  // Ties prefer fewer wrong tagged parts.
  const better = (a, b) => !b || a.edits < b.edits || (a.edits === b.edits && a.wrong.length < b.wrong.length);
  // row[j] is the best way to use the first j recognized words.
  let row = Array.from({ length: heard.length + 1 }, (_, j) => ({ edits: j, wrong: [] }));
  for (const slot of slots) {
    const best = [];
    for (const option of slot.options) {
      // Each cell keeps the state before this slot, so the slot's own edits are known at its end.
      let cells = row.map((from) => ({ edits: from.edits, from }));
      for (const word of option) {
        const next = [{ edits: cells[0].edits + 1, from: cells[0].from }];
        for (let j = 1; j <= heard.length; j++) {
          next.push([
            { edits: cells[j - 1].edits + (heard[j - 1] === word ? 0 : 1), from: cells[j - 1].from },
            { edits: cells[j].edits + 1, from: cells[j].from },
            { edits: next[j - 1].edits + 1, from: next[j - 1].from },
          ].reduce((a, b) => (b.edits < a.edits ? b : a)));
        }
        cells = next;
      }
      cells.forEach(({ edits, from }, j) => {
        const state = { edits, wrong: slot.category && edits > from.edits ? [...from.wrong, slot.category] : from.wrong };
        if (better(state, best[j])) best[j] = state;
      });
    }
    // Extra recognized words between slots.
    for (let j = 1; j <= heard.length; j++) {
      const extra = { edits: best[j - 1].edits + 1, wrong: best[j - 1].wrong };
      if (better(extra, best[j])) best[j] = extra;
    }
    row = best;
  }
  const end = openEnd ? row.reduce((a, b) => (better(b, a) ? b : a)) : row[heard.length];
  const tags = Object.fromEntries(CATEGORIES.map((c) => [c, {
    total: slots.filter((s) => s.category === c).length,
    wrong: end.wrong.filter((w) => w === c).length,
  }]));
  return { edits: end.edits, length: words(spoken(reference)).length, tags };
}
