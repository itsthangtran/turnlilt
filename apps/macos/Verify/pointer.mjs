// The panel first appears at the top center of its display (docs/product-design.md). The tallest
// sample is 296 points high.
const WIDTH = 440;
const BOTTOM = 8 + 296;
const MARGIN = 20;

/** Whether the pointer rests on that place. Unknown positions count as in the way. */
export function pointerInTheWay(pointer, display) {
  if (!pointer || !display) return true;
  return Math.abs(pointer.x - (display.x + display.width / 2)) <= WIDTH / 2 + MARGIN
    && pointer.y >= display.y - MARGIN && pointer.y <= display.y + BOTTOM + MARGIN;
}
