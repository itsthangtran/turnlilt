# Layout & surfaces

Spacing, radius and shadow values are in their views. The spacing scale is small on purpose: add no value without a job.

## Layout

- **Density:** standard macOS density in the app. Generous space only in the panel and the meeting note, where reading happens.
- **Alignment:** text aligns to a leading edge. Form labels sit on the first-line baseline of their control; a group label aligns with its first item. Rows that pair an icon with text share one 20pt icon column.
- **Reading column:** meeting notes in a centered column of 620pt maximum, at least `space-8` each side.
- **Targets:** native control sizes; custom click targets at least 24 × 24pt.
- **Edges:** text at least `space-3` from a surface edge.
- **Running out of space:** drop metadata first, then truncate single-line labels. Settings panes stack below 520pt width.

## Surfaces

1. `bg-window`: notes, library, settings.
2. Sidebar: native sidebar material; `bg-sidebar` only as the Reduce Transparency fallback.
3. `bg-panel`: the live panel.
4. `bg-elevated`: popovers, sheets and menus; prefer native ones.

Separate with `separator` or a change of surface, never boxes inside boxes: at most one container level per window region.

- **Radius:** `radius-s`, `radius-m`, `radius-l` for Turnlilt-drawn shapes only; `radius-full` only for the floating control bars (playback and the ask field) and their controls, and for preview stand-ins of large native controls, which macOS 26 and later draw as capsules (see *Native*: size sets the shape). Never restyle native controls or windows. Window corners are drawn by the system (macOS 27 uses one, less rounded radius for every window); the `radius-l` corner on a window in previews is a stand-in only.
- **There is no radius above 12pt.** A larger corner is a capsule, half its own height (14pt on a 28pt control, 24pt on the ask field), or the ask tray that wraps one.
- **Which radius:** `radius-l` for surfaces (panel, cards, popovers, decisions); `radius-m` for rows, custom buttons, inline messages and icon tiles; `radius-s` for small marks and tokens; `radius-full` as above. A shape inside another keeps the outer radius minus the inset, rounded to a token. The reverse holds for a surface that wraps a capsule: the ask tray around the 48pt field is the field’s radius plus the inset (24 + 4 = 28pt), so the two corners stay concentric. Glyph geometry and the app-icon mask keep their own shapes. Thin bars (the microphone level, the playback track, the accent bar beside an event) take `radius-full`: their ends are round, whatever their thickness.
- **Shadows:** only the panel (system window shadow; `shadow-panel` is the preview stand-in), native popovers and menus, and the two Turnlilt-drawn floating surfaces: the meeting start pop-up and the floating control bars, including the ask field and its answer (`shadow-popover`). Rows, decisions and quotes use a fill or a hairline.
- **Materials:** Liquid Glass and vibrancy only on chrome without reading text (toolbar, sidebar, menus), as macOS applies them. Reading text always sits on an opaque surface, so its contrast never depends on the wallpaper. In macOS 27 people can set Liquid Glass anywhere from clear to tinted (System Settings > Appearance); the panel, popovers, the meeting start pop-up and the floating bars stay opaque at every setting, and chrome next to them must read well at both ends.
- **Toolbar edge:** under a window’s toolbar, use the system scroll edge effect, which appears when content scrolls beneath it. No hairline or fill under the toolbar at rest; Turnlilt never draws its own.
