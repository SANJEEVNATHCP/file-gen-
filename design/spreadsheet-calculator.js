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

  let currentFile = null;
  let currentFileId = null;
  let currentMetadata = null;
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
    fileActions.hidden = !hasFile;
    clearWorkspaceBtn.disabled = !hasFile && !currentMetadata;
    metaEmpty.hidden = Boolean(currentMetadata);
    components.renderMetadata(metaGrid, headersWrap, worksheetSelect, currentMetadata);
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
      hideProgress();
      setStatusBanner(`Loaded "${file.name}" from backend.`, "success");
      syncWorkspaceState();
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
