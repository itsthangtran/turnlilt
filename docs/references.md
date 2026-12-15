# Reference architecture review

Turnlilt owns its behavior. These are source observations from three clean local checkouts, not runtime results or dependencies. Follow the linked revisions rather than a moving branch. Evaluate each pattern against the product requirements, not upstream feature parity.

## Yogurt: capture and vocabulary

[FrigadeHQ/yogurt · 85c58749 · MIT](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/LICENSE)

- The [recorder](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/native/yogurt-audio/main.swift#L1-L21) distinguishes mic from computer audio. It [writes fragmented tracks](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/native/yogurt-audio/main.swift#L127-L150) and separately [emits timestamped PCM](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/native/yogurt-audio/main.swift#L189-L199). Adopt the shared clock, not the file or subprocess protocol. Feed local ASR even when media retention is off. Never create a temporary recording in that mode.
- The [mic recovery path](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/native/yogurt-audio/main.swift#L839-L872) can switch to the default input. Turnlilt must instead show loss of a selected device. Keep gaps distinct from quiet frames, even if playback inserts silence. Use [interleaved tracks and warnings](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/test/capture.test.ts#L16-L45) as regression cases.
- The ASR path separates [prompt construction](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/src/main/asr/index.ts#L360) from [respelling](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/src/main/asr/index.ts#L520). [Vocabulary inputs](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/src/main/vocab.ts#L37-L62) can change during a call. Use the distinction, but freeze Turnlilt's glossary at Start. Test [case duplicates and generated titles](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/test/vocab.test.ts#L32-L55) as well as bilingual false corrections. A recognition hint alone never authorizes rewriting speech.

## Luna Translator: one panel across displays

[VUILabsAI/Luna-Translator · edfefef7 · Apache-2.0](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/LICENSE) · [third-party and model exclusions](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/README.md#L469-L471)

- The [community panel](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/macos/Sources/LunaCommunityMac/FloatingSubtitlePanel.swift#L35-L58) starts on the main screen and permits dragging. The [helper panel](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/macos/Sources/LunaAudioHelper/Subtitles/SubtitlePanel.swift#L1-L33) explicitly refuses key and main status. Adopt the focus rule, not blanket click-through: Turnlilt needs review controls and a drag handle. The helper leaves screen-share visibility at the default. Never promise that a floating panel is private during sharing.
- [Display tests](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/macos/Tests/LunaAudioHelperTests/SubtitleScreensHostTests.swift#L117-L173) exercise removal, fallback and return with multiple copies. Keep those transitions but project one panel only. A temporary fallback must not overwrite the user's preference. No translation service or audio relay is required.

## Meetily: finalization and review

[Zackriya-Solutions/meetily · 2166bc6f · MIT](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/LICENSE.md)

- [Stop](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src-tauri/src/audio/recording_commands.rs#L913-L1011) flushes streams and permits up to 600 seconds for transcription. Keep the ordering, not the timeout. Close live work immediately and bound local finalization separately. [Checkpoint recovery](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src-tauri/src/audio/incremental_saver.rs#L238-L345) illustrates recovery from saved parts. Do not infer a requirement for its external merger or save checkpoints when retention is off.
- The [player](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src/hooks/useAudioPlayer.ts#L60-L95) reads and copies file bytes before decoding and [starts from an offset](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src/hooks/useAudioPlayer.ts#L198-L204). Keep offset-based seeking; avoid making a full in-memory copy a prerequisite for reviewing long recordings.
- The summary service [tracks output language](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src-tauri/src/summary/service.rs#L138-L201) and [cancels a specific generation per meeting](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src-tauri/src/summary/service.rs#L217-L254). Apply those checks at publication too. A cancelled result must never overwrite the last completed summary. This does not select a model or require Meetily's runtime.

## Other references

These are background links, not part of the three-checkout review. Before copying anything, review file notices and dependency, model and asset terms separately from the root license.

| Source | Reference | Use | Exclude |
| --- | --- | --- | --- |
| OSMates | [`9f81031` architecture](https://github.com/osmates/osmates/blob/9f81031d055d91210d2a850585498d03e426e387/docs/architecture.md), [core manifest](https://github.com/osmates/osmates/blob/9f81031d055d91210d2a850585498d03e426e387/Packages/OSMatesCore/Package.swift) | Keep framework adapters away from application logic and keep privileges with the owner. | VM worker daemons, Rust guest agent and VM-specific tooling. |
| Cloudflare | [Decision models](https://developers.cloudflare.com/workers-ai/concepts/decision-models/), [Clef Flash](https://developers.cloudflare.com/workers-ai/models/clef-flash/), [data handling](https://developers.cloudflare.com/workers-ai/platform/data-usage/) | Typed classifier candidate and disclosure review. | Provider choice from vendor benchmark alone. |
