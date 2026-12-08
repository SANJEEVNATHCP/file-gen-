# FileFlow — Customisation Engine 2.0 HTTP API

All JSON responses follow the standard envelope:

```json
{ "success": true, "data": {}, "message": "..." }
```

Error responses use structured error codes without stack traces or internal paths:

```json
{ "success": false, "error": { "code": "INVALID_PARAMETERS", "message": "..." } }
```

## Endpoints

| Method | Path | Responsibility |
|---|---|---|
| `GET` | `/api/tasks/{task_id}/configuration` | Task metadata, parameter schema (`Basic` / `Advanced` / `Output`), conditional rules (`visibleWhen`, `disabledWhen`), validation metadata, and `previewCapabilities`. |
| `GET` | `/api/files/{file_id}/inspect` | Non-destructive inspection of the uploaded input file (PDF pages/thumbnails, image dimensions, spreadsheet/CSV rows & columns, archive entries, text lines, DOCX paragraphs, PPTX slides). |
| `GET` | `/api/files/{file_id}/pdf/page/{page}` | Renders a 1-based PDF page thumbnail as `image/png` (`?width=360`). |
| `GET` | `/api/files/{file_id}/raw` | Streams safe previewable uploaded files (`png`, `jpg`, `webp`, `gif`, `pdf`, `txt`, `csv`, `md`, `json`) with `X-Content-Type-Options: nosniff`. |
| `POST` | `/api/tasks/{task_id}/validate` | Validates input file compatibility, rejects unknown properties, enforces `visibleWhen`/`disabledWhen`, and returns resolved configuration + input summary. |
| `POST` | `/api/tasks/{task_id}/preview` | Generates a **true transformation output preview** in an isolated temporary workspace (resized/cropped image `previewDataUrl`, deduplicated/cleaned sample table rows, transformed text sample, PDF output page order/page-1 render), or reports `supported: false` with `limitationReason`. Temporary preview files are deleted immediately. |
| `POST` | `/api/tasks/{task_id}/process` | Executes the task on the uploaded file(s) and persists downloadable result artifact(s). |
| `POST` | `/api/tasks/{task_id}/batch` | Processes up to 50 uploaded files with shared/per-file settings and optional `bundleZip: true`. |
| `POST` | `/api/workflows/execute` | Executes 1 to 10 chained steps in a shared job workspace without intermediate downloads. |

## Preview Capabilities Object (`previewCapabilities`)

- `inspectable`: Input file structure can be inspected before processing.
- `selectionPreview`: Interactive preview selection (PDF pages, image crop box, table columns, archive entries, slides) is supported.
- `liveVisualPreview`: Live visual inspection of the input is supported.
- `transformationPreview`: `POST /api/tasks/{task_id}/preview` produces a transformed output preview.
- `approximatePreview`: Preview output size or metrics are approximate (e.g. `pdf.compress`).
- `outputPreview`: Direct output preview (`previewDataUrl`, `previewRows`, `previewText`, or `resultingPages`) is available.
- `previewLimitations`: Optional explanation when transformation preview is unavailable or approximate.
