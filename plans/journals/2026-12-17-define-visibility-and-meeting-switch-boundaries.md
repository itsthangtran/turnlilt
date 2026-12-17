---
title: Define visibility and meeting switch boundaries
date: 2026-12-17
summary: Separate temporary sharing consent from placement preferences and use one Start contract.
---

# Define visibility and meeting switch boundaries

## What happened

The v1.1 snapshot introduced two presentation controls, Library Start and a transition between meetings. The prior contracts covered automatic docking and two entry points.

## Decision

Manual Hide wins. Show Anyway expires with the share or meeting. The coordinator checks the next meeting before stopping the current recording and again after saving. Only a successful transition can open the next capture.

## Next steps

Review the source artifact corrections separately. Check sharing detection and measure the capture gap on a signed build when authorized. No sprint started.

> Historical work record: not durable authority. Prefer docs/specs/ADRs for current decisions.
