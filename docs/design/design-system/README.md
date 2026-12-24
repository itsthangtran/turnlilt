Turnlilt is a native macOS meeting copilot for people who work in English as a second language: during a live meeting it suggests what the user could say next, without pulling their attention from the conversation. These rules cover the live suggestion panel, the meeting note window around it, and the note afterwards.

**Status:** v1.2.2 · 24 Dec 2026 · simplification, with one rule for button shape (*Native*) and one for times (*Content & writing*). Fifteen components became seven; colors, type, spacing and the logo are unchanged.

## The idea

Be native everywhere except where speaking happens. Use standard macOS windows, controls, menus and materials. Spend identity in three places only: **how a spoken reply is set** (phrase-set lines, numbered sentences, a green start cue), **how a meeting is asked about** (the ask field, with quotes from the transcript), and **how a meeting reads afterwards** (a typeset page in New York). Turn Green (`accent`) means one thing: *start here*.

## Principles

1. **The words are the interface.** The live panel shows only what helps the user say the sentence.
2. **Show only what’s unusual.** No text means everything is normal: processed on this Mac, audio not kept, inputs working. Anything else adds one line, with at most one button.
3. **One place for each thing.** The current reply is in the panel, history is in the note, choices are in Settings.
4. **Still until it matters.** A useful reply stays until the conversation changes. Never stream, scroll, count down or pulse.
5. **Native first.** Use the macOS control whenever there is one.
6. **Shape means, color confirms.** Every state is readable without color.
7. **Honest.** Say plainly when something is missing or failed. The user can always tell whether Turnlilt is recording, and nothing leaves this Mac without their approval.
8. **Comfortable for hours.** Warm neutrals, high contrast without glare, one accent, a dark Dark mode.

## Native or custom

| Use the native macOS element | Build from tokens |
|---|---|
| Windows, sheets, sidebar, toolbar | The spoken reply (SpokenResponse) |
| Buttons, toggles, checkboxes, pop-ups, segmented controls, text and token fields, including the control row under a window’s title | Asking about meetings (AskField): the field and its answer with quotes |
| Menus (including the menu bar menu), tooltips, progress, disclosures | Recording status beside the mark, and the microphone level (RecordingStatus) |
| Materials, shadows, focus rings, SF Symbols | Inline messages (InlineMessage); long-reading layouts in New York (`note-*` styles) |
| | The meeting start pop-up (MeetingNotification, on the UI canvas): name, time, one native button, and one line only when something is unusual; `bg-elevated`, `radius-l`, `shadow-popover` |
| | The floating control bars (playback, the ask field): an opaque capsule, `bg-elevated`, `radius-full`, `shadow-popover`; never glass |

Native elements take the user’s accent color and system settings; Turnlilt supplies labels, layout and the accent (`accent-fill`). Previews draw native elements as HTML stand-ins: match the native look, never copy the stand-in.

## Logo

The **Lilt**: a short `accent` dash on the baseline, then one stroke that rises and settles like a spoken sentence. Use the files in **Logos**; see **Logo** for construction, colorways, clear space and misuse. Two inks only (ink and Turn Green) or one ink as a template. The wordmark is “turnlilt” in lowercase SF Pro Display Semibold. The mark identifies Turnlilt and never shows state: recording status is a separate glyph beside it (*RecordingStatus*).

## Voice

Plain and short. Title Case for buttons and menu items; sentence case everywhere else. Never mention AI or models, never say “I”, never apologize. Words and exact wording: *Content & writing*.

## Components

| Component | For |
|---|---|
| Logo | The mark and wordmark |
| SpokenResponse | The live panel: the reply, its states, reading sizes and feedback |
| RecordingStatus | Menu bar glyph, microphone level, the result of stopping |
| InlineMessage | One sentence and one fix |
| AskField | Questions about a meeting or a Folder |
| Native | macOS controls, the menu bar menu and alerts |
| Icons | Every SF Symbol by name |

Screens and flows are on the Turnlilt UI canvas. Rules about privacy, audio retention, saving and recovery belong to the product documents; earlier component pages that held them are under *archived*.

## For implementation

- **Tokens:** `assets/Exports/turnlilt-tokens.json` (Swift-style names, four appearances). One Color Set per color role.
- **Symbols:** *Icons* lists every SF Symbol by name.
- **Native first:** anything in the left column of *Native or custom* is the system control, not a rebuild of the preview.

## What is decided and what isn’t

Accepted by the product owner and drawn; **not tested**. Previews are HTML stand-ins, not proof of macOS behavior. Each component’s *Validation* lists what needs people and what needs a native build.

**Deferred:** remote suggestions and remote Ask. There is no design for them here; draw them when on-device quality is known. Their security rules stay in the product documents.
