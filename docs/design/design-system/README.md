Turnlilt is a native macOS meeting copilot for people who work in English as a second language: during a live meeting it suggests what the user could say next, without pulling their attention from the conversation. These rules cover the live suggestion panel, the meeting note window around it, and the note afterwards.

**Status:** v1.1.1 · 17 Dec 2026 · consistency patch of v1.1 (storage, permission and recovery; suggestion visibility; meeting entry and switching). No visual change. What is decided and what still needs a native build or participant testing: *Decisions and validation*, below.

## The idea

Be native everywhere except where speaking happens. Use standard macOS windows, controls, menus and materials. Spend identity in three places only: **how a spoken reply is set** (phrase-set lines, numbered sentences, a green start cue), **how a meeting is asked about** (the ask field, with quotes from the transcript), and **how a meeting reads afterwards** (a typeset page in New York). Turn Green (`accent`) means one thing: *start here*.

## Principles

1. **The words are the interface.** On the live panel, show only what helps the user say the sentence. No badges, avatars, model names, confidence scores, cards, feedback controls or icons inside a reply.
2. **Still until it matters.** A useful reply stays while it is still relevant; it changes only on a meaningful change in the conversation, with a short crossfade. Never stream words, highlight the current word, auto-scroll, time out or pulse.
3. **Native first, distinctive on purpose.** Use the native control whenever macOS has one. Custom design is reserved for the spoken reply, the ask field, recording status beside the mark, and long reading.
4. **Shape means, color confirms.** Every state is readable without color: by shape, position or words. Each color role has one job.
5. **Honest.** Say plainly when something is unavailable, incomplete or failed; never fake progress, certainty, completion or activity.
6. **Local first, in plain view.** Audio stays on this Mac. Speech recognition runs here. Only text you approve can be sent to a service: each recording or question is reviewed first, says where and why, and can be stopped; nothing is sent retroactively. The user can always tell whether Turnlilt is recording.
7. **Comfortable for hours.** Warm neutrals instead of pure white, high but not glaring contrast, one accent, quiet metadata, a genuinely dark Dark mode.

## Native or custom

| Use the native macOS element | Build from tokens |
|---|---|
| Windows, sheets, sidebar, toolbar | The spoken reply (SpokenResponse) |
| Buttons, toggles, checkboxes, pop-ups, segmented controls, text and token fields | Asking about meetings (AskField): the field and its answer with quotes |
| Menus (including the menu bar menu), tooltips, progress, disclosures | Recording status beside the mark and the recording capsule with its microphone level (RecordingStatus) |
| Materials, shadows, focus rings, SF Symbols | Inline messages (InlineMessage); long-reading layouts in New York (`note-*` styles) |
| | The meeting start pop-up (MeetingNotification, on the UI canvas): name, time, one Start Meeting button; `bg-elevated`, `radius-l`, `shadow-popover` |
| | The floating control bars (playback, the ask field): an opaque capsule, `bg-elevated`, `radius-full`, `shadow-popover`; never glass |

Native elements take the user’s accent color and system settings; Turnlilt supplies labels, layout and the accent (`accent-fill`). Previews draw native elements as HTML stand-ins: match the native look, never copy the stand-in.

## Logo

The **Lilt**: a short `accent` dash on the baseline, then one stroke that rises and settles like a spoken sentence. Use the files in **Logos**; see **Logo** for construction, colorways, clear space and misuse. Two inks only (ink and Turn Green) or one ink as a template. The wordmark is “turnlilt” in lowercase SF Pro Display Semibold. The mark identifies Turnlilt and never shows state: recording status is a separate glyph beside it (*RecordingStatus*).

## Voice

Plain and short. Title Case for buttons and menu items (**Start Meeting**, **Stop Meeting**, **Hide Suggestions**, **Show Suggestions**, **Open Note**, **Why This**); sentence case everywhere else. Say what happened and what continues: “Microphone disconnected. Recording continues with system audio.” Never mention AI or models, never say “I”, never apologize. Product words (Space, Folder, Meeting note, Live, Suggestion, Ask, Keep Audio): *Content & writing*.

## Components by job

| Job | Components |
|---|---|
| Brand | Logo |
| Live suggestions | SpokenResponse, ReadingSizes, LivePlayground, SuggestionFeedback |
| Recording and saving | RecordingStatus, MeetingLifecycle, InlineMessage |
| Privacy and audio | PrivacyDisclosure, AudioRetention |
| Preferences | PreferenceInheritance |
| Asking | AskField |
| Native references | NativeControls, NativeMenus, Icons |

Screens, navigation and complete journeys belong to the Turnlilt UI design, which composes these parts.

## For implementation

- **Tokens:** `assets/Exports/turnlilt-tokens.json` (Swift-style names, four appearances, type, reading sizes, spacing, radius, motion). One Color Set per color role in Xcode.
- **Symbols:** *Icons* lists every SF Symbol by name and where it appears.
- **Screens, states and specs:** the Turnlilt UI canvas: one page per product area, each component above its states, plus Specs (window sizes, panel position, keyboard).
- **Native first:** anything in the left column of *Native or custom* is the system control, not a rebuild of the preview.

## Decisions and validation

**Accepted (v1.1, corrected in v1.1.1):** the vocabulary in *Content & writing*; recording status separate from the logo; the microphone level as a functional meter; inputs: a denied input blocks Start, a lost input leaves a marked gap, the last lost input ends the recording as incomplete; where suggestions appear, by one ordered rule (manual Hide, detected sharing with Show Anyway, Keep Suggestions Floating, docked); replies replaced on a meaningful change in relevance; optional, local feedback; remote processing reviewed per recording (live suggestions, before Start) and per question (Ask), never mid-recording or retroactively; Keep Audio set before each recording and locked while it runs; save failures that say what, if anything, can be recovered; the start summary (Space, Folder, inputs, Keep Audio, processing) wherever a meeting starts; Switch Meeting as its own sequence; Folder values replace personal ones, only hotwords merge; no Turnlilt account.

**Needs a native build:** the status glyph beside the mark in a crowded menu bar and behind the notch; how macOS hides status items when space runs out; microphone level smoothing; screen-sharing detection and its gaps (never guaranteed); docking, Hide and Show Anyway across Spaces, full screen and display reconnects; time to stop, save and recheck during Switch Meeting; what can actually be recovered after a failed save; sheet sizes at large text; all contrast at 1×.

**Needs participant testing:** whether people notice the status glyph; when a reply should be replaced; whether Compact is needed; whether feedback is used; whether both privacy reviews are understood (where text goes, what is not shared, for how long); whether the start summary is read before Start.

**Not checked in this artifact:** keyboard order, VoiceOver output and Reduce Motion were specified, not run; previews are HTML stand-ins. Each component’s *Validation* line lists its own open items.
