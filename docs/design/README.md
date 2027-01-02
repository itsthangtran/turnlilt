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

## v1.2 decisions

Accepted 2026-12-24, for the product documents and the design, not as sprint approval or a claim about shipped behavior. The [proposal](https://github.com/itsthangtran/turnlilt/blob/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans/reports/261224-1246-proposal-docs-design-v1-2.md) records what each change costs. None of it has been tested with participants or on macOS.

**Principle:** show only what is unusual. No text means on-device processing, no kept audio and both inputs available. The core still checks everything before Start.

- The current reply is only in the live panel. It never docks, so no setting for that is needed.
- Keep Audio is set only in Settings.
- One note window serves the meeting during and after recording.
- Ask uses the page as its scope.
- The meeting objective is removed. Remote screens, Project Brief and questions across a Space are [deferred](../product-design.md#deferred).

v1.2.1 changes appearance only: native control size decides button shape, and Start is the prominent button on every surface. The rule is in [Native](design-system/components/Native/README.md).

v1.2.2 fixes review findings without adding a feature. A time beside a line counts from the start of that recording, and clock times appear only in the note heading and gap markers. Neutral buttons, selected segments and hotwords are visible in Dark. The action is named Open Note everywhere.

The tables below give the current behavior per ID. “Drawn” means the v1.2 artifacts show it, not that it was verified.

## Interaction decisions

First accepted after reviewing [PR #2](https://github.com/itsthangtran/turnlilt/pull/2) at `ec3518c`, revised for v1.2. See [UX-17 through UX-20](../product-design.md#acceptance-scenarios).

| ID | Decision and trade-off | State in the v1.2 artifacts |
| --- | --- | --- |
| D16 | Show Suggestions lets presenters read while sharing, at the risk of exposing a reply. Require confirmation for this share and meeting only. Manual Hide wins. | Drawn. One menu item instead of a separate Show Anyway. |
| D17 | Withdrawn. The current reply never leaves the panel, so there is no docking to override. The panel can cover the note window, and the user can move it. | Drawn. |
| D18 | Library Home saves a trip to the menu. It resolves and checks the same setup as the other entries. | Drawn for the default. The exception line and a blocked Start are drawn in the pop-up and menu, not in Library. |
| D19 | Switch Meeting avoids mixed transcripts. A safe switch can leave a recording gap. Ask once, with Keep Recording as the default. | The question is drawn. A blocked destination, failed save and failed recheck reuse the ordinary messages and are not drawn as a sequence. |

## Main flow decisions

First accepted 2026-12-17, revised for v1.2. Use [the overview](canvas/Main.dc.html) for the surfaces, [Decisions](canvas/Decisions.dc.html) for rules the screens do not show and [Journey](canvas/Journey.dc.html) for the walkthrough. The [product requirements](../product-design.md) settle conflicts with the exported screens.

| ID | Accepted behavior and reason | State in the v1.2 artifacts |
| --- | --- | --- |
| D01 | One explicit Start from the notification, menu or Library avoids a setup window. Show the meeting, its Folder and at most one exception. | Drawn. |
| D02 | Remote suggestions require a session grant. Remote Ask needs a separate grant per request. Provider settings authorize neither. | Not drawn. [Deferred](../product-design.md#deferred). |
| D03 | Use the series or last Folder in the Space. Switching active project starts a new session to protect earlier evidence. | Drawn, except a missing Space. The app has projects in place of folders, and a change of project [moves the note](../product-design.md#the-note-and-the-library) of the same session. |
| D04 | Personal presets keep setup short. A Folder can choose another style. | Drawn. |
| D05 | Share vocabulary without duplicating company terms in each project. | Folder hotwords drawn. Shared Space hotwords have no screen. |
| D06 | A new turn alone cannot interrupt reading. Retire obsolete advice immediately. | Written in Decisions and the design system. |
| D07 | The note window owns history so the panel stays readable. It never shows the current reply. | Drawn. |
| D08 | Camera placement helps on first use. Explicit placement wins thereafter. | Written in Decisions. |
| D09 | Manual Hide removes the panel and hides earlier suggestions in the note window. A collapsed line can still disclose tool use. | Panel removal drawn in Journey. The hidden list in the note is written, not drawn. |
| D10 | Capture must remain visible even without a panel. | Drawn: a status glyph beside the unchanged mark, words in the menu and Stop. |
| D11 | Optional local feedback must not crowd spoken text. Offer it only in Why This, during the meeting. | Drawn. |
| D12 | Saved offers Open Note without taking focus. | Drawn, with incomplete and failed saves. |
| D13 | Resume keeps one note without reopening a stopped session. One click, with the checks used for Start. | Drawn: the button and the marked gap. |
| D14 | Default Off avoids unexpected audio storage. Set it only in Settings. | Drawn, with the exception line in the pop-up. |
| D15 | Calendar assists entry. Ask answers explicit questions. Neither needs a Turnlilt account. | Drawn. |

Preserve the native Library sidebar and optional decision confirmation. Keep the notification and menu as equal Start paths.

## Canvas questions

These are the dispositions of nine questions raised by the v1.1 canvas. A validation target is not a measured result. Use the [meeting journey checks](../verification.md#meeting-journey-checks).

| ID | Question | Decision or validation target |
| --- | --- | --- |
| Q01 | Sign Out | No account in core. Disconnecting a provider preserves local data. |
| Q02 | Retention | Off by default, set only in Settings. Explain the loss of playback and test comprehension. |
| Q03 | Microphone level | Use real input only. Silence is still. Fall back to a static microphone. |
| Q04 | Resume age | Any finished note, with a fresh session and scope checks. |
| Q05 | Saved duration | Start with 10 seconds. Pause for hover or keyboard interaction. Test whether people miss it. |
| Q06 | Ask shortcut | ⌘J is an in-app candidate only. Check conflicts before assignment. |
| Q07 | Style by Space | No. Use the personal style and an optional Folder style. |
| Q08 | Join link | Start records only. Joining stays in the calendar or call app. |
| Q09 | Hide shortcut | Provide a configurable global shortcut. Test conflicts and manual recovery while sharing. |

## Open differences

Behavior the [product requirements](../product-design.md) decide and the v1.2 artifacts do not show, or show only in part. Do not edit exported files here. Draw each one before the backlog item that needs it.

| Behavior | In v1.2 | Needed before |
| --- | --- | --- |
| Project sources | Add Source, preparation, removal and Why This citations are not drawn. Folder Settings is the likely place. | K01, K02 |
| Shared Space hotwords (D05) | No editing surface. | S05, if a Space needs them |
| Missing Space (D03) | Start blocked until a Space is chosen is not drawn. | S05 |
| Blocked Start in Library (D18) | Drawn in the pop-up and menu only. | S10 |
| Switch failures (D19) | No sequence for a blocked destination, failed save or failed recheck. | S02 |
| Playback (D14) | The player is drawn. Expired or missing audio is not. | S10 |
| Cancelled question (D20) | Stop is drawn. The message after it is not. Local work says “Stopped.” | ASK1 |
| Hidden suggestions in the note (D09) | Written, not drawn. | S07 |

Remote review (D02, D21), Project Brief (D22, D23) and provider setup (D24) have no v1.2 design by decision. Reopen them with the [deferred work](../product-design.md#deferred), and never show a real key, private excerpt or generated claim as a verified decision.

## How to read an artboard

The markup inside `<x-dc>` is the layout. `{{name}}` holes are filled by `renderVals()` in the
`<script type="text/x-dc">` block, `<sc-for>` repeats, `<sc-if>` branches, and `<dc-import name="LivePanel" …>` embeds
another artboard with props. Each `-States` file shows its component’s states: the first in four appearances, the rest in Light. `Start-States` covers the pop-up and the menu. Meeting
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
