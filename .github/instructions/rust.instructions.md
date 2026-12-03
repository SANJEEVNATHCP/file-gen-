---
applyTo: "**/*.rs"
---

# FileFlow Rust Instructions

- Keep HTTP handlers thin: parse requests, authenticate/authorize, validate boundaries, enqueue work, and return structured responses.
- Put business logic in reusable library modules, not inside route handlers.
- Define a common processor contract and typed input/output/error models.
- Avoid cloning large buffers; prefer ownership transfer, borrowing, and streaming APIs.
- Use bounded concurrency and explicit limits for file size, job duration, memory, and queue depth.
- Never run long CPU-bound document processing directly on an async executor thread.
- Keep storage and queue providers behind small interfaces so implementations can be replaced.
- Make jobs idempotent where possible; use stable job IDs and safe retry rules.
- Do not trust file names or paths from clients. Generate server-side object keys and prevent path traversal.
- Use structured logs with correlation/job IDs; never log file contents, secrets, or sensitive user data.
- Return typed errors and map them to safe API responses. Do not expose stack traces to users.
- Add unit tests for processors and integration tests for API/job boundaries.
- Run `cargo fmt --check`, `cargo clippy`, and relevant `cargo test` commands when a Rust workspace exists.
- Do not introduce Tokio, Rayon, PDF libraries, or other crates until the actual workload and existing dependencies have been inspected.
