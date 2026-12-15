# Architecture decisions

## ADR-001: macOS native first

**Accepted.** Use Swift with SwiftUI for the main window and AppKit for the recommendation panel. Prioritize the two-display call experience over a cross-platform shell. Verify focus, fullscreen and device permissions in the signed app. Do not infer a supported OS floor from an upstream recorder.

## ADR-002: Separate lifecycle ownership from model choice

**Accepted.** The session coordinator owns Stop, freshness, deduplication, data grants and card publication. A model may suggest what to do but cannot reveal its own permissions, publish a card directly, or start a new request after Stop. Keep a single-model baseline. Treat Clef as a classifier candidate and OMP as a research runtime candidate, not dependencies of the session core. Selection criteria are in [Agent evaluation](../agent-evaluation.md).

## ADR-003: Local media and isolated storage

**Accepted.** Audio, ASR and persistent meeting storage remain on the machine. Remote inference is optional and text-only with explicit destination and context scope. Turnlilt gets its own app identity and data directory. No access to another app's data or migration without a separate decision.

## ADR-004: Select local summary independently of live inference

**Proposed.** Choose a local runtime when building meeting review. Evaluate one viable path against requested language, factual accuracy, cancellation, memory and packaging on the target Mac. Compare another only if a requirement fails or a concrete trade-off remains. [Meetily's generation handling](../references.md#meetily-finalization-and-review) informs the job contract, not runtime selection. A failed summary must not invalidate capture, transcript or live help.
