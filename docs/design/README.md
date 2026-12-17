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

Accepted 2026-12-17 for the product documents, not sprint approval or a claim about shipped behavior. Use [Main flow](canvas/Flows.dc.html) for the journey, [Panel rules](canvas/PanelRules.dc.html) for placement and [Journey](canvas/Journey.dc.html) for the walkthrough. The [product requirements](../product-design.md) settle conflicts with the exported v1.0 screens.

The last column tracks work in the **source artifacts**, not local edits. “Aligned” means the documents adopted the interaction. Keep outstanding changes visible until a refreshed snapshot demonstrates them. Check each affected component and its state boards in all appearances.

| ID | Accepted behavior and reason | UI canvas change still needed |
| --- | --- | --- |
| D01 | One explicit Start from the notification or menu avoids a setup window. | MeetingNotification and MenuBarMenu: show project, sources, retention and destination before Start. Show blocked permissions. |
| D02 | Remote text requires per-session approval. Provider settings cannot authorize disclosure. | MenuBarMenu and Settings: review destination, purpose and fields, choose local only and revoke. Show cancellation in Live and Ask. |
| D03 | Use the series or last Folder in the Space. Switching active project starts a new session to protect earlier evidence. | Flows, LivePanel and MenuBarMenu: show No Folder, missing Space and switch confirmation. Distinguish filing from switching. |
| D04 | Personal presets keep setup short. Folder overrides preserve project-specific wording. | Settings and Library: language, brevity, instructions, inherited values and reset. |
| D05 | Share vocabulary without duplicating company terms in each project. | Library: add Space hotwords and show the effective merge with Folder precedence. |
| D06 | A new turn alone cannot interrupt reading. Retire obsolete advice immediately. | Decisions, LivePanel and Journey: contrast acknowledgment with correction. |
| D07 | Live owns history so the floating panel stays readable. | Aligned on location. MeetingLive: illustrate stable history position on arrival. |
| D08 | Camera placement helps on first use. Explicit placement wins thereafter. | Specs and PanelRules: show fallback, drag and reconnect priority. |
| D09 | Hide removes both suggestion surfaces. A collapsed line can still disclose tool use. | PanelRules, LivePanel, MeetingLive and Interaction: distinguish manual Hide from automatic sharing protection. Show only one reply surface. |
| D10 | Capture must remain visible even without a panel. | MenuBarMenu: add a persistent accessible recording state separate from the unchanged mark, with Stop. |
| D11 | Optional local feedback must not crowd spoken text. | Why This, MeetingLive and MeetingNote: add Useful / Incorrect on the original reply. |
| D12 | Saved offers Open Note without taking focus. | Aligned on normal Stop. LivePanel and menu: add hidden completion, keyboard pause and persistent incomplete or failed saves. |
| D13 | Resume keeps one note without reopening a stopped session. | MeetingNote and Journey: show boundaries, fresh scope, gaps and session-specific playback. |
| D14 | Default Off avoids unexpected audio storage. | Settings and both Start entries: add Off, override, expiry and playback explanation. |
| D15 | Calendar assists entry. Ask answers explicit questions. Neither needs a Turnlilt account. | Keep optional calendar and manual entry. Add Ask scope, consent, evidence and refusal states. Move sign-in and sign-out out of core Settings and Library. |

**UI canvas:** Apply these changes to Main, Flows, Decisions, PanelRules, Specs and Journey wherever they describe the affected behavior. Preserve the native Library sidebar and optional decision confirmation. Keep the notification and menu as equal Start paths.

**Design system:** Update NativeMenus, Icons and the writing guide for Hide versus collapse, recording status and grant language. Keep Logo state-neutral. Specify real input levels and a static fallback in NativeControls. Update AskField and InlineMessage for scoped sources, unavailable answers and revoked access. Keep feedback outside SpokenResponse.

## Canvas questions

These are the dispositions of the nine questions in [Decisions](canvas/Decisions.dc.html). A validation target is not a measured result. Use the [meeting journey checks](../verification.md#meeting-journey-checks).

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

The table above tracks known v1.0 drift. Add newly discovered conflicts here on refresh. Do not reopen an accepted decision just because the artifact still differs.

## How to read an artboard

The markup inside `<x-dc>` is the layout. `{{name}}` holes are filled by `renderVals()` in the
`<script type="text/x-dc">` block, `<sc-for>` repeats, `<sc-if>` branches, and `<dc-import name="LivePanel" …>` embeds
another artboard with props. Each `-States` file shows one component in all its states and four appearances. Meeting
content is sample data. The account name and email addresses may resemble the owner's.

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
