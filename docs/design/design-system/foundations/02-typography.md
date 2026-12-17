# Typography

Sizes, line heights and weights are in the **Typography** view. Use the system font APIs (default, serif, monospaced design), never family names.

| Family | Use for |
|---|---|
| **SF Pro** | Everything live and interactive: the panel, controls, navigation, settings, metadata, transcript, hotwords |
| **New York** | Long reading after the meeting: note titles, summaries, decisions, quotes from the transcript. Never in the panel or UI labels |
| **SF Mono** | Technical identifiers in technical contexts (issue keys, build IDs). Never in spoken text or hotwords |

## Styles

| Style | Use |
|---|---|
| `app-title`, `app-title-2` | Window and pane titles; section titles in settings |
| `app-headline` | Row titles, group headers |
| `app-body` | Default UI text |
| `app-callout` | Help text under controls, short explanations |
| `app-caption` | Metadata and timestamps; the smallest app size. Keeps metadata in notes from reading as prose |
| `app-mono` | Identifiers and timecodes in technical contexts |
| `note-title`, `note-heading`, `note-body` | The meeting note; `note-body` at a 60–72 character measure |
| `note-quote` | Quotes from the transcript (What was said), italic |
| `live-*` | The live panel only (*Live panel*) |

## Rules

- **Emphasis** by weight or by the opener/follow-up relationship. Italic only for quotes; underline only for links on hover.
- **Tabular figures** in timers, timestamps, durations and tables; proportional in prose and speech.
- **Identifiers in notes** (`orders-v2`) stay in SF Pro, not mono, so the serif page is not broken by code styling.
- **No hyphenation.** Pretty wrapping in notes and the panel. Truncate with a tail ellipsis only in single-line list rows, never in spoken text or decisions.
- **No added tracking**; the system tracking is correct.
- **Vietnamese:** names keep their full diacritics everywhere (*Nguyễn Thị Phương Thảo*). Line heights of at least 1.3× (live) and 1.5× (notes) keep stacked diacritics clear.
- **Localization:** strings tolerate 30–40% expansion; buttons size to their labels.
- **Previews:** New York renders only in Safari; other browsers show Source Serif 4.
