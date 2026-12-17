# Design snapshot

A read-only copy of the two claude.ai artifacts that hold the Turnlilt UI design, so planning and review can read files
in the repository. Start at [INDEX.md](INDEX.md): it lists every artboard with its size, contract and backlog item.

| Path | Holds | Source |
| --- | --- | --- |
| `canvas/` | One `.dc.html` file per artboard and `canvas.json` (pages, frames, order) | [Turnlilt UI](https://claude.ai/artifact/TwLjysDQjb2kYTpmQxSvCN) |
| `design-system/` | Principles, tokens, foundations, writing guide, component specs, logos | [Turnlilt design system](https://claude.ai/artifact/HK4qLwbcgGpg8MKMePhqMi) |
| `source.json` | Artifact versions and export date | |
| `SHA256SUMS` | The sha256 of every copied file | |

The design system covers the interface. The system architecture is in [hla.md](../hla.md) and [lld.md](../lld.md).

## Which source decides

- **Behavior, data and privacy:** [product requirements](../product-design.md), [architecture](../hla.md),
  [contracts](../lld.md) and [accepted decisions](../decisions/README.md). An artboard does not override them, even
  where it says "Decided" or "Applied".
- **Appearance, wording and component anatomy:** this snapshot. Token values come from `design-system/tokens.json`.
- **Scope:** the [delivery plan](../../plans/261215-1455-turnlilt/plan.md). An artboard does not authorize work.

## Interaction decisions

Accepted after reviewing [PR #2](https://github.com/itsthangtran/turnlilt/pull/2) at `ec3518c`. These decisions extend D01, D08, D09 and D14 below. They settle the sharing, floating, Library and back-to-back meeting questions. The v1.1.1 artifacts now draw them, with the gaps noted below. The earlier Start requirements apply to Library as well. See [UX-17 through UX-20](../product-design.md#acceptance-scenarios).

| ID | Decision and trade-off | State in the v1.1.1 artifacts |
| --- | --- | --- |
| D16 | Show Anyway lets presenters read while sharing, at the risk of exposing a reply. Require confirmation for this share and meeting only. Manual Hide wins. | Aligned: warning and Cancel in the menu flow, no strip when hidden, expiry on a new share or meeting. |
| D17 | Keep Suggestions Floating supports reading near the camera. It overrides automatic docking, never privacy. | Aligned: a checked personal preference, off by default. Live keeps history without copying the current reply. |
| D18 | Library Home saves a trip to the menu. It needs the same disclosure space as other entries. | Project, inputs, retention and destination aligned on all three entries, with Open Note and Switch Meeting. Library: draw a denied or missing input too, not only a missing Space. |
| D19 | Switch Meeting avoids mixed transcripts. A safe switch can leave a recording gap. | Aligned: both names, Keep Recording, blocked destination, failed save and failed recheck. |

The other corrections requested after the v1.1 review are applied in v1.1.1: storage and permission wording, retention and recovery, Folder overrides, profile fields, feedback, Resume and the Journey order.

## Main flow decisions

Accepted 2026-12-17 for the product documents, not sprint approval or a claim about shipped behavior. Use [Main flow](canvas/Flows.dc.html) for the journey, [Panel rules](canvas/PanelRules.dc.html) for placement and [Journey](canvas/Journey.dc.html) for the walkthrough. The [product requirements](../product-design.md) settle conflicts with the exported screens.

The last column tracks work in the **source artifacts**, not local edits. Keep outstanding changes visible until a refreshed snapshot demonstrates them. Check each affected component and its state boards in all appearances. The v1.1.1 review compared text, states and specs only, so “Aligned” is not yet a visual check.

| ID | Accepted behavior and reason | State in the v1.1.1 artifacts |
| --- | --- | --- |
| D01 | One explicit Start from the notification or menu avoids a setup window. | Aligned: the same start summary in MeetingNotification, MenuBarMenu and Library, with system audio named. |
| D02 | Remote text requires per-session approval. Provider settings cannot authorize disclosure. | Review before Start, local only, revoke and stopped states aligned. The fields listed in the review still differ: see [Open differences](#open-differences). |
| D03 | Use the series or last Folder in the Space. Switching active project starts a new session to protect earlier evidence. | Aligned: No Folder, missing Space on every entry, switch confirmation, and filing separate from switching. |
| D04 | Personal presets keep setup short. Folder overrides preserve project-specific wording. | Aligned: presets, inherited values, reset, and Folder values that replace personal ones. |
| D05 | Share vocabulary without duplicating company terms in each project. | Aligned: shared hotwords, the merged list and Folder precedence. |
| D06 | A new turn alone cannot interrupt reading. Retire obsolete advice immediately. | Aligned in ReplyRelevance, LivePanel and MeetingLive. |
| D07 | Live owns history so the floating panel stays readable. | Aligned, including the stable reading position. |
| D08 | Camera placement helps on first use. Explicit placement wins thereafter. | Aligned: fallback, drag and reconnect priority. |
| D09 | Hide removes both suggestion surfaces. A collapsed line can still disclose tool use. | Aligned: Hide on both surfaces and one ordered visibility rule. |
| D10 | Capture must remain visible even without a panel. | Aligned: a status glyph beside the unchanged mark, words in the menu and Stop. |
| D11 | Optional local feedback must not crowd spoken text. | Aligned: Useful / Incorrect in Why This, on earlier replies in Live and in note review. |
| D12 | Saved offers Open Note without taking focus. | Aligned: hidden completion, keyboard pause, persistent problems and recovery only for verified data. |
| D13 | Resume keeps one note without reopening a stopped session. | Aligned: a start summary before Resume, boundaries, gaps and per-session playback. |
| D14 | Default Off avoids unexpected audio storage. | Aligned: Off, the choice before each recording, the lock while recording and the playback explanation. |
| D15 | Calendar assists entry. Ask answers explicit questions. Neither needs a Turnlilt account. | No account, optional calendar, Ask scope and a review per question aligned. The cancelled message still differs: see [Open differences](#open-differences). |

Preserve the native Library sidebar and optional decision confirmation. Keep the notification and menu as equal Start paths.

## Canvas questions

These are the dispositions of the nine questions in [Decisions](canvas/Decisions.dc.html), whose v1.1.1 resolutions match. A validation target is not a measured result. Use the [meeting journey checks](../verification.md#meeting-journey-checks).

| ID | Question | Decision or validation target |
| --- | --- | --- |
| Q01 | Sign Out | No account in core. Disconnecting a provider preserves local data. |
| Q02 | Retention | Off by default. Explain the loss of playback and test comprehension. |
| Q03 | Microphone level | Use real input only. Silence is still. Fall back to a static microphone. |
| Q04 | Resume age | Any finished note, with a fresh session and scope checks. |
| Q05 | Saved duration | Start with 10 seconds. Pause for hover or keyboard interaction. Test whether people miss it. |
| Q06 | Ask shortcut | ⌘J is an in-app candidate only. Check conflicts before assignment. |
| Q07 | Style by Space | No. Use personal defaults and optional Folder overrides. |
| Q08 | Join link | Start records only. Joining stays in the calendar or call app. |
| Q09 | Hide shortcut | Provide a configurable global shortcut. Test conflicts and manual recovery while sharing. |

## Open differences

Found in v1.1.1 and not settled. Follow the documents until the user decides. The differences listed for v1.1 are resolved. Do not reopen an accepted decision just because the artifact still differs.

| Topic | The design shows | The documents say |
| --- | --- | --- |
| Cancelled remote Ask | Stopping a question says “Nothing was sent or saved”, with no exception for a remote question already sent. | [Already transmitted text cannot be recalled](../lld.md#ordering-and-failure-rules). Say nothing was sent only when that is true. |
| Fields in the live review | The review lists only transcript excerpts and Folder context. The profile (name, aliases, role), speaking preferences and the meeting objective are neither listed as shared nor excluded. | Show [every allowed field](../lld.md#ordering-and-failure-rules) before opt-in. |

## How to read an artboard

The markup inside `<x-dc>` is the layout. `{{name}}` holes are filled by `renderVals()` in the
`<script type="text/x-dc">` block, `<sc-for>` repeats, `<sc-if>` branches, and `<dc-import name="LivePanel" …>` embeds
another artboard with props. Each `-States` file shows one component in all its states and four appearances. Meeting
content, names and email addresses are sample data.

Native controls are HTML stand-ins. Build the real macOS control, and use the SF Symbol names in
[Icons](design-system/components/Icons/README.md).

Opening a file in a browser does not render it: the canvas runtime is not copied. Also left out are the canvas copy of
the tokens, component previews, archived components, and the app icon images and web font that some artboards link to.

## Refresh it

Change the design in the artifact, never in `canvas/` or `design-system/`. Then run `/design-snapshot` in Claude Code
([instructions](../../.claude/skills/design-snapshot/SKILL.md)), which needs the claude.ai connector of the account that owns
both artifacts. Check the snapshot without network access:

```bash
node scripts/design-snapshot.mjs --check
```

It fails on a missing, extra or hand-edited file, an unmapped artboard, a dead contract link or a stale index. It
cannot tell whether the live artifacts have moved on.
