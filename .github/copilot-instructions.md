# FileFlow — GitHub Copilot Instructions

## Product context
FileFlow is a web platform for practical file-processing tasks, with a future visual node-based workflow editor. The existing repository contains the initial design under `design/`; preserve it and extend it incrementally.

The initial release is **non-AI**. Do not add AI tasks, model integrations, or AI infrastructure unless the product owner explicitly requests that scope.

## Core engineering principles
1. Inspect relevant files and existing patterns before proposing or changing code.
2. Reuse existing components, utilities, processors, and dependencies.
3. Make the smallest complete change that solves the requested task.
4. Do not rewrite whole files or restructure folders without a clear need.
5. Preserve existing behaviour, responsive design, accessibility, and visual language.
6. Keep UI, API, task orchestration, processing, persistence, and storage responsibilities separate.
7. Avoid adding dependencies when existing platform or project capabilities are sufficient.
8. Never invent environment variables, API contracts, test results, or deployment capabilities.
9. Ask before destructive changes, broad migrations, or changes that affect product scope.

## File-processing requirements
- Validate file extension, MIME type, size, and actual file structure where practical; never trust client-provided metadata alone.
- Treat uploaded files as untrusted input.
- Stream large files where supported instead of unnecessarily buffering entire files in memory.
- Use private storage and short-lived, scoped download URLs.
- Keep temporary files outside permanent application data and define cleanup behaviour.
- Make jobs observable with explicit states, safe retries, and useful error messages.
- Do not store file contents in ordinary database rows; store metadata and storage references.

## Rust requirements (when Rust code is introduced)
- Use clear module boundaries and small, testable functions.
- Prefer borrowing over unnecessary cloning.
- Return typed errors; avoid panics for expected failures.
- Do not block async runtime threads with long CPU-bound work.
- Put CPU-heavy work in bounded worker execution.
- Apply explicit limits to concurrency, file size, memory use, and processing time.
- Keep processors independent from HTTP handlers and storage-provider details.

## Quality and security
- Add or update tests for changed behaviour.
- Run the narrowest relevant formatter, linter, and tests; report commands and actual outcomes.
- Review diffs for unrelated edits, secrets, unsafe file paths, injection risks, and accidental data exposure.
- Never claim a test, build, deployment, or security check passed unless it was actually run.
- Do not log file contents, credentials, payment secrets, or personal data.

## Credit-efficient Copilot behaviour
- Start with a read-only inspection for unfamiliar or multi-file work.
- State the implementation plan and exact files expected to change before editing.
- Work in small, independently verifiable increments.
- Reuse existing code and project instructions; do not repeat large context unnecessarily.
- Avoid broad agent tasks such as "build the whole platform".
- Stop and report blockers instead of repeatedly guessing or regenerating.
- Summarise changed files, tests run, remaining risks, and the next smallest step.
