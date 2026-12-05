(() => {
  const api = window.FileFlowSpreadsheetApi.createClient();
  const { BACKEND_CAPABILITIES } = window.FileFlowSpreadsheetApi;
  const components = window.FileFlowSpreadsheetComponents;

  const apiPill = document.getElementById("sc-api-pill");
  const clearWorkspaceBtn = document.getElementById("clear-workspace-btn");
  const clearDialog = document.getElementById("sc-clear-dialog");
  const clearCancelBtn = document.getElementById("sc-clear-cancel");
  const clearConfirmBtn = document.getElementById("sc-clear-confirm");

  const dropzone = document.getElementById("sc-dropzone");
  const fileInput = document.getElementById("sc-file-input");
  const fileActions = document.getElementById("sc-file-actions");
  const replaceBtn = document.getElementById("sc-replace-btn");
  const removeBtn = document.getElementById("sc-remove-btn");

  const progressWrap = document.getElementById("sc-progress-wrap");
  const progressLabel = document.getElementById("sc-progress-label");
  const progressPct = document.getElementById("sc-progress-pct");
  const progressBar = document.getElementById("sc-progress-bar");
  const progressFill = document.getElementById("sc-progress-fill");
  const cancelUploadBtn = document.getElementById("sc-cancel-upload-btn");
  const uploadStatus = document.getElementById("sc-upload-status");

  const metaEmpty = document.getElementById("sc-meta-empty");
  const metaGrid = document.getElementById("sc-meta-grid");
  const headersWrap = document.getElementById("sc-headers-wrap");
  const worksheetSelect = document.getElementById("sc-worksheet-select");

  const catTabs = Array.from(document.querySelectorAll(".sc-cat-tab"));
  const configPlaceholder = document.getElementById("sc-config-placeholder");

  const previewSearch = document.getElementById("sc-preview-search");
  const previewLimitNote = document.getElementById("sc-preview-limit-note");
  const previewLoading = document.getElementById("sc-preview-loading");
  const previewEmpty = document.getElementById("sc-preview-empty");
  const tableScroll = document.getElementById("sc-table-scroll");
  const previewThead = document.getElementById("sc-preview-thead");
  const previewTbody = document.getElementById("sc-preview-tbody");
  const paginationEl = document.getElementById("sc-pagination");
  const pageInfoEl = document.getElementById("sc-page-info");
  const prevPageBtn = document.getElementById("sc-prev-page");
  const nextPageBtn = document.getElementById("sc-next-page");

  const PREVIEW_PAGE_SIZE = 100;
  let currentFile = null;
  let currentFileId = null;
  let currentMetadata = null;
  let currentPreview = null;
  let previewOffset = 0;
  let selectedColumnIndex = null;
  let previewSearchTimer = 0;
  let activeUploadController = null;
  let activeCategory = "mathematical";

  function extensionOf(filename) {
    const dot = filename.lastIndexOf(".");
    return dot >= 0 ? filename.slice(dot + 1).toLowerCase() : "";
  }

  function setStatusBanner(message, tone = "info") {
    if (!message) {
      uploadStatus.hidden = true;
      uploadStatus.textContent = "";
      uploadStatus.className = "sc-status-banner";
      return;
    }
    uploadStatus.hidden = false;
    uploadStatus.textContent = message;
    uploadStatus.className = `sc-status-banner${tone !== "info" ? ` is-${tone}` : ""}`;
  }

  function setProgress(pct, label = "Uploading workbook…") {
    progressWrap.hidden = false;
    progressLabel.textContent = label;
    progressPct.textContent = `${pct}%`;
    progressBar.setAttribute("aria-valuenow", String(pct));
    progressFill.style.width = `${pct}%`;
  }

  function hideProgress() {
    progressWrap.hidden = true;
    progressFill.style.width = "0%";
    progressBar.setAttribute("aria-valuenow", "0");
  }

  function syncWorkspaceState() {
    const hasFile = Boolean(currentFile);
    const hasWorkbook = Boolean(currentFileId && currentMetadata);
    fileActions.hidden = !hasFile;
    clearWorkspaceBtn.disabled = !hasFile && !currentMetadata;
    metaEmpty.hidden = Boolean(currentMetadata);
    previewSearch.disabled = !hasWorkbook;
    components.renderMetadata(metaGrid, headersWrap, worksheetSelect, currentMetadata);
    syncPreviewUI();
  }

  function syncPreviewUI() {
    if (!currentPreview || !Array.isArray(currentPreview.rows)) {
      tableScroll.hidden = true;
      paginationEl.hidden = true;
      previewLimitNote.hidden = true;
      previewEmpty.hidden = !previewLoading.hidden;
      return;
    }

    previewEmpty.hidden = true;
    tableScroll.hidden = false;
    components.renderPreviewTable(previewThead, previewTbody, currentPreview, selectedColumnIndex);

    const total = currentPreview.totalRows || currentPreview.rows.length;
    const start = currentPreview.rows.length ? (currentPreview.offset || 0) + 1 : 0;
    const end = (currentPreview.offset || 0) + currentPreview.rows.length;
    pageInfoEl.textContent = `Rows ${start}–${end} of ${total}`;
    paginationEl.hidden = false;
    prevPageBtn.disabled = (currentPreview.offset || 0) <= 0;
    nextPageBtn.disabled = end >= total;

    if (total > PREVIEW_PAGE_SIZE) {
      previewLimitNote.hidden = false;
      previewLimitNote.textContent = `Preview limited to ${PREVIEW_PAGE_SIZE} rows per page (${total.toLocaleString()} total rows in worksheet).`;
    } else {
      previewLimitNote.hidden = true;
    }
  }

  async function loadPreview() {
    if (!currentFileId) return;
    previewEmpty.hidden = true;
    tableScroll.hidden = true;
    previewLoading.hidden = false;
    try {
      const data = await api.fetchPreview(currentFileId, {
        worksheet: worksheetSelect.value || undefined,
        offset: previewOffset,
        limit: PREVIEW_PAGE_SIZE,
        search: previewSearch.value.trim()
      });
      currentPreview = data;
    } catch (err) {
      currentPreview = null;
      previewEmpty.textContent = err.message || "Unable to load spreadsheet preview.";
    } finally {
      previewLoading.hidden = true;
      syncPreviewUI();
    }
  }

  async function checkBackendStatus() {
    try {
      await api.checkHealth();
      apiPill.textContent = "Backend: /health online · Calc API pending";
      apiPill.className = "sc-api-pill is-offline";
    } catch {
      apiPill.textContent = "Backend offline · Preview mode";
      apiPill.className = "sc-api-pill is-offline";
    }
  }

  function validateFileLocally(file) {
    const ext = extensionOf(file.name);
    if (!BACKEND_CAPABILITIES.formats.includes(ext)) {
      return `Unsupported file format (.${ext || "unknown"}). Please select an XLSX, XLS, or CSV file.`;
    }
    if (file.size > api.MAX_FILE_SIZE_BYTES) {
      return `File "${file.name}" (${components.formatFileSize(file.size)}) exceeds the 50 MB backend limit.`;
    }
    if (file.size === 0) {
      return `File "${file.name}" is empty.`;
    }
    return null;
  }

  async function handleFileSelection(file) {
    if (!file) return;
    const validationError = validateFileLocally(file);
    if (validationError) {
      setStatusBanner(validationError, "error");
      return;
    }

    if (activeUploadController) {
      activeUploadController.abort();
    }

    currentFile = file;
    currentFileId = null;
    currentMetadata = null;
    syncWorkspaceState();

    activeUploadController = new AbortController();
    setStatusBanner(`Selected ${file.name} (${components.formatFileSize(file.size)}). Sending to backend…`, "info");
    setProgress(0, `Uploading ${file.name}…`);

    try {
      const uploadRes = await api.uploadFile(file, {
        signal: activeUploadController.signal,
        onProgress: (pct) => setProgress(pct, `Uploading ${file.name}…`)
      });

      currentFileId = uploadRes && uploadRes.fileId ? uploadRes.fileId : null;
      if (!currentFileId) {
        hideProgress();
        setStatusBanner("Upload completed, but the backend did not return a file identifier.", "warning");
        return;
      }

      setProgress(100, "Fetching workbook metadata…");
      const metadata = await api.fetchMetadata(currentFileId, activeUploadController.signal);
      currentMetadata = metadata;
      previewOffset = 0;
      selectedColumnIndex = null;
      hideProgress();
      setStatusBanner(`Loaded "${file.name}" from backend.`, "success");
      syncWorkspaceState();
      await loadPreview();
    } catch (err) {
      hideProgress();
      if (err && err.code === "ABORTED") {
        setStatusBanner("Upload cancelled.", "warning");
      } else {
        setStatusBanner(err.message || "Unable to upload workbook to backend.", "error");
      }
      syncWorkspaceState();
    } finally {
      activeUploadController = null;
    }
  }

  function clearWorkspace() {
    if (activeUploadController) {
      activeUploadController.abort();
      activeUploadController = null;
    }
    currentFile = null;
    currentFileId = null;
    currentMetadata = null;
    currentPreview = null;
    previewOffset = 0;
    selectedColumnIndex = null;
    previewSearch.value = "";
    previewEmpty.textContent = "No spreadsheet rows loaded yet. Upload a workbook to preview actual rows from the backend.";
    fileInput.value = "";
    hideProgress();
    setStatusBanner("");
    syncWorkspaceState();
  }

  dropzone.addEventListener("click", () => fileInput.click());
  dropzone.addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      fileInput.click();
    }
  });

  replaceBtn.addEventListener("click", () => fileInput.click());
  removeBtn.addEventListener("click", clearWorkspace);
  cancelUploadBtn.addEventListener("click", () => {
    if (activeUploadController) activeUploadController.abort();
  });

  fileInput.addEventListener("change", () => {
    const file = fileInput.files && fileInput.files[0];
    if (file) handleFileSelection(file);
    fileInput.value = "";
  });

  ["dragenter", "dragover"].forEach((ev) => {
    dropzone.addEventListener(ev, (event) => {
      event.preventDefault();
      dropzone.classList.add("is-dragging");
    });
  });

  ["dragleave", "drop"].forEach((ev) => {
    dropzone.addEventListener(ev, (event) => {
      event.preventDefault();
      dropzone.classList.remove("is-dragging");
    });
  });

  dropzone.addEventListener("drop", (event) => {
    const file = event.dataTransfer && event.dataTransfer.files && event.dataTransfer.files[0];
    if (file) handleFileSelection(file);
  });

  function selectPreviewColumn(colIndex) {
    selectedColumnIndex = selectedColumnIndex === colIndex ? null : colIndex;
    syncPreviewUI();
  }

  previewThead.addEventListener("click", (event) => {
    const th = event.target.closest("th[data-col-index]");
    if (!th) return;
    selectPreviewColumn(Number(th.dataset.colIndex));
  });

  previewThead.addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") {
      const th = event.target.closest("th[data-col-index]");
      if (!th) return;
      event.preventDefault();
      selectPreviewColumn(Number(th.dataset.colIndex));
    }
  });

  worksheetSelect.addEventListener("change", () => {
    previewOffset = 0;
    selectedColumnIndex = null;
    loadPreview();
  });

  previewSearch.addEventListener("input", () => {
    window.clearTimeout(previewSearchTimer);
    previewSearchTimer = window.setTimeout(() => {
      previewOffset = 0;
      loadPreview();
    }, 250);
  });

  prevPageBtn.addEventListener("click", () => {
    previewOffset = Math.max(0, previewOffset - PREVIEW_PAGE_SIZE);
    loadPreview();
  });

  nextPageBtn.addEventListener("click", () => {
    previewOffset += PREVIEW_PAGE_SIZE;
    loadPreview();
  });

  clearWorkspaceBtn.addEventListener("click", () => clearDialog.showModal());
  clearCancelBtn.addEventListener("click", () => clearDialog.close());
  clearConfirmBtn.addEventListener("click", () => {
    clearDialog.close();
    clearWorkspace();
  });

  catTabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      activeCategory = tab.dataset.scCat;
      catTabs.forEach((t) => t.setAttribute("aria-selected", String(t === tab)));
      const labels = {
        mathematical: "Mathematical operations (implemented in Rust engine; awaiting HTTP routes).",
        conditional: "Conditional calculations (configuration UI arrives in Stage 6).",
        categorical: "Categorical analysis (configuration UI arrives in Stage 6).",
        statistical: "Statistical analysis & Formula Builder (arrives in Stage 7)."
      };
      configPlaceholder.textContent = labels[activeCategory] || "";
    });
  });

  syncWorkspaceState();
  checkBackendStatus();
})();
