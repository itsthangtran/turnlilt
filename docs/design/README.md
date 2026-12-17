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

The current design is v1.0, marked "ready for implementation" by its author. That describes the design, not approval of
a sprint, and it does not settle the differences below.

## Open differences

The design was drawn after the documents and departs from them here. Until the user settles a row, follow the
document. When a row is settled, update the document or the artifact, then delete the row.

| Topic | Documents | Design |
| --- | --- | --- |
| Before Start | Show the selection, capture sources, retention and destination before Start ([before the meeting](../product-design.md#before-the-meeting)). | One click starts recording. No start window and no source choice. |
| Remote disclosure | Remote text needs a grant that shows destination, purpose and fields, and can be revoked ([lifecycle rules](../lld.md#ordering-and-failure-rules), UX-09). | No artboard shows the destination, the grant or revocation. |
| Folder at Start | Ask when the previous selection is gone (UX-13). Context is pinned at Start; a move never reassigns it ([context resolution](../lld.md#context-resolution)). | Chosen automatically from the calendar series or last use, and changeable during the meeting. |
| Speaking style | Personal default with Folder overrides, response language, brevity and optional instructions ([speaking preferences](../product-design.md#speaking-preferences)). | One of three styles for the whole app. Override per Space is an open question. |
| Hotwords | Space and Folder terms are merged ([context resolution](../lld.md#context-resolution)). | Edited per Folder only. |
| Replacing a reply | Never replace a relevant reply mid-read for a routine update ([panel events](../product-design.md#what-changes-on-the-panel)). | Replaced when a new turn starts. |
| Earlier replies | Reviewed in the panel with "Back to live" (UX-07). | No review mode in the panel. Earlier replies are in the note window's Live tab. |
| Panel placement | The panel follows the display the person chose last time and returns there on reconnect ([during the meeting](../product-design.md#during-the-meeting), UX-01). | It opens at the top center of the display that holds the camera, and remembers a position per display ([Specs](canvas/Specs.dc.html)). |
| Hiding the panel | Hide removes the panel; the menu bar keeps status and Stop (UX-02). The participant hides it before sharing. | Hide collapses it to one line that stays on screen. It collapses by itself during screen sharing and returns afterwards, and disappears while the note window is visible. |
| Recording indicator | A persistent capture indicator and Stop outside the panel (UX-02). | The menu bar icon never changes; recording is stated only in the opened menu, the panel or the note window. |
| Feedback | Suggestions can be marked useful or wrong ([after the meeting](../product-design.md#after-the-meeting)), and the mark is stored with the card. | No artboard has a feedback control. |
| After Stop | Open the saved meeting as a note ([after the meeting](../product-design.md#after-the-meeting)). | The panel offers Open Note for 10 seconds. The note never opens by itself. |
| Resume | A stopped session is final ([session lifecycle](../lld.md#session-lifecycle)). | Resume records into the same note. |
| Audio retention | A choice per meeting that includes keeping no audio ([lifecycle rules](../lld.md#ordering-and-failure-rules)). | An app setting: 7, 30 or 90 days or until deleted, 30 by default. |
| Not in the documents or backlog | | Calendar start prompts, account sign-in, and Ask. The Ask artboards assume a network connection and leave the provider undecided. |

The design also lists questions it leaves open, such as what happens to local data after sign-out and the default audio
retention: see "Open questions" in [Decisions](canvas/Decisions.dc.html).

## How to read an artboard

The markup inside `<x-dc>` is the layout. `{{name}}` holes are filled by `renderVals()` in the
`<script type="text/x-dc">` block, `<sc-for>` repeats, `<sc-if>` branches, and `<dc-import name="LivePanel" …>` embeds
another artboard with props. Each `-States` file shows one component in all its states and four appearances. Meeting
content is sample data; the account name and email addresses may resemble the owner's.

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
