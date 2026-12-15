# M5: Signed rehearsal

**Depends on:** M3 and M4 passed. **Status:** Pending.

- Use a signed build in a controlled two-display scenario before scheduling a consented meeting. Exercise [UX-01 to UX-06](../../docs/product-design.md#acceptance-scenarios), including panel hide, focus, source loss, restart and stale work.
- Record timing and feedback without raw private content in Git. Compare the observed recommendation experience against replay. Rehearse provider loss and verify the app keeps recording and clearly explains unavailable recommendations.
- Update setup documentation with actual toolchain, permissions and support bounds. Verify Sufflor still opens its own data if a fallback is needed. Release and data migration require a separate decision.

**Evidence:** list each device scenario and result, measured timings, and unresolved rollout blockers. If a privacy or data-integrity scenario fails, do not promote the build.
