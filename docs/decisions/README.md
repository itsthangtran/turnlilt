# Architecture decisions

## ADR-001: macOS native first

**Accepted.** Use Swift with SwiftUI for the main window and AppKit for the recommendation panel. The critical surface must behave correctly across focus, fullscreen and two displays. Reuse compatible native helpers. A Rust core or Tauri shell would force a second capture/panel integration without a committed Linux user. Electron remains a fallback only if a signed native spike cannot preserve the core meeting path at reasonable cost. Do not claim an OS-version floor before testing the chosen APIs and capture path.

## ADR-002: Separate lifecycle ownership from model choice

**Accepted.** The session coordinator owns Stop, freshness, deduplication, data grants and card publication. A model may suggest what to do but cannot reveal its own permissions, publish a card directly, or start a new request after Stop. Keep a single-model baseline. Treat Clef as a classifier candidate and OMP as a research runtime candidate, not dependencies of the session core. Selection criteria are in [Agent evaluation](../agent-evaluation.md).

## ADR-003: Local media and isolated storage

**Accepted.** Audio, ASR and persistent meeting storage remain on the machine. Remote inference is optional and text-only with explicit destination and context scope. Turnlilt gets its own app identity and data directory. Do not open Sufflor's database for writes. Do not archive or delete the old repository or offer migration without a separate decision.

## ADR-004: Hold the local summary runtime decision until the spike

**Proposed gate.** Test parity using existing summary behavior, including cancellation, output language and long-meeting memory. Reusing the existing worker carries packaging cost but reduces behavior risk; a native engine removes Node only if it preserves the behavior. Do not replace working inference for language uniformity or force a permanent sidecar before measuring.
