# Spreadsheet Calculator Status

## Stage 1 — Source Audit Status

Status: `COMPLETE`

Repository: `SANJEEVNATHCP/file-gen-`  
Branch: `main`  
Nested repository root: `file-gen-` under the parent workspace.  
Working tree note: the repository already had unrelated/pre-existing modified files before this audit. No source, frontend, or documentation files were changed for the calculator work except this status document.

## Scope and Baseline

Audited:

- Rust calculator engine: `src/engines/spreadsheet_calculator/*.rs`
- Spreadsheet readers/writers: `src/engines/spreadsheet.rs`, `src/engines/tabular.rs`
- HTTP layer: `src/http/**`, `src/processing.rs`, `src/error.rs`
- Frontend: `design/spreadsheet-api.js`, `design/spreadsheet-calculator.html`, `design/spreadsheet-calculator.js`, `design/spreadsheet-components.js`
- Documentation and tests: `docs/api/HTTP_API.md`, `docs/api/openapi.json`, `docs/development/BACKEND.md`, `tests/http_api.rs`, `Cargo.toml`, `Cargo.lock`

Baseline commands actually run from `file-gen-`:

- `cargo fmt --all -- --check` — passed, no output.
- `cargo check` — passed with two existing warnings:
  - unused `pub(crate) use mathematical::execute_mathematical` in `src/engines/spreadsheet_calculator/mod.rs:18`
  - `reader::Worksheet::table` exposes `pub(crate)` `tabular::Table` as `pub` in `src/engines/spreadsheet_calculator/reader.rs:24`
- `cargo test` — passed: 186 unit tests, 7 integration tests, 0 failed, 0 ignored.
- Frontend `node --check` was performed read-only during audit: `spreadsheet-api.js`, `spreadsheet-components.js`, and `spreadsheet-calculator.js` all passed syntax checks. No frontend test framework is configured.

## 1. Existing Functionality Inventory

### Engine modules

- `src/engines/spreadsheet_calculator/mod.rs` is the live orchestration/config API.
- `src/engines/spreadsheet_calculator/mathematical.rs` contains both the live operations and a large dead/parallel operation stack.
- `src/engines/spreadsheet_calculator/conditional.rs`, `categorical.rs`, `statistical.rs`, `formula.rs`, `reader.rs`, `validation.rs`, `output.rs` contain the live implementation for their areas.
- `src/engines/spreadsheet_calculator/foundation.rs` is a trait-based, structured-error, dead-code architecture with its own duplicate numeric/header/worksheet/result types. It is not used by HTTP or live calculation paths.
- The calculator reuses existing `spreadsheet::read_workbook`, `tabular::read_csv`, `spreadsheet::write_xlsx`, and `tabular::write_csv` helpers. There is no second spreadsheet read/write engine in the calculator.

### Live request/config surface

- `CalculationConfig` — `worksheet`, `has_headers`, `numeric_policy`, `operation`.
- `CalculationOperation` — 14 top-level variants.
- `CalculationValues`, `CalculationOutput`, `SpreadsheetMetadata`, `WorksheetMetadata`, `ColumnMetadata`, `InferredCellType`, `PreviewPage`.
- `OutputConfig` — `mode`, `format`, `preview_limit`, `numeric_precision`, `rounding`.
- `NumericPolicy` — `missing` and `invalid` policies (`skip` or `error`) plus `division_by_zero` (`error` or `warn`).
- `ColumnSelector` — `{kind:"index"}` or `{kind:"name"}`.

## 2. Calculation Operation Inventory

### Live top-level operations: 14

Source: `src/engines/spreadsheet_calculator/mod.rs:56-121`, dispatch `mod.rs:584-875`.

1. `Aggregate` — 10 metrics: `sum`, `average`, `minimum`, `maximum`, `count_numeric`, `count_non_empty`, `variance_population`, `variance_sample`, `standard_deviation_population`, `standard_deviation_sample`.
2. `Pairwise` — 4 metrics: `difference`, `multiplication`, `division`, `percentage`.
3. `RunningTotal`
4. `Ranking`
5. `WeightedAverage`
6. `ConditionalAggregate` — 3 metrics: `count`, `sum`, `average`.
7. `PercentageByCondition`
8. `ConditionalRanking`
9. `CategoryAnalysis`
10. `UniqueCategoryCount`
11. `CategoryEncoding`
12. `Statistics`
13. `Correlation`
14. `Formula`

### Formula functions: 10

Source: `src/engines/spreadsheet_calculator/formula.rs:27-50`.

- `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `IF`, `COUNTIF`, `SUMIF`, `ROUND`, `ABS`

### Conditional comparison operators: 11

Source: `src/engines/spreadsheet_calculator/conditional.rs:19-33`.

- `equals`, `not_equals`, `greater_than`, `greater_than_or_equal`, `less_than`, `less_than_or_equal`, `contains`, `starts_with`, `ends_with`, `is_empty`, `is_not_empty`
- Logical operators: `and`, `or`; nested `ConditionExpr::Group` is supported by Rust.

### Dead/parallel math operations: 18

Source: `src/engines/spreadsheet_calculator/mathematical.rs:610-657`; reachable only from `execute_mathematical`/`execute_mathematical_on_input` and their tests.

- `Sum`, `Average`, `Min`, `Max`, `Count`, `CountNumeric`, `CountEmpty`, `Add`, `Subtract`, `Multiply`, `Divide`, `PercentageChange`, `RunningTotal`, `RunningAverage`, `RunningMin`, `RunningMax`, `AscendingRank`, `DescendingRank`, `WeightedAverage`
- These must not be blindly duplicated into the live API. Some are already present under live names.

## 3. Existing API Endpoint Inventory

Canonical router: `src/http/mod.rs:20-61`. Axum 0.8 uses `{param}` syntax. No auth middleware exists; opaque IDs are the capability boundary.

### New API

- `GET /health`
- `GET /ready`
- `POST /api/files/upload`
- `GET /api/files/{file_id}`
- `DELETE /api/files/{file_id}`
- `GET /api/spreadsheet/{file_id}/metadata`
- `GET /api/spreadsheet/{file_id}/preview`
- `POST /api/spreadsheet/{file_id}/calculate`
- `GET /api/tasks`
- `POST /api/tasks/{task_id}/execute`
- `GET /api/results/{result_id}`
- `DELETE /api/results/{result_id}`
- `GET /api/results/{result_id}/download`

### Legacy API, still mounted

Source: `src/http/spreadsheet.rs:30-49`.

- `POST /api/spreadsheet/uploads`
- `POST /api/spreadsheet/uploads/{upload_id}/preview`
- `POST /api/spreadsheet/calculations`
- `GET /api/spreadsheet/results/{result_id}/preview`
- `GET /api/spreadsheet/results/{result_id}/download`

### Contract notes

- New JSON responses use `SuccessEnvelope<T>`: `{success:true,data:T,message:String}`.
- New errors use `{success:false,error:{code,message}}` with uppercase codes.
- Legacy responses/errors are snake_case, unwrapped, and omit `success`; legacy error codes are lowercase and may include `field`.
- `GET /api/spreadsheet/{file_id}/preview` supports search as a query parameter; there is no separate search route.
- Result preview exists only on the legacy route.
- `CalculateRequest` is flattened `CalculationConfig` plus optional `output` (`src/http/dto.rs:156-162`).
- New calculate handler does not reuse `calculate_and_write_file()`; legacy calculate does.

## 4. Frontend Integration Inventory

### Current frontend calls

Source: `design/spreadsheet-api.js`.

- `GET /health`
- `POST /api/spreadsheet/upload` — does not match either Rust upload route.
- `GET /api/spreadsheet/{fileId}/metadata`
- `GET /api/spreadsheet/{fileId}/preview?offset&limit&worksheet&search`
- `POST /api/spreadsheet/{fileId}/calculate`
- `GET /api/spreadsheet/results/{jobId}` — dead method and wrong route.
- `GET /api/spreadsheet/results/{jobId}/download?format=...` — format query is not part of the backend contract.

### UI areas present

- Upload, progress, cancel button, metadata, worksheet selection, preview/search/pagination.
- Five calculator tabs: mathematical, conditional, categorical, statistical, formula.
- Result panel with empty state, scalar hero, metrics, warnings, table, XLSX/CSV download buttons, clear dialog.

### Critical integration gaps

- Frontend does not unwrap `SuccessEnvelope`.
- Frontend expects upload response `fileId`; backend new route returns `data.file.fileId`.
- Frontend expects metadata fields `totalRows`, `totalColumns`, `columns[].name/index/detectedType`; backend returns `rowCount`, `columnCount`, `columnHeaders`, `detectedColumnTypes`.
- Frontend sends externally tagged PascalCase operations such as `{Aggregate:{metric:"Sum",column:{Index:1}}}`; backend expects internally tagged snake_case such as `{"operation":"aggregate","metric":"sum","column":{"kind":"index","value":1}}`.
- Numeric policy/ranking values use PascalCase in frontend and snake_case in Rust.
- Conditional/categorical/statistical/formula payloads use operation shapes that do not exist in Rust.
- No payload sends `output`; precision/rounding selectors therefore have no backend effect.
- Result rendering expects `jobId`, `values.Rows/Ranks`, `table`, `metrics`, `supportedDownloads`; backend returns `resultId`, tagged `values:{type,value}`, `preview`, `output`, `downloadUrl`.
- Stale capability flags claim endpoints are not connected and list conditional/categorical/formula capabilities as empty.
- Health pill always sets offline styling even on success.
- Upload abort has a controller race; no timeouts exist for preview/calculation/download.

## 5. Missing Features

### Active API missing or only present in dead code

- Percentage change.
- Running average / running min / running max.
- Configurable division-by-zero policy for active pairwise operations.
- As-zero missing-value policy in live numeric policy.
- Short-circuit `IF` evaluation in formula builder.
- Configurable output column selection/renaming.
- Configurable worksheet name for output.
- Frontend-visible full result rows beyond downloadable file; backend summaries intentionally return counts/full download.

### Frontend missing/incompatible

- Canonical API paths and envelope parsing.
- Correct operation payload builders for all five areas.
- Correct `output` configuration submission.
- Correct result parsing and download URL usage.
- Consistent error detail extraction from `{error:{code,message}}`.
- Timeouts and robust abort handling.
- Accurate capability flags and status text.

### Reader/header gaps

- `has_headers` is not consistent across upload metadata, preview/search, calculation, and output preview.
- `preview_result_file()` hardcodes `has_headers = true`.
- Preview/metadata often assume first row is header.

## 6. Bugs and Architectural Problems

### High priority

1. Frontend/backend API contracts do not match; calculator submissions cannot deserialize reliably.
2. New calculate handler reads input/result files multiple times and acquires the spreadsheet semaphore three times.
3. `calculate_and_write_file()` exists but is not reused by the new handler.
4. Two API stacks with different envelope/error contracts remain mounted.
5. Two calculator architectures coexist: live enum/config stack and dead trait-based `foundation.rs` stack.
6. Header policy is inconsistent across metadata, preview, search, calculation, and output preview.
7. Dead math stack has behavior differences that can be mistaken for supported live features.

### Correctness/robustness

- Active division/percentage hard-errors on zero denominator; no policy exists on the wire.
- Active weighted average allows negative weights; dead stack rejects them.
- `FormulaCall::If` evaluates both branches eagerly.
- Conditional non-numeric/invalid comparisons have silent fallback semantics.
- Non-finite values become category `Missing` rather than a distinct invalid outcome.
- `ConditionalAggregate` emits no skip/invalid warnings, unlike other operations.
- CSV injection guard prefixes legitimate text beginning with `-`, `+`, `=`, `@`.
- `grouped_table` derives header width from first group only; empty groups can emit a spurious header.
- Category frequency denominator can include rows omitted by missing policy.
- `size_bytes` silently becomes `0` if metadata read fails.
- `Query<PreviewQuery>` rejection bypasses the standard error envelope.
- Legacy result metadata hardcodes zero size/empty input files and assumes CSV/Sheet1 for previews/downloads.
- Std `Mutex` is held during filesystem I/O in `FileStore`.
- `foundation.rs` has blanket `#![allow(dead_code)]` and duplicates several live concepts.

## 7. Proposed Implementation Stages

1. **Stage 1 — Complete source audit and status document.** Current stage; this document is the deliverable.
2. **Stage 2 — Mathematical calculations and numeric policies.** Keep live stack only; verify results, precision, negatives, zero, empty/missing/invalid values, division by zero, overflow, column selection, output naming; decide explicitly on configurable rounding/division-before adding variants.
3. **Stage 3 — Conditional and categorical calculations.** Verify all 11 operators, nested groups, AND/OR, text/numeric/missing/invalid handling; map frontend payloads exactly to Rust structs; resolve normalization/case/encoding semantics.
4. **Stage 4 — Statistical calculations.** Verify empty/single-row/constant/missing/invalid handling; document Pearson correlation, linear-interpolation percentiles, and Tukey IQR outlier method.
5. **Stage 5 — Formula builder.** Keep typed AST; add short-circuit `IF` and stricter validation; only add functions after confirming requirement and avoiding duplicates.
6. **Stage 6 — Reader, header handling, validation.** Make `has_headers` and worksheet selection consistent across metadata, preview, search, calculation, and output; preserve no-header behavior.
7. **Stage 7 — Output generation and performance.** Reuse `calculate_and_write_file()` from the HTTP handler; reduce repeated reads/cloning; add output column/name/format/precision configuration without duplicate builders.
8. **Stage 8 — HTTP API synchronization.** Choose canonical new routes; update `design/spreadsheet-api.js`; document legacy routes; avoid duplicate endpoints; fix envelopes, status codes, error detail, download/result IDs.
9. **Stage 9 — Frontend calculator configuration.** Preserve layout/visual language; rewrite only calculator payload builders/parsers for all five areas; add validation, loading, errors, preview, empty state, download.
10. **Stage 10 — Regression testing and documentation.** Add tests for every supported operation and boundary case; run `cargo fmt --all -- --check`, `cargo check`, `cargo test`; run frontend syntax checks; finalize report.

No destructive or incompatible change will be made without first explaining the architectural decision.

## Stage 1 Completion Report

### Completed

- Inspected latest repository state and branch.
- Located all requested Rust, HTTP, frontend, docs, and test files.
- Produced functionality, operation, endpoint, and frontend inventories.
- Identified missing features, bugs, and architectural problems.
- Captured baseline formatter/check/test results.
- Created this status document.

### Remaining

- All implementation Stages 2–10.

### Modified files

- `docs/SPREADSHEET_CALCULATOR_STATUS.md` — created.

### Tests and results

- `cargo fmt --all -- --check` — passed.
- `cargo check` — passed with two pre-existing warnings.
- `cargo test` — passed: 186 unit + 7 integration tests.
- Frontend `node --check` — passed for the three audited JS files.

## Stage 2 — Mathematical Calculations and Numeric Policies

Status: `COMPLETE`

### Completed

- Verified live aggregate, pairwise, running total, ranking, weighted average, and output rounding behavior.
- Added `NumericPolicy.division_by_zero` with `error` (default) and `warn` behavior; `warn` returns `None` for the affected row and the existing row-skip warning is now worded to include undefined values.
- Rejected negative weights in live weighted average without changing valid zero/positive weight behavior.
- Added `RoundingMode` to `OutputConfig` with `half_away_from_zero` (default, alias `half_up`) and `none`; threaded it through summary, grouped, transformed, statistics, formula, frequency, and outlier output cells.
- Added unit tests for warn-and-skip division by zero and no-rounding output.
- Kept the existing live enum-based calculation stack; no duplicate math engine or new operation variants were introduced.

### Remaining

- Stage 3 conditional/categorical verification.
- Frontend must send snake_case numeric policy/ranking values and `output.rounding`; this is tracked for Stages 8–9.

### Modified files

- `src/engines/spreadsheet_calculator/mathematical.rs`
- `src/engines/spreadsheet_calculator/output.rs`
- `src/engines/spreadsheet_calculator/mod.rs`
- `src/engines/spreadsheet_calculator/statistical.rs` — test policy update only
- `docs/SPREADSHEET_CALCULATOR_STATUS.md`

### Tests and results

- `cargo fmt --all` — applied formatting.
- `cargo fmt --all -- --check` — passed.
- `cargo check` — passed with the same two pre-existing warnings.
- `cargo test` — passed: 188 unit tests + 7 integration tests, 0 failed, 0 ignored.

## Stage 3 — Conditional and Categorical Calculations

Status: `COMPLETE`

### Completed

- Verified all 11 comparison operators, AND/OR/nested groups, text/numeric/boolean comparisons, value validation, empty groups, and empty-result handling.
- Added warnings for blank/invalid values skipped by conditional sum/average.
- Verified 10 typed formula functions and left formula execution changes for Stage 5.
- Rejected non-finite numeric categories instead of silently converting them to `Missing`.
- Fixed category frequency percentages to use only retained rows as the denominator.
- Added `CategorySort` with `category_asc` (default), `count_desc`, and `value_desc` to `CategoryAnalysis` grouping.
- Added `uppercase_text` and `title_case_text` to `CategoryNormalization`; case modes are mutually exclusive.
- Changed category encoding to use hash-based unique lookup instead of repeated linear scans.
- Fixed grouped output headers for an empty group list.
- Added tests for frequency denominator, non-finite categories, and group sorting.

### Remaining

- Frontend must emit the exact Rust condition tree and categorical config; tracked for Stages 8–9.
- Statistical, formula, reader/header, output orchestration, and HTTP/frontend synchronization remain.

### Modified files

- `src/engines/spreadsheet_calculator/conditional.rs` — audited only; no source change required.
- `src/engines/spreadsheet_calculator/categorical.rs`
- `src/engines/spreadsheet_calculator/mod.rs`
- `src/engines/spreadsheet_calculator/output.rs`
- `docs/SPREADSHEET_CALCULATOR_STATUS.md`

### Tests and results

- `cargo fmt --all` — applied formatting.
- `cargo fmt --all -- --check` — passed.
- `cargo check` — passed with the same two pre-existing warnings.
- `cargo test --lib` — passed: 191 unit tests, 0 failed, 0 ignored.
- `cargo test --test http_api calculator_exposes_all_operation_groups_and_result_lifecycle` — passed.
- Full `cargo test --test http_api` now contains a newly added unrelated test `executes_all_sixty_registered_tasks_via_http_api`; it failed at `tests/http_api.rs:995` because `pdf.protect` returned 422 `INVALID_PARAMETERS` (`must be 8-127 bytes and contain no control characters`) where the test expected 202. This is outside calculator scope and was not modified.
- First full `cargo test` attempt also hit a transient Windows file lock when launching the integration-test binary; the focused rerun executed successfully.

## Stage 4 — Statistical Calculations

Status: `COMPLETE`

### Mathematical methods documented

- Descriptive summary: population/sample variance computed by Welford-style incremental mean and sum of squared deviations; standard deviation is the positive square root of those variances.
- Median/quartiles/percentiles: linear interpolation on sorted numeric values, with percentiles constrained to `0.0..=100.0` and at most 1000 requested values.
- Modes: values sharing the maximum frequency; empty when no value repeats.
- Frequency percentages: `count / numeric_value_count * 100`.
- Pearson correlation: pairwise complete rows only; returns `None` for fewer than 2 pairs or zero variance in either column, and clamps the coefficient to `-1.0..=1.0`.
- Tukey IQR outliers: values outside `[Q1 - 1.5*IQR, Q3 + 1.5*IQR]`.
- Z-score outliers: values where `abs(value - mean) > population_stddev * threshold`; default threshold `3.0`, configurable via `outlier_threshold`, with `None` when standard deviation is zero or unavailable.

### Completed

- Verified empty datasets, single-row datasets, constant columns, missing/invalid values, negative values, percentile boundaries, pairwise correlation edge cases, and frequency/count consistency.
- Added `OutlierMethod::ZScore` and a validated optional `outlier_threshold` to the `Statistics` operation.
- Added a Z-score outlier test and invalid-threshold validation.
- Kept existing Pearson, percentile, variance, and Tukey IQR behavior intact.

### Remaining

- Frontend must send `percentiles` as an array, `outlier_method`, and optional `outlier_threshold`; tracked for Stages 8–9.
- Formula, reader/header, output orchestration, and HTTP/frontend synchronization remain.

### Modified files

- `src/engines/spreadsheet_calculator/statistical.rs`
- `src/engines/spreadsheet_calculator/mod.rs`
- `docs/SPREADSHEET_CALCULATOR_STATUS.md`

### Tests and results

- `cargo fmt --all` — applied formatting.
- `cargo fmt --all -- --check` — passed.
- `cargo check` — passed with the same two pre-existing warnings.
- `cargo test --lib` — passed: 192 unit tests, 0 failed, 0 ignored.
- Focused calculator HTTP test passed using a separate temporary Cargo target directory because a running process held the default debug binary.

## Stage 5 — Formula Builder

Status: `COMPLETE`

### Completed

- Audited the typed `FormulaExpr`/`FormulaCall` AST; confirmed 10 supported functions: `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `IF`, `COUNTIF`, `SUMIF`, `ROUND`, `ABS`.
- Verified nested formulas, numeric/text/boolean values, finite-literal validation, cell-range validation, argument validation, typed result values, and error messages.
- Changed `IF` to evaluate only the selected branch for each data row, including nested `IF`, `ROUND`, and `ABS`; aggregate branches are still evaluated when selected.
- Added a test proving an invalid cell reference in the unselected branch does not fail the calculation.
- No arbitrary code execution or eval-based formula execution was introduced.
- No additional functions were added: the current frontend exposes only the 10 supported functions, and adding Excel parity functions would be a separate product decision.

### Remaining

- Frontend must build typed formula AST JSON instead of formula strings; tracked for Stages 8–9.
- Reader/header, output orchestration, HTTP/frontend synchronization, and regression documentation remain.

### Modified files

- `src/engines/spreadsheet_calculator/formula.rs`
- `docs/SPREADSHEET_CALCULATOR_STATUS.md`

### Tests and results

- `cargo fmt --all` — applied formatting.
- `cargo fmt --all -- --check` — passed.
- `cargo check` — passed with the same two pre-existing warnings.
- `cargo test --lib` — passed: 193 unit tests, 0 failed, 0 ignored.
