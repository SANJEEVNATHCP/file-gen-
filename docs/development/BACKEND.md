# Rust backend foundation

The backend is a Cargo package at the repository root. Its library keeps
configuration, errors, processing types, the processor contract, and the task
registry independent from the Axum HTTP layer. The same `Processor` interface
can be called by task handlers or a future workflow engine.

The HTTP surface currently contains only `GET /health`; processing is not
exposed through HTTP yet. On startup, the backend registers 60 processors
into the central `TaskRegistry`, using the configured maximum file size. The
current total is 60: 15 PDF, 10 image, 10 spreadsheet, 7 CSV, 7 Word, 4
PowerPoint, 4 archive, and 3 text tasks.

The PDF tasks cover compression, merging, splitting, page extraction/deletion/
rotation/reordering, page numbers, watermarks, metadata removal, PDF-to-PNG,
image-to-PDF, embedded-image extraction, page resizing, and password
protection. Inputs must be regular files inside the processing workspace.
PDF inputs are capped at 500 pages and the configured maximum file size;
decompressed streams, page content, render dimensions, and image dimensions
also have explicit limits. Embedded-image extraction currently supports
JPEG/DCT and 8-bit Flate RGB/grayscale images without predictors; unsupported
filters and color spaces return processing errors.

The image engine registers ten reusable processors through
`engines::image::register_processors`: compression, resizing, format
conversion, cropping, rotation, flipping, alpha-background compositing,
grayscale conversion, bulk renaming, and metadata removal. It accepts PNG,
JPEG, and WebP files, with a 10,000-pixel edge and 10-million-pixel limit.
Decoding also applies a 128 MiB allocation limit, and processing runs in a
bounded blocking worker pool. Bulk rename copies the original image bytes to
server-generated sequential names and is limited to 100 inputs and 100 MiB
combined.

Image task parameters use pixel dimensions/coordinates. Resizing defaults to
aspect-preserving `contain` and also supports `cover` and `stretch`; rotation
accepts 90, 180, or 270 degrees. Compression uses JPEG quality 75 by default,
while PNG and WebP use lossless encoders. Format conversion accepts `png`,
`jpeg`, or `webp`; JPEG output quality defaults to 90 and transparent pixels
are composited on white unless a `#RRGGBB` background is provided. Background
color replacement composites transparency onto the required `#RRGGBB` color.
Image transformations re-encode files and therefore remove embedded
metadata; JPEG re-encoding is lossy. Bulk renaming does not re-encode.
Bulk rename accepts an optional ASCII `base_name` (default `image`) and
produces sequential names such as `image-001.png`.

The spreadsheet engine reads XLS and XLSX workbooks and writes XLSX. Its ten
tasks clean cell whitespace across sheets, remove duplicate rows, split or
merge columns, sort rows, remove empty rows and columns, merge worksheets,
split worksheets into separate workbooks, extract one worksheet, and convert
one worksheet to CSV. Sheet selection uses a one-based index or exact sheet
name; tasks that operate on one sheet default to the first sheet unless they
require an explicit selection. Column selection uses a one-based index or an
exact, unambiguous header. The merge-worksheets task keeps the first header
and omits later headers when `has_headers` is true (the default).

Spreadsheet conversion is data-only: cell styles, charts, and other workbook
features are not retained. Formula results are read from cached cell values;
formulas are not recalculated, and formulas without a cached value are
rejected. Output workbooks use XLSX regardless of whether the input was XLS
or XLSX.

The CSV engine provides seven tasks: clean cells, remove duplicate rows, split
or merge columns, convert delimiters, sort rows, and convert CSV to XLSX.
CSV files are parsed and emitted with a CSV reader/writer, preserving field
contents and quoting as needed. Delimiters must be a single ASCII character
other than a quote or newline. `has_headers` defaults to true for row and
column operations; column names must be unique in the header or selected by
one-based index. CSV-to-Excel creates a single `Sheet1` worksheet.

The Word engine registers seven DOCX tasks: merge, split, convert to PDF/TXT/
HTML, add page numbers, edit a header or footer, remove metadata, and clean
tracked revisions/comments and metadata. Page splitting defaults to one output
per physical page and accepts one-based inclusive `page_ranges` pairs such as
`[[1, 2], [4, 4]]`. It refuses documents with a body paragraph or table spanning
multiple pages rather than silently truncating that content. Text conversion
extracts body paragraphs; HTML and PDF conversion use the Word document model.

The PowerPoint engine registers merge, split, PDF conversion, and PNG slide
export tasks. Splitting defaults to one output per slide and accepts one-based
inclusive `slide_ranges` pairs. PDF conversion and slide image export require
LibreOffice (`soffice`) at runtime, run headlessly with an isolated temporary
profile, and have a 120-second timeout. PowerPoint merging copies native editable
OOXML parts and their relationship graphs, including slide layouts, masters,
themes, charts, embedded workbooks, and media. It rejects presentations with
different slide dimensions, sections, or custom slide shows rather than
flattening or silently discarding them. Presentation-wide settings must match
the first deck, and unsupported presentation-level relationships are rejected.
Office packages are limited to 20,000 entries and 256 MiB expanded, with merged
outputs capped at 100 MiB compressed.

The archive engine implements ZIP creation, extraction, content listing, and
entry renaming. ZIP inputs are limited to 20,000 entries and 256 MiB expanded;
extraction is capped at 1,000 files and 100 MiB total. Extraction rejects
unsafe paths, case-colliding names, symbolic links, and encrypted entries.
Archive renaming takes a `renames` object mapping exact existing entry names to
new safe relative file paths; directory entries cannot be renamed. It preserves
entry data and ZIP metadata. Generated archives and listings are capped at
100 MiB.

The text engine accepts UTF-8 `.txt` files. It merges files in request order
(with an optional `separator`, defaulting to a newline), splits by
`lines_per_file` (default 1,000), and converts plain text to escaped HTML or a
fenced Markdown code block using the required `output_format` parameter.
Text outputs are capped at 100 MiB, and format conversion buffers at most
100 MiB of input; splitting returns at most 100 output files.

DOCX/PPTX input packages are capped at 20,000 entries and 256 MiB expanded
size, in addition to the configured per-file compressed-size limit. Generated
Office outputs are capped at 100 MiB. LibreOffice conversion output uses the
same output-size cap.

Both table engines cap inputs at 100,000 rows, 2,000 columns, and 500,000
cells. A CSV field is capped at 1 MiB, and workbook inputs are capped at 100
worksheets. Spreadsheet output is data-only and is limited to 100 MiB. Sorting
compares numeric values numerically and text values case-insensitively; numeric
CSV strings remain unchanged in the output.

Uploads should also pass through the reusable validator before processing.
The default file-size limit is 50 MiB and can be changed with
`FILEWORK_MAX_FILE_SIZE_BYTES`. Validation checks a task's allowed format,
filename safety, the file's actual size, and a content signature for binary
formats, including PNG, JPEG, GIF, WebP, DOCX, and PPTX; text and CSV inputs
are checked for a UTF-8 text sample. XLS/XLSX extensions and signatures are
also checked; workbook and Office package parsers validate file structure
before processing.

## Run locally

```powershell
cargo run
```

The server binds to `127.0.0.1:3000` by default. Override the address with
`FILEWORK_BIND_ADDR`, for example `127.0.0.1:8080`.
