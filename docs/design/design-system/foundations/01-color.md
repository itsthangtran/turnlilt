# Color

Reference roles, never hex values. Values for Light, Dark and both Increase Contrast appearances are in the **Colors** view.

## Native or Turnlilt

- **Native colors** for native controls, sidebar and toolbar materials, selection in native lists, and focus rings on native views. They follow the user’s accent and system settings.
- **Turnlilt roles** for the live panel, window content (`bg-window`), custom lists, the transcript, decisions and all states. The menu bar status item is a template image: macOS colors it, Turnlilt never does.
- Declare Turn Green as the app’s **AccentColor** with the `accent-fill` values. macOS draws white labels on accent fills, which is why `accent-fill` is darker than `accent` in Dark. Native controls show it only when the user picks the Multicolor accent (verify). Turnlilt-drawn green (start cue, custom selection, confirmed decisions) always uses `accent`.

## Roles

| Group | Tokens | Rule |
|---|---|---|
| Surfaces | `bg-window`, `bg-sidebar`, `bg-panel`, `bg-elevated`, `bg-subtle`, `bg-selected` | Warm neutrals near the system greys. `bg-panel` is always opaque. |
| Text | `text-primary`, `text-secondary`, `text-tertiary`, `text-disabled`, `text-on-accent` | Spoken text uses only `text-primary` (opener) and `text-secondary` (follow-ups). `text-tertiary` never carries speech. `text-on-accent` goes only on `accent-fill`. |
| Fills | `fill-hover`, `fill-pressed` | Translucent overlays for hover and press on Turnlilt-drawn controls only, so they read on any surface, including `bg-subtle`. Increase Contrast doubles them. Native controls draw their own. |
| Lines | `separator`, `border-strong` | `separator` is decoration. A boundary that identifies a control or state uses `border-strong`. |
| Accent | `accent`, `accent-fill`, `accent-subtle`, `focus-ring` | Turn Green: start cue, selection, focus, links, confirmed decisions. Nothing else. `accent` for green text and marks, `accent-fill` for green surfaces under white text. |
| States | `state-listening`, `state-warning`, `state-error`, `state-success` | One job each, always with a shape or words. |

## States

- **Recording:** a template status glyph beside the menu bar mark (`record.circle`), words (“Recording · 12 min”) and the microphone level in `state-listening`. No red dot and no colored logo; Stop is a neutral square. Capture states are told apart by shape (*RecordingStatus*), never by color.
- **Saved:** `state-success` with `checkmark.circle` and words. **Incomplete Recording** is a warning, **Save Failed** an error.
- **Warning** (degraded but working: a lost source, suggestions unavailable, a duplicate hotword): `state-warning` with `exclamationmark.triangle`, plus words.
- **Error** (needs action: a failed save, a denied permission, invalid input): `state-error` with `xmark.octagon`, words and a next step.
- **Info:** `info.circle` in `text-tertiary`; no state color.
- **Success:** `state-success` (Turn Green) always with a checkmark. Green alone never means success.

## Contrast floors

Hold these in every appearance; recheck after any color change.

- Spoken text (`text-primary`, `text-secondary` on `bg-panel`): **7:1**.
- All other text: 4.5:1. In Increase Contrast, all text: 7:1.
- `text-on-accent` on `accent-fill`, `accent` on any surface: 4.5:1.
- `state-listening`, `border-strong`, icons and focus rings: 3:1.

## Don’t

- Add a second accent, a gradient or a tint scale.
- Put Turn Green on large areas; the largest is a confirmed-decision band.
- Lighten `text-secondary` to quiet the follow-ups; size and weight already do that.
