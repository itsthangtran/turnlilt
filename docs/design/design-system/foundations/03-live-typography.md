# Live panel

The live panel is the product. SpokenResponse, ReadingSizes and LivePlayground show these rules.

## A reply

1. **Context line:** a short context (“Priya · rollout plan”) in `live-context`, `text-tertiary`.
2. **Opener:** the sentence the user can start saying at once. `live-opener`, `text-primary`.
3. **Follow-ups:** up to two sentences (reason, condition, next step). `live-follow`, `text-secondary`, `space-3` between sentences.
4. **Numbers:** only for two or three sentences, in the hanging margin (`panel-number-margin`) on the first baseline. “1” in `accent` Semibold; “2”, “3” in `text-tertiary`. `live-number`, tabular, never zero-padded.
5. **Turn dash:** for a single sentence, a short `accent` dash instead of a number, the same dash that opens the logo.

The text column is `panel-measure`; insets are `panel-inset-leading` and `panel-inset`. The opener is emphasized by size and weight, never color: the start cue is the only color in a reply.

## Line breaking

- Every sentence starts a new line.
- **Phrase-set:** break at the phrase boundaries delivered with the suggestion. At size M, keep opener phrases to 32 characters and follow-up phrases to 42.
- A phrase longer than the measure wraps with a **0.9em hanging indent**.
- Without break points, wrap by width with pretty wrapping; never wait for them.
- Never hyphenate, justify, center, or break inside an identifier or a number with its unit (“250 ms”, “orders-v2”).

## Reading sizes

The user picks S, M (default), L or XL; type sizes per size are the *Live reading sizes* styles. Numbers, gaps, insets and width scale with the type:

| Size | Sentence gap | Number margin | Insets (top / trailing / bottom / leading) | Width |
|---|---|---|---|---|
| S | 10 | 20 | 12 / 18 / 10 / 12 | 380 |
| **M** | 12 | 22 | 14 / 20 / 12 / 14 | 440 |
| L | 14 | 26 | 16 / 22 / 14 / 16 | 500 |
| XL | 16 | 30 | 18 / 24 / 16 / 18 | 560 |

The panel grows in height and never scrolls or shrinks the chosen size.

## Surface and stability

- Opaque `bg-panel`, `radius-l`, system window shadow; with Increase Contrast, a 1.5pt `text-primary` outline. No title bar.
- The **first line never moves**: the panel is anchored at its top edge and grows downward.
- A reply appears complete or not at all, replaced with the crossfade in *Motion*.
- Empty: the context line reads “Listening”. Unavailable: the `exclamationmark.triangle` glyph and words in `state-warning`, never a placeholder sentence.

## Never

A chat bubble, toast, card stack, teleprompter or language exercise. No word highlighting, progress bars or per-word animation.
