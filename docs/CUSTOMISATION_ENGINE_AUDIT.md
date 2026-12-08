# FileFlow — Customisation Engine 2.0 Baseline Audit

**Repository:** `https://github.com/SANJEEVNATHCP/file-gen-`  
**Branch:** `main` (head commit before 2.0 upgrades: `7a4636e`, with local PDF preview/toolbar fixes in `design/task.js`, `design/task.html`, `design/styles.css`, `tests/http_api.rs`)  
**Scope:** 60 registered `TaskRegistry` processors (`src/engines/*.rs`) + 1 dedicated `spreadsheet.calculator` workspace (`design/spreadsheet-calculator.html` + `src/http/handlers/calculator.rs`).

## 1. Current Architecture Summary

- **Backend (`src/`)**: Axum 0.8 HTTP API (`src/http/mod.rs`), `TaskRegistry` (`src/registry.rs`), typed `ProcessorMetadata` & `ParameterFieldSpec` (`src/processor.rs`), file & result lifecycle (`src/file_store.rs`), and 8 engine modules (`pdf`, `image`, `spreadsheet`, `csv`, `word`, `powerpoint`, `archive`, `text`) plus `spreadsheet_calculator`.
- **Frontend (`design/`)**: Static Fluent-inspired UI served directly by Axum fallback (`serve_frontend`) and compatible with Vercel static hosting: `index.html`, `all-tasks.html`, `task.html` + `task.js`, `spreadsheet-calculator.html`, `workflow.html`, `mega-menu.js`, `task-catalog.js`, `styles.css`.
- **Baseline Test Suite**:
  - `cargo test --test http_api`: 13 passed, 0 failed, 0 ignored.
  - Library unit tests (`cargo test --lib`): 193 passed, 0 failed, 0 ignored (verified prior to 2.0 upgrades).
  - `node --check design/task.js`: exit 0.

## 2. Gaps Identified for Customisation Engine 2.0

1. **`POST /api/tasks/{task_id}/preview` responsibility overlap**: Currently delegates directly to `validate(...)` and returns an input summary rather than a genuine transformed-output preview (resized/cropped image, transformed CSV/spreadsheet sample rows, trimmed text sample, PDF output page order/page-1 overlay render, or explicit limitation message).
2. **Coarse preview capability flag**: `ProcessorMetadata` only exposes `preview_capable: bool`, without distinguishing `inspectable`, `selectionPreview`, `liveVisualPreview`, `transformationPreview`, `approximatePreview`, `outputPreview`, and `previewLimitations`.
3. **Configuration schema metadata**: `ParameterFieldSpec` lacks `placeholder`, `validation` hints/rules, `previewImpact`, `order`, and `group`, and `disabled_when` is never populated or enforced on the backend.
4. **Unknown & hidden property handling**: `validate_properties_against_schema` in `src/http/handlers/tasks.rs` does not reject unknown property keys, and hidden/disabled conditional fields are not explicitly cleared/ignored according to schema rules.
5. **Frontend stale-response protection**: Rapid changes in `design/task.js` debounce validation, but out-of-order responses from `/validate` or `/preview` lack request sequence/abort protection.
6. **Runtime environment constraint**: `soffice` (LibreOffice) is not installed on the Windows host, so `powerpoint.format_converter` and `powerpoint.slide_image_exporter` remain `BLOCKED` at runtime unless LibreOffice is provided.

## 3. Dedicated Spreadsheet Calculator Audit

- `spreadsheet.calculator` (`design/spreadsheet-calculator.html` + `POST /api/spreadsheet/{file_id}/calculate` + `GET /api/spreadsheet/{file_id}/metadata` + `GET /api/spreadsheet/{file_id}/preview`) is fully implemented with worksheet selection, column selection, mathematical/statistical/aggregation/outlier/filter operations, precision, and CSV/XLSX/JSON export. It is preserved intact and documented alongside the 60 registered tasks.
