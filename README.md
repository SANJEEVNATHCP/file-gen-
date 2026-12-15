# FileWork Backend (file-gen)

Rust backend service for generating and converting documents (PDF, Excel, Word, PowerPoint, CSV, images) through a REST API.

## Tech stack
Rust · Axum (web framework) · Tokio (async runtime) · Serde (JSON)

## What it does
- Accepts file uploads and generation requests via REST endpoints
- Generates documents: PDF (`lopdf`), Excel (`rust_xlsxwriter`), Word (`rdocx`), PowerPoint (`pptx`), CSV
- Reads/converts existing files: Excel (`calamine`), images (`image`), XML (`quick-xml`)

## Run locally
```bash
cargo run --bin filework-backend
```

## Project structure
- `src/` — core backend logic
- `api/` — Axum API entry point
- `tests/` — test suite
- `docs/` — documentation
- `design/` — design notes

## Author
Sanjeevnath C P — B.Tech AI & Data Science, Jansons Institute of Technology, Coimbatore
