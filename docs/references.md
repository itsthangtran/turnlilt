# Reference architecture review

Turnlilt owns its behavior. These are source observations from pinned local checkouts, not runtime results or dependencies. Follow the linked revisions rather than a moving branch. Evaluate each pattern against the product requirements, not upstream feature parity.

## Yogurt: capture and vocabulary

[FrigadeHQ/yogurt · 85c58749 · MIT](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/LICENSE)

- The [recorder](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/native/yogurt-audio/main.swift#L1-L21) distinguishes mic from computer audio. It [writes fragmented tracks](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/native/yogurt-audio/main.swift#L127-L150) and separately [emits timestamped PCM](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/native/yogurt-audio/main.swift#L189-L199). Adopt the shared clock, not the file or subprocess protocol. Feed local ASR even when media retention is off. Never create a temporary recording in that mode.
- The [mic recovery path](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/native/yogurt-audio/main.swift#L839-L872) can switch to the default input. Turnlilt must instead show loss of a selected device. Keep gaps distinct from quiet frames, even if playback inserts silence. Use [interleaved tracks and warnings](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/test/capture.test.ts#L16-L45) as regression cases.
- The ASR path separates [prompt construction](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/src/main/asr/index.ts#L360) from [respelling](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/src/main/asr/index.ts#L520). [Vocabulary inputs](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/src/main/vocab.ts#L37-L62) can change during a call. Use the distinction, but freeze Turnlilt's glossary at Start. Test [case duplicates and generated titles](https://github.com/FrigadeHQ/yogurt/blob/85c58749b95d05220ee75546197ab1517bdc103a/app/test/vocab.test.ts#L32-L55) as well as bilingual false corrections. A recognition hint alone never authorizes rewriting speech.

## Luna Translator: one panel across displays

[VUILabsAI/Luna-Translator · edfefef7 · Apache-2.0](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/LICENSE) · [third-party and model exclusions](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/README.md#L469-L471)

- The [community panel](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/macos/Sources/LunaCommunityMac/FloatingSubtitlePanel.swift#L35-L58) starts on the main screen and permits dragging. The [helper panel](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/macos/Sources/LunaAudioHelper/Subtitles/SubtitlePanel.swift#L1-L33) explicitly refuses key and main status. Adopt the focus rule, not blanket click-through: Turnlilt needs review controls and a drag handle. The helper leaves screen-share visibility at the default. Never promise that a floating panel is private during sharing.
- [Display tests](https://github.com/VUILabsAI/Luna-Translator/blob/edfefef7afc644c8b173940913470889f0346350/macos/Tests/LunaAudioHelperTests/SubtitleScreensHostTests.swift#L117-L173) exercise removal, fallback and return with multiple copies. Keep those transitions but project one panel only. A temporary fallback must not overwrite the user's preference. No translation service or audio relay is required.
- For [captions](product-design.md#captions), revision [65c2368](https://github.com/VUILabsAI/Luna-Translator/tree/65c2368/macos/Sources/LunaAudioCore) was read on 2026-12-28. Adopt how long a translated line is held (2.5 s), the fade after 5 s, the two rows that keep the end of a line, and controls that appear on hover. Leave out several languages at once, spoken output, copies on several displays and the remote translation. The game tool of the same name, HIllya51/LunaTranslator, is unrelated and under GPL-3.0: do not copy from it.

## Meetily: finalization and review

[Zackriya-Solutions/meetily · 2166bc6f · MIT](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/LICENSE.md)

- [Stop](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src-tauri/src/audio/recording_commands.rs#L913-L1011) flushes streams and permits up to 600 seconds for transcription. Keep the ordering, not the timeout. Close live work immediately and bound local finalization separately. [Checkpoint recovery](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src-tauri/src/audio/incremental_saver.rs#L238-L345) illustrates recovery from saved parts. Do not infer a requirement for its external merger or save checkpoints when retention is off.
- The [player](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src/hooks/useAudioPlayer.ts#L60-L95) reads and copies file bytes before decoding and [starts from an offset](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src/hooks/useAudioPlayer.ts#L198-L204). Keep offset-based seeking; avoid making a full in-memory copy a prerequisite for reviewing long recordings.
- The summary service [tracks output language](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src-tauri/src/summary/service.rs#L138-L201) and [cancels a specific generation per meeting](https://github.com/Zackriya-Solutions/meetily/blob/2166bc6fe3ba585580f3f94b79cda7e7b91deb76/frontend/src-tauri/src/summary/service.rs#L217-L254). Apply those checks at publication too. A cancelled result must never overwrite the last completed summary. This does not select a model or require Meetily's runtime.

## TablePro: shared core and native clients

[TableProApp/TablePro · 932fd332f · AGPL-3.0-or-later](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/README.md#L156-L158). Use the architecture as a reference only. Do not copy code, scripts, generated bindings or assets. Review the [license](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/LICENSE), file notices and dependency terms before considering any reuse.

| Question | Evidence at this revision | Application to Turnlilt |
| --- | --- | --- |
| Where does shared code live? | [Root workspace](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/Cargo.toml#L1-L25), [ADR 0001](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/core/docs/decisions/0001-shared-core.md#L7-L11) and [dependency rule](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/core/ARCHITECTURE.md#L93-L94) | Keep shared crates free of GUI and OS adapter dependencies. Adopt the boundary, not the driver and service inventory. |
| Does every client need FFI? | [Linux layout](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/linux/ARCHITECTURE.md#L3-L22), [Windows root handle](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/windows/src/TablePro.Interop/TableProCore.cs#L11-L22) and [error mapping](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/core/ARCHITECTURE.md#L149) | Rust clients can call the core directly. Other languages use a thin wrapper. Keep one owner and stable errors, with native localization. |
| Why start with a shared core? | [Mac migration](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/core/docs/decisions/0010-macos-on-the-core.md#L7-L23) moves existing stores and callers in stages. | Avoid a second session store or preference authority from S00. There is no legacy client to migrate. |
| Which boundary did we measure? | [ADR 0002](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/core/docs/decisions/0002-uniffi-bindings.md#L7-L17) reports 51 checks on a prototype and separates generated bindings from specialized C calls for high-volume data. | S00 compared typed control calls and chose generated bindings. They left with the Swift app. Grid and terminal results cannot establish audio latency or safe callback ownership in S02. |
| How is integration checked? | [Apple build](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/apple/scripts/build-core.sh#L1-L16), [local package](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/apple/project.yml#L54-L57) and [core CI](https://github.com/TableProApp/TablePro/blob/932fd332f6acbe9b4298da44f68d7fdc32aa6bdb/.github/workflows/core.yml#L31-L157) | Test clean generation, packaging and target-specific runs independently. These sources do not prove a Turnlilt build or select a binding. |

## Summaries with evidence

Read on 2026-12-31 and 2027-01-01 for the summary, which was dropped on 2027-01-02. No larger meeting app was found that checks a point against its lines: [Cicada](https://github.com/wquguru/cicada/blob/dbf1b4f47416719f3a30f1d6c0d79c08f5f943da/Sources/Cicada/Notes.swift#L576-L760) asks for line IDs, but without a quote a wrong ID passes. Established projects outside of meetings do parts of it. Take the ideas, not the code or a dependency. The [trial](decisions/README.md#result-of-the-trial) used them.

| Project | License | Idea |
| --- | --- | --- |
| [LangExtract `2f0cef65`](https://github.com/google/langextract/blob/2f0cef65f063c7062fa1395ecd1176af298a6f7a/langextract/resolver.py#L58-L63) | Apache-2.0 | Finds each extracted text in the source, with 75% of its words in order |
| [Graphiti `d0c0d4e5`](https://github.com/getzep/graphiti/blob/d0c0d4e5ada02b6f92416a10738d11be066f27f4/graphiti_core/prompts/extract_nodes_and_edges.py#L120-L146) | Apache-2.0 | Numbers the messages, and each fact names its messages |
| [LlamaIndex `84453fa8`](https://github.com/run-llama/llama_index/blob/84453fa82764fb8053e4ab9e32d68be486f1230d/llama-index-core/llama_index/core/query_engine/citation_query_engine.py#L37-L155) | MIT | Numbers the sources of an answer |
| [GraphRAG `9f837908`](https://github.com/microsoft/graphrag/blob/9f837908c0cac04e3673f52db5f64800ac1cadb9/packages/graphrag/graphrag/config/defaults.py#L55-L152) | MIT | Windows of 1,200 tokens with an overlap of 100, and reports written from extracted facts |
| [LightRAG `df498b73`](https://github.com/HKUDS/LightRAG/blob/df498b73c5f8717f5ec8dcc4adbc1c680a918d17/lightrag/lightrag.py#L1808-L1815) | MIT | The same windows |
| [PaperQA `c692d0df`](https://github.com/Future-House/paper-qa/blob/c692d0dfeac4a0296599f7fe21a253a58b7ac12a/src/paperqa/settings.py#L95-L130) | Apache-2.0 | Answers only from notes that passed a score |

Small projects and single tests, as warnings and not as proof:

- [Modwen · 251806bb · Apache-2.0](https://github.com/AbdullhRtima/modwen/tree/251806bbd173163721ee00a421dbc528fb67ad10) stores the segments of each point, marks them on a click, and writes the summary from the points. It does not compare the quote, so a wrong but valid number passes.
- [Hesper · 0a1629a4 · MIT](https://github.com/Gbally/Hesper/tree/0a1629a440bea04874b0eaf6575b88d472787a3c) accepts a line if it has 70% of the words of the quote, and finds more tasks with short windows.
- [Yogurt · 13509d86 · MIT](https://github.com/FrigadeHQ/yogurt/tree/13509d86b68c4133b48d8afedd436ef1e2a4e6bb) recommends the same Gemma 4 E4B file for its notes. It stops them when a recording starts on Macs with less than 28 GB. It links no evidence.
- [A test by afterwords](https://github.com/miapb/afterwords/issues/129) found 2 of 6 decisions with E4B and 5 of 6 with Qwen3.5 9B, on one meeting.

## Other references

These are background links, outside the checkout reviews above. Before copying anything, review file notices and dependency, model and asset terms separately from the root license.

| Source | Reference | Use | Exclude |
| --- | --- | --- | --- |
| OSMates | [`9f81031` architecture](https://github.com/osmates/osmates/blob/9f81031d055d91210d2a850585498d03e426e387/docs/architecture.md), [core manifest](https://github.com/osmates/osmates/blob/9f81031d055d91210d2a850585498d03e426e387/Packages/OSMatesCore/Package.swift) | Keep framework adapters away from application logic and keep privileges with the owner. | VM worker daemons, Rust guest agent and VM-specific tooling. |
| Cloudflare | [Decision models](https://developers.cloudflare.com/workers-ai/concepts/decision-models/), [Clef Flash](https://developers.cloudflare.com/workers-ai/models/clef-flash/), [data handling](https://developers.cloudflare.com/workers-ai/platform/data-usage/) | Typed classifier candidate and disclosure review. | Provider choice from vendor benchmark alone. |
