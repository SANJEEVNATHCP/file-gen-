---
name: fix-fileflow-bug
description: Diagnose and fix one specific FileFlow bug with a regression test.
---

Investigate the reported bug before editing.

1. Reproduce or trace the failure using the supplied steps and evidence.
2. Identify the root cause; distinguish confirmed facts from hypotheses.
3. Find the narrowest responsible module and existing tests.
4. Make the smallest reliable fix.
5. Add a regression test that fails before the fix and passes after it, where practical.
6. Run focused checks and report exact results.

Do not rewrite unrelated code, suppress errors, weaken validation, or claim success without verification. If the evidence is insufficient, ask for the missing log, input, or reproduction step instead of guessing.
