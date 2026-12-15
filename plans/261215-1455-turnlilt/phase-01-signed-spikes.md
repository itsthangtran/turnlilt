# M1: Signed native spikes

**Depends on:** Design approval. **Status:** Pending.

- Capture: inspect the existing recorder handshake; run a signed harness against mic and system audio on an Apple Silicon Mac. Compare saved PCM timing and last utterance through Stop. Verify source loss distinct from silence. Record any OS minimum imposed by actual APIs.
- Panel: use an AppKit panel with the intended activation policy. On two displays, test drag, record start, card update, fullscreen, focus retention, hide and unplug. Drag once and relaunch to confirm placement restoration. Confirm Stop remains accessible with panel hidden.
- Local summary: compare worker reuse versus native inference on the same short and long EN/VI samples. Check cancellation, output language, memory on the target Mac and whether failures preserve the previous summary.

**Evidence:** signed build identity and macOS version, capture and overlay scenario results, summary parity evidence and an update to ADR-004. No toolchain choice, OS floor or overlay behavior is verified before the run.

**Stop:** If basic capture permissions, a reliably focus-safe panel or local summary parity require a different stack, return evidence and alternatives. Keep Sufflor untouched.
