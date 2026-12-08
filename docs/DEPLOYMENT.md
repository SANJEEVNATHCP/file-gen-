# FileFlow Deployment & Storage Architecture

## Architecture Overview

FileFlow separates static frontend delivery from the CPU/memory-intensive Rust + Axum processing backend:

```mermaid
flowchart LR
  User["Browser (Client)"] -->|"Static HTML/CSS/JS"| Vercel["Vercel Static Hosting (design/)"]
  User -->|"HTTPS API: upload / inspect / preview / process / download"| Backend["Rust + Axum Backend (Container / VM)"]
  Backend -->|"Read/Write Blobs + JSON Metadata"| SharedStorage["Shared Storage (FILEWORK_STORAGE_ROOT)"]
  Cleanup["Background Cleanup Worker"] -->|"TTL Expiry + Abandoned Jobs"| SharedStorage
```

- **Vercel** hosts the static `design/` directory (`vercel.json`). Set `<meta name="fileflow-api-base" content="https://your-backend.example.com">` or `window.FILEFLOW_API_BASE` to point the frontend to the backend URL.
- **Rust + Axum Backend** runs in a container (`Dockerfile`) with configurable concurrency (`FILEWORK_MAX_CONCURRENT_TASKS`, `FILEWORK_SPREADSHEET_CONCURRENCY`) and timeouts (`FILEWORK_TASK_TIMEOUT_SECONDS`).
- **Shared Storage (`FILEWORK_STORAGE_ROOT`)** stores uploaded blobs (`files/`), job workspaces (`jobs/`), and persisted artifact metadata (`meta/file-{id}.json`, `meta/result-{id}.json`), enabling multiple backend instances sharing a mounted volume to serve uploads, processing, and downloads across instances.
- **Background Cleanup Worker** runs every `FILEWORK_CLEANUP_INTERVAL_SECONDS` (default 60s), removing expired uploads, expired results, and abandoned job directories older than `FILEWORK_ARTIFACT_TTL_SECONDS` (default 1800s) while skipping any artifact protected by `ActiveFileGuard`.

## Local Development

```powershell
cd file-gen-
$env:FILEWORK_CORS_ALLOWED_ORIGIN="http://127.0.0.1:5500"
cargo run
```

## Production Docker Run

```bash
docker build -t fileflow-backend .
docker run -p 3000:3000 \
  -v fileflow_data:/data/filework \
  -e FILEWORK_CORS_ALLOWED_ORIGIN=https://your-frontend.vercel.app \
  fileflow-backend
```
