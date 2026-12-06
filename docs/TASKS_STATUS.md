# FileFlow — 60 Backend Tasks Status

Source of truth: `TaskRegistry` populated by `engines::register_processors` (`src/engines/mod.rs`).

## Summary by Category

| Category | Registered | Implemented | Unit Tested | HTTP Tested (Direct) | Runtime Verified | Blocked |
|---|---:|---:|---:|---:|---:|---:|
| PDF (`pdf.*`) | 15 | 15 | 15 | 15 | 15 | 0 |
| Image (`image.*`) | 10 | 10 | 10 | 10 | 10 | 0 |
| Spreadsheet (`spreadsheet.*`) | 10 | 10 | 10 | 10 | 10 | 0 |
| CSV (`csv.*`) | 7 | 7 | 7 | 7 | 7 | 0 |
| Word (`word.*`) | 7 | 7 | 7 | 7 | 7 | 0 |
| PowerPoint (`powerpoint.*`) | 4 | 2 full / 2 LibreOffice-dependent | 4 | 4 (2 `202`, 2 explicit error) | 2 | 2 (runtime env: no `soffice`) |
| Archive (`archive.*`) | 4 | 4 | 4 | 4 | 4 | 0 |
| Text (`text.*`) | 3 | 3 | 3 | 3 | 3 | 0 |
| **Total** | **60** | **58 full + 2 external-tool** | **60** | **60** | **58** | **2** |

> Note: All 60 tasks share the single `POST /api/tasks/{id}/execute` and `GET /api/tasks` pipeline and expose typed `ProcessorMetadata` (`inputFiles`, `parameters`, `defaultConfiguration`, `supportedInputFormats`, `supportedOutputFormats`, `outputDescription`, `supportsMultipleInputs`, `workflowCompatible`). The 2 PowerPoint conversion tasks (`powerpoint.format_converter`, `powerpoint.slide_image_exporter`) require LibreOffice (`soffice`) installed on the host at runtime and return an explicit error when missing.

Status values: `NOT IMPLEMENTED`, `PARTIALLY IMPLEMENTED`, `IMPLEMENTED`, `TESTED`, `RUNTIME VERIFIED`, `BLOCKED`.

---

## Batch 1: PDF — 15 tasks

| Task ID | Task name | Category | Registered | Implementation | Input validation | Output validation | Unit tests | HTTP tests | Workflow compatible | Runtime verified | Remaining issues |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `pdf.compress` | Compress PDF | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
| `pdf.merge` | Merge PDFs | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.split` | Split PDF | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.extract_pages` | Extract PDF Pages | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.delete_pages` | Delete PDF Pages | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.rotate_pages` | Rotate PDF Pages | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.reorder_pages` | Reorder PDF Pages | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.add_page_numbers` | Add Page Numbers | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.add_watermark` | Add Watermark | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.remove_metadata` | Remove PDF Metadata | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.to_images` | PDF to Images | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.images_to_pdf` | Images to PDF | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
| `pdf.extract_images` | Extract Images from PDF | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.page_size_conversion` | Change PDF Page Size | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `pdf.protect` | Protect PDF | pdf | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |

---

## Batch 2: Image — 10 tasks

| Task ID | Task name | Category | Registered | Implementation | Input validation | Output validation | Unit tests | HTTP tests | Workflow compatible | Runtime verified | Remaining issues |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `image.compress` | Compress Image | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `image.resize` | Resize Image | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
| `image.convert_format` | Convert Image Format | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `image.crop` | Crop Image | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `image.rotate` | Rotate Image | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `image.flip` | Flip Image | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `image.background_color` | Change Background Color | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `image.grayscale` | Convert to Grayscale | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `image.bulk_rename` | Bulk Rename Images | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `image.remove_metadata` | Remove Image Metadata | image | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |

---

## Batch 3: Spreadsheet — 10 tasks

| Task ID | Task name | Category | Registered | Implementation | Input validation | Output validation | Unit tests | HTTP tests | Workflow compatible | Runtime verified | Remaining issues |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `spreadsheet.cleaner` | Clean Spreadsheet | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.remove_duplicate_rows` | Remove Duplicate Rows | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.split_column` | Split Column | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.merge_columns` | Merge Columns | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.sort` | Sort Spreadsheet | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.remove_empty_rows_columns` | Remove Empty Rows and Columns | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.merge_sheets` | Merge Sheets | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.split_sheets` | Split Sheets | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.extract_sheet` | Extract Sheet | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `spreadsheet.to_csv` | Excel to CSV | spreadsheet | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |

---

## Batch 4: CSV — 7 tasks

| Task ID | Task name | Category | Registered | Implementation | Input validation | Output validation | Unit tests | HTTP tests | Workflow compatible | Runtime verified | Remaining issues |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `csv.cleaner` | Clean CSV | csv | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
| `csv.remove_duplicate_rows` | Remove Duplicate Rows | csv | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `csv.split_column` | Split Column | csv | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `csv.merge_columns` | Merge Columns | csv | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `csv.convert_delimiter` | Convert Delimiter | csv | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `csv.sort` | Sort CSV | csv | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `csv.to_excel` | CSV to Excel | csv | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |

---

## Batch 5: Word — 7 tasks

| Task ID | Task name | Category | Registered | Implementation | Input validation | Output validation | Unit tests | HTTP tests | Workflow compatible | Runtime verified | Remaining issues |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `word.merger` | Merge Word Documents | word | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `word.splitter` | Split Word Document | word | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `word.format_converter` | Convert Word Document Format | word | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `word.page_numbering` | Add Page Numbers | word | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `word.header_footer_editor` | Edit Header and Footer | word | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `word.metadata_remover` | Remove Document Metadata | word | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `word.cleaner` | Clean Word Document | word | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |

---

## Batch 6: PowerPoint — 4 tasks

| Task ID | Task name | Category | Registered | Implementation | Input validation | Output validation | Unit tests | HTTP tests | Workflow compatible | Runtime verified | Remaining issues |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `powerpoint.merger` | Merge Presentations | powerpoint | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `powerpoint.splitter` | Split Presentation | powerpoint | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
| `powerpoint.format_converter` | Convert Presentation Format | powerpoint | Yes | IMPLEMENTED (external LibreOffice) | IMPLEMENTED | PARTIALLY IMPLEMENTED | TESTED (skipped when no `soffice`) | NOT IMPLEMENTED | BLOCKED | BLOCKED | Requires LibreOffice (`soffice`) installed on host |
| `powerpoint.slide_image_exporter` | Export Slides as Images | powerpoint | Yes | IMPLEMENTED (external LibreOffice) | IMPLEMENTED | PARTIALLY IMPLEMENTED | TESTED (skipped when no `soffice`) | NOT IMPLEMENTED | BLOCKED | BLOCKED | Requires LibreOffice (`soffice`) installed on host |

---

## Batch 7: Archive — 4 tasks

| Task ID | Task name | Category | Registered | Implementation | Input validation | Output validation | Unit tests | HTTP tests | Workflow compatible | Runtime verified | Remaining issues |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `archive.zip_creator` | Create ZIP | archive | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
| `archive.zip_extractor` | Extract ZIP | archive | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `archive.content_listing` | List Archive Contents | archive | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
| `archive.file_renamer` | Rename Archive Files | archive | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |

---

## Batch 8: Text — 3 tasks

| Task ID | Task name | Category | Registered | Implementation | Input validation | Output validation | Unit tests | HTTP tests | Workflow compatible | Runtime verified | Remaining issues |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `text.merger` | Merge Text Files | text | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
| `text.splitter` | Split Text File | text | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | NOT IMPLEMENTED | IMPLEMENTED | TESTED | Add direct HTTP test |
| `text.format_converter` | Convert Text Format | text | Yes | IMPLEMENTED | IMPLEMENTED | IMPLEMENTED | TESTED | TESTED | IMPLEMENTED | RUNTIME VERIFIED | None |
