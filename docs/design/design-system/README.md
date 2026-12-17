Turnlilt is a native macOS meeting copilot for people who work in English as a second language: during a meeting it suggests what the user could say next. These rules cover the live suggestion panel, the app around it, and the meeting note afterwards.

**Status:** v1.0 · ready for implementation · 17 Dec 2026. Open product questions are listed on the canvas (Overview › Decisions); they affect single screens, not these rules.

## The idea

Be native everywhere except where speaking happens. Use standard macOS windows, controls, menus and materials. Spend identity in three places only: **how a spoken reply is set** (phrase-set lines, numbered sentences, a green start cue), **how a meeting is asked about** (the ask field, with quotes from the transcript), and **how a meeting reads afterwards** (a typeset page in New York). Turn Green (`accent`) means one thing: *start here*.

## Principles

1. **The words are the interface.** On the live panel, show only what helps the user say the sentence. No badges, avatars, model names, confidence scores, cards or icons inside a reply.
2. **Still until it matters.** Change only with a short crossfade. Never stream words, highlight the current word, auto-scroll or pulse.
3. **Native first, distinctive on purpose.** Use the native control whenever macOS has one. Custom design is reserved for the spoken reply, the ask field and long reading.
4. **Shape means, color confirms.** Every state is readable without color: by shape, position or words. Each color role has one job.
5. **Honest.** Say plainly when something is unavailable or failed; never fake progress, certainty or completion.
6. **Comfortable for hours.** Warm neutrals instead of pure white, high but not glaring contrast, one accent, quiet metadata, a genuinely dark Dark mode.

## Native or custom

| Use the native macOS element | Build from tokens |
|---|---|
| Windows, sidebar, toolbar | The spoken reply (SpokenResponse) |
| Buttons, toggles, checkboxes, pop-ups, segmented controls, fields | Asking about meetings (AskField): the field and its answer with quotes |
| Menus, tooltips, progress, disclosures | Inline messages (InlineMessage) |
| Materials, shadows, focus rings, SF Symbols | Long-reading layouts in New York (`note-*` styles) |
| | The meeting start pop-up (MeetingNotification): name, time, one Start Meeting button; `bg-elevated`, `radius-l`, `shadow-popover` |
| | The floating control bars (playback, and the ask field at the bottom of a window): an opaque capsule, `bg-elevated`, `radius-full`, `shadow-popover`; never glass |

Native elements take the user’s accent color and system settings; Turnlilt supplies labels, layout and the accent (`accent-fill`). Previews draw native elements as HTML stand-ins: match the native look, never copy the stand-in.

## Logo

The **Lilt**: a short `accent` dash on the baseline, then one stroke that rises and settles like a spoken sentence. Use the files in **Logos**; see **Logo** for construction, colorways, clear space and misuse. Two inks only (ink and Turn Green) or one ink as a template. The wordmark is “turnlilt” in lowercase SF Pro Display Semibold. The mark identifies Turnlilt and never shows state: the menu bar icon is the template mark alone, and status is always said in words.

## Voice

Plain and short. Title Case for buttons and menu items (**Start**, **Stop Meeting**, **Hide Suggestions**, **Show Suggestions**, **Why This**); sentence case everywhere else. Say what happened and what continues: “System audio lost. Recording continues from your microphone.” Never mention AI or models, never say “I”, never apologize. Full rules: *Content & writing*.

## For implementation

- **Tokens:** `assets/Exports/turnlilt-tokens.json` (Swift-style names, four appearances, type, reading sizes, spacing, radius, motion). One Color Set per color role in Xcode.
- **Symbols:** *Icons* lists every SF Symbol by name and where it appears.
- **Screens, states and specs:** the Turnlilt UI canvas: one page per product area, each component above its states, plus Specs (window sizes, panel position, keyboard).
- **Native first:** anything in the left column of *Native or custom* is the system control, not a rebuild of the preview.
