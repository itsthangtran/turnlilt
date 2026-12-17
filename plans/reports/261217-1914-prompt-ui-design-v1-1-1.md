Update the existing **Turnlilt UI Design** canvas in place from v1.1 to v1.1.1. Apply these corrections to actual reusable components, state boards, Overview and the interactive Journey. Do not just annotate problems or create another canvas.

Use the updated [Turnlilt Design System](https://claude.ai/artifact/HK4qLwbcgGpg8MKMePhqMi) if accessible. If unavailable, retain the existing tokens and geometry, apply the behavior below and flag the missing dependency. Do not edit the design system in this pass.

This is a targeted correction, not a redesign. Preserve the 26 existing artboards, file identifiers, native macOS visual language, four appearances, reading sizes S–XL, accessibility and English copy conventions. Keep Before → During → After. Prefer adding states to existing boards over new families. Use fictional examples. Do not expose check IDs or technical identifiers to users.

The following requirements are accepted. They supersede contradictory v1.1 text, including previous “Decided” rows. Do not reopen resolved questions or add new product scope.

## Before: one Start contract

**C09, C10, C12 · MeetingNotification, MenuBarMenu, Library, Settings**

- Keep three equal entry points: optional calendar notification one minute before an event, menu bar and the upcoming event in Library Home. Show the effective Space and Folder, selected microphone and system audio status, audio retention and processing destination before activation. Use compact metadata, not a new setup window. Do not hide system audio only in a submenu. One click starts a valid setup. Never auto-record, join a call or open a note on Start.
- Use the event’s calendar Space and recurring series mapping, otherwise the last Folder in that Space. Ad hoc uses the last selected Space. If the remembered Folder disappeared, show No Folder, never another project. If the Space is missing or ambiguous, block Start and offer selection on every path, including the menu. Calendar denial preserves manual Start.
- Same active event occurrence: Open Meeting Note. Different event, even another occurrence of the same series: Switch Meeting. Match by occurrence, not title. Repeated activation cannot create a second capture. Browsing Library never changes the recording context.
- Add optional aliases and role to the local profile. Let the menu reach effective vocabulary, project settings and an optional objective for this meeting only. No mandatory account or sign-in.

**C08 · Library and Settings**

A Folder speaking instruction replaces the personal value for that field. Remove “added to your personal instructions” and equivalent examples. Show inherited, overridden and restored values. Separate speaking instructions from project guidance. Keep Space and Folder hotwords merged, with Folder spelling taking priority.

**C02, C03, C04 · Settings, MeetingNotification, MenuBarMenu, MeetingLive, Ask, Specs and Journey**

- Explain local storage without implying no text can leave. Example: “Audio stays on this Mac. Only text you approve can be sent to a service.” Capture and speech recognition are local. Never send audio. Setting up a provider grants no access.
- For remote suggestions, show the review before recording. Name destination, purpose, permitted text and duration (“This recording only”). Offer Use On-Device Only as the default. The remote Journey must not start locally and then turn on sending in that recording. A broader scope or new destination requires a fresh recording and fresh approval. Revocation stops further sends and cancels affected work while local recording and transcription continue. Do not imply recall of sent text.
- Remote Ask uses **This question only**, not once per meeting. Show an independent review for each request, including a follow-up. Name the question, purpose, destination and permitted excerpts by source. Cancel or revoked access prevents further sends and late answers. Do not reuse live consent. Show Home scope selection, authorized sources only, cited answers and insufficient evidence. Never cross Spaces or add Ask to the floating panel.

## During: one visible reply at most

**C05, C06 · PanelRules, LivePanel, MeetingLive, MenuBarMenu, Interaction and Specs**

Use this exact precedence. Draw examples for each result:

1. Manual Hide hides current and earlier suggestions on both surfaces. The floating panel disappears entirely. Keep status and Stop in the menu bar. No floating “hidden” strip. Hide does not hide a shared transcript or note window.
2. Detected sharing hides suggestions unless the user confirms an exception for this share in this meeting. For automatic protection, offer Show Anyway… through the menu. Warn: “People in the meeting may see your suggestions, depending on what you share.” Cancel keeps them hidden. Confirmation applies to this share only. Never offer Always Allow. Manual Hide clears the exception. Show clears manual Hide but still requires confirmation during sharing. Ignore stale confirmations. Never promise reliable detection or capture exclusion.
3. When visible, use a floating reply if Keep Suggestions Floating is checked or the active Live view is covered, minimized or closed. The menu preference is personal, off by default and remembered across restarts. It cannot override Hide.
4. Otherwise dock in visible Live, including side by side. Never show the same current reply twice, steal focus, replay arrival or move the reader’s history position. Keep transcript and earlier replies available in Live when floating, unless hidden.

Expire Show Anyway on share end or replacement, meeting end or switch. Manual Hide survives docking, reconnects, sharing changes and direct meeting switches. Restoring visibility must not resurrect an obsolete reply.

**C07, C13, C14 · LivePanel, MeetingLive, ReplyRelevance and MeetingNote**

- Before Start, denied selected inputs block recording. During recording distinguish silence from loss. If the mic fails but authorized system audio remains, mark the gap and say “Microphone disconnected. Recording continues with system audio.” Also show the reverse. Only losing the last source ends capture as incomplete.
- Replace turn-based Listening copy with “Suggestions appear here when there’s something useful to say.” Keep an existing useful reply through an acknowledgment. Retire obsolete advice on correction or resolution. No timer, queue or word streaming.
- In note review show actionable Useful / Incorrect controls, not just “Marked useful.” Include no selection and both selected states, keyboard focus and accessible labels. Keep feedback optional, local and bound to the original reply. Keep it off the spoken text.

## After: truthful transitions and recovery

**C01, C15, C16 · LivePanel, MenuBarMenu, MeetingNote and Settings**

- Stop → Stopping → Saving → Saved only after success. Offer Open Note without opening automatically. Keep the 10-second success timeout, paused for hover and keyboard interaction. A hidden Stop reports completion in the menu only. Errors and incomplete saves persist.
- Remove unconditional promises of a kept recording. Show separate states for no committed data, a recoverable transcript prefix and verified retained media. Offer Recover Note only when recoverable data exists. With Off there is no raw recording on disk, even on failure. A retained-audio setting alone is not proof that audio survived.
- Keep Audio defaults to Off. Offer 7, 30 or 90 days, or Until Deleted. Allow an override before capture and lock it while active. Earlier recordings keep their original policy. A timestamp always opens the right transcript passage and plays only audio available for that period.
- Resume on any finished note previews project, capture inputs, retention starting from Settings and processing destination. Recheck permissions. Keep the note, start a fresh recording and show the gap. A failed Resume leaves earlier content intact. Switching Folder within a Space also creates a fresh recording in the same note. Moving a saved note changes filing only.

**C11 · MeetingNotification, Library, MenuBarMenu, InteractionExamples and Journey**

Switch Meeting is different from Resume or switching Folder. Show both meeting names, B’s effective setup and the consequence: “Switching stops and saves this meeting, then starts a new note.” Keep Recording or dismissal leaves A active. Never switch automatically.

Show these branches explicitly:

- Check B without opening its inputs or sending text. If blocked, say A is still recording. Offer Stop Current Meeting and the relevant fix. Require a fresh action after a blocked attempt.
- When ready, stop and save A before opening B. If A’s save fails or is partial, B has not started. Preserve recoverable data. No automatic restart.
- If B loses permission or its configuration changes after A saves, say A is saved and B has not started. Offer review or explicit retry. A user Stop cancels a pending switch.
- On success, create a new note and recording, even across Spaces. No overlap, inherited grants, prior project context or Show Anyway exception. Preserve manual Hide. Never promise a gapless transition.

## Prototype and final audit

**C17 · Retention continuity.** The current main Journey starts with Audio not kept but later plays audio. Pick 7 days explicitly for that example before Start. Show the same retention in notification, menu, recording and review. Keep a separate default-Off path where timestamps navigate without playback. Ensure imported components receive matching state values, not just corrected captions.

**C18 · Time continuity.** The main Journey stops at 10:42 and reviews at 10:53 but resumes at 10:30. Use a coherent example such as Stop 10:42, review 10:50–10:53, Resume 10:55. Align clocks, durations, separators, gaps, transcript positions and available playback in that scenario. Keep other independent examples internally consistent. The final Resume step must show a new active recording, not a finished note with only a recording icon.

Update Main, Flows, Decisions, PanelRules, Specs, InteractionExamples, Journey and affected components and their -States boards together. Keep exception paths separate from the main story. Test Next, Back, Start Over and scenario changes where the preview allows. Include the combined case: Library Start → float beside Live → share → confirm Show Anyway → switch to a different Space while sharing. B starts protected. Repeat with manual Hide and verify it stays hidden.

Mark the canvas v1.1.1. Return one row per C01–C18 with the actual artboard, state or prototype step, correction and remaining validation. List added or renamed files. Report inaccessible previews as unverified. Distinguish design evidence from native screen-sharing detection, focus, timing and usability checks. Do not claim runtime verification or sprint approval.