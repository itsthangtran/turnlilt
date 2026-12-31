// Tells a real window capture from an empty one, and a dark window from a light one. Decodes the one PNG format that screencapture
// writes here (8-bit RGB or RGBA, not interlaced) and rejects any other.
import { inflateSync } from 'node:zlib';

const EDGE = 10; // skips the window's border and rounded corners
const DIFFERENT = 24; // of 255, in any channel
// The sparsest real menu measures 0.039, the same menus with only their separators at most 0.015.
const MIN_CONTENT = 0.03;
// The note and the Library are large and can hold one line: that measures 0.012, the empty window 0.002.
const MIN_CONTENT_OF_LARGE = 0.006;

function decode(png) {
  if (png.toString('latin1', 1, 4) !== 'PNG') throw new Error('not a PNG');
  const data = [];
  let header;
  for (let at = 8; at < png.length;) {
    const length = png.readUInt32BE(at);
    const type = png.toString('latin1', at + 4, at + 8);
    const body = png.subarray(at + 8, at + 8 + length);
    if (type === 'IHDR') header = body;
    if (type === 'IDAT') data.push(body);
    at += length + 12;
  }
  const [width, height] = [header.readUInt32BE(0), header.readUInt32BE(4)];
  const channels = { 2: 3, 6: 4 }[header[9]];
  if (header[8] !== 8 || !channels || header[12] !== 0) throw new Error('unexpected PNG format');
  const raw = inflateSync(Buffer.concat(data));
  const stride = width * channels;
  const pixels = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x += 1) {
      const at = y * stride + x;
      const left = x >= channels ? pixels[at - channels] : 0;
      const up = y ? pixels[at - stride] : 0;
      const corner = y && x >= channels ? pixels[at - stride - channels] : 0;
      let add = 0;
      if (filter === 1) add = left;
      else if (filter === 2) add = up;
      else if (filter === 3) add = (left + up) >> 1;
      else if (filter === 4) {
        const [a, b, c] = [Math.abs(up - corner), Math.abs(left - corner), Math.abs(left + up - 2 * corner)];
        add = a <= b && a <= c ? left : b <= c ? up : corner;
      }
      pixels[at] = raw[y * (stride + 1) + 1 + x] + add;
    }
  }
  return { width, height, channels, pixels };
}

/** The WCAG contrast ratio of two colors. */
function contrastBetween(a, b) {
  const luminance = (color) => [[16, 0.2126], [8, 0.7152], [0, 0.0722]].reduce((sum, [shift, weight]) => {
    const value = ((color >> shift) & 255) / 255;
    return sum + weight * (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  }, 0);
  const [dark, light] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (light + 0.05) / (dark + 0.05);
}

/**
 * The most common color inside the window, the share of its pixels that differ from it, and the
 * contrast of the first line of text.
 */
function analyze(png) {
  const { width, height, channels, pixels } = decode(png);
  const visible = (x, y) => channels === 3 || pixels[(y * width + x) * channels + 3] > 200;
  let [left, right, top, bottom] = [width, -1, height, -1];
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      if (!visible(x, y)) continue;
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y);
    }
  }
  const inside = [];
  const counts = new Map();
  for (let y = top + EDGE; y <= bottom - EDGE; y += 1) {
    for (let x = left + EDGE; x <= right - EDGE; x += 1) {
      const at = (y * width + x) * channels;
      const color = (pixels[at] << 16) | (pixels[at + 1] << 8) | pixels[at + 2];
      inside.push(color);
      counts.set(color, (counts.get(color) ?? 0) + 1);
    }
  }
  if (!inside.length) return { common: 0, share: 0, contrast: 1 };
  const [common] = [...counts].reduce((best, entry) => (entry[1] > best[1] ? entry : best));
  const differs = (color) => [16, 8, 0].some((shift) => Math.abs(((color >> shift) & 255) - ((common >> shift) & 255)) > DIFFERENT);
  // The first line of text ends at the first empty row below it.
  const columns = right - left + 1 - 2 * EDGE;
  let contrast = 1;
  for (let at = 0, started = false; at < inside.length; at += columns) {
    const text = inside.slice(at, at + columns).filter(differs);
    if (started && !text.length) break;
    started ||= text.length > 0;
    for (const color of text) contrast = Math.max(contrast, contrastBetween(color, common));
  }
  return { common, share: inside.filter(differs).length / inside.length, contrast };
}

/** `mayBeSparse` is for a large window that can show very little. */
export const hasContent = (png, mayBeSparse = false) => analyze(png).share >= (mayBeSparse ? MIN_CONTENT_OF_LARGE : MIN_CONTENT);

export const firstLineContrast = (png) => analyze(png).contrast;

/**
 * The share of the panel's top line that is drawn on. A caption is below that line, and only its buttons
 * fill much of it. `points` is the width of the panel on the screen.
 */
export function topLineShare(png, points) {
  const { width, channels, pixels } = decode(png);
  const { common } = analyze(png);
  const scale = width / points;
  const [top, bottom, side] = [16, 40, 18].map((at) => Math.round(at * scale));
  let drawn = 0;
  for (let y = top; y < bottom; y += 1) {
    for (let x = side; x < width - side; x += 1) {
      const at = (y * width + x) * channels;
      if ([16, 8, 0].some((shift, index) => Math.abs(pixels[at + index] - ((common >> shift) & 255)) > DIFFERENT)) drawn += 1;
    }
  }
  return drawn / ((bottom - top) * (width - 2 * side));
}

/** Whether the window has a dark background. */
export function isDark(png) {
  const { common } = analyze(png);
  return ((common >> 16) & 255) + ((common >> 8) & 255) + (common & 255) < 3 * 128;
}
