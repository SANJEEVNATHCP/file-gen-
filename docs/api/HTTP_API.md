# FileFlow HTTP API

Backend reference for the Axum layer in `src/http`. The frontend is a separate
application; no frontend files are part of this API.

## Base URL and response format

Local default: `http://127.0.0.1:3000`. All JSON responses use one envelope:

```json
{ "success": true, "data": {}, "message": "Operation completed" }
```

Errors never include stack traces, internal paths, or secrets:

```json
{ "success": false, "error": { "code": "INVALID_FILE", "message": "The uploaded file is invalid" } }
```

`PreviewPage` objects are engine DTOs and use snake_case field names
(`worksheet`, `data_rows`, `offset`, `limit`, `columns`, `rows`). All HTTP-layer
DTOs use camelCase.

## Endpoints

| Method | Path | Purpose | Success |
| --- | --- | --- | --- |
| GET | `/health` | Liveness (plain text `ok`) | 200 |
| GET | `/ready` | State/registry readiness (no secrets) | 200 |
| POST | `/api/files/upload` | Multipart upload (`file`) | 201 |
| GET | `/api/files/{file_id}` | Stored file metadata | 200 |
| DELETE | `/api/files/{file_id}` | Delete file and derived results | 200 |
| GET | `/api/spreadsheet/{file_id}/metadata` | Worksheets, headers, detected types | 200 |
| GET | `/api/spreadsheet/{file_id}/preview` | Paginated, searchable rows | 200 |
| POST | `/api/spreadsheet/{file_id}/calculate` | Run a calculator operation | 201 |
| GET | `/api/tasks` | All registered processors (60 by default) | 200 |
| POST | `/api/tasks/{task_id}/execute` | Execute a registered processor | 202 |
| GET | `/api/results/{result_id}` | Job/result metadata | 200 |
| GET | `/api/results/{result_id}/download` | Stream generated output | 200 |
| DELETE | `/api/results/{result_id}` | Delete generated output | 200 |

The previously existing spreadsheet API remains available and shares the same
workspace store: `POST /api/spreadsheet/uploads`,
`POST /api/spreadsheet/uploads/{upload_id}/preview`,
`POST /api/spreadsheet/calculations`,
`GET /api/spreadsheet/results/{result_id}/preview`,
`GET /api/spreadsheet/results/{result_id}/download`. It keeps its original
response shape for compatibility.

## Uploads

Send `multipart/form-data` with exactly one field named `file`. Supported
extensions: `pdf`, `png`, `jpg`/`jpeg`, `webp`, `gif`, `xls`, `xlsx`, `docx`,
`pptx`, `zip`, `txt`, `csv`. The filename must be a single plain name (no
paths), at most 255 characters. Content signatures and UTF-8 checks are
validated after streaming; the request body and streamed bytes both enforce
`FILEWORK_MAX_FILE_SIZE_BYTES` (default 50 MiB). Empty files are rejected.
Server-generated IDs and filenames are used for storage.

```powershell
curl.exe -F "file=@sales.csv" http://127.0.0.1:3000/api/files/upload
```

```json
{
  "success": true,
  "data": {
    "file": {
      "fileId": "0123456789abcdef0123456789abcdef",
      "filename": "sales.csv",
      "sizeBytes": 36,
      "extension": "csv",
      "contentType": "text/csv; charset=utf-8",
      "createdAtUnix": 1764000000,
      "expiresAtUnix": 1764001800
    }
  },
  "message": "file uploaded"
}
```

For `.csv`, `.xls`, and `.xlsx`, worksheet metadata is inspected once during
upload and cached for the metadata endpoint.

## Spreadsheet metadata and preview

`GET /api/spreadsheet/{file_id}/metadata` returns `filename`, `size_bytes`,
`worksheets`, `active_worksheet`, `row_count`, `column_count`,
`column_headers`, and `detected_column_types`.

`GET /api/spreadsheet/{file_id}/preview` accepts:

| Query | Default | Constraint |
| --- | --- | --- |
| `worksheet` | first worksheet | exact worksheet name |
| `offset` | `0` | must not exceed the row count |
| `limit` | `50` | 1–500 |
| `search` | none | case-insensitive substring, max 256 chars |

Search is a plain substring filter (no regex), applied to cell text; it never
loads more than the requested page into the response. The engine reports the
filtered `data_rows` total in the `PreviewPage`.

## Spreadsheet calculator

`POST /api/spreadsheet/{file_id}/calculate` accepts the existing
`CalculationConfig` fields at the top level plus an optional `output` object:

```json
{
  "worksheet": "Sheet1",
  "has_headers": true,
  "numeric_policy": { "missing": "skip", "invalid": "error" },
  "operation": {
    "operation": "aggregate",
    "metric": "sum",
    "column": { "kind": "name", "value": "amount" }
  },
  "output": { "mode": "summary", "format": "csv", "preview_limit": 50, "numeric_precision": 2 }
}
```

Operations are the existing tagged `CalculationOperation` variants:
`aggregate`, `pairwise`, `running_total`, `ranking`, `weighted_average`,
`conditional_aggregate`, `percentage_by_condition`, `conditional_ranking`,
`category_analysis`, `unique_category_count`, `category_encoding`,
`statistics`, `correlation`, and `formula`. Formula input is a typed JSON
expression tree with allow-listed functions; arbitrary code/strings are never
evaluated. `output.mode` is `summary`, `grouped`, or `transformed`; `format`
is `csv` or `xlsx`. Calculated values, header issues, warnings, preview rows,
`result_id`, and `download_url` are returned. Full row/category details are
written to the output file and summarized as counts in JSON.

## Task execution

`GET /api/tasks` lists `taskId`, `category`, `displayName`,
`supportedInputFormats`, `supportedOutputFormats`, and
`supportsMultipleInputs` for every registered processor.

`POST /api/tasks/{task_id}/execute` accepts multipart parts:

- `file` or `files` (repeatable): input file with a filename. Multiple inputs
  are only accepted for merge/bulk tasks.
- `file_id` (repeatable, text): ID of a previously uploaded file to copy into
  the job workspace.
- `parameters` (text): a JSON object passed as `ProcessInput.parameters`;
  defaults to `{}`.

Inputs are validated against `Processor::supported_input_formats()` when the
processor declares any, then written inside a private per-job workspace.
`ProcessingContext` and `ProcessInput` are built from those validated files;
the existing processor is resolved through `TaskRegistry` and executed with
bounded concurrency and `FILEWORK_TASK_TIMEOUT_SECONDS`. Generated files are
copied out with safe names; the job response contains result IDs and download
URLs. Execution is synchronous; 202 indicates accepted-and-completed work.

## Results

`GET /api/results/{result_id}` returns status, input/output metadata, error
information when present, and creation/expiration timestamps.
`GET /api/results/{result_id}/download` streams the file with a safe
`Content-Disposition` and the stored content type.
`DELETE /api/results/{result_id}` removes the temporary output.

## Errors

| Status | Code | Meaning |
| --- | --- | --- |
| 400 | `BAD_REQUEST` | Malformed request, invalid ID/filename, missing input |
| 401 | `UNAUTHORIZED` | Reserved for future authentication |
| 403 | `FORBIDDEN` | Processor attempted to write outside its workspace |
| 404 | `NOT_FOUND`, `TASK_NOT_FOUND` | Unknown artifact or processor |
| 410 | `EXPIRED` | Artifact exceeded its 30-minute lifetime |
| 413 | `FILE_TOO_LARGE` | Upload exceeds the configured limit |
| 415 | `UNSUPPORTED_FILE_FORMAT` | Unknown/disallowed extension |
| 422 | `INVALID_FILE`, `INVALID_PARAMETERS` | Bad content or operation parameters |
| 429 | `RATE_LIMITED` | Reserved for a future rate limiter |
| 500 | `INTERNAL_ERROR` | Unexpected failure |
| 503 | `SERVICE_UNAVAILABLE` | Concurrency limit or timeout |

## Configuration

| Variable | Default | Purpose |
| --- | --- | --- |
| `FILEWORK_BIND_ADDR` | `127.0.0.1:3000` | Listen address |
| `FILEWORK_MAX_FILE_SIZE_BYTES` | `52428800` | Per-file/request byte limit |
| `FILEWORK_CORS_ALLOWED_ORIGIN` | unset | One explicit frontend origin; `*` rejected |
| `FILEWORK_MAX_CONCURRENT_TASKS` | `4` | Task execution semaphore |
| `FILEWORK_TASK_TIMEOUT_SECONDS` | `300` | Per-task timeout |
| `FILEWORK_SPREADSHEET_CONCURRENCY` | `2` | Shared blocking spreadsheet workers |

CORS is implemented without extra dependencies: only the configured origin is
echoed, `OPTIONS` preflight returns 204, and unconfigured origins receive no
CORS headers. Unset means same-origin only.

## Local testing

```powershell
cargo fmt --all -- --check
cargo check
cargo test
cargo run
```

Tests use isolated random OS temp directories; they do not touch production
files. The server performs no authentication: opaque IDs are bearer
capabilities, artifacts are in-memory and single-process, and expiry cleanup
is lazy on store access (30-minute TTL). Do not expose the API to untrusted
users until authentication, per-user ownership, and durable/shared storage are
added.
