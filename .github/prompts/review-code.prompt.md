---
name: review-fileflow-changes
description: Review FileFlow changes without modifying files.
---

Review the current changes as a code reviewer. Do not edit files.

Prioritise:
- correctness and regressions
- duplicated logic and missed reuse opportunities
- security, authorization, and untrusted file handling
- memory use, streaming, concurrency, and resource limits
- error handling, retries, and cleanup
- accessibility and responsive behaviour for UI changes
- tests and maintainability

Report only actionable findings, ordered by severity. Include file and line references where available, explain impact, and suggest the smallest safe correction. If no issues are found, state what was reviewed and what was not verified.
