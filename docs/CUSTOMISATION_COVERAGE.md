# FileFlow — 61-Task Customisation Coverage Report

Covers all **60** registered `TaskRegistry` processors (`GET /api/tasks/{id}/configuration`, `POST /api/tasks/{id}/validate`, `POST /api/tasks/{id}/preview`, `POST /api/tasks/{id}/process`, `POST /api/tasks/{id}/batch`, `POST /api/workflows/execute`) plus **1** dedicated frontend/backend workspace (`spreadsheet.calculator` at `spreadsheet-calculator.html` + `/api/spreadsheet/{file_id}/calculate`).

**Summary**: **59** `FULLY IMPLEMENTED` (end-to-end backend + preview + tests) · **2** `BLOCKED` (require external LibreOffice `soffice` binary on the host) · **0** `PARTIALLY IMPLEMENTED` · **0** `PLANNED`.

| # | Task ID | Task name | Basic properties | Advanced properties | Output properties | Backend status | Frontend rendering | Test status |
|---:|---|---|---|---|---|---|---|---|
| 1 | `pdf.compress` | Compress PDF | None | None | Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 2 | `pdf.merge` | Merge PDFs | None | None | Multi-input merge | PASS | `task.html` (no-options note) | PASS (unit + HTTP) |
| 3 | `pdf.split` | Split PDF | `mode` (`radio`: every_page/ranges/fixed_count), `pages_per_output` | `pages` (`page_range`) | Multi-file PDF | FULLY IMPLEMENTED | `task.html` (PDF thumbnails + mode controls) | PASS (unit + HTTP) |
| 4 | `pdf.extract_pages` | Extract PDF Pages | `separate_files` (`toggle`) | `pages` (`page_range`) | Output filename / multi-PDF | FULLY IMPLEMENTED | `task.html` (PDF thumbnails + multi-select) | PASS (unit + HTTP) |
| 5 | `pdf.delete_pages` | Delete PDF Pages | None | `pages` (`page_range`) | Output filename | FULLY IMPLEMENTED | `task.html` (PDF thumbnails + multi-select) | PASS (unit + HTTP) |
| 6 | `pdf.rotate_pages` | Rotate PDF Pages | `degrees` (`radio`: 90/180/270), `apply_to` (`select`: all/odd/even/custom) | `pages` (`page_range`) | Output filename | FULLY IMPLEMENTED | `task.html` (PDF thumbnails + controls) | PASS (unit + HTTP) |
| 7 | `pdf.reorder_pages` | Reorder PDF Pages | `order` (`integer[]`) | None | Output filename | FULLY IMPLEMENTED | `task.html` (PDF thumbnails + reorder buttons) | PASS (unit + HTTP) |
| 8 | `pdf.add_page_numbers` | Add Page Numbers | `start`, `position` (`select`) | `prefix`, `suffix`, `font_size`, `exclude_first_page` | Output filename | FULLY IMPLEMENTED | `task.html` (basic + advanced + output) | PASS (unit + HTTP) |
| 9 | `pdf.add_watermark` | Add Watermark | `text` (`text`) | `font_size`, `pages` (`page_range`) | Output filename | FULLY IMPLEMENTED | `task.html` (PDF thumbnails + basic + advanced) | PASS (unit + HTTP) |
| 10 | `pdf.remove_metadata` | Remove PDF Metadata | None | None | Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 11 | `pdf.to_images` | PDF to Images | None | None | Multi-file PNG | PASS | `task.html` (no-options note) | PASS (unit + HTTP) |
| 12 | `pdf.images_to_pdf` | Images to PDF | None | None | Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 13 | `pdf.extract_images` | Extract Images from PDF | None | None | Extracted PNG/JPG | PASS | `task.html` (no-options note) | PASS (unit + HTTP) |
| 14 | `pdf.page_size_conversion` | Change PDF Page Size | `size` (`select`: a4/letter/legal/a3/a5) | None | Output filename | PASS | `task.html` (basic + output) | PASS (unit + HTTP) |
| 15 | `pdf.protect` | Protect PDF | `password` (`text`, 8-127B) | None | Output filename | PASS | `task.html` (basic + output) | PASS (unit + HTTP) |
| 16 | `image.compress` | Compress Image | `quality` (`slider`: 1-100, JPEG) | None | Output filename | PASS | `task.html` (slider + output) | PASS (unit + HTTP) |
| 17 | `image.resize` | Resize Image | `width`, `height`, `fit` (`radio`) | None | Output filename | PASS | `task.html` (basic + output) | PASS (unit + HTTP) |
| 18 | `image.convert_format` | Convert Image Format | `quality` (`slider`, `format==jpg`) | `background` (`color`, `format==jpg`) | `format` (`select`), Output filename | PASS | `task.html` (conditional + output) | PASS (unit + HTTP) |
| 19 | `image.crop` | Crop Image | `x`, `y`, `width`, `height` (`number`) | None | Output filename | PASS | `task.html` (basic + output) | PASS (unit + HTTP) |
| 20 | `image.rotate` | Rotate Image | `degrees` (`radio`: 90/180/270) | None | Output filename | PASS | `task.html` (radio + output) | PASS (unit + HTTP) |
| 21 | `image.flip` | Flip Image | `axis` (`radio`: horizontal/vertical) | None | Output filename | PASS | `task.html` (radio + output) | PASS (unit + HTTP) |
| 22 | `image.background_color` | Change Background Color | `color` (`color` `#RRGGBB`) | None | Output filename | PASS | `task.html` (color + output) | PASS (unit + HTTP) |
| 23 | `image.grayscale` | Convert to Grayscale | None | None | Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 24 | `image.bulk_rename` | Bulk Rename Images | None | `base_name` (`text`) | Multi-file output | PASS | `task.html` (advanced) | PASS (unit + HTTP) |
| 25 | `image.remove_metadata` | Remove Image Metadata | None | None | Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 26 | `spreadsheet.calculator` | Spreadsheet Calculator | Worksheet, operation, columns, numeric policy | Percentiles, outlier method, threshold, filters | Mode, format (`csv`/`xlsx`/`json`), precision | PASS | `spreadsheet-calculator.html` (dedicated) | PASS (unit + HTTP) |
| 27 | `spreadsheet.cleaner` | Clean Spreadsheet | `trim_whitespace`, `collapse_spaces`, `remove_blank_rows`, `remove_blank_columns`, `text_case` | `has_headers` (`toggle`) | Output filename | FULLY IMPLEMENTED | `task.html` (table preview + basic + advanced) | PASS (unit + HTTP) |
| 28 | `spreadsheet.remove_duplicate_rows` | Remove Duplicate Rows | `matching_mode` (`radio`: all_columns/selected_columns), `match_columns` (`column_selector`, conditional), `keep` (`radio`: first/last) | `sheet`, `case_sensitive`, `trim_before_compare`, `has_headers` | Output filename | FULLY IMPLEMENTED | `task.html` (column chips + table preview) | PASS (unit + HTTP) |
| 29 | `spreadsheet.split_column` | Split Column | `column` (`column_selector`), `separator` | `sheet`, `has_headers` | Output filename | PASS | `task.html` (column chips + advanced + output) | PASS (unit + HTTP) |
| 30 | `spreadsheet.merge_columns` | Merge Columns | `columns` (`column_selector`, multi) | `separator`, `sheet`, `has_headers` | Output filename | PASS | `task.html` (column chips + advanced + output) | PASS (unit + HTTP) |
| 31 | `spreadsheet.sort` | Sort Spreadsheet | `column` (`column_selector`), `order` (`radio`) | `sheet`, `has_headers` | Output filename | PASS | `task.html` (column chips + radio + output) | PASS (unit + HTTP) |
| 32 | `spreadsheet.remove_empty_rows_columns` | Remove Empty Rows and Columns | None | `sheet`, `has_headers` | Output filename | PASS | `task.html` (advanced + output) | PASS (unit + HTTP) |
| 33 | `spreadsheet.merge_sheets` | Merge Sheets | None | `has_headers` (`toggle`) | Output filename | PASS | `task.html` (advanced + output) | PASS (unit + HTTP) |
| 34 | `spreadsheet.split_sheets` | Split Sheets | None | None | Multi-file XLSX | PASS | `task.html` (no-options note) | PASS (unit + HTTP) |
| 35 | `spreadsheet.extract_sheet` | Extract Sheet | None | `sheet` (`text`, required) | Output filename | PASS | `task.html` (advanced + output) | PASS (unit + HTTP) |
| 36 | `spreadsheet.to_csv` | Excel to CSV | `delimiter` (`select`) | `sheet` (`text`) | Output filename | PASS | `task.html` (basic + advanced + output) | PASS (unit + HTTP) |
| 37 | `csv.cleaner` | Clean CSV | `delimiter`, `trim_whitespace`, `collapse_spaces`, `remove_blank_rows`, `remove_blank_columns`, `text_case` | `has_headers` (`toggle`) | Output filename | FULLY IMPLEMENTED | `task.html` (table preview + basic + advanced) | PASS (unit + HTTP) |
| 38 | `csv.remove_duplicate_rows` | Remove Duplicate Rows | `delimiter`, `matching_mode` (`radio`: all_columns/selected_columns), `match_columns` (`column_selector`, conditional), `keep` (`radio`: first/last) | `case_sensitive`, `trim_before_compare`, `has_headers` | Output filename | FULLY IMPLEMENTED | `task.html` (column chips + table preview) | PASS (unit + HTTP) |
| 39 | `csv.split_column` | Split Column | `column` (`column_selector`), `separator`, `delimiter` | `has_headers` (`toggle`) | Output filename | PASS | `task.html` (column chips + advanced + output) | PASS (unit + HTTP) |
| 40 | `csv.merge_columns` | Merge Columns | `columns` (`column_selector`, multi), `delimiter` | `separator`, `has_headers` | Output filename | PASS | `task.html` (column chips + advanced + output) | PASS (unit + HTTP) |
| 41 | `csv.convert_delimiter` | Convert Delimiter | `from_delimiter` (`select`) | `has_headers` (`toggle`) | `to_delimiter` (`select`), Output filename | PASS | `task.html` (basic + advanced + output) | PASS (unit + HTTP) |
| 42 | `csv.sort` | Sort CSV | `column` (`column_selector`), `order` (`radio`), `delimiter` | `has_headers` (`toggle`) | Output filename | PASS | `task.html` (column chips + radio + output) | PASS (unit + HTTP) |
| 43 | `csv.to_excel` | CSV to Excel | `delimiter` (`select`) | `has_headers` (`toggle`) | Output filename | PASS | `task.html` (basic + advanced + output) | PASS (unit + HTTP) |
| 44 | `word.merger` | Merge Word Documents | None | None | Multi-input merge | PASS | `task.html` (no-options note) | PASS (unit + HTTP) |
| 45 | `word.splitter` | Split Word Document | None | `page_ranges` (`page_range`) | Multi-file DOCX | PASS | `task.html` (advanced) | PASS (unit + HTTP) |
| 46 | `word.format_converter` | Convert Word Document Format | None | None | `format` (`select`: pdf/txt/html), Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 47 | `word.page_numbering` | Add Page Numbers | None | None | Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 48 | `word.header_footer_editor` | Edit Header and Footer | `location` (`radio`: header/footer), `text` | None | Output filename | PASS | `task.html` (basic + output) | PASS (unit + HTTP) |
| 49 | `word.metadata_remover` | Remove Document Metadata | None | None | Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 50 | `word.cleaner` | Clean Word Document | None | None | Output filename | PASS | `task.html` (no-options note + output) | PASS (unit + HTTP) |
| 51 | `powerpoint.merger` | Merge Presentations | None | None | Multi-input merge | PASS | `task.html` (no-options note) | PASS (unit + HTTP) |
| 52 | `powerpoint.splitter` | Split Presentation | `slide_ranges` (`page_range`) | None | Multi-file PPTX | PASS | `task.html` (basic) | PASS (unit + HTTP) |
| 53 | `powerpoint.format_converter` | Convert Presentation Format | None | None | PDF (requires `soffice`) | BLOCKED (`soffice` missing on host) | `task.html` (API Pending banner) | PASS (error verified) |
| 54 | `powerpoint.slide_image_exporter` | Export Slides as Images | None | None | PNG (requires `soffice`) | BLOCKED (`soffice` missing on host) | `task.html` (API Pending banner) | PASS (error verified) |
| 55 | `archive.zip_creator` | Create ZIP | None | None | Multi-input ZIP | FULLY IMPLEMENTED | `task.html` (multi-file upload) | PASS (unit + HTTP) |
| 56 | `archive.zip_extractor` | Extract ZIP | `selected_entries` (`array<string>`) | None | Multi-file extracted | FULLY IMPLEMENTED | `task.html` (archive entry tree + checkboxes) | PASS (unit + HTTP) |
| 57 | `archive.content_listing` | List Archive Contents | None | None | Output filename | FULLY IMPLEMENTED | `task.html` (archive tree + output) | PASS (unit + HTTP) |
| 58 | `archive.file_renamer` | Rename Archive Files | `renames` (`key_value`) | None | Output filename | FULLY IMPLEMENTED | `task.html` (archive tree + key-value) | PASS (unit + HTTP) |
| 59 | `text.merger` | Merge Text Files | None | `separator` (`text`) | Multi-input merge | FULLY IMPLEMENTED | `task.html` (text preview + advanced) | PASS (unit + HTTP) |
| 60 | `text.splitter` | Split Text File | `lines_per_file` (`number`) | None | Multi-file TXT | FULLY IMPLEMENTED | `task.html` (line preview + basic) | PASS (unit + HTTP) |
| 61 | `text.format_converter` | Convert Text Format | `trim_lines`, `remove_blank_lines` | None | `output_format` (`html`/`md`/`txt`), `line_endings` (`preserve`/`lf`/`crlf`), Output filename | FULLY IMPLEMENTED | `task.html` (line preview + options) | PASS (unit + HTTP) |
