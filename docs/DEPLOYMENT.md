# FileFlow Single-Vercel Deployment & Storage Architecture

- **Upload Size on Vercel**: The Rust function currently receives multipart uploads through the function request body. Vercel limits function request bodies to 4.5 MB, so the backend caps individual uploads at 4 MiB in Vercel deployments. Local development retains the configured 50 MiB default. Larger private uploads need a separately implemented chunked/private-storage transport; do not use public Blob uploads for private user files.

## Architecture Overview

FileFlow runs as a **single Vercel project** serving both the static frontend (`design/`) and the Rust + Axum API (`api/axum.rs`) on the same origin, backed by **private Vercel Blob storage** and ephemeral `/tmp` per-job workspaces:

```text
                  USER (Browser)
                    |
                    v
         SINGLE VERCEL DOMAIN
      +-------------+-------------+
      |                           |
      v                           v
 Static Frontend           Rust + Axum Function
   (design/)                 (api/axum.rs)
                                  |
                    +-------------+-------------+
                    |                           |
                    v                           v
           Private Vercel Blob         Ephemeral /tmp
       (uploads/, results/, meta/)    (per-job workspace)
                    ^
                    |
          Vercel Cron (daily on the Hobby plan)
          GET /api/cron/cleanup
```

- **Static Frontend (`design/`)**: Served directly by Vercel (`outputDirectory: "design"`). `design/api-config.js` resolves to same-origin (`""`) in production so all `/api/...`, `/health`, and `/ready` requests stay on one Vercel domain.
- **Rust + Axum Function (`api/axum.rs`)**: Compiled with the official `vercel_runtime = "2"` (`features = ["axum"]`) and `VercelLayer`, reusing `filework_backend::http::router(state)` without duplicating routes or processors.
- **Private Vercel Blob Storage (`src/blob_store.rs`)**: Stores uploaded files (`uploads/{id}.{ext}`), processed results (`results/{id}.{ext}`), and durable metadata JSON (`meta/file-{id}.json`, `meta/result-{id}.json`) using `x-access: private`. `BLOB_READ_WRITE_TOKEN` is server-only and never exposed to client JavaScript.
- **Session Ownership Isolation**: Browser requests send `X-FileFlow-Session` (a 128-bit random token stored in `sessionStorage`, minimum 16 characters enforced server-side) or `fileflow_sid` cookie, persisted as `owner_id` on file, authorization, and result metadata so one browser session cannot read, complete, process, download, or delete another session's artifacts (`403 FORBIDDEN`). Note: this provides **per-session isolation**, not cryptographic user authentication (FileFlow has no user accounts/login).
- **Scheduled Cleanup (`GET /api/cron/cleanup`)**: Configured in `vercel.json` (`0 0 * * *`), secured via `Authorization: Bearer <CRON_SECRET>` (`401 UNAUTHORIZED` otherwise). Expired artifacts and unused upload authorizations are also rejected and deleted lazily at access time if accessed before the daily cron runs.

---

## Runtime Limits & Processor Compatibility

- **Function Execution Limit & Task Timeout**: `vercel.json` sets `maxDuration: 60` seconds for `api/axum.rs`. The actual maximum depends on the Vercel plan and compute configuration. When `VERCEL` or `VERCEL_ENV` is present, `src/config.rs` defaults `FILEWORK_TASK_TIMEOUT_SECONDS` to `45`s and clamps it to at most `50`s, reserving time for Blob download, result persistence, and response delivery. Timed-out tasks must not be reported as successful or save partial results.
- **Request Body Limit & Upload Transport**: Standard Vercel Function request payloads are capped at 4.5 MB. The current browser UI uploads multipart data through the Axum function, so `src/config.rs` caps each Vercel upload at 4 MiB (local development keeps the configured limit). The upload-authorization API is not a Vercel Blob client-token exchange and is not used by the current browser UI; `directBlobSupported` is therefore false. Keep user files private. A larger-file transport must be implemented and tested before raising this cap; do not switch to public Blob client uploads as a shortcut.
- **External Binary Limitation (`soffice`)**: Processors `powerpoint.format_converter` and `powerpoint.slide_image_exporter` require LibreOffice (`soffice`), which is not bundled in the standard Vercel Rust runtime and will return an unavailable/error response in serverless environments unless run in a container with LibreOffice installed.
- **Cron Precision**: Vercel Hobby Cron runs daily (`0 0 * * *`), not exact-second deletion; expiry is strictly enforced on every read/download/process request.

---

## Deploying to Vercel

1. Import `https://github.com/SANJEEVNATHCP/file-gen-` in Vercel.
2. Select branch `main`, **Root Directory**: `./`, **Framework Preset**: `Other`, **Output Directory**: `design`.
3. Add a **Private** Vercel Blob store to the project so Vercel sets `BLOB_READ_WRITE_TOKEN`.
4. Add a random secret environment variable `CRON_SECRET` in Vercel Project Settings (used by Vercel Cron when calling `/api/cron/cleanup`).
5. Optional environment variables:
   - `FILEWORK_MAX_FILE_SIZE_BYTES` (default `52428800` locally; Vercel deployments clamp this to `4194304` bytes)
   - `FILEWORK_ARTIFACT_TTL_SECONDS` (default `1800`)
   - `FILEWORK_TASK_TIMEOUT_SECONDS` (default `300`; keep below Vercel `maxDuration` in production, e.g. `55`)
6. Deploy and verify `GET https://<your-domain>/health` and `GET https://<your-domain>/api/tasks`.

---

## Local Development

Local Axum development (`src/main.rs`) remains unchanged:

```bash
cargo run
```

This binds `127.0.0.1:3000` (or `0.0.0.0:$PORT` when `PORT` is set), serves `design/` directly, and uses local `/tmp` storage unless `BLOB_READ_WRITE_TOKEN` is set.
