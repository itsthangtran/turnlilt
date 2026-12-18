---
title: Verify the S00 preference round trip
date: 2026-12-18
summary: The signed Mac menu restored Rust state. The same ten core tests passed on three operating systems.
---

# Verify the S00 preference round trip

## Outcome

S00 is ready for user review. Five CI jobs passed at 35476405db. The local development signature and menu checks were separate from CI. No merge or later sprint was authorized.

## Build lesson

The generated module map declared a framework module with a different name from the Swift import. The XCFramework contains a static archive. Giving its plain module the same name as the import fixed the clean build. A deliberately stale pair refused startup before opening a profile. Regenerating the package restored access.

## Decision

Use UniFFI for control messages. Measure the bounded audio path independently in S02. See the S00 review in the M1 phase for the comparison and test evidence.

> Historical work record: not durable authority. Prefer docs/specs/ADRs for current decisions.
