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
| D01 | One explicit Start from the notification, menu or Library avoids a setup window. | Aligned: the same start summary in MeetingNotification, MenuBarMenu and Library, with system audio named. |
| D02 | Remote suggestions require a session grant. Remote Ask needs a separate grant per request. Provider settings authorize neither. | Review before Start, local only, revoke and stopped states aligned. The fields listed in the review still differ: see [Open differences](#open-differences). |
| D03 | Use the series or last Folder in the Space. Switching active project starts a new session to protect earlier evidence. | Aligned: No Folder, missing Space on every entry, switch confirmation, and filing separate from switching. |
| D04 | Personal presets keep setup short. Folder overrides preserve project-specific wording. | Aligned: presets, inherited values, reset, and Folder values that replace personal ones. |
| D05 | Share vocabulary without duplicating company terms in each project. | Aligned: shared hotwords, the merged list and Folder precedence. |
| D06 | A new turn alone cannot interrupt reading. Retire obsolete advice immediately. | Aligned in ReplyRelevance, LivePanel and MeetingLive. |
| D07 | Live owns history so the floating panel stays readable. | Aligned, including the stable reading position. |
| D08 | Camera placement helps on first use. Explicit placement wins thereafter. | Aligned: fallback, drag and reconnect priority. |
| D09 | Manual Hide removes current and earlier suggestions on both surfaces. A collapsed line can still disclose tool use. | Aligned: Hide on both surfaces and one ordered visibility rule. |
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

## Correction history

Use the [Design System prompt](../../plans/reports/261217-1914-prompt-design-system-v1-1-1.md) first, then the [UI Design prompt](../../plans/reports/261217-1914-prompt-ui-design-v1-1-1.md). Both target v1.1.1. These are historical instructions for v1.1, not the active issue list. The C numbers record the original checks. Use the D tables for v1.1.1 coverage and [open differences](#open-differences) for exceptions.

Record evidence or remaining drift against the same ID. Check visual and native behavior separately using the [verification guide](../verification.md).

| Check | Evidence in v1.1 | Requested result in v1.1.1 |
| --- | --- | --- |
| C01 · D12, D14 | LivePanel and MenuBarMenu promise a kept recording on save failure. | Distinguish no committed data, a recoverable prefix and verified retained media. Off never leaves raw audio. Only offer [recovery](../architecture/session-lifecycle.md#ordering-and-failure-rules) for available data. |
| C02 · D02 | MeetingLive and Journey allow remote suggestions after a local Start. | Review before Start. Broader access or a new destination requires a fresh recording and grant. Revocation stops sends immediately. |
| C03 · D02, D15 | Specs describes remote Ask consent per meeting. | AskField and Ask show [one grant per request](../architecture/disclosure.md#ask-and-note-review), including follow-ups. Name the destination, purpose, question and permitted excerpts by source. |
| C04 · D02 | PrivacyDisclosure and Settings conflate local storage with never sharing text. | State that capture, recognition and storage stay local. Only approved text may leave. Never send audio. |
| C05 · D09, D16 | LivePanel offers Show Anyway on a visible strip. | Hide both surfaces. Offer a warning and Cancel through the menu for automatic protection only. Manual Hide wins. Expire the exception with this share or meeting. |
| C06 · D08, D17 | PanelRules and MeetingLive offer a floating override. | Default to automatic docking. Persist the personal preference across restarts. Show only one current reply and never bypass Hide. |
| C07 · UX-08 | LivePanel reports recording stopped on microphone loss alone. | Before Start, block denied inputs. During capture, identify the gap and continue on a remaining authorized input. End incomplete only on loss of the last input. |
| C08 · D04 | PreferenceInheritance adds Folder speaking instructions to personal ones. | Override per field. Reset restores the personal value. Project guidance stays separate. Only vocabulary merges. |
| C09 · D01, D18 | Library omits setup. The menu hides system audio in a submenu. | Show project, all sources, retention and destination before all three Start actions. An active occurrence opens its note. A different one offers Switch Meeting. |
| C10 · D03, D05 | Settings omits aliases and role. MenuBarMenu lacks vocabulary and objective. | Show optional local profile fields and menu access to effective hotwords, project settings and a meeting-only objective. |
| C11 · D19 | MeetingNotification offers Switch Meeting without the failure paths. | Follow [Switch Meeting](../architecture/session-lifecycle.md#switch-meeting). Check B before stopping A, save A, recheck B and start a new note. Show which meeting is recording or saved at every failure. |
| C12 · D03 | Only MeetingNotification shows missing Space. | Block all entries until the Space is valid. A deleted Folder in a valid Space shows No Folder, not a different project. |
| C13 · D06 | MeetingLive promises a suggestion at turn end. | Match ReplyRelevance. Keep useful replies through acknowledgments and retire obsolete ones. |
| C14 · D11 | MeetingNote shows a previous mark but no feedback actions. | Provide optional Useful / Incorrect actions in review with clear selection, bound to the original reply and stored locally. |
| C15 · D13 | MeetingNote does not preview the next recording’s settings. | Before Resume, show project, inputs, retention and destination. Use fresh permissions in the same note. Failure preserves earlier content. |
| C16 · D14 | AudioRetention suggests changing retention during capture. | Choose before each recording and lock while active. Start from Settings on Resume. Never change earlier recordings. |
| C17 · D14 | Journey starts with Audio Off but later plays audio. | Show an explicit retention choice before Start for the playback path. Off remains the default and allows transcript navigation only. |
| C18 · D13 | Journey resumes at 10:30 after Stop at 10:42 and review at 10:53. | Resume after review. Align clocks, gaps, transcript offsets and playback references across imported states. |

## Open differences

The product decisions below are accepted. The v1.1.1 copies still need changes in their source artifacts. Check the next export against [remote review](../product-design.md#remote-review) and [project sources](../product-design.md#project-sources). Do not edit exported files here.

| Decision | Difference in v1.1.1 | Required artifact change |
| --- | --- | --- |
| D20 · Truthful cancellation | AskField and Ask states say “Nothing was sent or saved” even after dispatch. Failure copy also assumes no transmission. | AskField, InlineMessage, Ask, Ask-States and Journey: distinguish pre-send Cancel, local Stop, confirmed send and uncertain timeout using the [message rules](../architecture/disclosure.md#cancellation-and-delivery). |
| D21 · Minimal disclosure | Live review lists transcript and Folder excerpts but leaves profile, style and objective ambiguous. | PrivacyDisclosure, Library and Specs: show actual approved excerpts, effective structured style values and exclusions per [field policy](../architecture/disclosure.md#permitted-fields). Keep Live, Ask and Project Research permissions separate. Only the last can include approved code excerpts. |
| D22 · Background research | Source readiness and research progress are distinct. | Library and Journey: show offline map ready before a Brief, optional research progress, partial results, unavailable evidence and nonblocking Start. |
| D23 · Inspect and correct | Folder needs a readable overview, not a generated text editor. | Show observations, inferences, dated citations and Needs Attention. Include View Sources, Correct, Exclude from Suggestions, Project Context and Needs Review after refresh. Preserve user wording. |
| D24 · Provider and research access | Provider setup must not grant repository access. | Settings, PrivacyDisclosure and Folder: separate key management from source consent. Show destination, model, eligible paths and excerpts, update policy, duration, estimates, unknown pricing, limits, usage, pause, cancel and revoke. Include Keep Local Only. |
| Library input availability (D18) | Library shows missing Space but not a denied or missing input. | Show the selected input and blocked Start without silently choosing a replacement. |
| Project sources | The new source and evidence flows need examples. | Show Add Source without options, partial preparation, removal, unavailable revisions, Why This citations and explicit deeper Ask with conflicting evidence. |

For the next source-artifact pass, align both the design system patterns and canvas states with [Project Brief](../product-design.md#project-brief). Show the D20 uncertain-send case during cancellation. Never display a real key, private source excerpt or model-generated claim as a verified decision. Keep the Library input availability check independent of this work.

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
