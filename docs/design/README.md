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

Accepted after reviewing [PR #2](https://github.com/itsthangtran/turnlilt/pull/2) at `ec3518c`. These decisions extend D01, D08, D09 and D14 below. They settle the sharing, floating, Library and back-to-back meeting questions. The screens still need changes. Apply the earlier Start requirements to Library as well. See [UX-17 through UX-20](../product-design.md#acceptance-scenarios).

| ID | Decision and trade-off | Change in the source artifacts |
| --- | --- | --- |
| D16 | Show Anyway lets presenters read while sharing, at the risk of exposing a reply. Require confirmation for this share and meeting only. Manual Hide wins. | PanelRules, LivePanel and NativeMenus: put the warning and Cancel in the menu flow. Leave no floating status line when hidden. Show expiry on a new share or meeting. |
| D17 | Keep Suggestions Floating supports reading near the camera. It overrides automatic docking, never privacy. | MenuBarMenu, MeetingLive and Specs: show a persistent personal checkmark, off by default. Keep history in Live without duplicating the current reply. |
| D18 | Library Home saves a trip to the menu. It needs the same disclosure space as other entries. | Library, MeetingNotification and MenuBarMenu: show the resolved project, all inputs, retention and destination. Show blocked Start, Open Meeting Note and Switch Meeting as appropriate. |
| D19 | Switch Meeting avoids mixed transcripts. A safe switch can leave a recording gap. | MeetingNotification, InteractionExamples and MeetingLifecycle: name both meetings, explain Stop and save, and show Keep Recording, blocked destination, failed save and failed restart checks. |

### Corrections for the next artifact refresh

Apply the same rules to Main, Flows, Decisions, Specs and Journey. Update state boards in every appearance. The v1.1 review also found these gaps outside the four decisions:

- **PrivacyDisclosure, Settings and Ask:** distinguish local storage from permitted text excerpts. Broader live access requires a fresh session. Remote Ask needs a grant per request, not per meeting.
- **AudioRetention, LivePanel and MenuBarMenu:** lock retention before Start. Never promise a kept recording with Off or offer recovery without committed data. Continue on a remaining authorized input if the microphone fails.
- **Library and Settings:** distinguish a Folder speaking override from project instructions. Expose aliases, role, effective vocabulary and the optional objective. Show missing Space for manual Start.
- **MeetingLive and MeetingNote:** describe relevance, not speaker turns. Offer feedback during review and show scope and retention before Resume.
- **Journey:** keep Resume later than Stop and review. Select retention explicitly in the playback example. With Off, a timestamp opens the transcript only.

## Main flow decisions

Accepted 2026-12-17 for the product documents, not sprint approval or a claim about shipped behavior. Use [Main flow](canvas/Flows.dc.html) for the journey, [Panel rules](canvas/PanelRules.dc.html) for placement and [Journey](canvas/Journey.dc.html) for the walkthrough. The [product requirements](../product-design.md) settle conflicts with the exported screens.

The last column tracks work in the **source artifacts**, not local edits. Keep outstanding changes visible until a refreshed snapshot demonstrates them. Check each affected component and its state boards in all appearances. The v1.1 review compared text, states and specs only, so “Aligned” is not yet a visual check.

| ID | Accepted behavior and reason | State in the v1.1 artifacts |
| --- | --- | --- |
| D01 | One explicit Start from the notification or menu avoids a setup window. | MeetingNotification aligned, including blocked permissions. MenuBarMenu: show system audio next to the microphone, not only in its submenu. See [Start without a setup line](#open-differences). |
| D02 | Remote text requires per-session approval. Provider settings cannot authorize disclosure. | Review sheet, local only, revoke and stopped states aligned. Timing, Ask scope and wording still differ: see [Open differences](#open-differences). |
| D03 | Use the series or last Folder in the Space. Switching active project starts a new session to protect earlier evidence. | No Folder, switch confirmation, and filing separate from switching aligned. Missing Space is drawn in MeetingNotification. MenuBarMenu: show it for an ad hoc Start too. |
| D04 | Personal presets keep setup short. Folder overrides preserve project-specific wording. | Presets, inherited values and reset aligned. Folder instructions still differ: see [Open differences](#open-differences). |
| D05 | Share vocabulary without duplicating company terms in each project. | Aligned: shared hotwords, the merged list and Folder precedence. |
| D06 | A new turn alone cannot interrupt reading. Retire obsolete advice immediately. | Aligned in ReplyRelevance. MeetingLive: the Listening text still says suggestions appear when the other person finishes a turn. |
| D07 | Live owns history so the floating panel stays readable. | Aligned, including the stable reading position. |
| D08 | Camera placement helps on first use. Explicit placement wins thereafter. | Aligned: fallback, drag and reconnect priority. |
| D09 | Hide removes both suggestion surfaces. A collapsed line can still disclose tool use. | Hide and one reply surface aligned. Two overrides are new: see [Open differences](#open-differences). |
| D10 | Capture must remain visible even without a panel. | Aligned: a status glyph beside the unchanged mark, words in the menu and Stop. |
| D11 | Optional local feedback must not crowd spoken text. | Useful / Incorrect in Why This and on earlier replies in Live aligned. MeetingNote: draw the buttons, not only a mark made during the meeting. |
| D12 | Saved offers Open Note without taking focus. | Aligned on hidden completion, keyboard pause and persistent problems. Recovery wording still differs: see [Open differences](#open-differences). |
| D13 | Resume keeps one note without reopening a stopped session. | Boundaries, gaps and per-session playback aligned. MeetingNote: show scope and retention before Resume starts. |
| D14 | Default Off avoids unexpected audio storage. | Off, override and playback explanation aligned. AudioRetention: its spec applies the override to the current recording, while the boards lock it before Start as the documents require. |
| D15 | Calendar assists entry. Ask answers explicit questions. Neither needs a Turnlilt account. | No account, optional calendar, Ask scope and evidence states aligned. Ask permission still differs: see [Open differences](#open-differences). |

Preserve the native Library sidebar and optional decision confirmation. Keep the notification and menu as equal Start paths.

## Canvas questions

These are the dispositions of the nine questions in [Decisions](canvas/Decisions.dc.html), whose v1.1 resolutions match. A validation target is not a measured result. Use the [meeting journey checks](../verification.md#meeting-journey-checks).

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

Found in v1.1 and not settled. Follow the documents until the user decides. Do not reopen an accepted decision just because the artifact still differs.

| Topic | The design shows | The documents say |
| --- | --- | --- |
| Recovery without kept audio | MenuBarMenu and LivePanel say “The recording is kept on this Mac” after Save Failed and offer Recover Note, with no exception for Keep Audio Off. | Off leaves no raw recording on disk. With nothing committed, [report a failed save](../lld.md#ordering-and-failure-rules) rather than promise recovery. |
| Remote during a recording | Review… or the Suggestions menu can allow remote after a local Start. Decisions says a meeting never broadens mid-meeting. | Start sets the maximum grant. A new destination or broader scope [requires a new session](../lld.md#ordering-and-failure-rules). |
| Remote Ask permission | Specs asks once per meeting. | Each request needs [its own grant](../lld.md#ask-and-note-review). |
| Privacy wording | PrivacyDisclosure says stored transcripts never leave the Mac, yet its own review shares transcript excerpts. | With a grant, [approved recent text can be sent](../hla.md#privacy-and-process-model). Capture and speech recognition stay local. |
| Sharing override | Show Anyway reveals suggestions while sharing is still detected. | [Hide suggestions when sharing is detected](../product-design.md#during-the-meeting) and restore them when it ends. No override is described. |
| Floating override | Keep Suggestions Floating keeps the panel up while Live is visible. | The reply is [docked when Live is visible](../product-design.md#during-the-meeting). No override is described. |
| Microphone access lost | LivePanel says “Recording stopped”, without saying whether system audio was also lost. | Recording [continues on the remaining granted source](../product-design.md#what-changes-on-the-panel). |
| Folder instructions | Added to the personal instructions. | A Folder value [overrides the personal one](../lld.md#context-resolution), setting by setting. |
| Start without a setup line | Library Home has a third Start Meeting button, without sources, retention or destination. | Start is in the notification and the menu, and [shows all of them first](../product-design.md#before-the-meeting). |
| Fields not drawn | Settings has only a name. The menu has no meeting objective or vocabulary. | The profile has optional [aliases and role](../product-design.md#before-the-meeting). The menu gives access to the objective and vocabulary. |
| Back-to-back meetings | Switch Meeting stops and saves the current meeting, then starts the next. | Not described. Only [one capture can be active](../lld.md#ordering-and-failure-rules). |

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
