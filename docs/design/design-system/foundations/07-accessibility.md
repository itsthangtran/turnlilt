# Accessibility

The product exists to help people read and speak under pressure; these are requirements, not extras.

| Area | Requirement |
|---|---|
| Contrast | The floors in *Color*: spoken text 7:1 in every appearance. |
| Increase Contrast | Use its token values; the panel gets a solid outline. |
| Reduce Transparency | Reading surfaces are already opaque; the sidebar falls back to `bg-sidebar`. |
| Liquid Glass setting (macOS 27) | Chrome must stay legible from clear to tinted; reading surfaces never change with it. |
| Reduce Motion | See *Motion*. |
| Text size | Live reading sizes S–XL; app text follows system text-size settings. Nothing breaks at XL. |
| Without color | Every state has a shape and words (*Iconography*, *InlineMessage*). |
| Keyboard focus | Native focus rings on native views; `focus-ring`, 3pt outside the shape, on custom views. |
| Assistive technology | Every glyph and icon-only control has a text label. Decorative marks (sentence numbers, the turn dash) are hidden; text reads in visual order. |
| 1× displays | Size M keeps the opener at 22pt; status glyphs use their optical size below 12pt. |
