# Proposal: align the product documents with design v1.2

**Status:** Accepted in full by the owner on 2026-12-24 and applied to `docs/` and the delivery plan. This is the record of the change. No sprint is authorized.

Design v1.2 simplifies the interface. The [Turnlilt UI canvas](https://claude.ai/artifact/TwLjysDQjb2kYTpmQxSvCN) and the [design system](https://claude.ai/artifact/HK4qLwbcgGpg8MKMePhqMi) already show it. When this was written the product documents still described v1.1.1. “Now” below means that version.

**Principle:** show only what is unusual. No text means processed on this Mac, audio not kept and inputs working. The core still checks everything before Start.

## What does not change

- One Start resolver and one coordinator for every entry point. One session per recording.
- Blocked Start on a denied or missing input. No silent substitution. Gaps marked in the transcript.
- Manual Hide always wins. Suggestions hide on detected sharing, and showing them needs a confirmation for that share.
- Text leaves the Mac only under an explicit grant. Audio never leaves.
- Recovery offered only for verified data. Failures stay visible.
- Decisions confirmed only by the user. Ask answers only with citations.
- ADR-001 through ADR-011.

## Decisions to change

| ID | Now | Proposed | Cost |
| --- | --- | --- | --- |
| D01, D18 | All three entries show Space, Folder, inputs, retention and destination before Start. | They show the meeting and its Folder, plus one line when a setting differs from the default. A blocked Start shows one sentence and one fix. | The normal setup is not spelled out. Test whether new users worry about it. |
| D07 | Live owns history and can hold the current reply. | One note window with Notes and Transcript. While recording, Notes lists earlier suggestions. | None known. |
| D09 | Hide on both surfaces. | Hide closes the panel and hides earlier suggestions in the note. | None. |
| D11 | Feedback in Why This, in Live and in note review. | Only in Why This, during the meeting. | Less feedback to collect. |
| D13 | A start summary before Resume. | Resume is one click, with the same checks and the same one-line rule as Start. | Scope is visible in the note, not repeated. |
| D14 | Keep Audio is chosen before each recording. | Set only in Settings, default Off. When on, the pop-up says so. | No exception for a single meeting. |
| D16 | Separate Show Anyway… item. | The same Show Suggestions item, which asks first while sharing. | None. The rule is unchanged. |
| D17 | Automatic docking, with Keep Suggestions Floating to override it. | Remove both. The current reply is always in the panel. | The panel can cover the note window. The user can move it. |
| D19 | Four switch screens. | One confirmation. Later failures use the ordinary save and Start messages, naming the meeting. | None. The switch order is unchanged. |
| D22–D24 | Project Brief and Project Research in M3. | Defer until after the first release. Keep the design in the documents. | K04 leaves M3. K02 does not depend on it. |
| D02, D21 | Remote review screens in v1. | Keep the rules. Draw no remote screens until M3 shows whether on-device quality is enough. | S08 needs a design pass first if remote stays in scope. |

Remove the **meeting objective**. It has no evidence behind it and does not belong in a menu. If a test shows value, it goes in the note.

## Text to change

Suggested wording. Each row replaces the passage named on the left.

### `docs/product-design.md`

| Passage | Proposed text |
| --- | --- |
| Before the meeting · All three entries | The notification, menu and Library show the meeting and its Folder. Add one line only when a setting differs from the default, such as kept audio. One click starts a valid configuration without a setup window. It never joins the call or opens the note. No click means no recording. When Start is blocked, show the first blocking problem and one action that fixes it. |
| Before the meeting · Keep Audio | Default Off. Settings also offers 7, 30 or 90 days, or Until Deleted. The value applies to new recordings and never changes earlier ones. When audio will be kept, say so before Start. Off leaves no raw recording on disk. |
| Before the meeting · opening paragraph | Remove “and role”. Add: show Spaces only when there are two or more. Link each calendar account to a Space when it is connected, so a missing Space is rare. |
| Speaking preferences | Settings has a style, one optional instruction and a reading size. A Folder can choose another style. Replies are in English. Remove preferred response language, brevity and per-field restore. |
| During the meeting · first two paragraphs | The live panel is the only place for the current reply. It never takes focus. The note window keeps the transcript and earlier suggestions, newest first, and never repeats the current reply. |
| During the meeting · Hide | Hide Suggestions closes the panel and hides earlier suggestions in the note window, without stopping capture. Hide and Stop appear in the panel on hover and keyboard focus, and are always in the menu. |
| Sharing a screen · Show Anyway… | Show Suggestions asks for confirmation while sharing is detected. The rest of the paragraph stays, without “docking”. |
| Switching meetings | Ask once: stop this meeting and start the next one. Keep Recording is the default. The checks and their order stay. |
| What the panel shows · Stop pressed | Disable suggestions immediately. Show “Saving…” until the note is committed. Keep the recording indicator until every input has closed. |
| After the meeting | Feedback stays under Why This. In the note, list suggestions in a closed “What Turnlilt suggested” section. Resume starts a new session in that note with the checks used for Start. |
| Ask | Ask from a note or a Folder. The page is the scope. Library Home and Space questions are deferred. |
| Project Brief, D22–D24 | Move under a “Deferred” heading. No change to the text. |

Acceptance scenarios:

| ID | Proposed text |
| --- | --- |
| UX-07 | Transcript and earlier suggestions hold their reading position as new ones arrive. The current reply appears only in the panel. Manual Hide survives sharing and reconnection. |
| UX-18 | The panel’s position survives restart and reconnection. The current reply is never shown in two places. Hide removes the panel and earlier suggestions in the note. |
| UX-19 | Notification, menu and Library resolve the same setup for the same meeting and show the same exception or blocking problem. Concurrent actions start at most one session. |
| UX-13, UX-20 | No change. |
| UX-25 to UX-27 | Defer with D22–D24. |

### Other documents

| Document | Change |
| --- | --- |
| `docs/lld.md` · meeting row | Remove the optional objective. |
| `docs/lld.md` · presentation table | Three rows: manual Hide, detected sharing without a confirmation, otherwise panel. Remove the Keep Suggestions Floating paragraph. |
| `docs/hla.md` · Reply presentation | Remove personal placement mode and Live visibility from the decision. |
| `docs/architecture/platform-boundary.md` | Core decides to hide or show, not to dock. Replace the example preference in the sequence diagram. |
| `docs/architecture/session-lifecycle.md` | Resolve Keep Audio from the app setting at Start. Keep the snapshot per session. |
| `docs/architecture/disclosure.md` | Remove the meeting objective and role from the local-only row. Rules unchanged. |
| `docs/conversation-intelligence.md` | Remove “Docking changes only where the current reply appears.” |
| `docs/verification.md` | Rewrite the UX-18 and UX-19 checks. Move UX-25 to UX-27 to deferred. |
| `docs/design/README.md` | Record the decisions above, close the D18 and D21 differences that no longer apply, and run `/design-snapshot`. |

### Delivery plan

| Item | Change |
| --- | --- |
| S00 | Stays accepted. The round trip through Rust, the binding and the signed build are still valid evidence. The preference it uses, Keep Suggestions Floating, is no longer a product setting. Replace it with a real one, such as the panel position, in a later approved sprint. |
| S01 | Remove the floating preference check. Add hover and keyboard access to Hide and Stop without taking focus from the call. |
| S02 | Entry shows the meeting, its Folder and one exception line. Test retention from Settings only. |
| S05 | One Folder description, hotwords and an optional style. |
| S07 | Remove the docking comparison. |
| ASK2 | Folder questions only. Space and Home questions deferred. |
| K04 | Deferred with D22–D24. |
| K03 | Consider after the first release, with K04. |

## Still open

1. **Project sources (ADR-007, K01).** Add Source stays in the plan, but v1.2 does not draw it. Folder Settings is the likely place. It needs a design pass before K01.
2. **Shared hotwords for a Space.** They stay in the data model. With one Space there is no place to edit them, so every hotword belongs to a Folder.
3. **Remote suggestions.** If M3 shows on-device replies are not good enough, the review sheet and its states need to be drawn before S08.

## Not verified

The v1.2 screens are HTML previews. They show intent, not macOS behavior. The change most likely to need a second look after testing is Hide and Stop appearing only on hover or focus. The canvas lists every usability and native check on its *Decisions and open questions* board.
