---
applyTo: "**/*.{test,spec}.{js,ts,tsx,rs}"
---

# FileFlow Test Instructions

- Test observable behaviour, edge cases, and failure paths; avoid tests coupled to private implementation details.
- Use small fixtures and generated test files; do not commit real customer documents or personal data.
- Cover invalid formats, empty files, oversized files, malformed documents, interrupted transfers, duplicate job submissions, and processor failures where relevant.
- Test authorization and ensure one user cannot access another user's uploads or results.
- Verify cleanup and retry behaviour without relying on production storage.
- Keep tests deterministic; avoid arbitrary sleeps and external network dependencies.
- Run focused tests first, then the broader suite when practical.
- Report exactly which commands ran and whether they passed, failed, or were skipped.
