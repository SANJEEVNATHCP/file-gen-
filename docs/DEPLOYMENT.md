# FileFlow Deployment & Storage Architecture

## Architecture Overview

FileFlow separates static frontend delivery on **Vercel** from the CPU/memory-intensive **Rust + Axum** processing backend:

```text
                  USER
                    |
                    v
             VERCEL FRONTEND (design/)
             HTML / CSS / JS
                    |
                    | HTTPS API (CORS-protected)
                    v
          RUST AXUM BACKEND (Container)
          Separate deployment (PORT / FILEWORK_BIND_ADDR)
                    |
          +---------+---------+
          |                   |
          v                   v
     FILE STORAGE        PROCESSING
   (FILEWORK_STORAGE_ROOT) ENGINES
          |
          v
    RESULT DOWNLOAD
```

- **Vercel** hosts the static `design/` directory (`vercel.json`) with `Framework Preset: Other` and no build step.
- **Rust + Axum Backend** runs in a container (`Dockerfile`) and automatically binds `0.0.0.0:$PORT` when `PORT` is provided (or `FILEWORK_BIND_ADDR` when set).
- **Shared Storage (`FILEWORK_STORAGE_ROOT`)**: Stores uploaded blobs (`files/`), job workspaces (`jobs/`), and persisted artifact metadata (`meta/file-{id}.json`, `meta/result-{id}.json`). Multi-instance backend deployments **must** mount genuinely shared persistent storage (e.g., EFS/NFS/managed persistent volume); a single-node local Docker volume is not shared across separate machines, and Vercel's ephemeral filesystem must never be used for uploads or results.
- **Background Cleanup Worker**: Runs every `FILEWORK_CLEANUP_INTERVAL_SECONDS` (default `60`s), removing expired uploads, expired results, and abandoned job directories older than `FILEWORK_ARTIFACT_TTL_SECONDS` (default `1800`s) while protecting active jobs via `ActiveFileGuard`.

---

## A. Deploy Frontend to Vercel

1. Import `https://github.com/SANJEEVNATHCP/file-gen-` in Vercel.
2. Select branch `main`.
3. Set **Root Directory** to `./`.
4. Select **Framework Preset**: `Other`.
5. Leave **Build Command** and **Install Command** empty (`None`).
6. Set **Output Directory** to `design`.
7. Configure the backend URL in HTML metadata (`design/*.html`) or runtime config before deploying:
   ```html
   <meta name="fileflow-api-base" content="https://YOUR-BACKEND-DOMAIN" />
   ```
   (Or set `window.FILEFLOW_API_BASE = "https://YOUR-BACKEND-DOMAIN";`). Note: if `FILEFLOW_API_BASE` is not configured in production, `design/api-config.js` will refuse to fall back to `localhost` and will show a clear configuration error.
8. Deploy and verify `https://YOUR-FRONTEND-DOMAIN/index.html` and `https://YOUR-FRONTEND-DOMAIN/task.html?id=pdf.extract_pages`.

---

## B. Deploy Rust Backend

1. Build the Docker image:
   ```bash
   docker build -t fileflow-backend .
   ```
2. Deploy to a container-compatible hosting provider (Railway, Render, Fly.io, Cloud Run, or VM).
3. Configure environment variables:
   - `PORT=3000` (provided automatically by most container hosts; binds `0.0.0.0:$PORT`).
   - `FILEWORK_STORAGE_ROOT=/data/filework` (mounted persistent/shared volume).
   - `FILEWORK_CORS_ALLOWED_ORIGIN=https://YOUR-FRONTEND-DOMAIN` (exact Vercel origin, no `*` wildcard).
   - `FILEWORK_DEV_CORS_ORIGIN=http://127.0.0.1:5500` (optional local dev origin).
   - `FILEWORK_ARTIFACT_TTL_SECONDS=1800`
   - `FILEWORK_CLEANUP_INTERVAL_SECONDS=60`
4. Verify the health endpoint:
   ```bash
   curl -i https://YOUR-BACKEND-DOMAIN/health
   ```
   Expected response: `200 OK` with body `ok`.

---

## C. Connect Frontend and Backend

Ensure:
1. `<meta name="fileflow-api-base" content="https://YOUR-BACKEND-DOMAIN" />` (or `window.FILEFLOW_API_BASE`) matches the exact HTTPS backend origin (no trailing slash).
2. `FILEWORK_CORS_ALLOWED_ORIGIN` on the Rust backend matches the exact HTTPS Vercel frontend origin (`https://YOUR-FRONTEND-DOMAIN`).

---

## D. Verify Deployment & Common Errors

- **CORS errors**: Confirm `FILEWORK_CORS_ALLOWED_ORIGIN` matches the exact browser `Origin` header (scheme + host + port, no trailing slash).
- **404 API routes**: Confirm `design/api-config.js` resolved `https://YOUR-BACKEND-DOMAIN` and requests are not going to the Vercel static origin.
- **502/503 backend errors**: Check container health (`GET /health`), `PORT` binding, and `FILEWORK_TASK_TIMEOUT_SECONDS`.
- **Missing static assets**: Confirm Vercel **Output Directory** is `design` and **Root Directory** is `./`.
- **Upload failures**: Check `FILEWORK_MAX_FILE_SIZE_BYTES` (default 50 MiB) and valid file extension/magic-byte signature.
- **Backend URL misconfiguration**: Open browser DevTools Console/Network; if `FileFlowApi.resolveConfig().configured` is `false`, set `window.FILEFLOW_API_BASE` or `<meta name="fileflow-api-base">`.
- **Storage persistence failures**: Verify `FILEWORK_STORAGE_ROOT` is writable and backed by persistent/shared storage across instances.

---

## E. Frontend API Endpoint Inventory

All frontend API requests resolve through `design/api-config.js` (`window.FileFlowApi`):

| Feature | Method | Path | Caller |
|---|---|---|---|
| Health check | `GET` | `/health` | `spreadsheet-api.js` |
| Task listing | `GET` | `/api/tasks` | `mega-menu.js` |
| Task configuration | `GET` | `/api/tasks/{id}/configuration` | `task.js` |
| File upload | `POST` | `/api/files/upload` | `task.js`, `spreadsheet-api.js` |
| File inspection | `GET` | `/api/files/{id}/inspect` | `task.js` |
| Raw preview | `GET` | `/api/files/{id}/raw` | `task.js` |
| PDF page thumbnail | `GET` | `/api/files/{id}/pdf/page/{page}` | `task.js` |
| Validate config | `POST` | `/api/tasks/{id}/validate` | `task.js` |
| Output preview | `POST` | `/api/tasks/{id}/preview` | `task.js` |
| Run single task | `POST` | `/api/tasks/{id}/process` | `task.js` |
| Run batch | `POST` | `/api/tasks/{id}/batch` | `task.js` |
| Run workflow chain | `POST` | `/api/workflows/execute` | `task.js` |
| Result download | `GET` | `/api/results/{id}/download` | `task.js`, `spreadsheet-api.js` |
| Spreadsheet metadata | `GET` | `/api/spreadsheet/{id}/metadata` | `spreadsheet-api.js` |
| Spreadsheet preview | `GET` | `/api/spreadsheet/{id}/preview` | `spreadsheet-api.js` |
| Spreadsheet calculate | `POST` | `/api/spreadsheet/{id}/calculate` | `spreadsheet-api.js` |

---

## F. Production Launch Checklist

- [ ] Rust container deployed with `PORT` and persistent `FILEWORK_STORAGE_ROOT`.
- [ ] `GET https://YOUR-BACKEND-DOMAIN/health` returns `200 OK` (`ok`).
- [ ] `FILEWORK_CORS_ALLOWED_ORIGIN` matches the exact Vercel `https://` origin.
- [ ] `<meta name="fileflow-api-base" content="https://YOUR-BACKEND-DOMAIN">` (or `window.FILEFLOW_API_BASE`) configured in Vercel frontend.
- [ ] Verified upload → inspect → preview → process → download from the live Vercel URL.
