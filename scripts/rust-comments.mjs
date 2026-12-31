// Reads Rust source and returns the comments that are not one of the allowed kinds.
// check-repository-rules.mjs has the rule and its planted violations.
import path from 'node:path';

const TOKEN = new RegExp([
  /(?<space>\s+)/,
  /(?<line>\/\/[^\n]*)/,
  /(?<block>\/\*)/,
  /(?<raw>[bc]?r(?<hashes>#*)")/,
  /(?<string>[bc]?"(?:\\[\s\S]|[^"\\])*")/,
  /(?<char>b?'(?:\\(?:u\{[^}\n]*\}|x[0-9A-Fa-f]{2}|[^\n])|[^\\'\n])')/,
  /(?<lifetime>'\p{XID_Continue}*)/,
  /(?<word>r#\p{XID_Continue}+|\p{XID_Continue}+)/,
  /(?<punct>[\s\S])/,
].map((part) => part.source).join('|'), 'uy');

/** The index after a block comment that opens at `from`. Block comments nest. */
function endOfBlock(text, from) {
  const marks = /\/\*|\*\//g;
  marks.lastIndex = from;
  let depth = 0;
  for (let mark; (mark = marks.exec(text));) {
    depth += mark[0] === '/*' ? 1 : -1;
    if (depth === 0) return marks.lastIndex;
  }
  return text.length;
}

/** Splits a file into code tokens and comments. A comment knows how many code tokens precede it. */
function lex(text) {
  const code = [];
  const comments = [];
  let line = 1;
  let lineHasCode = false;
  for (let at = 0; at < text.length;) {
    TOKEN.lastIndex = at;
    const { groups } = TOKEN.exec(text);
    let end = TOKEN.lastIndex;
    if (groups.block) end = endOfBlock(text, at);
    if (groups.raw) {
      const close = text.indexOf(`"${groups.hashes}`, end);
      end = close < 0 ? text.length : close + 1 + groups.hashes.length;
    }
    const value = text.slice(at, end);
    const newlines = value.split('\n').length - 1;
    if (groups.line || groups.block) {
      const kind = groups.block ? 'block' : /^\/\/\/(?!\/)/.test(value) ? 'outer' : value.startsWith('//!') ? 'inner' : 'plain';
      comments.push({ kind, text: value.trimEnd(), at, line, endLine: line + newlines, trailing: lineHasCode, before: code.length });
    } else if (!groups.space) {
      code.push({ text: value, at, line });
    }
    line += newlines;
    if (groups.space) lineHasCode &&= !newlines;
    else if (!groups.line && !groups.block) lineHasCode = true;
    at = end;
  }
  return { code, comments };
}

const isPub = (code, i) => code[i]?.text === 'pub' && code[i + 1]?.text !== '(';

/** For each code token, the kind of the braces around it: a public enum, trait or module, or neither. */
function contexts(code) {
  const around = [];
  const stack = [];
  let header = 0;
  for (let i = 0; i < code.length; i++) {
    const top = stack.at(-1) ?? 'file';
    around.push(top);
    const { text } = code[i];
    if (text === '{') {
      let kind = top === 'enum' || top === 'variant' ? 'variant' : 'other';
      for (let k = header, pub = false; k < i; k++) {
        pub ||= isPub(code, k);
        if (pub && ['enum', 'trait', 'mod'].includes(code[k].text)) {
          kind = code[k].text;
          break;
        }
      }
      stack.push(kind);
    } else if (text === '}') stack.pop();
    if (text === '{' || text === '}' || text === ';') header = i + 1;
  }
  around.push('file');
  return around;
}

/** The index after the bracket that closes the one at `open`. */
function closing(code, open) {
  let depth = 0;
  for (let i = open; i < code.length; i++) {
    if (code[i].text === '[') depth++;
    else if (code[i].text === ']' && --depth === 0) return i + 1;
  }
  return code.length;
}

/** `#[doc = ...]`, also inside `cfg_attr`, is a doc comment written as an attribute. */
function docAttributes(code) {
  const found = [];
  for (let i = 0; i < code.length; i++) {
    if (code[i].text !== '#') continue;
    const inner = code[i + 1]?.text === '!';
    const open = i + (inner ? 2 : 1);
    if (code[open]?.text !== '[') continue;
    const end = closing(code, open);
    const words = code.slice(open, end).map((token) => token.text);
    if (words.some((word, k) => word === 'doc' && words[k + 1] === '=')) {
      found.push({ kind: inner ? 'inner' : 'outer', text: words.join(' '), line: code[i].line, endLine: code[i].line, before: inner ? i : end, attribute: true });
    }
    i = end - 1;
  }
  return found;
}

/** Whether the item that starts at code token `i` is part of a public API. */
function isPublicItem(code, around, i) {
  let exported = false;
  while (code[i]?.text === '#') {
    const end = closing(code, i + 1);
    exported ||= code.slice(i, end).some((token) => token.text === 'macro_export');
    i = end;
  }
  if (code[i] === undefined || code[i].text === '}') return false;
  return isPub(code, i) || ['enum', 'trait', 'variant'].includes(around[i]) || (exported && code[i].text === 'macro_rules');
}

/** Whether `unsafe` is written in the statement or item that starts at code token `i`. */
function unsafeFollows(code, i) {
  for (let depth = 0; i < code.length; i++) {
    const { text } = code[i];
    if (text === 'unsafe') return true;
    if (['(', '[', '{'].includes(text)) depth++;
    else if ([')', ']', '}'].includes(text)) {
      if (--depth < 0 || (depth === 0 && text === '}' && !['else', '.', '?', '=', '|', 'if'].includes(code[i + 1]?.text))) return false;
    } else if (text === ';' && depth === 0) return false;
  }
  return false;
}

/** Whether the module that this file is has a `pub mod` line, or the file is the root of a library. */
function isPublicFile(file, repo) {
  if (/(?:^|\/)src\/lib\.rs$/.test(file.path)) return true;
  let dir = path.posix.dirname(file.path);
  let name = path.posix.basename(file.path, '.rs');
  if (name === 'mod') [name, dir] = [path.posix.basename(dir), path.posix.dirname(dir)];
  return [`${dir}/mod.rs`, `${dir}/lib.rs`, `${dir}/main.rs`, `${dir}.rs`].some((parent) => {
    if (parent === file.path || !repo.files.has(parent)) return false;
    const { code } = parsed(repo.files.get(parent));
    return code.some((token, i) => token.text === 'mod' && code[i + 1]?.text === name && code[i + 2]?.text === ';' && isPub(code, i - 1));
  });
}

const SHORT = 3;
const FORCED = /^\/\/ Forced by [^:]+: \S/;
const LINK = /https:\/\/[\w-]+\.\w/;
const LICENSE = /^\/\/ (?:SPDX-License-Identifier:|Copyright) \S/;
const UNFINISHED = /\b(?:TODO|FIXME|XXX|HACK)\b/;

/** Comments on their own lines, one directly below the other, of the same kind. */
function blocksOf(comments) {
  const blocks = [];
  for (const comment of comments) {
    const block = blocks.at(-1);
    const last = block?.at(-1);
    if (last && !last.trailing && !comment.trailing && comment.kind === last.kind && comment.kind !== 'block'
      && comment.line === last.endLine + 1 && comment.before === last.before) block.push(comment);
    else blocks.push([comment]);
  }
  return blocks;
}

const cache = new WeakMap();

function parsed(file) {
  if (!cache.has(file)) cache.set(file, lex(file.text));
  return cache.get(file);
}

const results = new WeakMap();

/** `refused` holds every comment line that is not allowed. `allowed` holds the start and end of the others. */
export function rustComments(file, repo) {
  if (results.has(file)) return results.get(file);
  const { code, comments } = parsed(file);
  const around = contexts(code);
  const refused = [];
  const allowed = [];
  const all = [...comments, ...docAttributes(code)].sort((a, b) => a.line - b.line);
  let publicFile;
  for (const block of blocksOf(all)) {
    const [first] = block;
    const { kind, trailing, attribute } = first;
    const next = block.at(-1).before;
    let allowedFrom = block.length;
    if (kind === 'block' || (trailing && !attribute)) {
      // Never allowed.
    } else if (kind === 'plain') {
      const safety = block.findIndex((c) => c.text.startsWith('// SAFETY:'));
      if (safety >= 0 && unsafeFollows(code, next)) allowedFrom = safety;
      else if (block.length <= SHORT && (FORCED.test(first.text) || block.some((c) => LINK.test(c.text)))) allowedFrom = 0;
    } else if (kind === 'inner' ? around[next] === 'mod' || (around[next] === 'file' && (publicFile ??= isPublicFile(file, repo))) : isPublicItem(code, around, next)) {
      allowedFrom = 0;
    } else if (kind === 'outer' && unsafeFollows(code, next)) {
      const safety = block.findIndex((c) => /^\/\/\/ (?:SAFETY:|# Safety$)/.test(c.text));
      if (safety >= 0) allowedFrom = safety;
    }
    const unfinished = block.some((c) => UNFINISHED.test(c.text));
    for (const [i, comment] of block.entries()) {
      const header = kind === 'plain' && !trailing && comment.before === 0 && LICENSE.test(comment.text);
      if (unfinished || (i < allowedFrom && !header)) refused.push(comment);
      else if (!attribute) allowed.push([comment.at, comment.at + comment.text.length]);
    }
  }
  const result = { refused, allowed };
  results.set(file, result);
  return result;
}
