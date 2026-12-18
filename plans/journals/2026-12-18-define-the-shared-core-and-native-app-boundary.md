---
title: Define the shared core and native app boundary
date: 2026-12-18
summary: One Rust coordinator owns session policy. S00 must prove portability and signed macOS integration separately.
---

# Define the shared core and native app boundary

## Decision

Keep native window and device operations in the macOS client. Use typed messages for control and a bounded stream for audio. Compare binding candidates on a real preference before committing to a library.

## Evidence boundary

The documentation describes gates, not a working app. No sprint, toolchain installation, platform build or device run was authorized.

> Historical work record: not durable authority. Prefer docs/specs/ADRs for current decisions.
