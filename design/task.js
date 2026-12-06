(() => {
  const MAX_LOCAL_PREVIEW_BYTES = 512 * 1024;
  const params = new URLSearchParams(window.location.search);
  const taskId = (params.get("id") || "").trim();

  const mobileNavToggle = document.getElementById("mobile-nav-toggle");
  const mobileMenu = document.getElementById("mobile-menu");
  const mobileMenuClose = document.getElementById("mobile-menu-close");

  const breadcrumbCurrent = document.getElementById("breadcrumb-current");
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
  const selectedFilesWrap = document.getElementById("selected-files");
  const fileCountEl = document.getElementById("file-count");
  const fileListEl = document.getElementById("file-list");
  const fileMessageEl = document.getElementById("file-message");

  const propertiesPanel = document.getElementById("properties-panel");
  const propertiesForm = document.getElementById("properties-form");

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
  const retentionNoteEl = document.getElementById("retention-note");

  let apiBase = "";
  let taskConfig = null;
  let maxFileSizeBytes = null;
  let availabilityState = "checking"; // "available" | "api_pending" | "offline"
  let selectedFiles = [];
  let nextFileId = 0;
  let isProcessing = false;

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

  function setFileMessage(message, isError = false) {
    fileMessageEl.textContent = message || "";
    fileMessageEl.classList.toggle("is-error", isError);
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
    const hasEnoughFiles = selectedFiles.length >= minFiles;
    const canExecute = availabilityState === "available" && hasEnoughFiles && !isProcessing;
    processButton.disabled = !canExecute;
    if (availabilityState === "api_pending") {
      processButton.textContent = "API Pending — Unavailable";
    } else if (availabilityState === "offline") {
      processButton.textContent = "Backend Offline";
    } else if (isProcessing) {
      processButton.textContent = "Processing…";
    } else {
      processButton.textContent = "Run task (₹10)";
    }
  }

  async function probeBackend() {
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
        const res = await fetch(`${base}/api/tasks`, { method: "GET" });
        if (!res.ok) continue;
        const json = await res.json();
        if (json && json.success && json.data && Array.isArray(json.data.tasks)) {
          return { base, tasks: json.data.tasks };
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
      displayName: task.name,
      category: category.id,
      description: task.desc,
      supportedInputFormats: [],
      inputFiles: { minFiles: 1, maxFiles: 1, optionalFiles: 0 },
      parameters: [],
      defaultConfiguration: {},
      supportedOutputFormats: [],
      outputDescription: "Processed file output",
      supportsMultipleInputs: false,
      workflowCompatible: true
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
    document.title = `${config.displayName} — FileFlow`;
    breadcrumbCurrent.textContent = config.displayName;
    taskCategoryPill.textContent = config.category.toUpperCase();
    taskPricePill.textContent = "₹10 per task";
    taskTitleEl.textContent = config.displayName;
    taskDescEl.textContent = config.description || "Run this file task in FileFlow.";

    const inputs = config.supportedInputFormats && config.supportedInputFormats.length
      ? config.supportedInputFormats.map((f) => f.toUpperCase()).join(", ")
      : "Any supported file";
    const outputs = config.supportedOutputFormats && config.supportedOutputFormats.length
      ? config.supportedOutputFormats.map((f) => f.toUpperCase()).join(", ")
      : "Original / extracted files";
    const minF = config.inputFiles?.minFiles ?? 1;
    const maxF = config.inputFiles?.maxFiles ?? 1;
    const fileRule = maxF > 1
      ? `${minF} to ${maxF} files (multiple allowed)`
      : "Single file";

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
    fileInput.multiple = Boolean(config.supportsMultipleInputs || maxF > 1);
    if (config.supportedInputFormats && config.supportedInputFormats.length) {
      fileInput.accept = config.supportedInputFormats.map((ext) => `.${ext}`).join(",");
    } else {
      fileInput.removeAttribute("accept");
    }

    uploadDropTitle.textContent = fileInput.multiple ? "Drop your files here" : "Drop your file here";
    uploadDropSubtitle.textContent = fileInput.multiple
      ? `Select ${minF} to ${maxF} files from your device.`
      : "Select a file from your device.";
    uploadHelperText.textContent = config.supportedInputFormats && config.supportedInputFormats.length
      ? `Accepted formats: ${config.supportedInputFormats.map((f) => f.toUpperCase()).join(", ")}.`
      : "Select files to include in the archive.";

    if (typeof maxFileSizeBytes === "number" && maxFileSizeBytes > 0) {
      uploadLimitBadge.hidden = false;
      uploadLimitBadge.textContent = `Max ${formatSize(maxFileSizeBytes)} per file`;
    } else {
      uploadLimitBadge.hidden = true;
    }
  }

  function renderPropertiesPanel(config) {
    const fields = Array.isArray(config.parameters) ? config.parameters : [];
    if (fields.length === 0) {
      propertiesPanel.hidden = true;
      taskWorkspaceGrid.classList.add("is-no-options");
      propertiesForm.replaceChildren();
      return;
    }

    propertiesPanel.hidden = false;
    taskWorkspaceGrid.classList.remove("is-no-options");
    propertiesForm.replaceChildren();

    fields.forEach((field) => {
      const wrapper = document.createElement("div");
      wrapper.className = "prop-field";

      const fieldId = `prop-${field.name}`;
      const label = document.createElement("label");
      label.setAttribute("for", fieldId);
      label.textContent = field.name.replace(/_/g, " ");
      if (field.required) {
        const req = document.createElement("span");
        req.className = "prop-required";
        req.textContent = "*";
        req.setAttribute("aria-hidden", "true");
        label.append(req);
      }

      let control;
      const defaultVal = field.defaultValue !== undefined
        ? field.defaultValue
        : config.defaultConfiguration?.[field.name];

      if (Array.isArray(field.allowedValues) && field.allowedValues.length > 0) {
        control = document.createElement("select");
        control.id = fieldId;
        control.name = field.name;
        if (!field.required) {
          const emptyOpt = document.createElement("option");
          emptyOpt.value = "";
          emptyOpt.textContent = "Default";
          control.append(emptyOpt);
        }
        field.allowedValues.forEach((val) => {
          const opt = document.createElement("option");
          opt.value = val;
          opt.textContent = val;
          if (defaultVal !== undefined && String(defaultVal) === String(val)) {
            opt.selected = true;
          }
          control.append(opt);
        });
        wrapper.append(label, control);
      } else if (field.kind === "boolean") {
        const row = document.createElement("div");
        row.className = "prop-checkbox-row";
        control = document.createElement("input");
        control.type = "checkbox";
        control.id = fieldId;
        control.name = field.name;
        control.checked = Boolean(defaultVal);
        row.append(control, label);
        wrapper.append(row);
      } else if (field.kind === "integer") {
        control = document.createElement("input");
        control.type = "number";
        control.step = "1";
        control.id = fieldId;
        control.name = field.name;
        if (defaultVal !== undefined && defaultVal !== null) {
          control.value = String(defaultVal);
        }
        wrapper.append(label, control);
      } else if (field.kind === "object<string, string>") {
        control = document.createElement("textarea");
        control.rows = 3;
        control.id = fieldId;
        control.name = field.name;
        control.placeholder = "old_name.txt -> new_name.txt";
        wrapper.append(label, control);
      } else {
        control = document.createElement("input");
        control.type = "text";
        control.id = fieldId;
        control.name = field.name;
        if (field.kind === "integer[]") {
          control.placeholder = "e.g. 1, 2, 3";
        } else if (field.kind === "array<[integer, integer]>") {
          control.placeholder = "e.g. 1-2, 3-4";
        } else if (field.kind === "array<string|integer>") {
          control.placeholder = "e.g. First, Last";
        }
        if (defaultVal !== undefined && defaultVal !== null) {
          control.value = Array.isArray(defaultVal) ? defaultVal.join(", ") : String(defaultVal);
        }
        wrapper.append(label, control);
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

      propertiesForm.append(wrapper);
    });
  }

  function collectAndValidateParameters() {
    const fields = Array.isArray(taskConfig?.parameters) ? taskConfig.parameters : [];
    const payload = {};
    let hasErrors = false;

    for (const field of fields) {
      const control = document.getElementById(`prop-${field.name}`);
      const errorEl = document.getElementById(`prop-${field.name}-error`);
      if (!control || !errorEl) continue;
      errorEl.hidden = true;
      errorEl.textContent = "";

      if (field.kind === "boolean") {
        payload[field.name] = Boolean(control.checked);
        continue;
      }

      const raw = (control.value || "").trim();
      if (!raw) {
        if (field.required) {
          errorEl.textContent = `${field.name.replace(/_/g, " ")} is required.`;
          errorEl.hidden = false;
          hasErrors = true;
        }
        continue;
      }

      if (field.kind === "integer") {
        const parsed = Number(raw);
        if (!Number.isInteger(parsed)) {
          errorEl.textContent = "Must be a whole number.";
          errorEl.hidden = false;
          hasErrors = true;
          continue;
        }
        payload[field.name] = parsed;
      } else if (field.kind === "integer[]") {
        const parts = raw.split(",").map((s) => s.trim()).filter(Boolean);
        const nums = parts.map((p) => Number(p));
        if (nums.length === 0 || nums.some((n) => !Number.isInteger(n) || n < 1)) {
          errorEl.textContent = "Enter comma-separated positive page numbers (e.g. 1, 2).";
          errorEl.hidden = false;
          hasErrors = true;
          continue;
        }
        payload[field.name] = nums;
      } else if (field.kind === "array<string|integer>") {
        const items = raw.split(",").map((s) => s.trim()).filter(Boolean).map((item) => {
          return /^\d+$/.test(item) ? Number(item) : item;
        });
        if (items.length === 0) {
          errorEl.textContent = "Enter at least one column name or 1-based index.";
          errorEl.hidden = false;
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
          errorEl.textContent = "Enter ranges like 1-2, 3-4.";
          errorEl.hidden = false;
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
          errorEl.textContent = "Enter one 'old -> new' mapping per line or a JSON object.";
          errorEl.hidden = false;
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

  function renderSelectedFiles() {
    fileListEl.replaceChildren();
    if (selectedFiles.length === 0) {
      selectedFilesWrap.hidden = true;
      fileCountEl.textContent = "0 files";
      updateProcessButtonState();
      return;
    }

    selectedFilesWrap.hidden = false;
    fileCountEl.textContent = `${selectedFiles.length} file${selectedFiles.length === 1 ? "" : "s"}`;

    selectedFiles.forEach((entry) => {
      const li = document.createElement("li");
      li.className = "file-row";

      const meta = document.createElement("div");
      meta.className = "file-meta";
      const nameEl = document.createElement("span");
      nameEl.className = "file-name";
      nameEl.textContent = entry.file.name;
      const sizeEl = document.createElement("span");
      sizeEl.className = "file-size";
      sizeEl.textContent = formatSize(entry.file.size);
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
    const allowed = new Set((taskConfig.supportedInputFormats || []).map((f) => f.toLowerCase()));
    const maxF = taskConfig.inputFiles?.maxFiles ?? 1;
    const allowMultiple = Boolean(taskConfig.supportsMultipleInputs || maxF > 1);
    const errors = [];

    if (!allowMultiple) {
      selectedFiles = [];
    }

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
      selectedFiles.push({ id: nextFileId += 1, file });
    }

    if (errors.length > 0) {
      setFileMessage(errors[0], true);
    } else if (selectedFiles.length > 0) {
      setFileMessage(`${selectedFiles.length} file${selectedFiles.length === 1 ? "" : "s"} ready.`, false);
    }
    renderSelectedFiles();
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

  function executeTask() {
    if (!taskConfig || isProcessing || availabilityState !== "available") return;
    const minFiles = taskConfig.inputFiles?.minFiles ?? 1;
    if (selectedFiles.length < minFiles) {
      setStatus(`Please select at least ${minFiles} file${minFiles === 1 ? "" : "s"}.`, "error");
      return;
    }

    const parameters = collectAndValidateParameters();
    if (!parameters) {
      setStatus("Please fix the highlighted options before running this task.", "error");
      return;
    }

    isProcessing = true;
    retryButton.hidden = true;
    resultPanel.hidden = true;
    progressWrap.hidden = false;
    setProgress(5);
    setStatus("Uploading files and running task…", "info");
    updateProcessButtonState();

    const formData = new FormData();
    const fieldName = selectedFiles.length > 1 ? "files" : "file";
    selectedFiles.forEach((entry) => {
      formData.append(fieldName, entry.file, entry.file.name);
    });
    formData.append("parameters", JSON.stringify(parameters));

    const xhr = new XMLHttpRequest();
    xhr.open("POST", `${apiBase}/api/tasks/${encodeURIComponent(taskConfig.taskId)}/execute`);

    xhr.upload.addEventListener("progress", (event) => {
      if (event.lengthComputable) {
        const pct = Math.min(85, Math.round((event.loaded / event.total) * 85));
        setProgress(pct);
      }
    });

    xhr.addEventListener("load", () => {
      isProcessing = false;
      let payload = null;
      try {
        payload = xhr.responseText ? JSON.parse(xhr.responseText) : null;
      } catch {
        payload = null;
      }

      if (xhr.status >= 200 && xhr.status < 300 && payload && payload.success && payload.data) {
        setProgress(100);
        setStatus("Task completed successfully.", "success");
        renderResult(payload.data);
      } else {
        setProgress(0);
        const serverMsg = payload?.error?.message || payload?.message;
        const msg = serverMsg || `Task failed with status ${xhr.status}.`;
        setStatus(msg, "error");
        retryButton.hidden = false;
      }
      updateProcessButtonState();
    });

    xhr.addEventListener("error", () => {
      isProcessing = false;
      setProgress(0);
      setStatus("Network error: unable to reach the FileFlow backend.", "error");
      retryButton.hidden = false;
      updateProcessButtonState();
    });

    xhr.send(formData);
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

    const backend = await probeBackend();
    if (backend) {
      apiBase = backend.base;
      const found = backend.tasks.find((item) => item.taskId === taskId);
      if (!found) {
        showNotFound(`Task "${taskId}" is not registered on the FileFlow backend.`);
        return;
      }
      taskConfig = found;
      maxFileSizeBytes = 50 * 1024 * 1024;
      availabilityState = found.workflowCompatible === false ? "api_pending" : "available";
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
    fileListEl.addEventListener("click", (event) => {
      const btn = event.target.closest(".remove-button");
      if (!btn) return;
      selectedFiles = selectedFiles.filter((entry) => String(entry.id) !== btn.dataset.fileId);
      setFileMessage("");
      renderSelectedFiles();
    });

    processButton.addEventListener("click", executeTask);
    retryButton.addEventListener("click", executeTask);
  }

  init();
})();
