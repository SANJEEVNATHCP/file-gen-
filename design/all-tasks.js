(() => {
  const categories = [
    {
      id: "pdf",
      title: "PDF tools",
      shortLabel: "PDF",
      description: "Compress, merge, split, edit pages, and convert PDF documents.",
      icon: '<svg viewBox="0 0 24 24" fill="none"><path d="M6 3.5h8l4 4v13H6v-17Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round"/><path d="M14 4v4h4M9 12.5h6m-6 3h4" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { no: 1, name: "Compress PDF", id: "pdf.compress", desc: "Reduce PDF file size for faster sharing and storage." },
        { no: 2, name: "Merge PDFs", id: "pdf.merge", desc: "Combine multiple PDF documents into a single file." },
        { no: 3, name: "Split PDF", id: "pdf.split", desc: "Separate a PDF into multiple smaller documents." },
        { no: 4, name: "Extract PDF Pages", id: "pdf.extract_pages", desc: "Pull specific pages into a standalone PDF file." },
        { no: 5, name: "Delete PDF Pages", id: "pdf.delete_pages", desc: "Remove unwanted pages from a PDF document." },
        { no: 6, name: "Rotate PDF Pages", id: "pdf.rotate_pages", desc: "Fix page orientation across selected or all pages." },
        { no: 7, name: "Reorder PDF Pages", id: "pdf.reorder_pages", desc: "Rearrange PDF pages into the exact order you need." },
        { no: 8, name: "Add Page Numbers", id: "pdf.add_page_numbers", desc: "Insert clean page numbering across your PDF." },
        { no: 9, name: "Add Watermark", id: "pdf.add_watermark", desc: "Stamp text or branding overlays onto PDF pages." },
        { no: 10, name: "Remove PDF Metadata", id: "pdf.remove_metadata", desc: "Strip author, title, and hidden document properties." },
        { no: 11, name: "PDF to Images", id: "pdf.to_images", desc: "Export PDF pages as crisp JPG or PNG images." },
        { no: 12, name: "Images to PDF", id: "pdf.images_to_pdf", desc: "Turn a set of images into one organized PDF." },
        { no: 13, name: "Extract Images from PDF", id: "pdf.extract_images", desc: "Save embedded photos and graphics from a PDF." },
        { no: 14, name: "Change PDF Page Size", id: "pdf.page_size_conversion", desc: "Standardize page dimensions to A4, Letter, or custom." },
        { no: 15, name: "Protect PDF", id: "pdf.protect", desc: "Add password protection and access restrictions." }
      ]
    },
    {
      id: "image",
      title: "Image tools",
      shortLabel: "Images",
      description: "Resize, compress, convert, crop, and clean up everyday photos.",
      icon: '<svg viewBox="0 0 24 24" fill="none"><rect x="3.5" y="4.5" width="17" height="15" rx="2" stroke="currentColor" stroke-width="1.55"/><circle cx="9" cy="9.5" r="1.5" stroke="currentColor" stroke-width="1.4"/><path d="m5.5 17 4.2-4 2.8 2 2.5-2.5 3.5 3.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>',
      tasks: [
        { no: 16, name: "Compress Image", id: "image.compress", desc: "Shrink image file size while preserving visual clarity." },
        { no: 17, name: "Resize Image", id: "image.resize", desc: "Set exact pixel dimensions or percentage scaling." },
        { no: 18, name: "Convert Image Format", id: "image.convert_format", desc: "Convert between JPG, PNG, WebP, and other formats." },
        { no: 19, name: "Crop Image", id: "image.crop", desc: "Trim edges or frame an image to a target aspect ratio." },
        { no: 20, name: "Rotate Image", id: "image.rotate", desc: "Rotate photos by 90°, 180°, or custom angles." },
        { no: 21, name: "Flip Image", id: "image.flip", desc: "Mirror an image horizontally or vertically." },
        { no: 22, name: "Change Background Color", id: "image.background_color", desc: "Replace transparent or plain backgrounds with a solid color." },
        { no: 23, name: "Convert to Grayscale", id: "image.grayscale", desc: "Turn color images into clean black-and-white tones." },
        { no: 24, name: "Bulk Rename Images", id: "image.bulk_rename", desc: "Rename batches of images with consistent patterns." },
        { no: 25, name: "Remove Image Metadata", id: "image.remove_metadata", desc: "Clear EXIF camera, location, and device metadata." }
      ]
    },
    {
      id: "sheet",
      title: "Spreadsheet / Excel tools",
      shortLabel: "Excel",
      description: "Clean, deduplicate, reshape, and convert Excel workbooks.",
      icon: '<svg viewBox="0 0 24 24" fill="none"><rect x="4" y="3.5" width="16" height="17" rx="2" stroke="currentColor" stroke-width="1.55"/><path d="M4.5 8.5h15m-15 5h15M10 8.5V20m5-11.5V20" stroke="currentColor" stroke-width="1.35"/></svg>',
      tasks: [
        { no: 26, name: "Clean Spreadsheet", id: "spreadsheet.cleaner", desc: "Trim whitespace, normalize formatting, and tidy cells." },
        { no: 27, name: "Remove Duplicate Rows", id: "spreadsheet.remove_duplicate_rows", desc: "Detect and strip repeated records across sheets." },
        { no: 28, name: "Split Column", id: "spreadsheet.split_column", desc: "Divide one column into multiple fields by delimiter." },
        { no: 29, name: "Merge Columns", id: "spreadsheet.merge_columns", desc: "Combine multiple columns into one formatted field." },
        { no: 30, name: "Sort Spreadsheet", id: "spreadsheet.sort", desc: "Order rows alphabetically or numerically by column." },
        { no: 31, name: "Remove Empty Rows and Columns", id: "spreadsheet.remove_empty_rows_columns", desc: "Clear blank rows and unused columns automatically." },
        { no: 32, name: "Merge Sheets", id: "spreadsheet.merge_sheets", desc: "Consolidate multiple tabs or workbooks into one sheet." },
        { no: 33, name: "Split Sheets", id: "spreadsheet.split_sheets", desc: "Export each worksheet tab into its own file." },
        { no: 34, name: "Extract Sheet", id: "spreadsheet.extract_sheet", desc: "Pull a single named worksheet from a workbook." },
        { no: 35, name: "Excel to CSV", id: "spreadsheet.to_csv", desc: "Convert Excel worksheets into portable CSV files." }
      ]
    },
    {
      id: "csv",
      title: "CSV tools",
      shortLabel: "CSV",
      description: "Tidy, transform, delimit, and convert structured CSV datasets.",
      icon: '<svg viewBox="0 0 24 24" fill="none"><path d="M6 3.5h8l4 4v13H6v-17Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round"/><path d="M14 4v4h4M8.5 13h7m-7 3h7" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/><circle cx="10.5" cy="13" r=".7" fill="currentColor"/><circle cx="13.5" cy="16" r=".7" fill="currentColor"/></svg>',
      tasks: [
        { no: 36, name: "Clean CSV", id: "csv.cleaner", desc: "Fix inconsistent spacing, quotes, and malformed rows." },
        { no: 37, name: "Remove Duplicate Rows", id: "csv.remove_duplicate_rows", desc: "Eliminate duplicate entries from CSV datasets." },
        { no: 38, name: "Split Column", id: "csv.split_column", desc: "Break apart combined CSV columns into separate fields." },
        { no: 39, name: "Merge Columns", id: "csv.merge_columns", desc: "Join multiple CSV columns with a custom separator." },
        { no: 40, name: "Convert Delimiter", id: "csv.convert_delimiter", desc: "Switch between comma, semicolon, tab, or pipe delimiters." },
        { no: 41, name: "Sort CSV", id: "csv.sort", desc: "Sort CSV rows cleanly by one or more columns." },
        { no: 42, name: "CSV to Excel", id: "csv.to_excel", desc: "Convert plain CSV data into a formatted Excel file." }
      ]
    },
    {
      id: "doc",
      title: "Word / DOCX tools",
      shortLabel: "Word",
      description: "Merge, split, format, and prepare Word documents.",
      icon: '<svg viewBox="0 0 24 24" fill="none"><path d="M6 3.5h8l4 4v13H6v-17Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round"/><path d="M14 4v4h4M9 12h6m-6 3h5m-5 3h3" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { no: 43, name: "Merge Word Documents", id: "word.merger", desc: "Combine multiple DOCX files into one cohesive document." },
        { no: 44, name: "Split Word Document", id: "word.splitter", desc: "Break a long Word document into separate sections." },
        { no: 45, name: "Convert Word Document Format", id: "word.format_converter", desc: "Convert DOCX files to PDF, TXT, or other formats." },
        { no: 46, name: "Add Page Numbers", id: "word.page_numbering", desc: "Insert consistent page numbers into Word headers or footers." },
        { no: 47, name: "Edit Header and Footer", id: "word.header_footer_editor", desc: "Update document headers and footers across pages." },
        { no: 48, name: "Remove Document Metadata", id: "word.metadata_remover", desc: "Strip author, revision, and hidden properties from DOCX." },
        { no: 49, name: "Clean Word Document", id: "word.cleaner", desc: "Normalize spacing, styles, and leftover formatting." }
      ]
    },
    {
      id: "ppt",
      title: "PowerPoint tools",
      shortLabel: "PowerPoint",
      description: "Combine, split, convert, and export presentation slide decks.",
      icon: '<svg viewBox="0 0 24 24" fill="none"><rect x="3.5" y="4.5" width="17" height="13" rx="2" stroke="currentColor" stroke-width="1.55"/><path d="M12 17.5V21m-3.5 0h7M8 9.5h4.5m-4.5 3h7" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { no: 50, name: "Merge Presentations", id: "powerpoint.merger", desc: "Combine slides from multiple PPTX decks into one." },
        { no: 51, name: "Split Presentation", id: "powerpoint.splitter", desc: "Split a presentation into smaller slide decks." },
        { no: 52, name: "Convert Presentation Format", id: "powerpoint.format_converter", desc: "Convert PPTX presentations to PDF or other formats." },
        { no: 53, name: "Export Slides as Images", id: "powerpoint.slide_image_exporter", desc: "Render presentation slides as high-resolution images." }
      ]
    },
    {
      id: "archive",
      title: "Archive tools",
      shortLabel: "Archive",
      description: "Package, extract, inspect, and organize ZIP archives.",
      icon: '<svg viewBox="0 0 24 24" fill="none"><rect x="4" y="4" width="16" height="16" rx="2.5" stroke="currentColor" stroke-width="1.55"/><path d="M12 4v16m-2-12h4m-4 3h4m-4 3h4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>',
      tasks: [
        { no: 54, name: "Create ZIP", id: "archive.zip_creator", desc: "Bundle files and folders into a compressed ZIP archive." },
        { no: 55, name: "Extract ZIP", id: "archive.zip_extractor", desc: "Unpack files cleanly from a ZIP archive." },
        { no: 56, name: "List Archive Contents", id: "archive.content_listing", desc: "Inspect files and sizes inside an archive before extracting." },
        { no: 57, name: "Rename Archive Files", id: "archive.file_renamer", desc: "Rename entries inside an archive without repacking." }
      ]
    },
    {
      id: "text",
      title: "Text tools",
      shortLabel: "Text",
      description: "Merge, split, and convert plain-text and structured text files.",
      icon: '<svg viewBox="0 0 24 24" fill="none"><path d="M6 3.5h8l4 4v13H6v-17Z" stroke="currentColor" stroke-width="1.55" stroke-linejoin="round"/><path d="M14 4v4h4M8.5 11.5h7m-7 3h7m-7 3h4.5" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/></svg>',
      tasks: [
        { no: 58, name: "Merge Text Files", id: "text.merger", desc: "Concatenate multiple text files into a single document." },
        { no: 59, name: "Split Text File", id: "text.splitter", desc: "Divide a large text file by lines, size, or sections." },
        { no: 60, name: "Convert Text Format", id: "text.format_converter", desc: "Convert between TXT, Markdown, JSON, and line endings." }
      ]
    }
  ];

  const totalTasks = categories.reduce((sum, cat) => sum + cat.tasks.length, 0);
  const filterPillsEl = document.getElementById("filter-pills");
  const catalogGroupsEl = document.getElementById("catalog-groups");
  const catalogCountEl = document.getElementById("catalog-count");
  const catalogStatusEl = document.getElementById("catalog-status");
  const catalogEmptyEl = document.getElementById("catalog-empty");
  const searchInputEl = document.getElementById("task-search");
  const resetFiltersBtn = document.getElementById("reset-filters");

  const mobileNavToggle = document.getElementById("mobile-nav-toggle");
  const mobileMenu = document.getElementById("mobile-menu");
  const mobileMenuClose = document.getElementById("mobile-menu-close");

  let activeCategory = "all";
  let searchQuery = "";
  let selectedTaskId = null;

  function closeMobileMenu(restoreFocus = true) {
    if (!mobileMenu.open) return;
    mobileMenu.close();
    document.body.classList.remove("menu-open");
    mobileNavToggle.setAttribute("aria-expanded", "false");
    mobileNavToggle.setAttribute("aria-label", "Open navigation menu");
    if (restoreFocus) mobileNavToggle.focus();
  }

  mobileNavToggle.addEventListener("click", () => {
    if (mobileMenu.open) {
      closeMobileMenu();
      return;
    }
    mobileMenu.showModal();
    document.body.classList.add("menu-open");
    mobileNavToggle.setAttribute("aria-expanded", "true");
    mobileNavToggle.setAttribute("aria-label", "Close navigation menu");
    const firstLink = mobileMenu.querySelector("a[href]");
    if (firstLink) firstLink.focus();
  });

  mobileMenuClose.addEventListener("click", () => closeMobileMenu());
  mobileMenu.addEventListener("cancel", (event) => {
    event.preventDefault();
    closeMobileMenu();
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && mobileMenu.open) {
      event.preventDefault();
      closeMobileMenu();
    }
  });
  mobileMenu.addEventListener("click", (event) => {
    if (event.target === mobileMenu) closeMobileMenu();
  });
  mobileMenu.querySelectorAll("a[href]").forEach((link) => {
    link.addEventListener("click", () => closeMobileMenu(false));
  });
  window.addEventListener("resize", () => {
    if (window.innerWidth >= 768) closeMobileMenu(false);
  });

  function renderFilterPills() {
    const pills = [
      { id: "all", label: `All (${totalTasks})` },
      ...categories.map((cat) => ({
        id: cat.id,
        label: `${cat.shortLabel} (${cat.tasks.length})`
      }))
    ];

    filterPillsEl.replaceChildren(
      ...pills.map((pill) => {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "filter-pill";
        btn.role = "tab";
        btn.dataset.category = pill.id;
        btn.setAttribute("aria-selected", String(activeCategory === pill.id));
        if (pill.id !== "all") {
          const dot = document.createElement("span");
          dot.className = `pill-dot icon-${pill.id}`;
          dot.setAttribute("aria-hidden", "true");
          btn.append(dot);
        }
        btn.append(document.createTextNode(pill.label));
        return btn;
      })
    );
  }

  function createTaskCard(category, task) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = "catalog-card";
    card.dataset.processorId = task.id;
    card.dataset.taskName = task.name;
    card.setAttribute("aria-pressed", String(selectedTaskId === task.id));

    const top = document.createElement("div");
    top.className = "catalog-card-top";

    const icon = document.createElement("span");
    icon.className = `catalog-card-icon icon-${category.id}`;
    icon.setAttribute("aria-hidden", "true");
    icon.innerHTML = category.icon;

    const num = document.createElement("span");
    num.className = "catalog-card-no";
    num.textContent = `#${String(task.no).padStart(2, "0")}`;

    top.append(icon, num);

    const title = document.createElement("span");
    title.className = "catalog-card-title";
    title.textContent = task.name;

    const desc = document.createElement("span");
    desc.className = "catalog-card-desc";
    desc.textContent = task.desc;

    const foot = document.createElement("div");
    foot.className = "catalog-card-foot";

    const code = document.createElement("code");
    code.className = "processor-id";
    code.textContent = task.id;

    const action = document.createElement("span");
    action.className = "catalog-card-action";
    action.innerHTML = selectedTaskId === task.id
      ? 'Selected <span aria-hidden="true">✓</span>'
      : 'Preview <span aria-hidden="true">→</span>';

    foot.append(code, action);
    card.append(top, title, desc, foot);
    return card;
  }

  function renderCatalog() {
    const query = searchQuery.trim().toLowerCase();
    let visibleCount = 0;
    const sections = [];

    categories.forEach((category) => {
      if (activeCategory !== "all" && activeCategory !== category.id) return;

      const matchingTasks = category.tasks.filter((task) => {
        if (!query) return true;
        return (
          task.name.toLowerCase().includes(query) ||
          task.id.toLowerCase().includes(query) ||
          task.desc.toLowerCase().includes(query) ||
          category.title.toLowerCase().includes(query)
        );
      });

      if (!matchingTasks.length) return;
      visibleCount += matchingTasks.length;

      const section = document.createElement("section");
      section.className = `catalog-group cat-group-${category.id}`;
      section.id = `cat-${category.id}`;
      section.setAttribute("aria-labelledby", `cat-title-${category.id}`);

      const head = document.createElement("div");
      head.className = "catalog-group-head";

      const headLeft = document.createElement("div");
      headLeft.className = "catalog-group-title-wrap";

      const catIcon = document.createElement("span");
      catIcon.className = `category-icon icon-${category.id}`;
      catIcon.setAttribute("aria-hidden", "true");
      catIcon.innerHTML = category.icon;

      const textWrap = document.createElement("div");
      const h2 = document.createElement("h2");
      h2.id = `cat-title-${category.id}`;
      h2.textContent = category.title;

      const sub = document.createElement("p");
      sub.textContent = category.description;
      textWrap.append(h2, sub);

      headLeft.append(catIcon, textWrap);

      const badge = document.createElement("span");
      badge.className = "catalog-group-count";
      badge.textContent = `${matchingTasks.length} ${matchingTasks.length === 1 ? "task" : "tasks"}`;

      head.append(headLeft, badge);

      const grid = document.createElement("div");
      grid.className = "catalog-grid";
      grid.append(...matchingTasks.map((task) => createTaskCard(category, task)));

      section.append(head, grid);
      sections.push(section);
    });

    catalogGroupsEl.replaceChildren(...sections);
    catalogEmptyEl.hidden = visibleCount > 0;
    catalogCountEl.textContent = `Showing ${visibleCount} of ${totalTasks} tasks`;
  }

  filterPillsEl.addEventListener("click", (event) => {
    const pill = event.target.closest(".filter-pill");
    if (!pill) return;
    activeCategory = pill.dataset.category;
    renderFilterPills();
    renderCatalog();
  });

  searchInputEl.addEventListener("input", () => {
    searchQuery = searchInputEl.value;
    renderCatalog();
  });

  resetFiltersBtn.addEventListener("click", () => {
    activeCategory = "all";
    searchQuery = "";
    searchInputEl.value = "";
    renderFilterPills();
    renderCatalog();
    searchInputEl.focus();
  });

  catalogGroupsEl.addEventListener("click", (event) => {
    const card = event.target.closest(".catalog-card");
    if (!card) return;
    const processorId = card.dataset.processorId;
    const taskName = card.dataset.taskName;
    const wasSelected = selectedTaskId === processorId;
    selectedTaskId = wasSelected ? null : processorId;
    renderCatalog();
    catalogStatusEl.textContent = wasSelected
      ? "Task selection cleared. Processing is not connected yet."
      : `${taskName} (${processorId}) selected. Task setup and processing are unavailable in this frontend preview.`;
  });

  renderFilterPills();
  renderCatalog();
})();
