(() => {
  const maxFileSize = 20 * 1024 * 1024;
  const allowedExtensions = new Set(["pdf", "doc", "docx", "xls", "xlsx", "csv", "jpg", "jpeg", "png", "webp"]);
  const root = document.documentElement;
  const themeToggle = document.getElementById("theme-toggle");
  const themeLabel = document.getElementById("theme-label");
  const themeColorMeta = document.getElementById("theme-color-meta");
  const fileInput = document.getElementById("file-input");
  const dropzone = document.getElementById("dropzone");
  const heroChooseFiles = document.getElementById("hero-choose-files");
  const selectedFiles = document.getElementById("selected-files");
  const fileList = document.getElementById("file-list");
  const fileCount = document.getElementById("file-count");
  const fileMessage = document.getElementById("file-message");
  const browseTasksButton = document.getElementById("browse-tasks-button");
  const taskStatus = document.getElementById("task-status");
  const taskCards = Array.from(document.querySelectorAll(".task-card"));
  const mobileNavToggle = document.getElementById("mobile-nav-toggle");
  const mobileMenu = document.getElementById("mobile-menu");
  const mobileMenuClose = document.getElementById("mobile-menu-close");
  const files = [];
  let nextFileId = 0;
  let themeTransitionTimer = 0;

  function applyTheme(theme, persist = true, animate = false) {
    const nextTheme = theme === "dark" ? "dark" : "light";
    if (animate && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      root.classList.add("is-theme-transitioning");
      window.clearTimeout(themeTransitionTimer);
      themeTransitionTimer = window.setTimeout(() => {
        root.classList.remove("is-theme-transitioning");
      }, 260);
    }
    root.dataset.theme = nextTheme;
    themeLabel.textContent = nextTheme === "dark" ? "Dark" : "Light";
    const nextThemeLabel = nextTheme === "dark" ? "light" : "dark";
    themeToggle.setAttribute("aria-label", `Switch to ${nextThemeLabel} theme`);
    themeToggle.title = `Switch to ${nextThemeLabel} theme`;
    themeColorMeta.content = nextTheme === "dark" ? "#111318" : "#F7F8FA";
    if (persist) {
      try {
        localStorage.setItem("fileflow-theme", nextTheme);
      } catch {
        // The visual theme still works when storage is unavailable.
      }
    }
  }

  themeToggle.addEventListener("click", () => {
    applyTheme(root.dataset.theme === "dark" ? "light" : "dark", true, true);
  });
  applyTheme(root.dataset.theme, false, false);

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

  function extensionOf(name) {
    const dot = name.lastIndexOf(".");
    return dot >= 0 ? name.slice(dot + 1).toLowerCase() : "";
  }

  function formatSize(bytes) {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function setFileMessage(text, isError = false) {
    fileMessage.textContent = text;
    fileMessage.classList.toggle("is-error", isError);
  }

  function createFileRow(entry) {
    const item = document.createElement("li");
    item.className = "file-row";

    const badge = document.createElement("span");
    badge.className = "file-type";
    badge.setAttribute("aria-hidden", "true");
    badge.textContent = extensionOf(entry.file.name).slice(0, 4) || "file";

    const meta = document.createElement("span");
    meta.className = "file-meta";
    const name = document.createElement("span");
    name.className = "file-name";
    name.textContent = entry.file.name;
    name.title = entry.file.name;
    const size = document.createElement("span");
    size.className = "file-size";
    size.textContent = formatSize(entry.file.size);
    meta.append(name, size);

    const remove = document.createElement("button");
    remove.className = "remove-button";
    remove.type = "button";
    remove.setAttribute("aria-label", `Remove ${entry.file.name}`);
    remove.dataset.fileId = String(entry.id);
    remove.innerHTML = '<svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m5 5 10 10m0-10L5 15" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>';

    item.append(badge, meta, remove);
    return item;
  }

  function renderFiles() {
    fileList.replaceChildren(...files.map(createFileRow));
    selectedFiles.hidden = files.length === 0;
    fileCount.textContent = `${files.length} file${files.length === 1 ? "" : "s"} selected`;
  }

  function addFiles(selected) {
    const rejected = [];
    let added = 0;
    let duplicates = 0;
    const existing = new Set(files.map(({ file }) => `${file.name}\u0000${file.size}\u0000${file.lastModified}`));

    Array.from(selected).forEach((file) => {
      const extension = extensionOf(file.name);
      const fileKey = `${file.name}\u0000${file.size}\u0000${file.lastModified}`;
      if (!allowedExtensions.has(extension)) {
        rejected.push(`${file.name}: unsupported format`);
      } else if (file.size > maxFileSize) {
        rejected.push(`${file.name}: over the 20 MB limit`);
      } else if (existing.has(fileKey)) {
        duplicates += 1;
      } else {
        files.push({ id: ++nextFileId, file });
        existing.add(fileKey);
        added += 1;
      }
    });

    renderFiles();
    if (rejected.length) {
      const details = rejected.slice(0, 2).join("; ");
      const remaining = rejected.length > 2 ? `; and ${rejected.length - 2} more` : "";
      const addedNote = added ? `${added} file${added === 1 ? "" : "s"} added. ` : "";
      setFileMessage(`${addedNote}${details}${remaining}. Supported files are up to 20 MB each.`, true);
    } else if (added && duplicates) {
      setFileMessage(`${added} file${added === 1 ? "" : "s"} added. ${duplicates} duplicate${duplicates === 1 ? " was" : "s were"} skipped.`);
    } else if (added) {
      setFileMessage(`${added} file${added === 1 ? "" : "s"} added to the local preview.`);
    } else if (duplicates) {
      setFileMessage("That file is already in the local preview.");
    } else {
      setFileMessage("No files were added. Choose a supported file to continue.", true);
    }
  }

  function openFilePicker() {
    fileInput.click();
  }

  dropzone.addEventListener("click", openFilePicker);
  dropzone.addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      openFilePicker();
    }
  });

  if (heroChooseFiles) {
    heroChooseFiles.addEventListener("click", openFilePicker);
  }

  fileInput.addEventListener("change", () => {
    addFiles(fileInput.files || []);
    fileInput.value = "";
  });

  ["dragenter", "dragover"].forEach((eventName) => {
    dropzone.addEventListener(eventName, (event) => {
      event.preventDefault();
      dropzone.classList.add("is-dragging");
    });
  });

  ["dragleave", "drop"].forEach((eventName) => {
    dropzone.addEventListener(eventName, (event) => {
      event.preventDefault();
      dropzone.classList.remove("is-dragging");
    });
  });

  dropzone.addEventListener("drop", (event) => {
    if (event.dataTransfer && event.dataTransfer.files) addFiles(event.dataTransfer.files);
  });

  fileList.addEventListener("click", (event) => {
    const removeButton = event.target.closest(".remove-button");
    if (!removeButton) return;
    const index = files.findIndex(({ id }) => String(id) === removeButton.dataset.fileId);
    if (index < 0) return;
    const [removed] = files.splice(index, 1);
    renderFiles();
    setFileMessage(`${removed.file.name} removed from the local preview.`);
  });

  browseTasksButton.addEventListener("click", () => {
    const behavior = window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth";
    document.getElementById("popular-tasks").scrollIntoView({ behavior, block: "start" });
    const selectedCard = taskCards.find((card) => card.getAttribute("aria-pressed") === "true");
    const destination = selectedCard || taskCards[0];
    if (destination) destination.focus({ preventScroll: true });
    taskStatus.textContent = files.length
      ? `${files.length} local file${files.length === 1 ? " is" : "s are"} listed above. Choose a task to mark it in this preview; processing remains unavailable.`
      : "Choose a task to mark it in this preview. Processing remains unavailable.";
  });

  taskCards.forEach((card) => {
    card.addEventListener("click", () => {
      const wasSelected = card.getAttribute("aria-pressed") === "true";
      taskCards.forEach((other) => other.setAttribute("aria-pressed", "false"));
      if (wasSelected) {
        taskStatus.textContent = "Task selection cleared. No file was uploaded or processed.";
        return;
      }
      card.setAttribute("aria-pressed", "true");
      taskStatus.textContent = `${card.dataset.task} selected. Task setup and processing are unavailable in this homepage preview.`;
    });
  });
})();
