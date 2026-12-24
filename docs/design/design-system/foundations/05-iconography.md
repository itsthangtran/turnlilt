# Iconography

**SF Symbols only**, plus one custom glyph: the Turnlilt mark, used as the menu bar icon (*Logo*). The **Icons** component lists every symbol in use by name.

## Recording status

The mark never changes. One SF Symbol may sit after it in the same status item, as a template image: `record.circle` recording, `exclamationmark.circle` recording with a problem, `exclamationmark.triangle` needs attention (*RecordingStatus*). A circle means recording is on.

## Rules

- **Weight:** Regular next to Regular text, Semibold only next to Semibold text. One weight per view.
- **Size:** let the symbol inherit the label’s font, about 1.15× its size (13pt text → 15pt icon). Never fix sizes.
- **Alignment:** on the first-line baseline of the label. Alert icons and spinners share one 14pt box so their labels start at the same edge.
- **Color:** monochrome or hierarchical, in a text role or one state color. No multicolor symbols. Exception: sidebar row icons use `accent`, as macOS 27 colors sidebar icons with the accent color; the row label stays `text-primary`.
- **Effects:** symbols don’t animate, except the system replace transition when one swaps for another (play ↔ pause); instant with Reduce Motion.
- **Inventory:** every symbol in use is listed by name in *Icons*, which is the handoff list for the app.
- **Words first:** actions (Start, Stop, Confirm) and every warning use words. An icon alone only for repeated, universal controls with a tooltip and an accessibility label (play/pause). Never an icon inside a spoken reply.

## Alerts

| Level | Symbol | Color | Example |
|---|---|---|---|
| Info | `info.circle` | `text-tertiary` | Rare; usually say nothing |
| Warning | `exclamationmark.triangle` | `state-warning` | “Microphone disconnected” |
| Error | `xmark.octagon` | `state-error` | “This meeting couldn’t be saved” |

One icon per message, at its start, always with words; errors add a next step. Warning and error never share a shape. When suggestions fail, the panel leads its context line with the warning glyph and says what still works; no alert, and the mark never changes shape. **Success** (`checkmark.circle`, `state-success`) is used only for a saved note and a confirmed decision.

## Menus

Turnlilt’s own menu items have no icons. Use one only to identify what words cannot (a device in a device list). Never on actions such as Hide, Pause or Stop. Icons that macOS 27 adds to standard items (Settings…, Quit and similar) stay as the system draws them; don’t add or remove them.
