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
- Empty: the context line reads “Suggestions appear here when there’s something useful to say.” It never implies a reply will come when a speaker finishes. Unavailable: the `exclamationmark.triangle` glyph and words in `state-warning`, never a placeholder sentence.

## When a reply changes

Replace on a meaningful change in conversational relevance, not merely on a speaker turn.

- **Never promise** a reply when a speaker finishes: a pause or the end of a question doesn’t guarantee one.
- **Keep** a useful reply while the user may be reading or saying it. An acknowledgment (“Right”, “Okay”), an interruption, another speaker taking a turn or a routine update does not replace a reply that is still relevant.
- **Replace** when the premise is corrected, the question is answered or resolved, or the topic materially changes. Remove a reply that has become wrong even if nothing replaces it (the panel returns to its empty line).
- **Never** queue replies to show one after another, remove a relevant reply on a reading timer, or show a countdown, progress bar, pause button or highlighted words.
- The floating panel shows **only the current suggestion**. Earlier suggestions are listed in the note window’s **Live** tab, newest first, with their times.

## Where suggestions appear

One ordered rule; the first match wins:

1. **Manual Hide** (**Hide Suggestions**): hidden everywhere: the current and earlier suggestions.
2. **Screen sharing detected:** hidden everywhere, unless the user chose **Show Anyway** for this share in this meeting.
3. **Keep Suggestions Floating** is on, or no active Live view is visible: the floating panel only.
4. Otherwise: docked in the Live tab only.

- Hidden means gone: the floating panel closes completely and leaves no strip. Recording status and **Stop Meeting** stay in the menu bar and the recording capsule.
- Hidden stays hidden: a new suggestion never brings it back. Manual Hide survives window changes, docking, Spaces, display reconnects and a direct Switch Meeting, until **Show Suggestions**.
- **Show Suggestions** clears a manual Hide; while sharing is detected it opens the Show Anyway warning instead of bypassing it.
- **Show Anyway…** (menu, only while hidden for sharing) asks first: “People in the meeting may see your suggestions, depending on what you share.” **Cancel** keeps them hidden. The exception ends with a manual Hide, when the share ends or is replaced, and when the meeting ends or is switched. There is no Always Allow.
- Hiding suggestions never hides a shared note window or transcript. Never claim that sharing is always detected or that a window is excluded from capture.
- **Keep Suggestions Floating** is a personal, checked menu preference, off by default and remembered across restarts and Folders. It overrides docking only, never hiding. The Live tab still lists earlier suggestions without copying the current one.
- Moving a reply between floating and docked, or restoring it after Show, never replays its arrival crossfade or its VoiceOver announcement.
- **Compact** (optional, a UI decision) shrinks the floating panel to its context line and capsule. It is not hiding: a new suggestion still appears. Never label Compact as Hide.
