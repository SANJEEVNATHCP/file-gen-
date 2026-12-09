# FileFlow Single-Vercel Deployment & Storage Architecture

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
          Vercel Cron (hourly)
          GET /api/cron/cleanup
```

- **Static Frontend (`design/`)**: Served directly by Vercel (`outputDirectory: "design"`). `design/api-config.js` resolves to same-origin (`""`) in production so all `/api/...`, `/health`, and `/ready` requests stay on one Vercel domain.
- **Rust + Axum Function (`api/axum.rs`)**: Compiled with the official `vercel_runtime = "2"` (`features = ["axum"]`) and `VercelLayer`, reusing `filework_backend::http::router(state)` without duplicating routes or processors.
- **Private Vercel Blob Storage (`src/blob_store.rs`)**: Stores uploaded files (`uploads/{id}.{ext}`), processed results (`results/{id}.{ext}`), and durable metadata JSON (`meta/file-{id}.json`, `meta/result-{id}.json`) using `x-access: private`. `BLOB_READ_WRITE_TOKEN` is server-only and never exposed to client JavaScript.
- **Session Ownership Isolation**: Browser requests send `X-FileFlow-Session` (or `fileflow_sid` cookie), persisted in `owner_id` on file and result metadata so one user cannot read, process, download, or delete another user's artifacts (`403 FORBIDDEN`).
- **Scheduled Cleanup (`GET /api/cron/cleanup`)**: Configured in `vercel.json` (`0 * * * *`), secured via `Authorization: Bearer <CRON_SECRET>` (`401 UNAUTHORIZED` otherwise). Expired artifacts are also rejected (`410 GONE`) and deleted lazily at access time if accessed before the hourly cron runs.

---

## Runtime Limits & Processor Compatibility

- **Function Execution Limit**: `vercel.json` sets `maxDuration: 60` seconds and `memory: 1024` MB for `api/axum.rs` (requires Vercel Pro for 60s; Hobby plans are capped lower by Vercel).
- **Request Body Limit**: Standard Vercel Function request payloads are capped at 4.5 MB. For larger files, use `POST /api/files/upload-authorize` and `POST /api/files/upload-complete` with direct-to-Blob uploads.
- **External Binary Limitation (`soffice`)**: Processors `powerpoint.format_converter` and `powerpoint.slide_image_exporter` require LibreOffice (`soffice`), which is not bundled in the standard Vercel Rust runtime and will return an unavailable/error response in serverless environments unless run in a container with LibreOffice installed.
- **Cron Precision**: Vercel Cron runs on an hourly schedule (`0 * * * *`), not exact-second deletion; expiry is strictly enforced on every read/download/process request.

---

## Deploying to Vercel

1. Import `https://github.com/SANJEEVNATHCP/file-gen-` in Vercel.
2. Select branch `main`, **Root Directory**: `./`, **Framework Preset**: `Other`, **Output Directory**: `design`.
3. Add a **Private** Vercel Blob store to the project so Vercel sets `BLOB_READ_WRITE_TOKEN`.
4. Add a random secret environment variable `CRON_SECRET` in Vercel Project Settings (used by Vercel Cron when calling `/api/cron/cleanup`).
5. Optional environment variables:
   - `FILEWORK_MAX_FILE_SIZE_BYTES` (default `52428800`)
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
