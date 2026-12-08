(() => {
  const MAX_LOCAL_PREVIEW_BYTES = 512 * 1024;
  const params = new URLSearchParams(window.location.search);
  const taskId = (params.get("id") || "").trim();

  const mobileNavToggle = document.getElementById("mobile-nav-toggle");
  const mobileMenu = document.getElementById("mobile-menu");
  const mobileMenuClose = document.getElementById("mobile-menu-close");

  const breadcrumbCurrent = document.getElementById("breadcrumb-current");
  const resetSettingsBtn = document.getElementById("reset-settings-btn");
  const panelResetBtn = document.getElementById("panel-reset-btn");
  const taskHeaderCard = document.getElementById("task-header-card");
  const taskCategoryPill = document.getElementById("task-category-pill");
  const taskAvailabilityPill = document.getElementById("task-availability-pill");
  const taskPricePill = document.getElementById("task-price-pill");
  const taskTitleEl = document.getElementById("task-title");
  const taskDescEl = document.getElementById("task-desc");
  const taskInputFormatsEl = document.getElementById("task-input-formats");
  const taskOutputFormatsEl = document.getElementById("task-output-formats");
  const taskFileRuleEl = document.getElementById("task-file-rule");
  const taskNotFoundEl = document.getElementById("task-not-found");
  const taskNotFoundCopyEl = document.getElementById("task-not-found-copy");
  const taskWorkspaceBand = document.getElementById("task-workspace-band");
  const taskWorkspaceGrid = document.getElementById("task-workspace-grid");

  const uploadHelperText = document.getElementById("upload-helper-text");
  const uploadLimitBadge = document.getElementById("upload-limit-badge");
  const dropzone = document.getElementById("dropzone");
  const uploadDropTitle = document.getElementById("upload-drop-title");
  const uploadDropSubtitle = document.getElementById("upload-drop-subtitle");
  const fileInput = document.getElementById("file-input");
  const uploadProgressWrap = document.getElementById("upload-progress-wrap");
  const uploadProgressBar = document.getElementById("upload-progress-bar");
  const uploadProgressFill = document.getElementById("upload-progress-fill");
  const uploadProgressLabel = document.getElementById("upload-progress-label");
  const selectedFilesWrap = document.getElementById("selected-files");
  const fileCountEl = document.getElementById("file-count");
  const replaceFileBtn = document.getElementById("replace-file-btn");
  const fileListEl = document.getElementById("file-list");
  const fileMessageEl = document.getElementById("file-message");

  const previewCard = document.getElementById("processing-preview-card");
  const previewApproxBadge = document.getElementById("preview-approx-badge");
  const previewSummaryText = document.getElementById("preview-summary-text");
  const previewTagsEl = document.getElementById("preview-tags");

  const visualPreviewPanel = document.getElementById("visual-preview-panel");
  const visualPreviewSubtitle = document.getElementById("visual-preview-subtitle");
  const visualPreviewToolbar = document.getElementById("visual-preview-toolbar");
  const visualPreviewStage = document.getElementById("visual-preview-stage");

  const propertiesPanel = document.getElementById("properties-panel");
  const propertiesCollapse = document.getElementById("properties-collapse");
  const propertiesForm = document.getElementById("properties-form");
  const panelUndoBtn = document.getElementById("panel-undo-btn");
  const presetsBar = document.getElementById("presets-bar");
  const presetSelect = document.getElementById("preset-select");
  const presetSaveBtn = document.getElementById("preset-save-btn");
  const presetDeleteBtn = document.getElementById("preset-delete-btn");

  const modeSingleBtn = document.getElementById("mode-single-btn");
  const modeChainBtn = document.getElementById("mode-chain-btn");
  const modeBatchBtn = document.getElementById("mode-batch-btn");
  const chainBuilder = document.getElementById("chain-builder");
  const chainTaskSelect = document.getElementById("chain-task-select");
  const chainAddBtn = document.getElementById("chain-add-btn");
  const chainStepsList = document.getElementById("chain-steps-list");
  const batchOptions = document.getElementById("batch-options");
  const batchBundleZip = document.getElementById("batch-bundle-zip");
  const batchResultsWrap = document.getElementById("batch-results-wrap");

  const jobStatePill = document.getElementById("job-state-pill");
  const processButton = document.getElementById("process-button");
  const retryButton = document.getElementById("retry-button");
  const progressWrap = document.getElementById("progress-wrap");
  const progressBar = document.getElementById("progress-bar");
  const progressFill = document.getElementById("progress-fill");
  const progressLabel = document.getElementById("progress-label");
  const statusBanner = document.getElementById("status-banner");

  const resultPanel = document.getElementById("result-panel");
  const resultSummaryText = document.getElementById("result-summary-text");
  const resultListEl = document.getElementById("result-list");
  const resultPreviewEl = document.getElementById("result-preview");
  const processAgainBtn = document.getElementById("process-again-btn");
  const changeSettingsBtn = document.getElementById("change-settings-btn");
  const retentionNoteEl = document.getElementById("retention-note");

  let apiBase = "";
  let taskConfig = null;
  let maxFileSizeBytes = null;
  let availabilityState = "checking"; // "available" | "api_pending" | "offline"
  let selectedFiles = []; // { id, file, fileId, uploading, error }
  let detectedColumns = [];
  let nextFileId = 0;
  let isProcessing = false;
  let validateTimer = null;
  let inspectedFile = null;
  let selectedPages = [];
  let pdfZoom = 1;
  let aspectRatioLocked = true;
  let selectedArchiveEntries = new Set();
  let inspectOffset = 0;
  let inspectSheet = null;
  let configHistory = [];
  let isRestoringHistory = false;
  let executionMode = "single"; // "single" | "chain" | "batch"
  let chainSteps = [];
  let nextChainStepId = 0;

  function setupMobileNav() {
    if (!mobileNavToggle || !mobileMenu || !mobileMenuClose) return;
    const closeMenu = (restoreFocus = true) => {
      if (!mobileMenu.open) return;
      mobileMenu.close();
      document.body.classList.remove("menu-open");
      mobileNavToggle.setAttribute("aria-expanded", "false");
      if (restoreFocus) mobileNavToggle.focus();
    };
    mobileNavToggle.addEventListener("click", () => {
      if (mobileMenu.open) {
        closeMenu();
        return;
      }
      mobileMenu.showModal();
      document.body.classList.add("menu-open");
      mobileNavToggle.setAttribute("aria-expanded", "true");
    });
    mobileMenuClose.addEventListener("click", () => closeMenu());
    mobileMenu.addEventListener("cancel", (event) => {
      event.preventDefault();
      closeMenu();
    });
    mobileMenu.addEventListener("click", (event) => {
      if (event.target === mobileMenu) closeMenu();
    });

    if (window.innerWidth <= 900 && propertiesCollapse) {
      propertiesCollapse.removeAttribute("open");
    }
  }

  function formatSize(bytes) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function extensionOf(name) {
    const dot = name.lastIndexOf(".");
    return dot >= 0 ? name.slice(dot + 1).toLowerCase() : "";
  }

  function setStatus(message, variant = "info") {
    statusBanner.hidden = !message;
    statusBanner.textContent = message || "";
    statusBanner.className = "status-banner";
    if (variant === "success") statusBanner.classList.add("is-success");
    if (variant === "error") statusBanner.classList.add("is-error");
    if (variant === "warning") statusBanner.classList.add("is-warning");
  }

  function setJobState(stateLabel, cssModifier = "") {
    if (!jobStatePill) return;
    jobStatePill.hidden = !stateLabel;
    jobStatePill.textContent = stateLabel || "";
    jobStatePill.className = "job-state-pill";
    if (cssModifier) jobStatePill.classList.add(cssModifier);
  }

  function setFileMessage(message, isError = false) {
    fileMessageEl.textContent = message || "";
    fileMessageEl.classList.toggle("is-error", isError);
  }

  function setUploadProgress(percent, visible = true) {
    uploadProgressWrap.hidden = !visible;
    const clamped = Math.max(0, Math.min(100, Math.round(percent)));
    uploadProgressBar.setAttribute("aria-valuenow", String(clamped));
    uploadProgressFill.style.width = `${clamped}%`;
    uploadProgressLabel.textContent = `${clamped}%`;
  }

  function setProgress(percent) {
    const clamped = Math.max(0, Math.min(100, Math.round(percent)));
    progressBar.setAttribute("aria-valuenow", String(clamped));
    progressFill.style.width = `${clamped}%`;
    progressLabel.textContent = `${clamped}%`;
  }

  function updateProcessButtonState() {
    if (!taskConfig) {
      processButton.disabled = true;
      return;
    }
    const minFiles = taskConfig.inputFiles?.minFiles ?? 1;
    const readyCount = selectedFiles.filter((f) => f.fileId && !f.uploading && !f.error).length;
    const anyUploading = selectedFiles.some((f) => f.uploading);
    const canExecute =
      availabilityState === "available" &&
      readyCount >= minFiles &&
      !anyUploading &&
      !isProcessing;

    processButton.disabled = !canExecute;
    if (availabilityState === "api_pending") {
      processButton.textContent = "API Pending — Unavailable";
    } else if (availabilityState === "offline") {
      processButton.textContent = "Backend Offline";
    } else if (anyUploading) {
      processButton.textContent = "Uploading…";
    } else if (isProcessing) {
      processButton.textContent = "Processing…";
    } else {
      processButton.textContent = `Run task (₹${taskConfig.priceInr || 10})`;
    }
  }

  async function probeConfiguration(id) {
    const candidates = [];
    if (window.FILEFLOW_API_BASE) {
      candidates.push(String(window.FILEFLOW_API_BASE).replace(/\/+$/, ""));
    }
    if (window.location.protocol !== "file:") {
      candidates.push("");
    }
    if (!candidates.includes("http://127.0.0.1:3000")) {
      candidates.push("http://127.0.0.1:3000");
    }

    for (const base of candidates) {
      try {
        const res = await fetch(`${base}/api/tasks/${encodeURIComponent(id)}/configuration`, {
          method: "GET"
        });
        if (res.status === 404) {
          return { base, notFound: true, config: null };
        }
        if (!res.ok) continue;
        const json = await res.json();
        if (json && json.success && json.data) {
          return { base, notFound: false, config: json.data };
        }
      } catch {
        // try next candidate
      }
    }
    return null;
  }

  function buildFallbackConfig(catalogMatch) {
    const { category, task } = catalogMatch;
    return {
      taskId: task.id,
      name: task.name,
      category: category.id,
      description: task.desc,
      inputFormats: [],
      outputFormats: [],
      inputFiles: { minFiles: 1, maxFiles: 1, optionalFiles: 0 },
      batchSupport: false,
      previewCapable: false,
      workflowCompatible: true,
      maxFileSizeBytes: null,
      priceInr: 10,
      properties: [],
      defaultConfiguration: {},
      outputDescription: "Processed file output"
    };
  }

  function showNotFound(reason) {
    taskHeaderCard.hidden = true;
    taskWorkspaceBand.hidden = true;
    taskNotFoundEl.hidden = false;
    taskNotFoundCopyEl.textContent = reason;
    breadcrumbCurrent.textContent = "Not found";
    document.title = "Task Not Found — FileFlow";
  }

  function renderTaskHeader(config) {
    const title = config.name || config.displayName || config.taskId;
    document.title = `${title} — FileFlow`;
    breadcrumbCurrent.textContent = title;
    taskCategoryPill.textContent = (config.category || "general").toUpperCase();
    taskPricePill.textContent = `₹${config.priceInr || 10} per task`;
    taskTitleEl.textContent = title;
    taskDescEl.textContent = config.description || "Run this file task in FileFlow.";

    const inList = config.inputFormats || config.supportedInputFormats || [];
    const outList = config.outputFormats || config.supportedOutputFormats || [];
    const inputs = inList.length ? inList.map((f) => f.toUpperCase()).join(", ") : "Any supported file";
    const outputs = outList.length ? outList.map((f) => f.toUpperCase()).join(", ") : "Original / extracted files";
    const minF = config.inputFiles?.minFiles ?? 1;
    const maxF = config.inputFiles?.maxFiles ?? 1;
    const fileRule = maxF > 1 ? `${minF} to ${maxF} files (multiple allowed)` : "Single file";

    taskInputFormatsEl.textContent = inputs;
    taskOutputFormatsEl.textContent = outputs;
    taskFileRuleEl.textContent = fileRule;

    taskAvailabilityPill.className = "task-availability-pill";
    if (availabilityState === "available") {
      taskAvailabilityPill.textContent = "Ready";
    } else if (availabilityState === "api_pending") {
      taskAvailabilityPill.textContent = "API Pending";
      taskAvailabilityPill.classList.add("is-pending");
    } else {
      taskAvailabilityPill.textContent = "Backend Offline";
      taskAvailabilityPill.classList.add("is-offline");
    }
  }

  function configureUploadSection(config) {
    const maxF = config.inputFiles?.maxFiles ?? 1;
    const minF = config.inputFiles?.minFiles ?? 1;
    const inList = config.inputFormats || config.supportedInputFormats || [];
    const allowMulti = Boolean(config.batchSupport || config.supportsMultipleInputs || maxF > 1);

    fileInput.multiple = allowMulti;
    if (inList.length) {
      fileInput.accept = inList.map((ext) => `.${ext}`).join(",");
    } else {
      fileInput.removeAttribute("accept");
    }

    uploadDropTitle.textContent = allowMulti ? "Drop your files here" : "Drop your file here";
    uploadDropSubtitle.textContent = allowMulti
      ? `Select ${minF} to ${maxF} files from your device.`
      : "Select a file from your device.";
    uploadHelperText.textContent = inList.length
      ? `Accepted formats: ${inList.map((f) => f.toUpperCase()).join(", ")}.`
      : "Select files to include in the archive.";

    if (typeof maxFileSizeBytes === "number" && maxFileSizeBytes > 0) {
      uploadLimitBadge.hidden = false;
      uploadLimitBadge.textContent = `Max ${formatSize(maxFileSizeBytes)} per file`;
    } else {
      uploadLimitBadge.hidden = true;
    }
  }

  function createFieldControl(field, defaultVal) {
    const fieldId = `prop-${field.name}`;
    const wrapper = document.createElement("div");
    wrapper.className = "prop-field";
    wrapper.dataset.fieldKey = field.name;

    const label = document.createElement("label");
    label.setAttribute("for", fieldId);
    label.textContent = field.label || field.name.replace(/_/g, " ");
    if (field.required) {
      const req = document.createElement("span");
      req.className = "prop-required";
      req.textContent = "*";
      req.setAttribute("aria-hidden", "true");
      label.append(req);
    }

    const uiType = field.uiType || "text";
    const options = Array.isArray(field.options) && field.options.length > 0
      ? field.options
      : (field.allowedValues || []).map((v) => ({ label: v, value: v }));

    if (uiType === "radio" && options.length > 0) {
      wrapper.append(label);
      const group = document.createElement("div");
      group.className = "prop-radio-group";
      group.setAttribute("role", "radiogroup");
      options.forEach((opt, idx) => {
        const pill = document.createElement("label");
        pill.className = "prop-radio-pill";
        const radio = document.createElement("input");
        radio.type = "radio";
        radio.name = field.name;
        radio.value = opt.value;
        if (idx === 0 && !field.required && defaultVal === undefined) {
          radio.checked = false;
        }
        if (defaultVal !== undefined && String(defaultVal) === String(opt.value)) {
          radio.checked = true;
        }
        radio.addEventListener("change", onPropertyChanged);
        pill.append(radio, document.createTextNode(opt.label));
        group.append(pill);
      });
      wrapper.append(group);
    } else if (options.length > 0) {
      const select = document.createElement("select");
      select.id = fieldId;
      select.name = field.name;
      if (!field.required) {
        const emptyOpt = document.createElement("option");
        emptyOpt.value = "";
        emptyOpt.textContent = "Default";
        select.append(emptyOpt);
      }
      options.forEach((opt) => {
        const optionEl = document.createElement("option");
        optionEl.value = opt.value;
        optionEl.textContent = opt.label;
        if (defaultVal !== undefined && String(defaultVal) === String(opt.value)) {
          optionEl.selected = true;
        }
        select.append(optionEl);
      });
      select.addEventListener("change", onPropertyChanged);
      wrapper.append(label, select);
    } else if (uiType === "toggle" || field.kind === "boolean") {
      const row = document.createElement("div");
      row.className = "prop-checkbox-row";
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.id = fieldId;
      checkbox.name = field.name;
      checkbox.checked = Boolean(defaultVal);
      checkbox.addEventListener("change", onPropertyChanged);
      row.append(checkbox, label);
      wrapper.append(row);
    } else if (uiType === "slider") {
      wrapper.append(label);
      const row = document.createElement("div");
      row.className = "prop-slider-row";
      const range = document.createElement("input");
      range.type = "range";
      range.id = fieldId;
      range.name = field.name;
      range.min = String(field.min ?? 1);
      range.max = String(field.max ?? 100);
      range.value = String(defaultVal ?? 75);
      const badge = document.createElement("span");
      badge.className = "prop-slider-value";
      badge.textContent = `${range.value}%`;
      range.addEventListener("input", () => {
        badge.textContent = `${range.value}%`;
        onPropertyChanged();
      });
      row.append(range, badge);
      wrapper.append(row);
    } else if (uiType === "color") {
      wrapper.append(label);
      const row = document.createElement("div");
      row.className = "prop-color-row";
      const picker = document.createElement("input");
      picker.type = "color";
      picker.value = typeof defaultVal === "string" && /^#[0-9a-f]{6}$/i.test(defaultVal)
        ? defaultVal
        : "#FFFFFF";
      const hex = document.createElement("input");
      hex.type = "text";
      hex.id = fieldId;
      hex.name = field.name;
      hex.value = defaultVal !== undefined ? String(defaultVal) : "#FFFFFF";
      picker.addEventListener("input", () => {
        hex.value = picker.value.toUpperCase();
        onPropertyChanged();
      });
      hex.addEventListener("input", () => {
        if (/^#[0-9a-f]{6}$/i.test(hex.value.trim())) {
          picker.value = hex.value.trim();
        }
        onPropertyChanged();
      });
      row.append(picker, hex);
      wrapper.append(row);
    } else if (field.kind === "integer") {
      const input = document.createElement("input");
      input.type = "number";
      input.step = "1";
      input.id = fieldId;
      input.name = field.name;
      if (field.min !== undefined && field.min !== null) input.min = String(field.min);
      if (field.max !== undefined && field.max !== null) input.max = String(field.max);
      if (defaultVal !== undefined && defaultVal !== null) input.value = String(defaultVal);
      input.addEventListener("input", onPropertyChanged);
      wrapper.append(label, input);
    } else if (field.kind === "object<string, string>") {
      const textarea = document.createElement("textarea");
      textarea.rows = 3;
      textarea.id = fieldId;
      textarea.name = field.name;
      textarea.placeholder = "old_name.txt -> new_name.txt";
      textarea.addEventListener("input", onPropertyChanged);
      wrapper.append(label, textarea);
    } else {
      wrapper.append(label);
      if (uiType === "column_selector" && detectedColumns.length > 0) {
        const chips = document.createElement("div");
        chips.className = "prop-column-chips";
        detectedColumns.forEach((colName) => {
          const chip = document.createElement("button");
          chip.type = "button";
          chip.className = "prop-col-chip";
          chip.textContent = colName;
          chip.addEventListener("click", () => {
            const inputEl = document.getElementById(fieldId);
            if (!inputEl) return;
            if (field.multiple) {
              const current = inputEl.value.split(",").map((s) => s.trim()).filter(Boolean);
              const idx = current.indexOf(colName);
              if (idx >= 0) current.splice(idx, 1);
              else current.push(colName);
              inputEl.value = current.join(", ");
            } else {
              inputEl.value = colName;
            }
            onPropertyChanged();
          });
          chips.append(chip);
        });
        wrapper.append(chips);
      }

      const input = document.createElement("input");
      input.type = field.name === "password" ? "password" : "text";
      input.id = fieldId;
      input.name = field.name;
      if (field.kind === "integer[]" || uiType === "page_range") {
        input.placeholder = "e.g. 1, 2, 3";
      } else if (field.kind === "array<[integer, integer]>") {
        input.placeholder = "e.g. 1-2, 3-4";
      } else if (field.kind === "array<string|integer>") {
        input.placeholder = "e.g. First, Last";
      }
      if (defaultVal !== undefined && defaultVal !== null) {
        input.value = Array.isArray(defaultVal) ? defaultVal.join(", ") : String(defaultVal);
      }
      input.addEventListener("input", onPropertyChanged);
      wrapper.append(input);
    }

    if (field.description) {
      const help = document.createElement("p");
      help.className = "prop-help";
      help.textContent = field.description;
      wrapper.append(help);
    }

    const errorEl = document.createElement("p");
    errorEl.className = "prop-error";
    errorEl.id = `${fieldId}-error`;
    errorEl.hidden = true;
    wrapper.append(errorEl);

    return wrapper;
  }

  function renderPropertiesPanel(config) {
    const fields = Array.isArray(config.properties) ? config.properties : [];
    const maxF = config.inputFiles?.maxFiles ?? 1;
    const showOutputFilename = availabilityState === "available" && maxF === 1;

    propertiesPanel.hidden = false;
    taskWorkspaceGrid.classList.remove("is-no-options");
    propertiesForm.replaceChildren();

    const basicFields = fields.filter((f) => (f.section || "basic") === "basic");
    const advancedFields = fields.filter((f) => f.section === "advanced");
    const outputFields = fields.filter((f) => f.section === "output");
    resetSettingsBtn.hidden = fields.length === 0;

    if (basicFields.length === 0 && advancedFields.length === 0) {
      const emptyNote = document.createElement("p");
      emptyNote.className = "properties-empty-note";
      emptyNote.textContent =
        "No additional processing options are required for this task. It runs with its standard defaults.";
      propertiesForm.append(emptyNote);
    }

    if (basicFields.length > 0) {
      const group = document.createElement("div");
      group.className = "properties-section-group";
      const heading = document.createElement("h3");
      heading.className = "properties-section-title";
      heading.textContent = "Basic settings";
      group.append(heading);
      basicFields.forEach((f) => {
        const def = f.defaultValue !== undefined ? f.defaultValue : config.defaultConfiguration?.[f.name];
        group.append(createFieldControl(f, def));
      });
      propertiesForm.append(group);
    }

    if (advancedFields.length > 0) {
      const details = document.createElement("details");
      details.className = "properties-advanced";
      const summary = document.createElement("summary");
      summary.textContent = `Advanced settings (${advancedFields.length})`;
      const body = document.createElement("div");
      body.className = "properties-advanced-body";
      advancedFields.forEach((f) => {
        const def = f.defaultValue !== undefined ? f.defaultValue : config.defaultConfiguration?.[f.name];
        body.append(createFieldControl(f, def));
      });
      details.append(summary, body);
      propertiesForm.append(details);
    }

    if (outputFields.length > 0 || showOutputFilename) {
      const group = document.createElement("div");
      group.className = "properties-section-group";
      const heading = document.createElement("h3");
      heading.className = "properties-section-title";
      heading.textContent = "Output settings";
      group.append(heading);
      outputFields.forEach((f) => {
        const def = f.defaultValue !== undefined ? f.defaultValue : config.defaultConfiguration?.[f.name];
        group.append(createFieldControl(f, def));
      });

      if (showOutputFilename) {
        const nameWrap = document.createElement("div");
        nameWrap.className = "prop-field";
        const nameLabel = document.createElement("label");
        nameLabel.setAttribute("for", "prop-output-filename");
        nameLabel.textContent = "Output filename (optional)";
        const nameInput = document.createElement("input");
        nameInput.type = "text";
        nameInput.id = "prop-output-filename";
        nameInput.placeholder = "Leave blank for automatic name";
        const nameHelp = document.createElement("p");
        nameHelp.className = "prop-help";
        nameHelp.textContent = "Customizes the downloaded filename when a single file is produced.";
        nameWrap.append(nameLabel, nameInput, nameHelp);
        group.append(nameWrap);
      }
      propertiesForm.append(group);
    }

    applyConditionalVisibility();
    initPresetsUi();
    configHistory = [snapshotFormValues()];
    updateUndoButton();
  }

  function snapshotFormValues() {
    const fields = Array.isArray(taskConfig?.properties) ? taskConfig.properties : [];
    const snap = {};
    fields.forEach((f) => {
      snap[f.name] = getRawFieldValue(f);
    });
    const outName = document.getElementById("prop-output-filename");
    if (outName) snap.__outputFilename = outName.value;
    return snap;
  }

  function setFieldValue(name, value) {
    const field = (taskConfig?.properties || []).find((f) => f.name === name);
    if (field && field.uiType === "radio") {
      const target = propertiesForm.querySelector(`input[name="${name}"][value="${CSS.escape(String(value))}"]`);
      if (target) target.checked = true;
      return;
    }
    const control = document.getElementById(`prop-${name}`);
    if (!control) return;
    if (control.type === "checkbox") {
      control.checked = Boolean(value);
    } else {
      control.value = value == null ? "" : String(value);
      if (field && field.uiType === "slider") {
        const badge = document.getElementById(`prop-${name}-value`);
        if (badge) badge.textContent = control.value;
      }
    }
  }

  function restoreFormValues(snapshot) {
    if (!snapshot) return;
    isRestoringHistory = true;
    const fields = Array.isArray(taskConfig?.properties) ? taskConfig.properties : [];
    fields.forEach((f) => {
      if (Object.prototype.hasOwnProperty.call(snapshot, f.name)) {
        setFieldValue(f.name, snapshot[f.name]);
      }
    });
    const outName = document.getElementById("prop-output-filename");
    if (outName && typeof snapshot.__outputFilename === "string") {
      outName.value = snapshot.__outputFilename;
    }
    applyConditionalVisibility();
    isRestoringHistory = false;
    scheduleServerValidation();
  }

  function updateUndoButton() {
    if (panelUndoBtn) {
      panelUndoBtn.disabled = configHistory.length <= 1;
    }
  }

  function undoLastChange() {
    if (configHistory.length <= 1) return;
    configHistory.pop();
    const prev = configHistory[configHistory.length - 1];
    restoreFormValues(prev);
    updateUndoButton();
    setStatus("Reverted last settings change.", "info");
  }

  function presetStorageKey() {
    return `fileflow.presets.v1.${taskConfig?.taskId || taskId}`;
  }

  function readPresets() {
    try {
      const raw = localStorage.getItem(presetStorageKey());
      const parsed = raw ? JSON.parse(raw) : [];
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  }

  function writePresets(list) {
    try {
      localStorage.setItem(presetStorageKey(), JSON.stringify(list));
    } catch {
      // ignore storage quota errors
    }
  }

  function initPresetsUi() {
    if (!presetsBar || !presetSelect || !taskConfig) return;
    const hasFields = Array.isArray(taskConfig.properties) && taskConfig.properties.length > 0;
    presetsBar.hidden = !hasFields;
    if (!hasFields) return;
    const list = readPresets();
    presetSelect.replaceChildren();
    const placeholder = document.createElement("option");
    placeholder.value = "";
    placeholder.textContent = list.length > 0 ? "Apply saved preset…" : "No saved presets yet";
    presetSelect.append(placeholder);
    list.forEach((p, idx) => {
      const opt = document.createElement("option");
      opt.value = String(idx);
      opt.textContent = p.name;
      presetSelect.append(opt);
    });
    if (presetDeleteBtn) presetDeleteBtn.hidden = true;
  }

  function getRawFieldValue(field) {
    if (field.uiType === "radio") {
      const checked = propertiesForm.querySelector(`input[name="${field.name}"]:checked`);
      return checked ? checked.value : "";
    }
    const control = document.getElementById(`prop-${field.name}`);
    if (!control) return "";
    if (control.type === "checkbox") return Boolean(control.checked);
    return control.value || "";
  }

  function applyConditionalVisibility() {
    const fields = Array.isArray(taskConfig?.properties) ? taskConfig.properties : [];
    const currentValues = {};
    fields.forEach((f) => {
      currentValues[f.name] = getRawFieldValue(f);
    });

    fields.forEach((f) => {
      const wrapper = propertiesForm.querySelector(`[data-field-key="${f.name}"]`);
      if (!wrapper) return;
      if (f.visibleWhen) {
        const actual = currentValues[f.visibleWhen.key];
        wrapper.hidden = String(actual) !== String(f.visibleWhen.equals);
      } else {
        wrapper.hidden = false;
      }
    });
  }

  function collectAndValidateParameters(showInlineErrors = true) {
    const fields = Array.isArray(taskConfig?.properties) ? taskConfig.properties : [];
    const payload = {};
    let hasErrors = false;

    for (const field of fields) {
      const wrapper = propertiesForm.querySelector(`[data-field-key="${field.name}"]`);
      const errorEl = document.getElementById(`prop-${field.name}-error`);
      if (errorEl) {
        errorEl.hidden = true;
        errorEl.textContent = "";
      }
      if (wrapper && wrapper.hidden) continue;

      const rawVal = getRawFieldValue(field);
      if (field.kind === "boolean") {
        payload[field.name] = Boolean(rawVal);
        continue;
      }

      const raw = String(rawVal).trim();
      if (!raw) {
        if (field.required) {
          if (showInlineErrors && errorEl) {
            errorEl.textContent = `${field.label || field.name} is required.`;
            errorEl.hidden = false;
          }
          hasErrors = true;
        }
        continue;
      }

      if (field.kind === "integer") {
        const parsed = Number(raw);
        if (!Number.isInteger(parsed)) {
          if (showInlineErrors && errorEl) {
            errorEl.textContent = "Must be a whole number.";
            errorEl.hidden = false;
          }
          hasErrors = true;
          continue;
        }
        if (field.min !== undefined && field.min !== null && parsed < field.min) {
          if (showInlineErrors && errorEl) {
            errorEl.textContent = `Must be at least ${field.min}.`;
            errorEl.hidden = false;
          }
          hasErrors = true;
          continue;
        }
        if (field.max !== undefined && field.max !== null && parsed > field.max) {
          if (showInlineErrors && errorEl) {
            errorEl.textContent = `Must be at most ${field.max}.`;
            errorEl.hidden = false;
          }
          hasErrors = true;
          continue;
        }
        payload[field.name] = parsed;
      } else if (field.kind === "integer[]") {
        const nums = [];
        let bad = false;
        for (const chunk of raw.split(",").map((s) => s.trim()).filter(Boolean)) {
          const rangeMatch = chunk.match(/^(\d+)\s*-\s*(\d+)$/);
          if (rangeMatch) {
            const start = Number(rangeMatch[1]);
            const end = Number(rangeMatch[2]);
            if (start < 1 || end < start || end - start > 500) {
              bad = true;
              break;
            }
            for (let p = start; p <= end; p += 1) nums.push(p);
          } else if (/^\d+$/.test(chunk) && Number(chunk) >= 1) {
            nums.push(Number(chunk));
          } else {
            bad = true;
            break;
          }
        }
        if (bad || nums.length === 0) {
          if (showInlineErrors && errorEl) {
            errorEl.textContent = "Enter page numbers or ranges like 1, 3-5.";
            errorEl.hidden = false;
          }
          hasErrors = true;
          continue;
        }
        payload[field.name] = nums;
      } else if (field.kind === "array<string|integer>") {
        const items = raw.split(",").map((s) => s.trim()).filter(Boolean).map((item) => {
          return /^\d+$/.test(item) ? Number(item) : item;
        });
        if (items.length === 0) {
          if (showInlineErrors && errorEl) {
            errorEl.textContent = "Enter at least one column name or 1-based index.";
            errorEl.hidden = false;
          }
          hasErrors = true;
          continue;
        }
        payload[field.name] = items;
      } else if (field.kind === "array<[integer, integer]>") {
        const ranges = [];
        let bad = false;
        for (const chunk of raw.split(",").map((s) => s.trim()).filter(Boolean)) {
          const match = chunk.match(/^(\d+)\s*-\s*(\d+)$/);
          if (match) {
            ranges.push([Number(match[1]), Number(match[2])]);
          } else if (/^\d+$/.test(chunk)) {
            const n = Number(chunk);
            ranges.push([n, n]);
          } else {
            bad = true;
            break;
          }
        }
        if (bad || ranges.length === 0) {
          if (showInlineErrors && errorEl) {
            errorEl.textContent = "Enter ranges like 1-2, 3-4.";
            errorEl.hidden = false;
          }
          hasErrors = true;
          continue;
        }
        payload[field.name] = ranges;
      } else if (field.kind === "object<string, string>") {
        try {
          if (raw.startsWith("{")) {
            const parsedObj = JSON.parse(raw);
            if (!parsedObj || typeof parsedObj !== "object" || Array.isArray(parsedObj)) {
              throw new Error("invalid object");
            }
            payload[field.name] = parsedObj;
          } else {
            const mapping = {};
            let count = 0;
            for (const line of raw.split(/\r?\n/).map((l) => l.trim()).filter(Boolean)) {
              const parts = line.split("->").map((p) => p.trim());
              if (parts.length !== 2 || !parts[0] || !parts[1]) {
                throw new Error("invalid mapping");
              }
              mapping[parts[0]] = parts[1];
              count += 1;
            }
            if (count === 0) throw new Error("empty");
            payload[field.name] = mapping;
          }
        } catch {
          if (showInlineErrors && errorEl) {
            errorEl.textContent = "Enter one 'old -> new' mapping per line or a JSON object.";
            errorEl.hidden = false;
          }
          hasErrors = true;
        }
      } else if (field.kind === "string|integer") {
        payload[field.name] = /^\d+$/.test(raw) ? Number(raw) : raw;
      } else {
        payload[field.name] = raw === "\\t" ? "\t" : raw;
      }
    }

    return hasErrors ? null : payload;
  }

  function onPropertyChanged(event) {
    if (!isRestoringHistory && event?.target?.id && inspectedFile?.kind === "image" && taskConfig?.taskId === "image.resize" && aspectRatioLocked && inspectedFile.width && inspectedFile.height) {
      const ratio = inspectedFile.width / inspectedFile.height;
      if (event.target.id === "prop-width") {
        const w = Number(event.target.value);
        if (Number.isFinite(w) && w > 0) {
          setFieldValue("height", Math.max(1, Math.round(w / ratio)));
        }
      } else if (event.target.id === "prop-height") {
        const h = Number(event.target.value);
        if (Number.isFinite(h) && h > 0) {
          setFieldValue("width", Math.max(1, Math.round(h * ratio)));
        }
      }
    }
    if (!isRestoringHistory) {
      const snap = snapshotFormValues();
      const prev = configHistory[configHistory.length - 1];
      if (!prev || JSON.stringify(prev) !== JSON.stringify(snap)) {
        configHistory.push(snap);
        if (configHistory.length > 30) configHistory.shift();
        updateUndoButton();
      }
    }
    applyConditionalVisibility();
    scheduleServerValidation();
    if (inspectedFile?.kind === "image" && taskConfig?.taskId === "image.crop") {
      updateImageCropOverlay();
    }
  }

  function scheduleServerValidation() {
    if (availabilityState !== "available") return;
    clearTimeout(validateTimer);
    validateTimer = setTimeout(runServerValidation, 220);
  }

  async function runServerValidation() {
    if (!taskConfig || availabilityState !== "available") return;
    const readyIds = selectedFiles.filter((f) => f.fileId).map((f) => f.fileId);
    const props = collectAndValidateParameters(false) || {};

    try {
      const res = await fetch(`${apiBase}/api/tasks/${encodeURIComponent(taskConfig.taskId)}/validate`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          inputFileIds: readyIds,
          properties: props
        })
      });
      if (!res.ok) return;
      const json = await res.json();
      if (!json?.success || !json.data) return;

      const { preview, warnings, fieldErrors } = json.data;
      if (preview) {
        previewCard.hidden = false;
        previewApproxBadge.hidden = !preview.approximate;
        previewSummaryText.textContent = preview.summary || "";
        previewTagsEl.replaceChildren();

        if (Array.isArray(preview.columns) && preview.columns.length > 0) {
          const prevCols = detectedColumns.join("|");
          detectedColumns = preview.columns;
          if (prevCols !== detectedColumns.join("|")) {
            renderPropertiesPanel(taskConfig);
          }
          preview.columns.slice(0, 8).forEach((col) => {
            const tag = document.createElement("span");
            tag.className = "preview-tag";
            tag.textContent = col;
            previewTagsEl.append(tag);
          });
        }
      } else {
        previewCard.hidden = true;
      }

      if (fieldErrors && fieldErrors.files) {
        setFileMessage(fieldErrors.files, true);
      } else if (Array.isArray(warnings) && warnings.length > 0) {
        setStatus(warnings[0], "warning");
      }
    } catch {
      // non-fatal preview/validation error
    }
  }

  function uploadSingleFile(entry) {
    return new Promise((resolve) => {
      const formData = new FormData();
      formData.append("file", entry.file, entry.file.name);

      const xhr = new XMLHttpRequest();
      xhr.open("POST", `${apiBase}/api/files/upload`);

      xhr.upload.addEventListener("progress", (event) => {
        if (event.lengthComputable) {
          setUploadProgress(Math.round((event.loaded / event.total) * 100), true);
        }
      });

      xhr.addEventListener("load", () => {
        entry.uploading = false;
        setUploadProgress(100, false);
        let payload = null;
        try {
          payload = xhr.responseText ? JSON.parse(xhr.responseText) : null;
        } catch {
          payload = null;
        }
        if (xhr.status >= 200 && xhr.status < 300 && payload?.success && payload.data?.file?.fileId) {
          entry.fileId = payload.data.file.fileId;
          entry.error = null;
          setFileMessage(`${entry.file.name} uploaded and verified.`, false);
          inspectUploadedFile(entry.fileId);
        } else {
          entry.error = payload?.error?.message || `Upload failed (${xhr.status}).`;
          setFileMessage(entry.error, true);
        }
        renderSelectedFiles();
        scheduleServerValidation();
        resolve();
      });

      xhr.addEventListener("error", () => {
        entry.uploading = false;
        setUploadProgress(0, false);
        entry.error = "Network error while uploading file.";
        setFileMessage(entry.error, true);
        renderSelectedFiles();
        resolve();
      });

      xhr.send(formData);
    });
  }

  function renderSelectedFiles() {
    fileListEl.replaceChildren();
    if (selectedFiles.length === 0) {
      selectedFilesWrap.hidden = true;
      replaceFileBtn.hidden = true;
      previewCard.hidden = true;
      fileCountEl.textContent = "0 files";
      updateProcessButtonState();
      return;
    }

    selectedFilesWrap.hidden = false;
    replaceFileBtn.hidden = fileInput.multiple;
    fileCountEl.textContent = `${selectedFiles.length} file${selectedFiles.length === 1 ? "" : "s"}`;

    selectedFiles.forEach((entry) => {
      const li = document.createElement("li");
      li.className = "file-row";

      const meta = document.createElement("div");
      meta.className = "file-meta";
      const nameEl = document.createElement("span");
      nameEl.className = "file-name";
      nameEl.textContent = entry.file.name;
      const ext = extensionOf(entry.file.name).toUpperCase() || "FILE";
      const statusSuffix = entry.uploading
        ? " · Uploading…"
        : entry.error
          ? ` · ${entry.error}`
          : entry.fileId
            ? " · Ready"
            : "";
      const sizeEl = document.createElement("span");
      sizeEl.className = "file-size";
      sizeEl.textContent = `${ext} · ${formatSize(entry.file.size)}${statusSuffix}`;
      meta.append(nameEl, sizeEl);

      const removeBtn = document.createElement("button");
      removeBtn.type = "button";
      removeBtn.className = "remove-button";
      removeBtn.dataset.fileId = String(entry.id);
      removeBtn.setAttribute("aria-label", `Remove ${entry.file.name}`);
      removeBtn.innerHTML = '<svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m5 5 10 10m0-10L5 15" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>';

      li.append(meta, removeBtn);
      fileListEl.append(li);
    });

    updateProcessButtonState();
  }

  function addFiles(incoming) {
    if (!taskConfig) return;
    const inList = taskConfig.inputFormats || taskConfig.supportedInputFormats || [];
    const allowed = new Set(inList.map((f) => f.toLowerCase()));
    const maxF = executionMode === "batch" ? 50 : (taskConfig.inputFiles?.maxFiles ?? 1);
    const allowMultiple = executionMode === "batch" || Boolean(taskConfig.batchSupport || taskConfig.supportsMultipleInputs || maxF > 1);
    const errors = [];

    if (!allowMultiple) {
      selectedFiles = [];
      detectedColumns = [];
    }

    const toUpload = [];
    for (const file of Array.from(incoming || [])) {
      if (selectedFiles.length >= maxF) {
        errors.push(`Maximum ${maxF} file${maxF === 1 ? "" : "s"} allowed.`);
        break;
      }
      if (file.size === 0) {
        errors.push(`${file.name} is empty.`);
        continue;
      }
      if (typeof maxFileSizeBytes === "number" && file.size > maxFileSizeBytes) {
        errors.push(`${file.name} exceeds ${formatSize(maxFileSizeBytes)}.`);
        continue;
      }
      const ext = extensionOf(file.name);
      if (allowed.size > 0 && !allowed.has(ext)) {
        errors.push(`${file.name} (${ext || "unknown"}) is not supported for this task.`);
        continue;
      }
      const entry = {
        id: nextFileId += 1,
        file,
        fileId: null,
        uploading: availabilityState === "available",
        error: null
      };
      selectedFiles.push(entry);
      if (availabilityState === "available") {
        toUpload.push(entry);
      }
    }

    if (errors.length > 0) {
      setFileMessage(errors[0], true);
    } else if (toUpload.length > 0) {
      setFileMessage(`Uploading ${toUpload.length} file${toUpload.length === 1 ? "" : "s"}…`, false);
    }
    renderSelectedFiles();

    toUpload.forEach((entry) => {
      uploadSingleFile(entry);
    });
  }

  function renderResult(data) {
    resultPanel.hidden = false;
    resultListEl.replaceChildren();
    resultPreviewEl.hidden = true;
    resultPreviewEl.replaceChildren();

    const outputs = Array.isArray(data.outputs) ? data.outputs : [];
    const downloadUrls = Array.isArray(data.downloadUrls) ? data.downloadUrls : [];

    resultSummaryText.textContent = `${outputs.length} output file${outputs.length === 1 ? "" : "s"} generated.`;

    outputs.forEach((out, index) => {
      const li = document.createElement("li");
      li.className = "result-item";

      const info = document.createElement("div");
      info.className = "result-item-info";
      const strong = document.createElement("strong");
      strong.textContent = out.filename || `output-${index + 1}`;
      const span = document.createElement("span");
      span.textContent = `${formatSize(out.sizeBytes || 0)} · ${out.contentType || "application/octet-stream"}`;
      info.append(strong, span);

      const urlPath = downloadUrls[index] || "";
      const downloadHref = urlPath ? `${apiBase}${urlPath}` : "#";
      const link = document.createElement("a");
      link.className = "button-primary";
      link.href = downloadHref;
      link.download = out.filename || "";
      link.textContent = "Download";

      li.append(info, link);
      resultListEl.append(li);

      if (index === 0 && urlPath) {
        const contentType = String(out.contentType || "").toLowerCase();
        if (contentType.startsWith("image/")) {
          const img = document.createElement("img");
          img.src = downloadHref;
          img.alt = out.filename || "Output image preview";
          resultPreviewEl.append(img);
          resultPreviewEl.hidden = false;
        } else if (
          contentType.startsWith("text/") &&
          (out.sizeBytes || 0) <= MAX_LOCAL_PREVIEW_BYTES
        ) {
          fetch(downloadHref)
            .then((r) => (r.ok ? r.text() : ""))
            .then((text) => {
              if (!text) return;
              const pre = document.createElement("pre");
              pre.textContent = text;
              resultPreviewEl.replaceChildren(pre);
              resultPreviewEl.hidden = false;
            })
            .catch(() => {});
        }
      }
    });

    if (data.expiresAtUnix) {
      const expiresDate = new Date(data.expiresAtUnix * 1000).toLocaleString();
      retentionNoteEl.textContent = `Output artifacts are stored temporarily on the server and expire at ${expiresDate}.`;
    } else {
      retentionNoteEl.textContent = "Output artifacts are stored temporarily on the server.";
    }
  }

  async function executeTask() {
    if (!taskConfig || isProcessing || availabilityState !== "available") return;
    const readyIds = selectedFiles.filter((f) => f.fileId && !f.error).map((f) => f.fileId);
    const minFiles = taskConfig.inputFiles?.minFiles ?? 1;
    if (readyIds.length < minFiles) {
      setStatus(`Please upload at least ${minFiles} valid file${minFiles === 1 ? "" : "s"}.`, "error");
      return;
    }

    const parameters = collectAndValidateParameters(true);
    if (!parameters) {
      setStatus("Please fix the highlighted options before running this task.", "error");
      return;
    }

    const outputFilenameInput = document.getElementById("prop-output-filename");
    const outputFilename = outputFilenameInput ? outputFilenameInput.value.trim() : "";

    isProcessing = true;
    retryButton.hidden = true;
    resultPanel.hidden = true;
    progressWrap.hidden = false;
    setProgress(25);
    setJobState("Processing", "is-processing");
    setStatus("Running task on the FileFlow server…", "info");
    updateProcessButtonState();

    try {
      const res = await fetch(
        `${apiBase}/api/tasks/${encodeURIComponent(taskConfig.taskId)}/process`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            inputFileIds: readyIds,
            properties: parameters,
            output: outputFilename ? { filename: outputFilename } : undefined
          })
        }
      );

      let payload = null;
      try {
        payload = await res.json();
      } catch {
        payload = null;
      }

      isProcessing = false;
      if (res.ok && payload && payload.success && payload.data) {
        setProgress(100);
        setJobState("Completed", "is-completed");
        setStatus("Task completed successfully.", "success");
        renderResult(payload.data);
      } else {
        setProgress(0);
        setJobState("Failed", "is-failed");
        const serverMsg = payload?.error?.message || payload?.message;
        setStatus(serverMsg || `Task failed with status ${res.status}.`, "error");
        retryButton.hidden = false;
      }
    } catch {
      isProcessing = false;
      setProgress(0);
      setJobState("Failed", "is-failed");
      setStatus("Network error: unable to reach the FileFlow backend.", "error");
      retryButton.hidden = false;
    }
    updateProcessButtonState();
  }

  async function runExecutionDispatch() {
    if (executionMode === "chain") {
      await executeWorkflowChain();
    } else if (executionMode === "batch") {
      await executeBatchMode();
    } else {
      await executeTask();
    }
  }

  async function inspectUploadedFile(fileId, opts = {}) {
    if (!fileId || availabilityState !== "available" || !visualPreviewPanel) return;
    const q = new URLSearchParams();
    if (opts.sheet) q.set("sheet", opts.sheet);
    if (typeof opts.offset === "number") q.set("offset", String(opts.offset));
    q.set("limit", "50");

    try {
      const res = await fetch(`${apiBase}/api/files/${encodeURIComponent(fileId)}/inspect?${q.toString()}`);
      if (!res.ok) return;
      const json = await res.json();
      if (!json?.success || !json.data) return;
      inspectedFile = json.data;
      inspectOffset = opts.offset || 0;
      inspectSheet = json.data.activeSheet || null;
      if (json.data.kind === "pdf") {
        selectedPages = (json.data.pages || []).map((p) => p.pageNumber);
      }
      if (json.data.kind === "archive") {
        selectedArchiveEntries = new Set((json.data.entries || []).filter((e) => !e.isDir).map((e) => e.path));
      }
      renderVisualPreview();
    } catch {
      // ignore non-fatal inspection error
    }
  }

  function renderVisualPreview() {
    if (!visualPreviewPanel || !visualPreviewStage || !visualPreviewToolbar) return;
    if (!inspectedFile) {
      visualPreviewPanel.hidden = true;
      visualPreviewStage.replaceChildren();
      visualPreviewToolbar.replaceChildren();
      return;
    }
    visualPreviewPanel.hidden = false;
    visualPreviewToolbar.replaceChildren();
    visualPreviewStage.replaceChildren();

    const data = inspectedFile;
    if (data.kind === "pdf") {
      renderPdfPreview(data);
    } else if (data.kind === "image") {
      renderImagePreview(data);
    } else if (data.kind === "spreadsheet" || data.kind === "csv") {
      renderTabularPreview(data);
    } else if (data.kind === "archive") {
      renderArchivePreview(data);
    } else if (data.kind === "text") {
      renderTextPreview(data);
    } else if (data.kind === "word" || data.kind === "powerpoint") {
      renderDocumentPreview(data);
    } else {
      visualPreviewSubtitle.textContent = `${data.fileName} (${formatSize(data.sizeBytes)})`;
      const p = document.createElement("p");
      p.className = "preview-empty-note";
      p.textContent = "Binary file uploaded and verified. Configure your options on the right to process.";
      visualPreviewStage.append(p);
    }
  }

  function syncPagesToForm() {
    const pagesInput = document.getElementById("prop-pages");
    const orderInput = document.getElementById("prop-order");
    if (pagesInput && selectedPages.length > 0) {
      pagesInput.value = selectedPages.join(", ");
      onPropertyChanged();
    }
    if (orderInput && selectedPages.length > 0) {
      orderInput.value = selectedPages.join(", ");
      onPropertyChanged();
    }
  }

  function renderPdfPreview(data) {
    const pages = data.pages || [];
    visualPreviewSubtitle.textContent = `${data.fileName} · ${data.pageCount || pages.length} page(s) · Click pages to select`;

    const addBtn = (label, handler, active = false) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = `preview-tool-btn${active ? " is-active" : ""}`;
      b.textContent = label;
      b.addEventListener("click", handler);
      visualPreviewToolbar.append(b);
    };

    [1, 1.35, 1.75].forEach((z) => {
      addBtn(`${Math.round(z * 100)}%`, () => {
        pdfZoom = z;
        renderPdfPreview(data);
      }, pdfZoom === z);
    });
    addBtn("All", () => {
      selectedPages = pages.map((p) => p.pageNumber);
      syncPagesToForm();
      renderPdfPreview(data);
    });
    addBtn("Odd", () => {
      selectedPages = pages.map((p) => p.pageNumber).filter((n) => n % 2 === 1);
      syncPagesToForm();
      renderPdfPreview(data);
    });
    addBtn("Even", () => {
      selectedPages = pages.map((p) => p.pageNumber).filter((n) => n % 2 === 0);
      syncPagesToForm();
      renderPdfPreview(data);
    });
    addBtn("Reverse", () => {
      selectedPages = [...selectedPages].reverse();
      syncPagesToForm();
      renderPdfPreview(data);
    });

    const grid = document.createElement("div");
    grid.className = "pdf-thumb-grid";
    grid.style.setProperty("--pdf-thumb-min", `${Math.round(128 * pdfZoom)}px`);

    const orderedList = taskConfig?.taskId === "pdf.reorder_pages"
      ? selectedPages.map((num) => pages.find((p) => p.pageNumber === num)).filter(Boolean)
      : pages;

    orderedList.forEach((p, idx) => {
      const isSelected = selectedPages.includes(p.pageNumber);
      const card = document.createElement("div");
      card.className = `pdf-thumb-card${isSelected ? " is-selected" : ""}`;

      const img = document.createElement("img");
      img.src = `${apiBase}${p.thumbnailUrl}?width=${Math.round(240 * pdfZoom)}`;
      img.alt = `Page ${p.pageNumber}`;
      img.loading = "lazy";

      const footer = document.createElement("div");
      footer.className = "pdf-thumb-footer";
      const label = document.createElement("span");
      label.textContent = `Page ${p.pageNumber}`;
      footer.append(label);

      if (taskConfig?.taskId === "pdf.reorder_pages") {
        const moveWrap = document.createElement("div");
        moveWrap.className = "pdf-reorder-btns";
        const leftBtn = document.createElement("button");
        leftBtn.type = "button";
        leftBtn.textContent = "←";
        leftBtn.disabled = idx === 0;
        leftBtn.addEventListener("click", (e) => {
          e.stopPropagation();
          if (idx > 0) {
            [selectedPages[idx - 1], selectedPages[idx]] = [selectedPages[idx], selectedPages[idx - 1]];
            syncPagesToForm();
            renderPdfPreview(data);
          }
        });
        const rightBtn = document.createElement("button");
        rightBtn.type = "button";
        rightBtn.textContent = "→";
        rightBtn.disabled = idx === orderedList.length - 1;
        rightBtn.addEventListener("click", (e) => {
          e.stopPropagation();
          if (idx < orderedList.length - 1) {
            [selectedPages[idx], selectedPages[idx + 1]] = [selectedPages[idx + 1], selectedPages[idx]];
            syncPagesToForm();
            renderPdfPreview(data);
          }
        });
        moveWrap.append(leftBtn, rightBtn);
        footer.append(moveWrap);
      }

      card.addEventListener("click", () => {
        if (taskConfig?.taskId === "pdf.reorder_pages") return;
        if (selectedPages.includes(p.pageNumber)) {
          selectedPages = selectedPages.filter((n) => n !== p.pageNumber);
        } else {
          selectedPages = [...selectedPages, p.pageNumber].sort((a, b) => a - b);
        }
        syncPagesToForm();
        renderPdfPreview(data);
      });

      card.append(img, footer);
      grid.append(card);
    });

    visualPreviewStage.append(grid);
  }

  function updateImageCropOverlay() {
    const box = document.getElementById("visual-crop-box");
    const img = document.getElementById("visual-preview-image");
    if (!box || !img || !inspectedFile?.width || !inspectedFile?.height) return;
    const x = Math.max(0, Number(document.getElementById("prop-x")?.value || 0));
    const y = Math.max(0, Number(document.getElementById("prop-y")?.value || 0));
    const w = Math.max(1, Number(document.getElementById("prop-width")?.value || inspectedFile.width));
    const h = Math.max(1, Number(document.getElementById("prop-height")?.value || inspectedFile.height));
    box.style.left = `${Math.min(100, (x / inspectedFile.width) * 100)}%`;
    box.style.top = `${Math.min(100, (y / inspectedFile.height) * 100)}%`;
    box.style.width = `${Math.min(100, (w / inspectedFile.width) * 100)}%`;
    box.style.height = `${Math.min(100, (h / inspectedFile.height) * 100)}%`;
  }

  function renderImagePreview(data) {
    visualPreviewSubtitle.textContent = `${data.fileName} · ${data.width} × ${data.height} px`;

    if (taskConfig?.taskId === "image.resize") {
      const lockBtn = document.createElement("button");
      lockBtn.type = "button";
      lockBtn.className = `preview-tool-btn${aspectRatioLocked ? " is-active" : ""}`;
      lockBtn.textContent = aspectRatioLocked ? "Aspect lock: ON" : "Aspect lock: OFF";
      lockBtn.addEventListener("click", () => {
        aspectRatioLocked = !aspectRatioLocked;
        renderImagePreview(data);
      });
      visualPreviewToolbar.append(lockBtn);
    } else if (taskConfig?.taskId === "image.crop") {
      const applyCropPreset = (x, y, w, h) => {
        setFieldValue("x", Math.round(x));
        setFieldValue("y", Math.round(y));
        setFieldValue("width", Math.max(1, Math.round(w)));
        setFieldValue("height", Math.max(1, Math.round(h)));
        onPropertyChanged();
      };
      [
        ["Full", () => applyCropPreset(0, 0, data.width, data.height)],
        ["1:1 Square", () => {
          const s = Math.min(data.width, data.height);
          applyCropPreset((data.width - s) / 2, (data.height - s) / 2, s, s);
        }],
        ["16:9", () => {
          const w = data.width;
          const h = Math.min(data.height, Math.round((w * 9) / 16));
          applyCropPreset(0, (data.height - h) / 2, w, h);
        }],
        ["Center 50%", () => applyCropPreset(data.width * 0.25, data.height * 0.25, data.width * 0.5, data.height * 0.5)]
      ].forEach(([label, fn]) => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "preview-tool-btn";
        b.textContent = label;
        b.addEventListener("click", fn);
        visualPreviewToolbar.append(b);
      });
    }

    const wrap = document.createElement("div");
    wrap.className = "image-preview-frame";
    const img = document.createElement("img");
    img.id = "visual-preview-image";
    img.src = `${apiBase}${data.previewUrl}`;
    img.alt = data.fileName;
    wrap.append(img);

    if (taskConfig?.taskId === "image.crop") {
      const box = document.createElement("div");
      box.id = "visual-crop-box";
      box.className = "visual-crop-box";
      wrap.append(box);
      setTimeout(updateImageCropOverlay, 0);
    }

    visualPreviewStage.append(wrap);
  }

  function renderTabularPreview(data) {
    const sheets = data.worksheets || [];
    const totalRows = data.totalRows ?? (data.rows || []).length;
    visualPreviewSubtitle.textContent = `${data.fileName} · ${totalRows} data row(s) · ${data.totalColumns ?? data.columns.length} column(s) · Click a column header to select`;

    if (sheets.length > 1) {
      sheets.forEach((ws) => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = `preview-tool-btn${ws.name === data.activeSheet ? " is-active" : ""}`;
        b.textContent = ws.name;
        b.addEventListener("click", () => {
          setFieldValue("sheet", ws.name);
          onPropertyChanged();
          inspectUploadedFile(data.fileId, { sheet: ws.name, offset: 0 });
        });
        visualPreviewToolbar.append(b);
      });
    }

    if (totalRows > 50) {
      const prevBtn = document.createElement("button");
      prevBtn.type = "button";
      prevBtn.className = "preview-tool-btn";
      prevBtn.textContent = "Prev 50";
      prevBtn.disabled = inspectOffset === 0;
      prevBtn.addEventListener("click", () => {
        inspectUploadedFile(data.fileId, { sheet: data.activeSheet, offset: Math.max(0, inspectOffset - 50) });
      });
      const nextBtn = document.createElement("button");
      nextBtn.type = "button";
      nextBtn.className = "preview-tool-btn";
      nextBtn.textContent = "Next 50";
      nextBtn.disabled = inspectOffset + 50 >= totalRows;
      nextBtn.addEventListener("click", () => {
        inspectUploadedFile(data.fileId, { sheet: data.activeSheet, offset: inspectOffset + 50 });
      });
      visualPreviewToolbar.append(prevBtn, nextBtn);
    }

    const tableWrap = document.createElement("div");
    tableWrap.className = "tabular-preview-scroll";
    const table = document.createElement("table");
    table.className = "tabular-preview-table";

    const thead = document.createElement("thead");
    const trHead = document.createElement("tr");
    (data.columns || []).forEach((colName) => {
      const th = document.createElement("th");
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "col-select-btn";
      btn.textContent = colName;
      btn.title = `Select column "${colName}"`;
      btn.addEventListener("click", () => {
        const singleCol = document.getElementById("prop-column");
        const multiCols = document.getElementById("prop-columns") || document.getElementById("prop-match_columns");
        if (singleCol) {
          singleCol.value = colName;
          onPropertyChanged();
        } else if (multiCols) {
          const existing = multiCols.value.split(",").map((s) => s.trim()).filter(Boolean);
          if (!existing.includes(colName)) existing.push(colName);
          multiCols.value = existing.join(", ");
          onPropertyChanged();
        }
      });
      th.append(btn);
      trHead.append(th);
    });
    thead.append(trHead);
    table.append(thead);

    const tbody = document.createElement("tbody");
    (data.rows || []).forEach((row) => {
      const tr = document.createElement("tr");
      row.forEach((cell) => {
        const td = document.createElement("td");
        td.textContent = cell == null ? "" : String(cell);
        tr.append(td);
      });
      tbody.append(tr);
    });
    table.append(tbody);
    tableWrap.append(table);
    visualPreviewStage.append(tableWrap);
  }

  function renderArchivePreview(data) {
    const entries = data.entries || [];
    visualPreviewSubtitle.textContent = `${data.fileName} · ${data.entryCount ?? entries.length} archive entries`;
    const list = document.createElement("ul");
    list.className = "archive-tree-list";
    const isExtractor = taskConfig?.taskId === "archive.zip_extractor";

    entries.forEach((entry) => {
      const li = document.createElement("li");
      li.className = "archive-tree-row";
      if (isExtractor && !entry.isDir) {
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = selectedArchiveEntries.has(entry.path);
        cb.addEventListener("change", () => {
          if (cb.checked) selectedArchiveEntries.add(entry.path);
          else selectedArchiveEntries.delete(entry.path);
          const input = document.getElementById("prop-selected_entries");
          if (input) {
            input.value = Array.from(selectedArchiveEntries).join(", ");
            onPropertyChanged();
          }
        });
        li.append(cb);
      }
      const pathEl = document.createElement("span");
      pathEl.className = "archive-entry-path";
      pathEl.textContent = entry.path;
      const sizeEl = document.createElement("span");
      sizeEl.className = "archive-entry-size";
      sizeEl.textContent = entry.isDir ? "Folder" : formatSize(entry.sizeBytes);
      li.append(pathEl, sizeEl);
      list.append(li);
    });
    visualPreviewStage.append(list);
  }

  function renderTextPreview(data) {
    const total = data.lineCount ?? 0;
    visualPreviewSubtitle.textContent = `${data.fileName} · ${total} line(s)`;
    if (total > 50) {
      const prevBtn = document.createElement("button");
      prevBtn.type = "button";
      prevBtn.className = "preview-tool-btn";
      prevBtn.textContent = "Prev 50 lines";
      prevBtn.disabled = inspectOffset === 0;
      prevBtn.addEventListener("click", () => {
        inspectUploadedFile(data.fileId, { offset: Math.max(0, inspectOffset - 50) });
      });
      const nextBtn = document.createElement("button");
      nextBtn.type = "button";
      nextBtn.className = "preview-tool-btn";
      nextBtn.textContent = "Next 50 lines";
      nextBtn.disabled = inspectOffset + 50 >= total;
      nextBtn.addEventListener("click", () => {
        inspectUploadedFile(data.fileId, { offset: inspectOffset + 50 });
      });
      visualPreviewToolbar.append(prevBtn, nextBtn);
    }

    const box = document.createElement("div");
    box.className = "text-lines-preview";
    (data.lines || []).forEach((item) => {
      const row = document.createElement("div");
      row.className = "text-line-row";
      const ln = document.createElement("span");
      ln.className = "text-line-num";
      ln.textContent = String(item.lineNumber);
      const txt = document.createElement("code");
      txt.textContent = item.text;
      row.append(ln, txt);
      box.append(row);
    });
    visualPreviewStage.append(box);
  }

  function renderDocumentPreview(data) {
    if (data.kind === "word") {
      visualPreviewSubtitle.textContent = `${data.fileName} · ${data.paragraphCount ?? 0} paragraph(s)`;
      const wrap = document.createElement("div");
      wrap.className = "doc-preview-cards";
      (data.paragraphs || []).slice(0, 30).forEach((text, i) => {
        const card = document.createElement("div");
        card.className = "doc-preview-para";
        card.textContent = `${i + 1}. ${text}`;
        wrap.append(card);
      });
      visualPreviewStage.append(wrap);
    } else {
      visualPreviewSubtitle.textContent = `${data.fileName} · ${data.slideCount ?? 0} slide(s)`;
      const wrap = document.createElement("div");
      wrap.className = "doc-preview-cards";
      (data.slides || []).forEach((s) => {
        const card = document.createElement("div");
        card.className = "doc-slide-card";
        const title = document.createElement("strong");
        title.textContent = `Slide ${s.slideNumber}: ${s.title}`;
        const snip = document.createElement("p");
        snip.textContent = s.snippet;
        card.append(title, snip);
        wrap.append(card);
      });
      visualPreviewStage.append(wrap);
    }
  }

  function setExecutionMode(mode) {
    executionMode = mode;
    if (modeSingleBtn) modeSingleBtn.classList.toggle("is-active", mode === "single");
    if (modeChainBtn) modeChainBtn.classList.toggle("is-active", mode === "chain");
    if (modeBatchBtn) modeBatchBtn.classList.toggle("is-active", mode === "batch");
    if (chainBuilder) chainBuilder.hidden = mode !== "chain";
    if (batchOptions) batchOptions.hidden = mode !== "batch";
    if (taskConfig) {
      fileInput.multiple = mode === "batch" || Boolean(taskConfig.batchSupport || taskConfig.supportsMultipleInputs);
    }
    if (mode === "chain" && chainSteps.length === 0 && taskConfig) {
      chainSteps.push({
        id: nextChainStepId += 1,
        taskId: taskConfig.taskId,
        name: taskConfig.name,
        properties: collectAndValidateParameters(false) || {}
      });
      renderChainSteps();
    }
    updateProcessButtonText();
  }

  function updateProcessButtonText() {
    if (isProcessing || availabilityState !== "available") return;
    if (executionMode === "chain") {
      processButton.textContent = `Run chain (${chainSteps.length} step${chainSteps.length === 1 ? "" : "s"})`;
    } else if (executionMode === "batch") {
      const readyCount = selectedFiles.filter((f) => f.fileId && !f.error).length;
      processButton.textContent = `Run batch (${readyCount} file${readyCount === 1 ? "" : "s"})`;
    } else {
      processButton.textContent = `Run task (₹${taskConfig?.priceInr || 10})`;
    }
  }

  function populateChainTasks() {
    if (!chainTaskSelect || !window.FileFlowCatalog) return;
    chainTaskSelect.replaceChildren();
    window.FileFlowCatalog.categories.forEach((cat) => {
      const group = document.createElement("optgroup");
      group.label = cat.name;
      cat.tasks.forEach((t) => {
        if (t.id === "spreadsheet.calculator") return;
        const opt = document.createElement("option");
        opt.value = t.id;
        opt.textContent = t.name;
        if (taskConfig && t.id === taskConfig.taskId) opt.selected = true;
        group.append(opt);
      });
      if (group.children.length > 0) chainTaskSelect.append(group);
    });
  }

  function renderChainSteps() {
    if (!chainStepsList) return;
    chainStepsList.replaceChildren();
    chainSteps.forEach((step, idx) => {
      const li = document.createElement("li");
      li.className = "chain-step-item";
      const label = document.createElement("span");
      label.textContent = `${idx + 1}. ${step.name} (${step.taskId})`;
      const actions = document.createElement("div");
      actions.className = "chain-step-actions";
      if (idx === 0) {
        const syncBtn = document.createElement("button");
        syncBtn.type = "button";
        syncBtn.className = "preview-tool-btn";
        syncBtn.textContent = "Use current panel settings";
        syncBtn.addEventListener("click", () => {
          step.properties = collectAndValidateParameters(false) || {};
          setStatus(`Synced panel settings into step ${idx + 1}.`, "info");
        });
        actions.append(syncBtn);
      }
      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "preview-tool-btn";
      delBtn.textContent = "Remove";
      delBtn.disabled = chainSteps.length <= 1;
      delBtn.addEventListener("click", () => {
        chainSteps = chainSteps.filter((s) => s.id !== step.id);
        renderChainSteps();
        updateProcessButtonText();
      });
      actions.append(delBtn);
      li.append(label, actions);
      chainStepsList.append(li);
    });
  }

  async function executeWorkflowChain() {
    if (!taskConfig || isProcessing || availabilityState !== "available") return;
    const readyIds = selectedFiles.filter((f) => f.fileId && !f.error).map((f) => f.fileId);
    if (readyIds.length === 0) {
      setStatus("Upload at least one file before running a chain.", "error");
      return;
    }
    if (chainSteps[0] && chainSteps[0].taskId === taskConfig.taskId) {
      const props = collectAndValidateParameters(true);
      if (!props) return;
      chainSteps[0].properties = props;
    }

    isProcessing = true;
    resultPanel.hidden = true;
    progressWrap.hidden = false;
    setProgress(30);
    setJobState("Processing chain", "is-processing");
    setStatus(`Executing ${chainSteps.length}-step operation chain…`, "info");
    updateProcessButtonState();

    try {
      const res = await fetch(`${apiBase}/api/workflows/execute`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          inputFileIds: readyIds,
          steps: chainSteps.map((s) => ({ taskId: s.taskId, properties: s.properties || {} }))
        })
      });
      const payload = await res.json().catch(() => null);
      isProcessing = false;
      if (res.ok && payload?.success && payload.data) {
        setProgress(100);
        setJobState("Completed", "is-completed");
        setStatus("Operation chain completed successfully.", "success");
        renderResult(payload.data);
      } else {
        setProgress(0);
        setJobState("Failed", "is-failed");
        setStatus(payload?.error?.message || `Chain failed (${res.status}).`, "error");
      }
    } catch {
      isProcessing = false;
      setProgress(0);
      setJobState("Failed", "is-failed");
      setStatus("Network error while executing operation chain.", "error");
    }
    updateProcessButtonState();
  }

  async function executeBatchMode() {
    if (!taskConfig || isProcessing || availabilityState !== "available") return;
    const readyIds = selectedFiles.filter((f) => f.fileId && !f.error).map((f) => f.fileId);
    if (readyIds.length === 0) {
      setStatus("Upload one or more files to run batch processing.", "error");
      return;
    }
    const parameters = collectAndValidateParameters(true);
    if (!parameters) {
      setStatus("Please fix the highlighted options before running batch mode.", "error");
      return;
    }

    isProcessing = true;
    resultPanel.hidden = true;
    if (batchResultsWrap) {
      batchResultsWrap.hidden = true;
      batchResultsWrap.replaceChildren();
    }
    progressWrap.hidden = false;
    setProgress(25);
    setJobState("Running batch", "is-processing");
    setStatus(`Processing ${readyIds.length} files in batch…`, "info");
    updateProcessButtonState();

    try {
      const res = await fetch(`${apiBase}/api/tasks/${encodeURIComponent(taskConfig.taskId)}/batch`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          items: readyIds.map((fileId) => ({ fileId })),
          sharedProperties: parameters,
          bundleZip: Boolean(batchBundleZip?.checked)
        })
      });
      const payload = await res.json().catch(() => null);
      isProcessing = false;
      if (res.ok && payload?.success && payload.data) {
        const d = payload.data;
        setProgress(100);
        setJobState(d.failedCount > 0 ? "Completed with errors" : "Completed", d.failedCount > 0 ? "is-failed" : "is-completed");
        setStatus(`Batch finished: ${d.succeededCount} succeeded, ${d.failedCount} failed.`, d.failedCount > 0 ? "warning" : "success");
        if (batchResultsWrap) {
          batchResultsWrap.hidden = false;
          d.results.forEach((item) => {
            const row = document.createElement("div");
            row.className = `batch-result-row ${item.status === "completed" ? "is-ok" : "is-err"}`;
            const name = document.createElement("span");
            name.textContent = `${item.fileName} — ${item.status}`;
            row.append(name);
            if (item.downloadUrl) {
              const a = document.createElement("a");
              a.className = "download-button";
              a.href = `${apiBase}${item.downloadUrl}`;
              a.textContent = "Download";
              row.append(a);
            } else if (item.error) {
              const err = document.createElement("span");
              err.className = "batch-err-msg";
              err.textContent = item.error;
              row.append(err);
            }
            batchResultsWrap.append(row);
          });
          if (d.bundleDownloadUrl) {
            const zipBtn = document.createElement("a");
            zipBtn.className = "button-primary batch-zip-download";
            zipBtn.href = `${apiBase}${d.bundleDownloadUrl}`;
            zipBtn.textContent = "Download all as ZIP";
            batchResultsWrap.append(zipBtn);
          }
        }
      } else {
        setProgress(0);
        setJobState("Failed", "is-failed");
        setStatus(payload?.error?.message || `Batch failed (${res.status}).`, "error");
      }
    } catch {
      isProcessing = false;
      setProgress(0);
      setJobState("Failed", "is-failed");
      setStatus("Network error while running batch.", "error");
    }
    updateProcessButtonState();
  }

  function resetAllSettings() {
    if (!taskConfig) return;
    renderPropertiesPanel(taskConfig);
    setStatus("Settings reset to defaults.", "info");
    scheduleServerValidation();
  }

  async function init() {
    setupMobileNav();

    if (!taskId) {
      showNotFound("No task ID was provided in the URL.");
      return;
    }

    if (taskId === "spreadsheet.calculator") {
      window.location.replace("spreadsheet-calculator.html");
      return;
    }

    const result = await probeConfiguration(taskId);
    if (result && result.notFound) {
      showNotFound(`Task "${taskId}" is not registered on the FileFlow backend.`);
      return;
    } else if (result && result.config) {
      apiBase = result.base;
      taskConfig = result.config;
      maxFileSizeBytes = taskConfig.maxFileSizeBytes || null;
      availabilityState = taskConfig.workflowCompatible === false ? "api_pending" : "available";
    } else {
      const catalogMatch = window.FileFlowCatalog ? window.FileFlowCatalog.findTask(taskId) : null;
      if (!catalogMatch) {
        showNotFound(`Task "${taskId}" was not found in the FileFlow catalogue.`);
        return;
      }
      apiBase = "";
      taskConfig = buildFallbackConfig(catalogMatch);
      availabilityState = "offline";
    }

    renderTaskHeader(taskConfig);
    configureUploadSection(taskConfig);
    renderPropertiesPanel(taskConfig);
    setJobState(availabilityState === "available" ? "Queued" : "", "is-queued");
    updateProcessButtonState();

    if (availabilityState === "api_pending") {
      setStatus(
        "This task is currently marked as API Pending / Unavailable in this runtime environment and cannot be executed yet.",
        "warning"
      );
    } else if (availabilityState === "offline") {
      setStatus(
        "Backend server is offline. Start the FileFlow backend server to upload files and run this task.",
        "warning"
      );
    }

    dropzone.addEventListener("click", () => fileInput.click());
    dropzone.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        fileInput.click();
      }
    });
    ["dragenter", "dragover"].forEach((name) => {
      dropzone.addEventListener(name, (event) => {
        event.preventDefault();
        dropzone.classList.add("is-dragging");
      });
    });
    ["dragleave", "drop"].forEach((name) => {
      dropzone.addEventListener(name, (event) => {
        event.preventDefault();
        dropzone.classList.remove("is-dragging");
      });
    });
    dropzone.addEventListener("drop", (event) => {
      if (event.dataTransfer?.files) addFiles(event.dataTransfer.files);
    });
    fileInput.addEventListener("change", () => {
      addFiles(fileInput.files || []);
      fileInput.value = "";
    });
    replaceFileBtn.addEventListener("click", () => fileInput.click());
    fileListEl.addEventListener("click", (event) => {
      const btn = event.target.closest(".remove-button");
      if (!btn) return;
      selectedFiles = selectedFiles.filter((entry) => String(entry.id) !== btn.dataset.fileId);
      if (selectedFiles.length === 0) detectedColumns = [];
      setFileMessage("");
      renderSelectedFiles();
      scheduleServerValidation();
    });

    resetSettingsBtn.addEventListener("click", resetAllSettings);
    panelResetBtn.addEventListener("click", resetAllSettings);
    if (panelUndoBtn) panelUndoBtn.addEventListener("click", undoLastChange);
    if (presetSaveBtn) {
      presetSaveBtn.addEventListener("click", () => {
        const name = window.prompt("Preset name:");
        if (!name || !name.trim()) return;
        const list = readPresets();
        list.push({ name: name.trim(), values: snapshotFormValues() });
        writePresets(list);
        initPresetsUi();
        setStatus(`Saved preset "${name.trim()}".`, "success");
      });
    }
    if (presetSelect) {
      presetSelect.addEventListener("change", () => {
        const idx = presetSelect.value;
        if (idx === "") {
          if (presetDeleteBtn) presetDeleteBtn.hidden = true;
          return;
        }
        const list = readPresets();
        const chosen = list[Number(idx)];
        if (chosen) {
          restoreFormValues(chosen.values);
          if (presetDeleteBtn) presetDeleteBtn.hidden = false;
          setStatus(`Applied preset "${chosen.name}".`, "info");
        }
      });
    }
    if (presetDeleteBtn) {
      presetDeleteBtn.addEventListener("click", () => {
        const idx = Number(presetSelect?.value);
        const list = readPresets();
        if (!Number.isInteger(idx) || idx < 0 || idx >= list.length) return;
        const removed = list.splice(idx, 1);
        writePresets(list);
        initPresetsUi();
        setStatus(`Deleted preset "${removed[0]?.name || ""}".`, "info");
      });
    }
    if (modeSingleBtn) modeSingleBtn.addEventListener("click", () => setExecutionMode("single"));
    if (modeChainBtn) modeChainBtn.addEventListener("click", () => setExecutionMode("chain"));
    if (modeBatchBtn) modeBatchBtn.addEventListener("click", () => setExecutionMode("batch"));
    populateChainTasks();
    if (chainAddBtn && chainTaskSelect) {
      chainAddBtn.addEventListener("click", () => {
        if (chainSteps.length >= 10) return;
        const tid = chainTaskSelect.value;
        const found = window.FileFlowCatalog ? window.FileFlowCatalog.findTask(tid) : null;
        chainSteps.push({
          id: nextChainStepId += 1,
          taskId: tid,
          name: found ? found.name : tid,
          properties: {}
        });
        renderChainSteps();
        updateProcessButtonText();
      });
    }
    processButton.addEventListener("click", runExecutionDispatch);
    retryButton.addEventListener("click", runExecutionDispatch);
    processAgainBtn.addEventListener("click", runExecutionDispatch);
    changeSettingsBtn.addEventListener("click", () => {
      if (propertiesCollapse) propertiesCollapse.open = true;
      propertiesPanel.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  }

  init();
})();
