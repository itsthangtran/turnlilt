---
title: Separate native control and audio evidence
date: 2026-12-18
summary: The TablePro review informs the S00 binding comparison without treating it as Turnlilt audio evidence.
---

# Separate native control and audio evidence

## Decision

Keep shared crates under core/crates in the root workspace. One native host owns one core. Compare typed control calls on a real preference and assess bounded audio transport separately.

## Evidence boundary

Only documentation and review gates changed. Binding selection, signed builds and audio measurements require their own authorized work.

> Historical work record: not durable authority. Prefer docs/specs/ADRs for current decisions.
