(() => {
  const WORKFLOW_CATALOG = [
    {
      id: "pdf",
      title: "PDF",
      shortLabel: "PDF",
      icon: '<svg viewBox="0 0 24 24" fill="none"><path d="M6 3.5h8l4 4v13H6v-17Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round"/><path d="M14 4v4h4M9 12.5h6m-6 3h4" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { id: "pdf.compress", name: "Compress PDF", desc: "Reduce PDF file size for faster sharing." },
        { id: "pdf.merge", name: "Merge PDFs", desc: "Combine multiple PDFs into one file." },
        { id: "pdf.split", name: "Split PDF", desc: "Separate a PDF into smaller documents." },
        { id: "pdf.extract_pages", name: "Extract PDF Pages", desc: "Pull specific pages into a new PDF." },
        { id: "pdf.delete_pages", name: "Delete PDF Pages", desc: "Remove unwanted pages from a PDF." },
        { id: "pdf.rotate_pages", name: "Rotate PDF Pages", desc: "Fix page orientation across pages." },
        { id: "pdf.reorder_pages", name: "Reorder PDF Pages", desc: "Rearrange PDF pages in custom order." },
        { id: "pdf.add_page_numbers", name: "Add Page Numbers", desc: "Insert page numbers across your PDF." },
        { id: "pdf.add_watermark", name: "Add Watermark", desc: "Stamp text overlays onto PDF pages." },
        { id: "pdf.remove_metadata", name: "Remove PDF Metadata", desc: "Strip hidden document properties." },
        { id: "pdf.to_images", name: "PDF to Images", desc: "Export PDF pages as JPG or PNG." },
        { id: "pdf.images_to_pdf", name: "Images to PDF", desc: "Turn images into one organized PDF." },
        { id: "pdf.extract_images", name: "Extract Images from PDF", desc: "Save embedded images from a PDF." },
        { id: "pdf.page_size_conversion", name: "Change PDF Page Size", desc: "Standardize pages to A4 or Letter." },
        { id: "pdf.protect", name: "Protect PDF", desc: "Add password protection to a PDF." }
      ]
    },
    {
      id: "image",
      title: "Images",
      shortLabel: "Images",
      icon: '<svg viewBox="0 0 24 24" fill="none"><rect x="3.5" y="4.5" width="17" height="15" rx="2" stroke="currentColor" stroke-width="1.55"/><circle cx="9" cy="9.5" r="1.5" stroke="currentColor" stroke-width="1.4"/><path d="m5.5 17 4.2-4 2.8 2 2.5-2.5 3.5 3.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>',
      tasks: [
        { id: "image.compress", name: "Compress Image", desc: "Shrink image size while keeping clarity." },
        { id: "image.resize", name: "Resize Image", desc: "Set exact pixel dimensions or scale." },
        { id: "image.convert_format", name: "Convert Image Format", desc: "Convert between JPG, PNG, and WebP." },
        { id: "image.crop", name: "Crop Image", desc: "Trim edges to a target aspect ratio." },
        { id: "image.rotate", name: "Rotate Image", desc: "Rotate photos by 90°, 180°, or 270°." },
        { id: "image.flip", name: "Flip Image", desc: "Mirror an image horizontally or vertically." },
        { id: "image.background_color", name: "Change Background Color", desc: "Replace transparent backgrounds with color." },
        { id: "image.grayscale", name: "Convert to Grayscale", desc: "Convert color images to black-and-white." },
        { id: "image.bulk_rename", name: "Bulk Rename Images", desc: "Rename image batches with patterns." },
        { id: "image.remove_metadata", name: "Remove Image Metadata", desc: "Clear EXIF camera and location data." }
      ]
    },
    {
      id: "sheet",
      title: "Spreadsheet",
      shortLabel: "Excel",
      icon: '<svg viewBox="0 0 24 24" fill="none"><rect x="4" y="3.5" width="16" height="17" rx="2" stroke="currentColor" stroke-width="1.55"/><path d="M4.5 8.5h15m-15 5h15M10 8.5V20m5-11.5V20" stroke="currentColor" stroke-width="1.35"/></svg>',
      tasks: [
        { id: "spreadsheet.cleaner", name: "Clean Spreadsheet", desc: "Trim whitespace and normalize cells." },
        { id: "spreadsheet.remove_duplicate_rows", name: "Remove Duplicate Rows", desc: "Strip repeated rows across sheets." },
        { id: "spreadsheet.split_column", name: "Split Column", desc: "Divide a column into multiple fields." },
        { id: "spreadsheet.merge_columns", name: "Merge Columns", desc: "Combine columns into one field." },
        { id: "spreadsheet.sort", name: "Sort Spreadsheet", desc: "Order rows alphabetically or numerically." },
        { id: "spreadsheet.remove_empty_rows_columns", name: "Remove Empty Rows and Columns", desc: "Clear blank rows and unused columns." },
        { id: "spreadsheet.merge_sheets", name: "Merge Sheets", desc: "Consolidate tabs into one worksheet." },
        { id: "spreadsheet.split_sheets", name: "Split Sheets", desc: "Export each tab into its own file." },
        { id: "spreadsheet.extract_sheet", name: "Extract Sheet", desc: "Pull a named worksheet from a workbook." },
        { id: "spreadsheet.to_csv", name: "Excel to CSV", desc: "Convert worksheets into CSV files." }
      ]
    },
    {
      id: "csv",
      title: "CSV",
      shortLabel: "CSV",
      icon: '<svg viewBox="0 0 24 24" fill="none"><path d="M6 3.5h8l4 4v13H6v-17Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round"/><path d="M14 4v4h4M8.5 13h7m-7 3h7" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { id: "csv.cleaner", name: "Clean CSV", desc: "Fix spacing, quotes, and malformed rows." },
        { id: "csv.remove_duplicate_rows", name: "Remove Duplicate Rows", desc: "Remove duplicate entries from CSV data." },
        { id: "csv.split_column", name: "Split Column", desc: "Split combined CSV columns into fields." },
        { id: "csv.merge_columns", name: "Merge Columns", desc: "Join CSV columns with a separator." },
        { id: "csv.convert_delimiter", name: "Convert Delimiter", desc: "Switch comma, semicolon, or tab delimiters." },
        { id: "csv.sort", name: "Sort CSV", desc: "Sort CSV rows by selected columns." },
        { id: "csv.to_excel", name: "CSV to Excel", desc: "Convert CSV data into an Excel file." }
      ]
    },
    {
      id: "doc",
      title: "Word",
      shortLabel: "Word",
      icon: '<svg viewBox="0 0 24 24" fill="none"><path d="M6 3.5h8l4 4v13H6v-17Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round"/><path d="M14 4v4h4M9 12h6m-6 3h5m-5 3h3" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { id: "word.merger", name: "Merge Word Documents", desc: "Combine multiple DOCX files into one." },
        { id: "word.splitter", name: "Split Word Document", desc: "Break a Word document into sections." },
        { id: "word.format_converter", name: "Convert Word Document Format", desc: "Convert DOCX to PDF or TXT." },
        { id: "word.page_numbering", name: "Add Page Numbers", desc: "Insert page numbers in headers/footers." },
        { id: "word.header_footer_editor", name: "Edit Header and Footer", desc: "Update headers and footers across pages." },
        { id: "word.metadata_remover", name: "Remove Document Metadata", desc: "Strip author and revision properties." },
        { id: "word.cleaner", name: "Clean Word Document", desc: "Normalize spacing and styles in DOCX." }
      ]
    },
    {
      id: "ppt",
      title: "PowerPoint",
      shortLabel: "PPTX",
      icon: '<svg viewBox="0 0 24 24" fill="none"><rect x="3.5" y="4.5" width="17" height="13" rx="2" stroke="currentColor" stroke-width="1.55"/><path d="M12 17.5V21m-3.5 0h7M8 9.5h4.5m-4.5 3h7" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { id: "powerpoint.merger", name: "Merge Presentations", desc: "Combine slides from multiple PPTX decks." },
        { id: "powerpoint.splitter", name: "Split Presentation", desc: "Split a presentation into smaller decks." },
        { id: "powerpoint.format_converter", name: "Convert Presentation Format", desc: "Convert PPTX decks to PDF or other formats." },
        { id: "powerpoint.slide_image_exporter", name: "Export Slides as Images", desc: "Render slides as high-resolution images." }
      ]
    },
    {
      id: "archive",
      title: "Archive",
      shortLabel: "ZIP",
      icon: '<svg viewBox="0 0 24 24" fill="none"><rect x="4" y="4" width="16" height="16" rx="2.5" stroke="currentColor" stroke-width="1.55"/><path d="M12 4v16m-2-12h4m-4 3h4m-4 3h4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>',
      tasks: [
        { id: "archive.zip_creator", name: "Create ZIP", desc: "Bundle files into a compressed ZIP archive." },
        { id: "archive.zip_extractor", name: "Extract ZIP", desc: "Unpack files cleanly from a ZIP archive." },
        { id: "archive.content_listing", name: "List Archive Contents", desc: "Inspect files inside an archive." },
        { id: "archive.file_renamer", name: "Rename Archive Files", desc: "Rename entries inside a ZIP archive." }
      ]
    },
    {
      id: "text",
      title: "Text",
      shortLabel: "Text",
      icon: '<svg viewBox="0 0 24 24" fill="none"><path d="M6 3.5h8l4 4v13H6v-17Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round"/><path d="M14 4v4h4M8.5 11.5h7m-7 3h7m-7 3h4.5" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { id: "text.merger", name: "Merge Text Files", desc: "Concatenate multiple text files into one." },
        { id: "text.splitter", name: "Split Text File", desc: "Divide a text file by lines or size." },
        { id: "text.format_converter", name: "Convert Text Format", desc: "Convert TXT, Markdown, and line endings." }
      ]
    }
  ];

  window.FILEFLOW_WORKFLOW_CATALOG = WORKFLOW_CATALOG;
})();
