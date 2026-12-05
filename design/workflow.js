(() => {
  const STORAGE_KEY = "fileflow-workflows-v1";

  const dashboardView = document.getElementById("dashboard-view");
  const studioView = document.getElementById("studio-view");
  const workflowGrid = document.getElementById("workflow-grid");
  const workflowEmpty = document.getElementById("workflow-empty");
  const emptyStateTitle = document.getElementById("empty-state-title");
  const emptyStateCopy = document.getElementById("empty-state-copy");
  const emptyCreateBtn = document.getElementById("empty-create-btn");
  const createWorkflowBtn = document.getElementById("create-workflow-btn");
  const workflowSearch = document.getElementById("workflow-search");
  const workflowSort = document.getElementById("workflow-sort");
  const workflowCount = document.getElementById("workflow-count");

  const backToDashboardBtn = document.getElementById("back-to-dashboard-btn");
  const studioWorkflowName = document.getElementById("studio-workflow-name");
  const renameWorkflowBtn = document.getElementById("rename-workflow-btn");
  const unsavedIndicator = document.getElementById("unsaved-indicator");
  const saveDraftBtn = document.getElementById("save-draft-btn");
  const exportJsonBtn = document.getElementById("export-json-btn");
  const guidanceWfName = document.getElementById("guidance-wf-name");
  const guidanceWfId = document.getElementById("guidance-wf-id");
  const statusMessage = document.getElementById("status-message");
  const statusCounts = document.getElementById("status-counts");

  const renameDialog = document.getElementById("rename-dialog");
  const renameForm = document.getElementById("rename-form");
  const renameInput = document.getElementById("rename-input");
  const renameDescInput = document.getElementById("rename-desc-input");
  const renameCancelBtn = document.getElementById("rename-cancel-btn");

  const deleteDialog = document.getElementById("delete-dialog");
  const deleteDialogCopy = document.getElementById("delete-dialog-copy");
  const deleteCancelBtn = document.getElementById("delete-cancel-btn");
  const deleteConfirmBtn = document.getElementById("delete-confirm-btn");

  const unsavedDialog = document.getElementById("unsaved-dialog");
  const unsavedCancelBtn = document.getElementById("unsaved-cancel-btn");
  const unsavedDiscardBtn = document.getElementById("unsaved-discard-btn");
  const unsavedSaveBtn = document.getElementById("unsaved-save-btn");

  const librarySearch = document.getElementById("library-search");
  const libraryFilters = document.getElementById("library-filters");
  const taskLibraryList = document.getElementById("task-library-list");
  const libraryCountBadge = document.getElementById("library-count-badge");
  const libraryEmpty = document.getElementById("library-empty");
  const libraryResetBtn = document.getElementById("library-reset-btn");
  const libraryDetail = document.getElementById("library-detail");

  const canvasPane = document.getElementById("canvas-pane");
  const canvasViewport = document.getElementById("canvas-viewport");
  const connectionsSvg = document.getElementById("connections-svg");
  const nodesLayer = document.getElementById("nodes-layer");
  const canvasGuidance = document.getElementById("canvas-guidance");
  const canvasToast = document.getElementById("canvas-toast");

  const inspectorBadge = document.getElementById("inspector-badge");
  const inspectorEmpty = document.getElementById("inspector-empty");
  const inspectorContent = document.getElementById("inspector-content");

  const validationPanel = document.getElementById("validation-panel");
  const validationPanelCounts = document.getElementById("validation-panel-counts");
  const validationList = document.getElementById("validation-list");
  const validationCloseBtn = document.getElementById("validation-close-btn");
  const validationSummaryBtn = document.getElementById("validation-summary-btn");
  const validationSummaryText = document.getElementById("validation-summary-text");
  const validationSep = document.getElementById("validation-sep");

  const btnUndo = document.getElementById("btn-undo");
  const btnRedo = document.getElementById("btn-redo");
  const btnZoomOut = document.getElementById("btn-zoom-out");
  const btnZoomIn = document.getElementById("btn-zoom-in");
  const zoomReadout = document.getElementById("zoom-readout");
  const btnFit = document.getElementById("btn-fit");
  const btnArrange = document.getElementById("btn-arrange");

  const floatZoomOut = document.getElementById("float-zoom-out");
  const floatZoomIn = document.getElementById("float-zoom-in");
  const floatFit = document.getElementById("float-fit");
  const floatCenter = document.getElementById("float-center");
  const floatMinimapToggle = document.getElementById("float-minimap-toggle");

  const minimapContainer = document.getElementById("minimap-container");
  const minimapSvg = document.getElementById("minimap-svg");

  const shortcutsHelpBtn = document.getElementById("shortcuts-help-btn");
  const shortcutsDialog = document.getElementById("shortcuts-dialog");
  const shortcutsCloseBtn = document.getElementById("shortcuts-close-btn");

  const taskLibraryPanel = document.getElementById("task-library-panel");
  const propertiesInspector = document.getElementById("properties-inspector");
  const toggleLibraryDrawerBtn = document.getElementById("toggle-library-drawer-btn");
  const toggleInspectorDrawerBtn = document.getElementById("toggle-inspector-drawer-btn");
  const closeLibraryDrawerBtn = document.getElementById("close-library-drawer-btn");
  const closeInspectorDrawerBtn = document.getElementById("close-inspector-drawer-btn");

  const addStartNodeBtn = document.getElementById("add-start-node-btn");
  const addEndNodeBtn = document.getElementById("add-end-node-btn");

  const mobileNavToggle = document.getElementById("mobile-nav-toggle");
  const mobileMenu = document.getElementById("mobile-menu");
  const mobileMenuClose = document.getElementById("mobile-menu-close");

  const catalog = Array.isArray(window.FILEFLOW_WORKFLOW_CATALOG) ? window.FILEFLOW_WORKFLOW_CATALOG : [];
  const totalCatalogTasks = catalog.reduce((sum, cat) => sum + cat.tasks.length, 0);
  const collapsedCategories = new Set();
  let libraryCategoryFilter = "all";
  let selectedLibraryTaskId = null;

  let workflows = loadWorkflows();
  let activeWorkflow = null;
  let hasUnsavedChanges = false;
  let pendingDeleteId = null;

  let panX = 0;
  let panY = 0;
  let zoom = 1;
  const selectedNodeIds = new Set();
  let selectedConnectionId = null;
  let activeInspectorTab = "parameters";
  let openNodeMenuId = null;
  let clipboardNodes = [];
  let undoStack = [];
  let redoStack = [];
  let panState = null;
  let dragState = null;
  let connectState = null;
  let toastTimer = 0;
  let minimapVisible = true;
  let minimapBounds = null;

  function loadWorkflows() {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      const parsed = raw ? JSON.parse(raw) : [];
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  }

  function persistWorkflows() {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(workflows));
    } catch {
      // Local persistence may be unavailable in restricted contexts.
    }
  }

  function generateWorkflowId() {
    const rand = Math.random().toString(36).slice(2, 7);
    return `wf_${Date.now().toString(36)}_${rand}`;
  }

  function formatTimestamp(isoString) {
    if (!isoString) return "";
    const date = new Date(isoString);
    if (Number.isNaN(date.getTime())) return "";
    return date.toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit"
    });
  }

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

  function updateStatusBar() {
    if (!activeWorkflow) {
      statusMessage.textContent = "Workflow Dashboard · Local drafts only";
      statusCounts.textContent = `${workflows.length} saved ${workflows.length === 1 ? "draft" : "drafts"}`;
      validationSummaryBtn.hidden = true;
      validationSep.hidden = true;
      return;
    }
    const nodesLen = Array.isArray(activeWorkflow.nodes) ? activeWorkflow.nodes.length : 0;
    const connLen = Array.isArray(activeWorkflow.connections) ? activeWorkflow.connections.length : 0;
    statusMessage.textContent = hasUnsavedChanges
      ? `${activeWorkflow.name} · Unsaved changes`
      : `${activeWorkflow.name} · Saved locally`;
    statusCounts.textContent = `${nodesLen} ${nodesLen === 1 ? "node" : "nodes"} · ${connLen} ${connLen === 1 ? "connection" : "connections"}`;
    validationSummaryBtn.hidden = false;
    validationSep.hidden = false;
  }

  function createWorkflowCard(wf) {
    const card = document.createElement("article");
    card.className = "wf-card";

    const top = document.createElement("div");
    top.className = "wf-card-top";
    const title = document.createElement("h3");
    title.className = "wf-card-title";
    title.textContent = wf.name || "Untitled workflow";
    const badge = document.createElement("span");
    badge.className = "wf-card-status";
    badge.textContent = "Draft";
    top.append(title, badge);

    const desc = document.createElement("p");
    desc.className = "wf-card-desc";
    desc.textContent = wf.description || "Local workflow draft ready for editing in Workflow Studio.";

    const meta = document.createElement("div");
    meta.className = "wf-card-meta";
    const nodeCount = Array.isArray(wf.nodes) ? wf.nodes.length : 0;
    const nodesSpan = document.createElement("span");
    nodesSpan.textContent = `${nodeCount} ${nodeCount === 1 ? "node" : "nodes"}`;
    meta.append(nodesSpan);

    const editedText = formatTimestamp(wf.updatedAt);
    if (editedText) {
      const editedSpan = document.createElement("span");
      editedSpan.textContent = `Edited ${editedText}`;
      meta.append(editedSpan);
    }

    const actions = document.createElement("div");
    actions.className = "wf-card-actions";

    const openBtn = document.createElement("button");
    openBtn.type = "button";
    openBtn.className = "button-primary wf-card-open";
    openBtn.textContent = "Open";
    openBtn.dataset.action = "open";
    openBtn.dataset.id = wf.id;

    const dupBtn = document.createElement("button");
    dupBtn.type = "button";
    dupBtn.className = "wf-card-action-btn";
    dupBtn.textContent = "Duplicate";
    dupBtn.dataset.action = "duplicate";
    dupBtn.dataset.id = wf.id;

    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "wf-card-action-btn is-danger";
    delBtn.textContent = "Delete";
    delBtn.dataset.action = "delete";
    delBtn.dataset.id = wf.id;

    actions.append(openBtn, dupBtn, delBtn);
    card.append(top, desc, meta, actions);
    return card;
  }

  function renderDashboard() {
    const query = workflowSearch.value.trim().toLowerCase();
    const sortBy = workflowSort.value;

    const filtered = workflows.filter((wf) => {
      if (!query) return true;
      return (
        (wf.name || "").toLowerCase().includes(query) ||
        (wf.description || "").toLowerCase().includes(query)
      );
    });

    filtered.sort((a, b) => {
      if (sortBy === "name") {
        return (a.name || "").localeCompare(b.name || "");
      }
      if (sortBy === "nodes") {
        const aNodes = Array.isArray(a.nodes) ? a.nodes.length : 0;
        const bNodes = Array.isArray(b.nodes) ? b.nodes.length : 0;
        return bNodes - aNodes;
      }
      return new Date(b.updatedAt || b.createdAt || 0) - new Date(a.updatedAt || a.createdAt || 0);
    });

    workflowCount.textContent = `${workflows.length} local ${workflows.length === 1 ? "draft" : "drafts"}`;

    if (filtered.length === 0) {
      workflowGrid.hidden = true;
      workflowEmpty.hidden = false;
      if (workflows.length > 0 && query) {
        emptyStateTitle.textContent = "No matching workflows";
        emptyStateCopy.textContent = `No local workflow drafts match "${workflowSearch.value.trim()}".`;
        emptyCreateBtn.hidden = true;
      } else {
        emptyStateTitle.textContent = "No workflows yet";
        emptyStateCopy.textContent = "Create your first workflow to open the visual studio and organize file tasks in one place. Drafts are stored locally in your browser.";
        emptyCreateBtn.hidden = false;
      }
    } else {
      workflowEmpty.hidden = true;
      workflowGrid.hidden = false;
      workflowGrid.replaceChildren(...filtered.map(createWorkflowCard));
    }

    updateStatusBar();
  }

  function syncStudioHeader() {
    if (!activeWorkflow) return;
    studioWorkflowName.textContent = activeWorkflow.name;
    guidanceWfName.textContent = activeWorkflow.name;
    guidanceWfId.textContent = activeWorkflow.id;
    unsavedIndicator.hidden = !hasUnsavedChanges;
    updateStatusBar();
  }

  function openStudio(workflow, unsaved = false) {
    activeWorkflow = JSON.parse(JSON.stringify(workflow));
    if (!Array.isArray(activeWorkflow.nodes)) activeWorkflow.nodes = [];
    if (!Array.isArray(activeWorkflow.connections)) activeWorkflow.connections = [];
    hasUnsavedChanges = unsaved;
    selectedNodeIds.clear();
    selectedConnectionId = null;
    openNodeMenuId = null;
    undoStack = [];
    redoStack = [];
    panX = 0;
    panY = 0;
    zoom = 1;
    dashboardView.hidden = true;
    studioView.hidden = false;
    document.body.classList.add("is-studio-mode");
    applyCanvasTransform();
    renderCanvasNodes();
    if (activeWorkflow.nodes.length > 0) {
      requestAnimationFrame(() => fitCanvasToNodes());
    }
    updateHistoryButtons();
    syncStudioHeader();
  }

  function showDashboard() {
    activeWorkflow = null;
    hasUnsavedChanges = false;
    validationPanel.hidden = true;
    validationSummaryBtn.setAttribute("aria-expanded", "false");
    studioView.hidden = true;
    dashboardView.hidden = false;
    document.body.classList.remove("is-studio-mode");
    renderDashboard();
  }

  function createNewWorkflow() {
    const now = new Date().toISOString();
    const newWorkflow = {
      id: generateWorkflowId(),
      name: "Untitled workflow",
      description: "",
      nodes: [],
      connections: [],
      createdAt: now,
      updatedAt: now
    };
    workflows.unshift(newWorkflow);
    persistWorkflows();
    openStudio(newWorkflow, false);
  }

  function saveActiveDraft() {
    if (!activeWorkflow) return;
    activeWorkflow.updatedAt = new Date().toISOString();
    const idx = workflows.findIndex((wf) => wf.id === activeWorkflow.id);
    if (idx >= 0) {
      workflows[idx] = JSON.parse(JSON.stringify(activeWorkflow));
    } else {
      workflows.unshift(JSON.parse(JSON.stringify(activeWorkflow)));
    }
    persistWorkflows();
    hasUnsavedChanges = false;
    syncStudioHeader();
  }

  function duplicateWorkflow(id) {
    const source = workflows.find((wf) => wf.id === id);
    if (!source) return;
    const now = new Date().toISOString();
    const copy = {
      ...JSON.parse(JSON.stringify(source)),
      id: generateWorkflowId(),
      name: `${source.name} (Copy)`,
      createdAt: now,
      updatedAt: now
    };
    workflows.unshift(copy);
    persistWorkflows();
    renderDashboard();
  }

  function requestDeleteWorkflow(id) {
    const target = workflows.find((wf) => wf.id === id);
    if (!target) return;
    pendingDeleteId = id;
    deleteDialogCopy.textContent = `Delete "${target.name}"? This removes the local draft from this browser.`;
    deleteDialog.showModal();
  }

  createWorkflowBtn.addEventListener("click", createNewWorkflow);
  emptyCreateBtn.addEventListener("click", createNewWorkflow);
  backToDashboardBtn.addEventListener("click", () => {
    if (hasUnsavedChanges) {
      unsavedDialog.showModal();
      return;
    }
    showDashboard();
  });

  unsavedCancelBtn.addEventListener("click", () => unsavedDialog.close());
  unsavedDiscardBtn.addEventListener("click", () => {
    unsavedDialog.close();
    showDashboard();
  });
  unsavedSaveBtn.addEventListener("click", () => {
    saveActiveDraft();
    unsavedDialog.close();
    showDashboard();
  });

  window.addEventListener("beforeunload", (event) => {
    if (activeWorkflow && hasUnsavedChanges) {
      event.preventDefault();
      event.returnValue = "";
    }
  });

  saveDraftBtn.addEventListener("click", saveActiveDraft);

  exportJsonBtn.addEventListener("click", () => {
    if (!activeWorkflow) return;
    const blob = new Blob([JSON.stringify(activeWorkflow, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = `${activeWorkflow.name.toLowerCase().replace(/[^a-z0-9]+/g, "-") || "workflow"}.json`;
    link.click();
    URL.revokeObjectURL(url);
  });

  renameWorkflowBtn.addEventListener("click", () => {
    if (!activeWorkflow) return;
    renameInput.value = activeWorkflow.name;
    renameDescInput.value = activeWorkflow.description || "";
    renameDialog.showModal();
    renameInput.select();
  });

  renameCancelBtn.addEventListener("click", () => renameDialog.close());
  renameForm.addEventListener("submit", (event) => {
    event.preventDefault();
    if (!activeWorkflow) return;
    const nextName = renameInput.value.trim() || "Untitled workflow";
    activeWorkflow.name = nextName;
    activeWorkflow.description = renameDescInput.value.trim();
    hasUnsavedChanges = true;
    renameDialog.close();
    saveActiveDraft();
  });

  deleteCancelBtn.addEventListener("click", () => {
    pendingDeleteId = null;
    deleteDialog.close();
  });

  deleteConfirmBtn.addEventListener("click", () => {
    if (pendingDeleteId) {
      workflows = workflows.filter((wf) => wf.id !== pendingDeleteId);
      persistWorkflows();
      pendingDeleteId = null;
    }
    deleteDialog.close();
    renderDashboard();
  });

  workflowGrid.addEventListener("click", (event) => {
    const btn = event.target.closest("button[data-action]");
    if (!btn) return;
    const { action, id } = btn.dataset;
    if (action === "open") {
      const target = workflows.find((wf) => wf.id === id);
      if (target) openStudio(target, false);
    } else if (action === "duplicate") {
      duplicateWorkflow(id);
    } else if (action === "delete") {
      requestDeleteWorkflow(id);
    }
  });

  function showLibraryDetail(cat, task, isSelected = false) {
    if (!task) {
      libraryDetail.innerHTML = '<span class="wf-library-detail-label">Hover or select a tool to inspect its processor ID.</span>';
      return;
    }
    const prefix = isSelected ? "Selected" : "Processor";
    libraryDetail.innerHTML = "";
    const label = document.createElement("span");
    label.append(`${prefix}: `);
    const strong = document.createElement("strong");
    strong.textContent = task.name;
    const sep = document.createTextNode(" · ");
    const code = document.createElement("code");
    code.textContent = task.id;
    const note = document.createTextNode(" (Registered · execution API pending)");
    label.append(strong, sep, code, note);
    libraryDetail.append(label);
  }

  function renderLibraryFilters() {
    const items = [
      { id: "all", label: `All (${totalCatalogTasks})` },
      ...catalog.map((cat) => ({ id: cat.id, label: cat.shortLabel }))
    ];
    libraryFilters.replaceChildren(
      ...items.map((item) => {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "wf-lib-filter";
        btn.role = "tab";
        btn.dataset.category = item.id;
        btn.setAttribute("aria-selected", String(libraryCategoryFilter === item.id));
        btn.textContent = item.label;
        return btn;
      })
    );
  }

  function renderTaskLibrary() {
    const query = librarySearch.value.trim().toLowerCase();
    let visibleCount = 0;
    const fragments = [];

    catalog.forEach((cat) => {
      if (libraryCategoryFilter !== "all" && libraryCategoryFilter !== cat.id) return;

      const matching = cat.tasks.filter((task) => {
        if (!query) return true;
        return (
          task.name.toLowerCase().includes(query) ||
          task.id.toLowerCase().includes(query) ||
          task.desc.toLowerCase().includes(query) ||
          cat.title.toLowerCase().includes(query)
        );
      });

      if (!matching.length) return;
      visibleCount += matching.length;

      const isExpanded = query ? true : !collapsedCategories.has(cat.id);
      const group = document.createElement("div");
      group.className = "wf-lib-group";
      group.dataset.category = cat.id;

      const headerBtn = document.createElement("button");
      headerBtn.type = "button";
      headerBtn.className = "wf-lib-group-btn";
      headerBtn.setAttribute("aria-expanded", String(isExpanded));
      headerBtn.dataset.toggleCategory = cat.id;

      const left = document.createElement("span");
      left.className = "wf-lib-group-left";
      left.innerHTML = `<svg class="wf-lib-chevron" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg><span class="wf-lib-cat-dot icon-${cat.id}" aria-hidden="true"></span><span>${cat.title}</span>`;

      const countBadge = document.createElement("span");
      countBadge.className = "wf-lib-group-count";
      countBadge.textContent = String(matching.length);

      headerBtn.append(left, countBadge);

      const list = document.createElement("div");
      list.className = "wf-lib-items";
      list.hidden = !isExpanded;

      matching.forEach((task) => {
        const item = document.createElement("button");
        item.type = "button";
        item.className = `wf-lib-item${selectedLibraryTaskId === task.id ? " is-selected" : ""}`;
        item.draggable = true;
        item.dataset.processorId = task.id;
        item.dataset.categoryId = cat.id;
        item.title = `${task.name} (${task.id}) — Registered processor (execution API pending)`;

        const icon = document.createElement("span");
        icon.className = `wf-lib-item-icon icon-${cat.id}`;
        icon.setAttribute("aria-hidden", "true");
        icon.innerHTML = cat.icon;

        const body = document.createElement("span");
        body.className = "wf-lib-item-body";

        const title = document.createElement("span");
        title.className = "wf-lib-item-title";
        title.textContent = task.name;

        const desc = document.createElement("span");
        desc.className = "wf-lib-item-desc";
        desc.textContent = task.desc;

        const meta = document.createElement("span");
        meta.className = "wf-lib-item-meta";

        const procId = document.createElement("code");
        procId.className = "wf-lib-proc-id";
        procId.textContent = task.id;

        const avail = document.createElement("span");
        avail.className = "wf-lib-avail";
        avail.textContent = "API pending";

        meta.append(procId, avail);
        body.append(title, desc, meta);
        item.append(icon, body);
        list.append(item);
      });

      group.append(headerBtn, list);
      fragments.push(group);
    });

    taskLibraryList.replaceChildren(...fragments);
    libraryEmpty.hidden = visibleCount > 0;
    libraryCountBadge.textContent = `${visibleCount} ${visibleCount === 1 ? "tool" : "tools"}`;
  }

  function findTaskById(processorId) {
    for (const cat of catalog) {
      const task = cat.tasks.find((t) => t.id === processorId);
      if (task) return { cat, task };
    }
    return null;
  }

  libraryFilters.addEventListener("click", (event) => {
    const btn = event.target.closest(".wf-lib-filter");
    if (!btn) return;
    libraryCategoryFilter = btn.dataset.category;
    renderLibraryFilters();
    renderTaskLibrary();
  });

  librarySearch.addEventListener("input", renderTaskLibrary);

  libraryResetBtn.addEventListener("click", () => {
    libraryCategoryFilter = "all";
    librarySearch.value = "";
    renderLibraryFilters();
    renderTaskLibrary();
    librarySearch.focus();
  });

  taskLibraryList.addEventListener("click", (event) => {
    const toggleBtn = event.target.closest("button[data-toggle-category]");
    if (toggleBtn) {
      const catId = toggleBtn.dataset.toggleCategory;
      if (collapsedCategories.has(catId)) {
        collapsedCategories.delete(catId);
      } else {
        collapsedCategories.add(catId);
      }
      renderTaskLibrary();
      return;
    }

    const itemBtn = event.target.closest("button.wf-lib-item");
    if (!itemBtn) return;
    const found = findTaskById(itemBtn.dataset.processorId);
    if (!found) return;
    selectedLibraryTaskId = found.task.id;
    renderTaskLibrary();
    showLibraryDetail(found.cat, found.task, true);
    if (activeWorkflow) {
      addTaskNode(found.cat, found.task);
    }
  });

  taskLibraryList.addEventListener("mouseover", (event) => {
    const itemBtn = event.target.closest("button.wf-lib-item");
    if (!itemBtn) return;
    const found = findTaskById(itemBtn.dataset.processorId);
    if (found) showLibraryDetail(found.cat, found.task, selectedLibraryTaskId === found.task.id);
  });

  taskLibraryList.addEventListener("focusin", (event) => {
    const itemBtn = event.target.closest("button.wf-lib-item");
    if (!itemBtn) return;
    const found = findTaskById(itemBtn.dataset.processorId);
    if (found) showLibraryDetail(found.cat, found.task, selectedLibraryTaskId === found.task.id);
  });

  taskLibraryList.addEventListener("dragstart", (event) => {
    const itemBtn = event.target.closest("button.wf-lib-item");
    if (!itemBtn || !event.dataTransfer) return;
    event.dataTransfer.setData("text/plain", itemBtn.dataset.processorId);
    event.dataTransfer.effectAllowed = "copy";
  });

  /* ===== STAGE 3: CANVAS & NODE RENDERING ===== */

  function generateNodeId() {
    return `node_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
  }

  function snapshotGraph() {
    if (!activeWorkflow) return null;
    return JSON.stringify({
      nodes: activeWorkflow.nodes,
      connections: activeWorkflow.connections
    });
  }

  function pushUndoSnapshot(prevSnapshot) {
    if (!prevSnapshot) return;
    const current = snapshotGraph();
    if (prevSnapshot === current) return;
    undoStack.push(prevSnapshot);
    if (undoStack.length > 50) undoStack.shift();
    redoStack = [];
    hasUnsavedChanges = true;
    updateHistoryButtons();
    syncStudioHeader();
  }

  function updateHistoryButtons() {
    btnUndo.disabled = undoStack.length === 0;
    btnRedo.disabled = redoStack.length === 0;
  }

  function applySnapshot(json) {
    if (!activeWorkflow || !json) return;
    const parsed = JSON.parse(json);
    activeWorkflow.nodes = parsed.nodes || [];
    activeWorkflow.connections = parsed.connections || [];
    const validIds = new Set(activeWorkflow.nodes.map((n) => n.id));
    Array.from(selectedNodeIds).forEach((id) => {
      if (!validIds.has(id)) selectedNodeIds.delete(id);
    });
    hasUnsavedChanges = true;
    renderCanvasNodes();
    updateHistoryButtons();
    syncStudioHeader();
  }

  function performUndo() {
    if (!undoStack.length || !activeWorkflow) return;
    const current = snapshotGraph();
    const prev = undoStack.pop();
    redoStack.push(current);
    applySnapshot(prev);
  }

  function performRedo() {
    if (!redoStack.length || !activeWorkflow) return;
    const current = snapshotGraph();
    const next = redoStack.pop();
    undoStack.push(current);
    applySnapshot(next);
  }

  function applyCanvasTransform() {
    canvasViewport.style.transform = `translate(${panX}px, ${panY}px) scale(${zoom})`;
    canvasPane.style.backgroundPosition = `${panX}px ${panY}px`;
    canvasPane.style.backgroundSize = `${20 * zoom}px ${20 * zoom}px`;
    zoomReadout.textContent = `${Math.round(zoom * 100)}%`;
    renderMinimap();
  }

  function centerWorkflow() {
    if (!activeWorkflow || !activeWorkflow.nodes.length) {
      panX = 0;
      panY = 0;
      applyCanvasTransform();
      return;
    }
    const rect = canvasPane.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    activeWorkflow.nodes.forEach((node) => {
      minX = Math.min(minX, node.x);
      minY = Math.min(minY, node.y);
      maxX = Math.max(maxX, node.x + 240);
      maxY = Math.max(maxY, node.y + 112);
    });
    const contentW = maxX - minX;
    const contentH = maxY - minY;
    panX = (rect.width - contentW * zoom) / 2 - minX * zoom;
    panY = (rect.height - contentH * zoom) / 2 - minY * zoom;
    applyCanvasTransform();
  }

  function setZoom(nextZoom, pivotClientX = null, pivotClientY = null) {
    const clamped = Math.min(2, Math.max(0.35, Number(nextZoom.toFixed(2))));
    if (clamped === zoom) return;
    const rect = canvasPane.getBoundingClientRect();
    const cx = pivotClientX !== null ? pivotClientX - rect.left : rect.width / 2;
    const cy = pivotClientY !== null ? pivotClientY - rect.top : rect.height / 2;
    const worldX = (cx - panX) / zoom;
    const worldY = (cy - panY) / zoom;
    zoom = clamped;
    panX = cx - worldX * zoom;
    panY = cy - worldY * zoom;
    applyCanvasTransform();
  }

  function fitCanvasToNodes() {
    if (!activeWorkflow || !activeWorkflow.nodes.length) {
      panX = 0;
      panY = 0;
      zoom = 1;
      applyCanvasTransform();
      return;
    }
    const rect = canvasPane.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    activeWorkflow.nodes.forEach((node) => {
      minX = Math.min(minX, node.x);
      minY = Math.min(minY, node.y);
      maxX = Math.max(maxX, node.x + 240);
      maxY = Math.max(maxY, node.y + 112);
    });
    const pad = 64;
    const contentW = Math.max(240, maxX - minX);
    const contentH = Math.max(120, maxY - minY);
    const nextZoom = Math.min(1.25, Math.max(0.35, Math.min((rect.width - pad * 2) / contentW, (rect.height - pad * 2) / contentH)));
    zoom = Number(nextZoom.toFixed(2));
    panX = (rect.width - contentW * zoom) / 2 - minX * zoom;
    panY = (rect.height - contentH * zoom) / 2 - minY * zoom;
    applyCanvasTransform();
  }

  function autoArrangeNodes() {
    if (!activeWorkflow || !activeWorkflow.nodes.length) return;
    const prev = snapshotGraph();
    const startNodes = activeWorkflow.nodes.filter((n) => n.type === "start");
    const taskNodes = activeWorkflow.nodes.filter((n) => n.type === "task");
    const endNodes = activeWorkflow.nodes.filter((n) => n.type === "end");
    const ordered = [...startNodes, ...taskNodes, ...endNodes];
    const cols = Math.max(1, Math.min(4, ordered.length));
    const colGap = 290;
    const rowGap = 150;
    ordered.forEach((node, idx) => {
      const col = idx % cols;
      const row = Math.floor(idx / cols);
      node.x = 80 + col * colGap;
      node.y = 80 + row * rowGap;
    });
    pushUndoSnapshot(prev);
    renderCanvasNodes();
    fitCanvasToNodes();
  }

  function nextNodePosition() {
    const rect = canvasPane.getBoundingClientRect();
    const centerX = ((rect.width || 720) / 2 - panX) / zoom - 120;
    const centerY = ((rect.height || 480) / 2 - panY) / zoom - 52;
    const offset = (activeWorkflow ? activeWorkflow.nodes.length : 0) % 6;
    return {
      x: Math.round(centerX + offset * 26 - 60),
      y: Math.round(centerY + offset * 22 - 40)
    };
  }

  function addTaskNode(cat, task, coords = null) {
    if (!activeWorkflow) return;
    const prev = snapshotGraph();
    const pos = coords || nextNodePosition();
    const node = {
      id: generateNodeId(),
      type: "task",
      categoryId: cat.id,
      processorId: task.id,
      title: task.name,
      description: task.desc,
      x: pos.x,
      y: pos.y,
      config: {}
    };
    activeWorkflow.nodes.push(node);
    selectedNodeIds.clear();
    selectedNodeIds.add(node.id);
    openNodeMenuId = null;
    pushUndoSnapshot(prev);
    renderCanvasNodes();
    if (window.innerWidth <= 1120) closeDrawers();
  }

  function addStructuralNode(kind, coords = null) {
    if (!activeWorkflow) return;
    const prev = snapshotGraph();
    const pos = coords || nextNodePosition();
    const isStart = kind === "start";
    const node = {
      id: generateNodeId(),
      type: isStart ? "start" : "end",
      categoryId: isStart ? "start" : "end",
      processorId: null,
      title: isStart ? "Start" : "End",
      description: isStart ? "Workflow entry point" : "Workflow exit point",
      x: pos.x,
      y: pos.y
    };
    activeWorkflow.nodes.push(node);
    selectedNodeIds.clear();
    selectedNodeIds.add(node.id);
    openNodeMenuId = null;
    pushUndoSnapshot(prev);
    renderCanvasNodes();
    if (window.innerWidth <= 1120) closeDrawers();
  }

  function deleteNodesByIds(idsSet) {
    if (!activeWorkflow || !idsSet.size) return;
    const prev = snapshotGraph();
    activeWorkflow.nodes = activeWorkflow.nodes.filter((n) => !idsSet.has(n.id));
    activeWorkflow.connections = activeWorkflow.connections.filter(
      (c) => !idsSet.has(c.fromNodeId) && !idsSet.has(c.toNodeId)
    );
    idsSet.forEach((id) => selectedNodeIds.delete(id));
    openNodeMenuId = null;
    pushUndoSnapshot(prev);
    renderCanvasNodes();
    if (window.innerWidth <= 1120) closeDrawers();
  }

  function duplicateNodesByIds(idsSet) {
    if (!activeWorkflow || !idsSet.size) return;
    const prev = snapshotGraph();
    const newSelection = [];
    activeWorkflow.nodes
      .filter((n) => idsSet.has(n.id))
      .forEach((source) => {
        const copy = {
          ...JSON.parse(JSON.stringify(source)),
          id: generateNodeId(),
          x: source.x + 32,
          y: source.y + 32
        };
        activeWorkflow.nodes.push(copy);
        newSelection.push(copy.id);
      });
    selectedNodeIds.clear();
    newSelection.forEach((id) => selectedNodeIds.add(id));
    openNodeMenuId = null;
    pushUndoSnapshot(prev);
    renderCanvasNodes();
    if (window.innerWidth <= 1120) closeDrawers();
  }

  function getNodeIconMarkup(node) {
    if (node.type === "start") {
      return {
        cls: "is-start",
        svg: '<svg viewBox="0 0 20 20" fill="none"><path d="M6.5 4.75v10.5L15 10 6.5 4.75Z" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>'
      };
    }
    if (node.type === "end") {
      return {
        cls: "is-end",
        svg: '<svg viewBox="0 0 20 20" fill="none"><rect x="5" y="5" width="10" height="10" rx="2" stroke="currentColor" stroke-width="1.6"/></svg>'
      };
    }
    const cat = catalog.find((c) => c.id === node.categoryId);
    return {
      cls: `icon-${node.categoryId}`,
      svg: cat ? cat.icon : ""
    };
  }

  /* ===== STAGE 4: DRAG-DROP & SVG CONNECTIONS ===== */

  function showCanvasToast(message) {
    canvasToast.textContent = message;
    canvasToast.hidden = false;
    statusMessage.textContent = message;
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      canvasToast.hidden = true;
    }, 2800);
  }

  function generateConnectionId() {
    return `conn_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`;
  }

  function getPortWorldPosition(nodeId, portType) {
    if (!activeWorkflow) return { x: 0, y: 0 };
    const node = activeWorkflow.nodes.find((n) => n.id === nodeId);
    if (!node) return { x: 0, y: 0 };
    const el = nodesLayer.querySelector(`.wf-node[data-node-id="${nodeId}"]`);
    const height = el ? el.offsetHeight : 96;
    const width = el ? el.offsetWidth : 240;
    return {
      x: portType === "out" ? node.x + width : node.x,
      y: node.y + height / 2
    };
  }

  function buildBezierPath(x1, y1, x2, y2) {
    const dx = Math.max(48, Math.abs(x2 - x1) * 0.45);
    return `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
  }

  function hasPath(startId, targetId) {
    const visited = new Set();
    const queue = [startId];
    while (queue.length) {
      const curr = queue.shift();
      if (curr === targetId) return true;
      if (visited.has(curr)) continue;
      visited.add(curr);
      (activeWorkflow.connections || []).forEach((conn) => {
        if (conn.fromNodeId === curr && !visited.has(conn.toNodeId)) {
          queue.push(conn.toNodeId);
        }
      });
    }
    return false;
  }

  function validateConnection(fromNodeId, toNodeId) {
    if (!activeWorkflow) return "No active workflow.";
    if (fromNodeId === toNodeId) return "Cannot connect a node to itself.";
    const fromNode = activeWorkflow.nodes.find((n) => n.id === fromNodeId);
    const toNode = activeWorkflow.nodes.find((n) => n.id === toNodeId);
    if (!fromNode || !toNode) return "Invalid connection endpoints.";
    if (fromNode.type === "end" || toNode.type === "start") {
      return "Invalid port direction for structural node.";
    }
    const duplicate = activeWorkflow.connections.some(
      (c) => c.fromNodeId === fromNodeId && c.toNodeId === toNodeId
    );
    if (duplicate) return "These nodes are already connected.";
    if (hasPath(toNodeId, fromNodeId)) {
      return "Cannot create a circular connection.";
    }
    return null;
  }

  function renderConnections() {
    if (!activeWorkflow) return;
    const svgNS = "http://www.w3.org/2000/svg";
    const conns = activeWorkflow.connections || [];
    const connectedOut = new Set();
    const connectedIn = new Set();
    const children = [];

    conns.forEach((conn) => {
      const fromPos = getPortWorldPosition(conn.fromNodeId, "out");
      const toPos = getPortWorldPosition(conn.toNodeId, "in");
      connectedOut.add(conn.fromNodeId);
      connectedIn.add(conn.toNodeId);

      const g = document.createElementNS(svgNS, "g");
      g.setAttribute("class", `wf-connection-group${selectedConnectionId === conn.id ? " is-selected" : ""}`);
      g.dataset.connectionId = conn.id;

      const d = buildBezierPath(fromPos.x, fromPos.y, toPos.x, toPos.y);

      const hit = document.createElementNS(svgNS, "path");
      hit.setAttribute("class", "wf-connection-hit");
      hit.setAttribute("d", d);

      const path = document.createElementNS(svgNS, "path");
      path.setAttribute("class", "wf-connection-path");
      path.setAttribute("d", d);

      g.append(hit, path);
      children.push(g);
    });

    if (connectState) {
      const preview = document.createElementNS(svgNS, "path");
      preview.setAttribute("class", "wf-connection-preview");
      preview.setAttribute("d", buildBezierPath(connectState.startX, connectState.startY, connectState.currentX, connectState.currentY));
      children.push(preview);
    }

    connectionsSvg.replaceChildren(...children);

    nodesLayer.querySelectorAll(".wf-port-out").forEach((el) => {
      el.classList.toggle("is-connected", connectedOut.has(el.dataset.nodeId));
    });
    nodesLayer.querySelectorAll(".wf-port-in").forEach((el) => {
      el.classList.toggle("is-connected", connectedIn.has(el.dataset.nodeId));
    });
  }

  function deleteSelectedConnection() {
    if (!activeWorkflow || !selectedConnectionId) return;
    const prev = snapshotGraph();
    activeWorkflow.connections = activeWorkflow.connections.filter((c) => c.id !== selectedConnectionId);
    selectedConnectionId = null;
    pushUndoSnapshot(prev);
    renderConnections();
  }

  function renderCanvasNodes() {
    if (!activeWorkflow) return;
    const nodes = activeWorkflow.nodes || [];
    canvasGuidance.hidden = nodes.length > 0;

    const elements = nodes.map((node) => {
      const el = document.createElement("div");
      el.className = `wf-node${selectedNodeIds.has(node.id) ? " is-selected" : ""}`;
      el.dataset.nodeId = node.id;
      el.tabIndex = 0;
      el.setAttribute("role", "group");
      el.setAttribute("aria-label", `${node.title} node`);
      el.style.left = `${node.x}px`;
      el.style.top = `${node.y}px`;

      const head = document.createElement("div");
      head.className = "wf-node-head";

      const iconMeta = getNodeIconMarkup(node);
      const icon = document.createElement("span");
      icon.className = `wf-node-icon ${iconMeta.cls}`;
      icon.setAttribute("aria-hidden", "true");
      icon.innerHTML = iconMeta.svg;

      const title = document.createElement("span");
      title.className = "wf-node-title";
      title.textContent = node.title;
      title.title = node.title;

      const menuBtn = document.createElement("button");
      menuBtn.type = "button";
      menuBtn.className = "wf-node-menu-btn";
      menuBtn.dataset.nodeMenuToggle = node.id;
      menuBtn.setAttribute("aria-label", `Actions for ${node.title}`);
      menuBtn.innerHTML = '<svg viewBox="0 0 16 16" fill="none"><circle cx="3.5" cy="8" r="1.2" fill="currentColor"/><circle cx="8" cy="8" r="1.2" fill="currentColor"/><circle cx="12.5" cy="8" r="1.2" fill="currentColor"/></svg>';

      head.append(icon, title, menuBtn);

      const menu = document.createElement("div");
      menu.className = "wf-node-menu";
      menu.hidden = openNodeMenuId !== node.id;
      menu.innerHTML = `<button type="button" data-node-action="duplicate" data-node-id="${node.id}">Duplicate</button><button type="button" class="is-danger" data-node-action="delete" data-node-id="${node.id}">Delete</button>`;

      const desc = document.createElement("p");
      desc.className = "wf-node-desc";
      desc.textContent = node.description || "";

      const foot = document.createElement("div");
      foot.className = "wf-node-foot";

      const state = document.createElement("span");
      const isStruct = node.type === "start" || node.type === "end";
      state.className = `wf-node-state ${isStruct ? "is-structure" : ""}`;
      state.innerHTML = `<span class="wf-node-state-dot" aria-hidden="true"></span><span>${isStruct ? "Structure" : "API pending"}</span>`;

      foot.append(state);

      if (node.processorId) {
        const proc = document.createElement("code");
        proc.className = "wf-lib-proc-id";
        proc.textContent = node.processorId;
        foot.append(proc);
      }

      if (node.type !== "start") {
        const portIn = document.createElement("span");
        portIn.className = "wf-port wf-port-in";
        portIn.dataset.port = "in";
        portIn.dataset.nodeId = node.id;
        el.append(portIn);
      }

      if (node.type !== "end") {
        const portOut = document.createElement("span");
        portOut.className = "wf-port wf-port-out";
        portOut.dataset.port = "out";
        portOut.dataset.nodeId = node.id;
        el.append(portOut);
      }

      el.append(head, menu, desc, foot);
      return el;
    });

    nodesLayer.replaceChildren(...elements);
    renderConnections();
    renderInspector();
    renderValidation();
    renderMinimap();
    syncStudioHeader();
  }

  /* ===== STAGE 8: MINIMAP, SHORTCUTS & RESPONSIVE DRAWERS ===== */

  function renderMinimap() {
    if (!activeWorkflow || !minimapVisible || !minimapSvg) return;
    const rect = canvasPane.getBoundingClientRect();
    const viewW = (rect.width || 800) / zoom;
    const viewH = (rect.height || 600) / zoom;
    const viewX = -panX / zoom;
    const viewY = -panY / zoom;

    let minX = viewX;
    let minY = viewY;
    let maxX = viewX + viewW;
    let maxY = viewY + viewH;

    (activeWorkflow.nodes || []).forEach((n) => {
      minX = Math.min(minX, n.x - 40);
      minY = Math.min(minY, n.y - 40);
      maxX = Math.max(maxX, n.x + 280);
      maxY = Math.max(maxY, n.y + 140);
    });

    const worldW = Math.max(400, maxX - minX);
    const worldH = Math.max(260, maxY - minY);
    const mapW = 180;
    const mapH = 116;
    const scale = Math.min((mapW - 12) / worldW, (mapH - 12) / worldH);
    const offsetX = (mapW - worldW * scale) / 2;
    const offsetY = (mapH - worldH * scale) / 2;

    minimapBounds = { minX, minY, scale, offsetX, offsetY };

    const svgNS = "http://www.w3.org/2000/svg";
    const items = [];

    (activeWorkflow.connections || []).forEach((c) => {
      const from = activeWorkflow.nodes.find((n) => n.id === c.fromNodeId);
      const to = activeWorkflow.nodes.find((n) => n.id === c.toNodeId);
      if (!from || !to) return;
      const line = document.createElementNS(svgNS, "line");
      line.setAttribute("x1", String(offsetX + (from.x + 240 - minX) * scale));
      line.setAttribute("y1", String(offsetY + (from.y + 46 - minY) * scale));
      line.setAttribute("x2", String(offsetX + (to.x - minX) * scale));
      line.setAttribute("y2", String(offsetY + (to.y + 46 - minY) * scale));
      line.setAttribute("stroke", "#94A3B8");
      line.setAttribute("stroke-width", "1.2");
      items.push(line);
    });

    (activeWorkflow.nodes || []).forEach((n) => {
      const r = document.createElementNS(svgNS, "rect");
      r.setAttribute("x", String(offsetX + (n.x - minX) * scale));
      r.setAttribute("y", String(offsetY + (n.y - minY) * scale));
      r.setAttribute("width", String(Math.max(8, 240 * scale)));
      r.setAttribute("height", String(Math.max(5, 92 * scale)));
      r.setAttribute("rx", "2");
      r.setAttribute("fill", selectedNodeIds.has(n.id) ? "#2563EB" : "#CBD5E1");
      items.push(r);
    });

    const vp = document.createElementNS(svgNS, "rect");
    vp.setAttribute("x", String(offsetX + (viewX - minX) * scale));
    vp.setAttribute("y", String(offsetY + (viewY - minY) * scale));
    vp.setAttribute("width", String(Math.max(10, viewW * scale)));
    vp.setAttribute("height", String(Math.max(8, viewH * scale)));
    vp.setAttribute("rx", "2");
    vp.setAttribute("fill", "rgba(37, 99, 235, 0.08)");
    vp.setAttribute("stroke", "#2563EB");
    vp.setAttribute("stroke-width", "1.25");
    items.push(vp);

    minimapSvg.replaceChildren(...items);
  }

  minimapContainer.addEventListener("pointerdown", (event) => {
    event.stopPropagation();
    if (!minimapBounds || !activeWorkflow) return;
    const mRect = minimapContainer.getBoundingClientRect();
    const cRect = canvasPane.getBoundingClientRect();
    const mx = event.clientX - mRect.left;
    const my = event.clientY - mRect.top;
    const worldX = minimapBounds.minX + (mx - minimapBounds.offsetX) / minimapBounds.scale;
    const worldY = minimapBounds.minY + (my - minimapBounds.offsetY) / minimapBounds.scale;
    panX = (cRect.width / 2) - worldX * zoom;
    panY = (cRect.height / 2) - worldY * zoom;
    applyCanvasTransform();
  });

  function closeDrawers() {
    taskLibraryPanel.classList.remove("is-drawer-open");
    propertiesInspector.classList.remove("is-drawer-open");
    toggleLibraryDrawerBtn.setAttribute("aria-expanded", "false");
    toggleInspectorDrawerBtn.setAttribute("aria-expanded", "false");
  }

  toggleLibraryDrawerBtn.addEventListener("click", () => {
    const next = !taskLibraryPanel.classList.contains("is-drawer-open");
    closeDrawers();
    if (next) {
      taskLibraryPanel.classList.add("is-drawer-open");
      toggleLibraryDrawerBtn.setAttribute("aria-expanded", "true");
    }
  });

  toggleInspectorDrawerBtn.addEventListener("click", () => {
    const next = !propertiesInspector.classList.contains("is-drawer-open");
    closeDrawers();
    if (next) {
      propertiesInspector.classList.add("is-drawer-open");
      toggleInspectorDrawerBtn.setAttribute("aria-expanded", "true");
    }
  });

  closeLibraryDrawerBtn.addEventListener("click", () => {
    closeDrawers();
    toggleLibraryDrawerBtn.focus();
  });

  closeInspectorDrawerBtn.addEventListener("click", () => {
    closeDrawers();
    toggleInspectorDrawerBtn.focus();
  });

  floatCenter.addEventListener("click", centerWorkflow);

  floatMinimapToggle.addEventListener("click", () => {
    minimapVisible = !minimapVisible;
    minimapContainer.hidden = !minimapVisible;
    floatMinimapToggle.setAttribute("aria-pressed", String(minimapVisible));
    if (minimapVisible) renderMinimap();
  });

  shortcutsHelpBtn.addEventListener("click", () => {
    shortcutsDialog.showModal();
  });

  shortcutsCloseBtn.addEventListener("click", () => shortcutsDialog.close());
  shortcutsDialog.addEventListener("click", (event) => {
    if (event.target === shortcutsDialog) shortcutsDialog.close();
  });

  /* ===== STAGE 6: WORKFLOW VALIDATION ===== */

  function validateWorkflow(wf) {
    const issues = [];
    if (!wf) return issues;
    const nodes = Array.isArray(wf.nodes) ? wf.nodes : [];
    const conns = Array.isArray(wf.connections) ? wf.connections : [];
    const nodeMap = new Map(nodes.map((n) => [n.id, n]));

    if (nodes.length === 0) {
      issues.push({
        severity: "error",
        message: "Workflow is empty. Add a Start node, task nodes, and an End node.",
        nodeId: null
      });
      return issues;
    }

    const startNodes = nodes.filter((n) => n.type === "start");
    const endNodes = nodes.filter((n) => n.type === "end");
    const taskNodes = nodes.filter((n) => n.type === "task");

    if (startNodes.length === 0) {
      issues.push({ severity: "error", message: "Missing Start node.", nodeId: null });
    } else if (startNodes.length > 1) {
      issues.push({
        severity: "warning",
        message: `Multiple Start nodes (${startNodes.length}) found; expected one entry point.`,
        nodeId: startNodes[1].id
      });
    }

    if (endNodes.length === 0) {
      issues.push({ severity: "error", message: "Missing End node.", nodeId: null });
    } else if (endNodes.length > 1) {
      issues.push({
        severity: "warning",
        message: `Multiple End nodes (${endNodes.length}) found.`,
        nodeId: endNodes[1].id
      });
    }

    const seenPairs = new Set();
    conns.forEach((c) => {
      const fromNode = nodeMap.get(c.fromNodeId);
      const toNode = nodeMap.get(c.toNodeId);
      if (!fromNode || !toNode) {
        issues.push({ severity: "error", message: "Connection references a missing node.", nodeId: null });
        return;
      }
      if (c.fromNodeId === c.toNodeId) {
        issues.push({ severity: "error", message: `${fromNode.title} cannot connect to itself.`, nodeId: fromNode.id });
        return;
      }
      if (fromNode.type === "end" || toNode.type === "start") {
        issues.push({ severity: "error", message: `Invalid connection direction between ${fromNode.title} and ${toNode.title}.`, nodeId: fromNode.id });
      }
      const key = `${c.fromNodeId}->${c.toNodeId}`;
      if (seenPairs.has(key)) {
        issues.push({ severity: "error", message: `Duplicate connection between ${fromNode.title} and ${toNode.title}.`, nodeId: fromNode.id });
      } else {
        seenPairs.add(key);
      }
    });

    nodes.forEach((node) => {
      const hasIn = conns.some((c) => c.toNodeId === node.id);
      const hasOut = conns.some((c) => c.fromNodeId === node.id);
      if (node.type === "start" && !hasOut) {
        issues.push({ severity: "warning", message: "Start node has no outgoing connection.", nodeId: node.id });
      } else if (node.type === "end" && !hasIn) {
        issues.push({ severity: "warning", message: "End node has no incoming connection.", nodeId: node.id });
      } else if (node.type === "task") {
        if (!hasIn && !hasOut) {
          issues.push({ severity: "warning", message: `${node.title} is disconnected from the workflow.`, nodeId: node.id });
        } else if (!hasIn || !hasOut) {
          issues.push({
            severity: "warning",
            message: `${node.title} is missing ${!hasIn ? "an incoming" : "an outgoing"} connection.`,
            nodeId: node.id
          });
        }
      }
    });

    if (taskNodes.length > 0) {
      issues.push({
        severity: "warning",
        message: "Task configuration integration is not available yet (execution API pending).",
        nodeId: taskNodes[0].id
      });
    }

    return issues;
  }

  function renderValidation() {
    if (!activeWorkflow) return;
    const issues = validateWorkflow(activeWorkflow);
    const errors = issues.filter((i) => i.severity === "error").length;
    const warnings = issues.filter((i) => i.severity === "warning").length;

    validationSummaryText.textContent = `${errors} ${errors === 1 ? "error" : "errors"} · ${warnings} ${warnings === 1 ? "warning" : "warnings"}`;
    validationSummaryBtn.classList.toggle("has-errors", errors > 0);
    validationSummaryBtn.classList.toggle("has-warnings", errors === 0 && warnings > 0);

    const pills = [];
    if (errors > 0) pills.push(`<span class="wf-val-pill is-error">${errors} ${errors === 1 ? "error" : "errors"}</span>`);
    if (warnings > 0) pills.push(`<span class="wf-val-pill is-warning">${warnings} ${warnings === 1 ? "warning" : "warnings"}</span>`);
    if (errors === 0 && warnings === 0) pills.push('<span class="wf-val-pill is-ok">Valid structure</span>');
    validationPanelCounts.innerHTML = pills.join("");

    if (issues.length === 0) {
      validationList.innerHTML = '<li><div class="wf-validation-item"><span class="wf-val-sev is-ok">OK</span><span>No structural issues detected.</span></div></li>';
      return;
    }

    validationList.replaceChildren(
      ...issues.map((issue) => {
        const li = document.createElement("li");
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "wf-validation-item";
        if (issue.nodeId) btn.dataset.focusNodeId = issue.nodeId;

        const sev = document.createElement("span");
        sev.className = `wf-val-sev ${issue.severity === "error" ? "is-error" : "is-warning"}`;
        sev.textContent = issue.severity === "error" ? "Error" : "Warn";

        const msg = document.createElement("span");
        msg.textContent = issue.message;

        btn.append(sev, msg);
        li.append(btn);
        return li;
      })
    );
  }

  validationSummaryBtn.addEventListener("click", () => {
    const nextOpen = validationPanel.hidden;
    validationPanel.hidden = !nextOpen;
    validationSummaryBtn.setAttribute("aria-expanded", String(nextOpen));
    if (nextOpen) renderValidation();
  });

  validationCloseBtn.addEventListener("click", () => {
    validationPanel.hidden = true;
    validationSummaryBtn.setAttribute("aria-expanded", "false");
  });

  validationList.addEventListener("click", (event) => {
    const btn = event.target.closest("button[data-focus-node-id]");
    if (!btn || !activeWorkflow) return;
    const nodeId = btn.dataset.focusNodeId;
    selectedNodeIds.clear();
    selectedNodeIds.add(nodeId);
    selectedConnectionId = null;
    renderCanvasNodes();
  });

  /* ===== STAGE 5: PROPERTIES INSPECTOR ===== */

  function getNodeCategoryLabel(node) {
    if (node.type === "start" || node.type === "end") return "Structural node";
    const cat = catalog.find((c) => c.id === node.categoryId);
    return cat ? cat.title : "Task";
  }

  function getNodeValidationSummary(node) {
    const conns = activeWorkflow ? activeWorkflow.connections || [] : [];
    const hasIn = conns.some((c) => c.toNodeId === node.id);
    const hasOut = conns.some((c) => c.fromNodeId === node.id);
    if (node.type === "start") {
      return hasOut
        ? { ok: true, text: "Start node connected to downstream workflow." }
        : { ok: false, text: "Connect Start output to the first task node." };
    }
    if (node.type === "end") {
      return hasIn
        ? { ok: true, text: "End node receives upstream workflow output." }
        : { ok: false, text: "Connect a task output to End." };
    }
    if (!hasIn && !hasOut) {
      return { ok: false, text: "Node is disconnected. Add incoming or outgoing connections." };
    }
    if (!hasIn || !hasOut) {
      return { ok: false, text: !hasIn ? "Missing incoming connection." : "Missing outgoing connection." };
    }
    return { ok: true, text: "Connected in flow. Configuration integration is not available yet." };
  }

  function renderInspector() {
    if (!activeWorkflow || selectedNodeIds.size === 0) {
      inspectorBadge.hidden = true;
      inspectorEmpty.hidden = false;
      inspectorContent.hidden = true;
      inspectorContent.replaceChildren();
      return;
    }

    if (selectedNodeIds.size > 1) {
      inspectorBadge.hidden = false;
      inspectorBadge.textContent = `${selectedNodeIds.size} selected`;
      inspectorEmpty.hidden = true;
      inspectorContent.hidden = false;
      inspectorContent.innerHTML = `
        <div class="wf-insp-body">
          <div class="wf-insp-notice">
            <strong>Multiple nodes selected</strong>
            ${selectedNodeIds.size} nodes are currently selected on the canvas. Drag any selected node to move them together, or use the actions below.
          </div>
        </div>
        <div class="wf-insp-actions">
          <button class="wf-card-action-btn" id="insp-multi-dup" type="button">Duplicate all</button>
          <button class="wf-card-action-btn is-danger" id="insp-multi-del" type="button">Delete all</button>
        </div>
      `;
      return;
    }

    const nodeId = Array.from(selectedNodeIds)[0];
    const node = activeWorkflow.nodes.find((n) => n.id === nodeId);
    if (!node) {
      inspectorBadge.hidden = true;
      inspectorEmpty.hidden = false;
      inspectorContent.hidden = true;
      return;
    }

    inspectorBadge.hidden = false;
    inspectorBadge.textContent = node.type === "task" ? "Task" : "Structure";
    inspectorEmpty.hidden = true;
    inspectorContent.hidden = false;

    const iconMeta = getNodeIconMarkup(node);
    const categoryLabel = getNodeCategoryLabel(node);
    const conns = activeWorkflow.connections || [];
    const upstream = conns
      .filter((c) => c.toNodeId === node.id)
      .map((c) => activeWorkflow.nodes.find((n) => n.id === c.fromNodeId))
      .filter(Boolean);
    const downstream = conns
      .filter((c) => c.fromNodeId === node.id)
      .map((c) => activeWorkflow.nodes.find((n) => n.id === c.toNodeId))
      .filter(Boolean);
    const validation = getNodeValidationSummary(node);

    const header = document.createElement("div");
    header.className = "wf-insp-header";
    header.innerHTML = `
      <div class="wf-insp-title-row">
        <span class="wf-node-icon ${iconMeta.cls}" aria-hidden="true">${iconMeta.svg}</span>
        <div class="wf-insp-title-wrap">
          <h3 class="wf-insp-name"></h3>
          <span class="wf-insp-category"></span>
        </div>
      </div>
      ${node.processorId ? `<code class="wf-insp-proc"></code>` : ""}
      <p class="wf-insp-desc"></p>
    `;
    header.querySelector(".wf-insp-name").textContent = node.title;
    header.querySelector(".wf-insp-category").textContent = categoryLabel;
    if (node.processorId) header.querySelector(".wf-insp-proc").textContent = node.processorId;
    header.querySelector(".wf-insp-desc").textContent = node.description || "";

    const tabs = document.createElement("div");
    tabs.className = "wf-insp-tabs";
    tabs.setAttribute("role", "tablist");
    tabs.setAttribute("aria-label", "Node properties tabs");
    const tabDefs = [
      { id: "parameters", label: "Parameters" },
      { id: "input", label: "Input" },
      { id: "output", label: "Output" },
      { id: "advanced", label: "Advanced" }
    ];
    tabDefs.forEach((t) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "wf-insp-tab";
      btn.role = "tab";
      btn.dataset.inspTab = t.id;
      btn.setAttribute("aria-selected", String(activeInspectorTab === t.id));
      btn.textContent = t.label;
      tabs.append(btn);
    });

    const body = document.createElement("div");
    body.className = "wf-insp-body";

    if (activeInspectorTab === "parameters") {
      const notice = document.createElement("div");
      notice.className = "wf-insp-notice";
      if (node.type === "task") {
        notice.innerHTML = "<strong>Parameters</strong>Configuration integration is not available yet.";
      } else {
        notice.innerHTML = `<strong>Structural Node</strong>${node.type === "start" ? "Marks the entry point of this workflow." : "Marks the exit point of this workflow."}`;
      }

      const renameWrap = document.createElement("div");
      renameWrap.innerHTML = `
        <label class="wf-field-label" for="insp-rename-input">Node label</label>
        <div class="wf-insp-rename-row">
          <input class="wf-text-input" id="insp-rename-input" type="text" maxlength="60">
          <button class="wf-card-action-btn" id="insp-rename-save" type="button">Rename</button>
        </div>
      `;
      renameWrap.querySelector("#insp-rename-input").value = node.title;

      const valBox = document.createElement("div");
      valBox.className = `wf-insp-validation${validation.ok ? " is-ok" : ""}`;
      valBox.textContent = validation.text;

      body.append(notice, renameWrap, valBox);
    } else if (activeInspectorTab === "input") {
      if (node.type === "start") {
        body.innerHTML = '<div class="wf-insp-notice"><strong>Input</strong>Start nodes do not accept incoming connections.</div>';
      } else if (!upstream.length) {
        body.innerHTML = '<div class="wf-insp-notice"><strong>Input</strong>No upstream nodes connected yet. Drag from another node’s output connector to this node’s input connector.</div>';
      } else {
        const list = document.createElement("ul");
        list.className = "wf-insp-list";
        upstream.forEach((u) => {
          const li = document.createElement("li");
          li.textContent = u.processorId ? `${u.title} (${u.processorId})` : u.title;
          list.append(li);
        });
        body.append(list);
      }
    } else if (activeInspectorTab === "output") {
      if (node.type === "end") {
        body.innerHTML = '<div class="wf-insp-notice"><strong>Output</strong>End nodes do not emit outgoing connections.</div>';
      } else if (!downstream.length) {
        body.innerHTML = '<div class="wf-insp-notice"><strong>Output</strong>No downstream nodes connected yet. Drag from this node’s output connector to another node’s input connector.</div>';
      } else {
        const list = document.createElement("ul");
        list.className = "wf-insp-list";
        downstream.forEach((d) => {
          const li = document.createElement("li");
          li.textContent = d.processorId ? `${d.title} (${d.processorId})` : d.title;
          list.append(li);
        });
        body.append(list);
      }
    } else if (activeInspectorTab === "advanced") {
      body.innerHTML = `
        <div class="wf-insp-kv">
          <div class="wf-insp-kv-row"><span class="wf-insp-kv-label">Node ID</span><span class="wf-insp-kv-val">${node.id}</span></div>
          <div class="wf-insp-kv-row"><span class="wf-insp-kv-label">Type</span><span class="wf-insp-kv-val">${node.type}</span></div>
          <div class="wf-insp-kv-row"><span class="wf-insp-kv-label">Position</span><span class="wf-insp-kv-val">${node.x}, ${node.y}</span></div>
          <div class="wf-insp-kv-row"><span class="wf-insp-kv-label">Execution API</span><span class="wf-insp-kv-val">${node.type === "task" ? "Pending" : "N/A"}</span></div>
        </div>
      `;
    }

    const actions = document.createElement("div");
    actions.className = "wf-insp-actions";
    actions.innerHTML = `
      <button class="wf-card-action-btn" id="insp-duplicate-btn" type="button">Duplicate</button>
      <button class="wf-card-action-btn is-danger" id="insp-delete-btn" type="button">Delete</button>
    `;

    inspectorContent.replaceChildren(header, tabs, body, actions);
  }

  inspectorContent.addEventListener("click", (event) => {
    const tabBtn = event.target.closest("button[data-insp-tab]");
    if (tabBtn) {
      activeInspectorTab = tabBtn.dataset.inspTab;
      renderInspector();
      return;
    }

    if (event.target.id === "insp-rename-save") {
      if (!activeWorkflow || selectedNodeIds.size !== 1) return;
      const input = document.getElementById("insp-rename-input");
      const nodeId = Array.from(selectedNodeIds)[0];
      const node = activeWorkflow.nodes.find((n) => n.id === nodeId);
      if (!node || !input) return;
      const nextTitle = input.value.trim();
      if (!nextTitle || nextTitle === node.title) return;
      const prev = snapshotGraph();
      node.title = nextTitle;
      pushUndoSnapshot(prev);
      renderCanvasNodes();
      return;
    }

    if (event.target.id === "insp-duplicate-btn" || event.target.id === "insp-multi-dup") {
      duplicateNodesByIds(new Set(selectedNodeIds));
      return;
    }

    if (event.target.id === "insp-delete-btn" || event.target.id === "insp-multi-del") {
      deleteNodesByIds(new Set(selectedNodeIds));
    }
  });

  inspectorContent.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && event.target.id === "insp-rename-input") {
      event.preventDefault();
      const saveBtn = document.getElementById("insp-rename-save");
      if (saveBtn) saveBtn.click();
    }
  });

  connectionsSvg.addEventListener("pointerdown", (event) => {
    const group = event.target.closest(".wf-connection-group");
    if (!group) return;
    event.stopPropagation();
    selectedNodeIds.clear();
    selectedConnectionId = group.dataset.connectionId;
    renderCanvasNodes();
  });

  nodesLayer.addEventListener("pointerdown", (event) => {
    const outPort = event.target.closest(".wf-port-out");
    if (outPort && activeWorkflow) {
      event.stopPropagation();
      const fromNodeId = outPort.dataset.nodeId;
      const startPos = getPortWorldPosition(fromNodeId, "out");
      connectState = {
        fromNodeId,
        startX: startPos.x,
        startY: startPos.y,
        currentX: startPos.x,
        currentY: startPos.y
      };
      selectedConnectionId = null;
      renderConnections();
      renderMinimap();
      return;
    }

    if (event.target.closest(".wf-port-in")) {
      event.stopPropagation();
      return;
    }

    const menuBtn = event.target.closest("button[data-node-menu-toggle]");
    if (menuBtn) {
      event.stopPropagation();
      const nid = menuBtn.dataset.nodeMenuToggle;
      openNodeMenuId = openNodeMenuId === nid ? null : nid;
      renderCanvasNodes();
      return;
    }

    const menuActionBtn = event.target.closest("button[data-node-action]");
    if (menuActionBtn) {
      event.stopPropagation();
      const { nodeAction, nodeId } = menuActionBtn.dataset;
      if (nodeAction === "duplicate") duplicateNodesByIds(new Set([nodeId]));
      if (nodeAction === "delete") deleteNodesByIds(new Set([nodeId]));
      return;
    }

    const nodeEl = event.target.closest(".wf-node");
    if (!nodeEl || !activeWorkflow) return;
    event.stopPropagation();
    openNodeMenuId = null;
    selectedConnectionId = null;

    const nodeId = nodeEl.dataset.nodeId;
    const isMulti = event.shiftKey || event.ctrlKey || event.metaKey;
    if (isMulti) {
      if (selectedNodeIds.has(nodeId)) {
        selectedNodeIds.delete(nodeId);
      } else {
        selectedNodeIds.add(nodeId);
      }
    } else if (!selectedNodeIds.has(nodeId)) {
      selectedNodeIds.clear();
      selectedNodeIds.add(nodeId);
    }

    renderCanvasNodes();

    const startPositions = new Map();
    activeWorkflow.nodes.forEach((n) => {
      if (selectedNodeIds.has(n.id)) startPositions.set(n.id, { x: n.x, y: n.y });
    });

    if (!startPositions.size) return;

    dragState = {
      startClientX: event.clientX,
      startClientY: event.clientY,
      startPositions,
      prevSnapshot: snapshotGraph(),
      moved: false
    };
  });

  canvasPane.addEventListener("pointerdown", (event) => {
    if (event.target.closest(".wf-node, .wf-canvas-floating, .wf-canvas-guidance, .wf-connection-group, .wf-validation-panel, .wf-canvas-toast")) return;
    if (openNodeMenuId || selectedNodeIds.size || selectedConnectionId) {
      openNodeMenuId = null;
      selectedNodeIds.clear();
      selectedConnectionId = null;
      renderCanvasNodes();
    }
    panState = {
      startClientX: event.clientX,
      startClientY: event.clientY,
      startPanX: panX,
      startPanY: panY
    };
    canvasPane.classList.add("is-panning");
  });

  window.addEventListener("pointermove", (event) => {
    if (connectState && activeWorkflow) {
      const rect = canvasPane.getBoundingClientRect();
      connectState.currentX = (event.clientX - rect.left - panX) / zoom;
      connectState.currentY = (event.clientY - rect.top - panY) / zoom;
      nodesLayer.querySelectorAll(".wf-port-in").forEach((p) => p.classList.remove("is-connecting-target"));
      const hovered = document.elementFromPoint(event.clientX, event.clientY);
      const inPort = hovered && hovered.closest(".wf-port-in");
      if (inPort && inPort.dataset.nodeId !== connectState.fromNodeId) {
        inPort.classList.add("is-connecting-target");
      }
      renderConnections();
      renderMinimap();
      return;
    }

    if (dragState && activeWorkflow) {
      const dx = (event.clientX - dragState.startClientX) / zoom;
      const dy = (event.clientY - dragState.startClientY) / zoom;
      if (Math.abs(dx) > 1 || Math.abs(dy) > 1) dragState.moved = true;
      activeWorkflow.nodes.forEach((n) => {
        const origin = dragState.startPositions.get(n.id);
        if (!origin) return;
        n.x = Math.round(origin.x + dx);
        n.y = Math.round(origin.y + dy);
        const el = nodesLayer.querySelector(`.wf-node[data-node-id="${n.id}"]`);
        if (el) {
          el.style.left = `${n.x}px`;
          el.style.top = `${n.y}px`;
        }
      });
      renderConnections();
      renderMinimap();
      return;
    }

    if (panState) {
      panX = panState.startPanX + (event.clientX - panState.startClientX);
      panY = panState.startPanY + (event.clientY - panState.startClientY);
      applyCanvasTransform();
    }
  });

  window.addEventListener("pointerup", (event) => {
    if (connectState && activeWorkflow) {
      nodesLayer.querySelectorAll(".wf-port-in").forEach((p) => p.classList.remove("is-connecting-target"));
      const hovered = document.elementFromPoint(event.clientX, event.clientY);
      const inPort = hovered && hovered.closest(".wf-port-in");
      if (inPort) {
        const toNodeId = inPort.dataset.nodeId;
        const err = validateConnection(connectState.fromNodeId, toNodeId);
        if (err) {
          showCanvasToast(err);
        } else {
          const prev = snapshotGraph();
          activeWorkflow.connections.push({
            id: generateConnectionId(),
            fromNodeId: connectState.fromNodeId,
            toNodeId
          });
          pushUndoSnapshot(prev);
        }
      }
      connectState = null;
      renderConnections();
      renderInspector();
      renderValidation();
      renderMinimap();
      return;
    }

    if (dragState) {
      if (dragState.moved) {
        pushUndoSnapshot(dragState.prevSnapshot);
        renderInspector();
      }
      dragState = null;
    }
    if (panState) {
      panState = null;
      canvasPane.classList.remove("is-panning");
    }
  });

  /* Drag-and-drop from Task Library & Structure onto Canvas */
  addStartNodeBtn.addEventListener("dragstart", (event) => {
    if (event.dataTransfer) {
      event.dataTransfer.setData("text/plain", "struct:start");
      event.dataTransfer.effectAllowed = "copy";
    }
  });

  addEndNodeBtn.addEventListener("dragstart", (event) => {
    if (event.dataTransfer) {
      event.dataTransfer.setData("text/plain", "struct:end");
      event.dataTransfer.effectAllowed = "copy";
    }
  });

  canvasPane.addEventListener("dragover", (event) => {
    if (!activeWorkflow) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
    canvasPane.classList.add("is-drop-target");
  });

  canvasPane.addEventListener("dragleave", (event) => {
    if (event.target === canvasPane) {
      canvasPane.classList.remove("is-drop-target");
    }
  });

  canvasPane.addEventListener("drop", (event) => {
    canvasPane.classList.remove("is-drop-target");
    if (!activeWorkflow || !event.dataTransfer) return;
    event.preventDefault();
    const payload = event.dataTransfer.getData("text/plain");
    if (!payload) return;
    const rect = canvasPane.getBoundingClientRect();
    const coords = {
      x: Math.round((event.clientX - rect.left - panX) / zoom - 120),
      y: Math.round((event.clientY - rect.top - panY) / zoom - 46)
    };
    if (payload === "struct:start") {
      addStructuralNode("start", coords);
    } else if (payload === "struct:end") {
      addStructuralNode("end", coords);
    } else {
      const found = findTaskById(payload);
      if (found) addTaskNode(found.cat, found.task, coords);
    }
  });

  canvasPane.addEventListener("wheel", (event) => {
    event.preventDefault();
    const delta = event.deltaY < 0 ? 0.1 : -0.1;
    setZoom(zoom + delta, event.clientX, event.clientY);
  }, { passive: false });

  btnZoomIn.addEventListener("click", () => setZoom(zoom + 0.15));
  floatZoomIn.addEventListener("click", () => setZoom(zoom + 0.15));
  btnZoomOut.addEventListener("click", () => setZoom(zoom - 0.15));
  floatZoomOut.addEventListener("click", () => setZoom(zoom - 0.15));
  btnFit.addEventListener("click", fitCanvasToNodes);
  floatFit.addEventListener("click", fitCanvasToNodes);
  btnArrange.addEventListener("click", autoArrangeNodes);
  btnUndo.addEventListener("click", performUndo);
  btnRedo.addEventListener("click", performRedo);
  addStartNodeBtn.addEventListener("click", () => addStructuralNode("start"));
  addEndNodeBtn.addEventListener("click", () => addStructuralNode("end"));

  document.addEventListener("keydown", (event) => {
    if (!activeWorkflow || studioView.hidden) return;
    const tag = event.target && event.target.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;

    const mod = event.ctrlKey || event.metaKey;
    if (mod && event.key.toLowerCase() === "z" && !event.shiftKey) {
      event.preventDefault();
      performUndo();
    } else if (mod && ((event.key.toLowerCase() === "z" && event.shiftKey) || event.key.toLowerCase() === "y")) {
      event.preventDefault();
      performRedo();
    } else if (mod && event.key.toLowerCase() === "s") {
      event.preventDefault();
      saveActiveDraft();
    } else if (mod && event.key.toLowerCase() === "d" && selectedNodeIds.size) {
      event.preventDefault();
      duplicateNodesByIds(selectedNodeIds);
    } else if (mod && event.key.toLowerCase() === "c" && selectedNodeIds.size) {
      clipboardNodes = activeWorkflow.nodes
        .filter((n) => selectedNodeIds.has(n.id))
        .map((n) => JSON.parse(JSON.stringify(n)));
    } else if (mod && event.key.toLowerCase() === "v" && clipboardNodes.length) {
      event.preventDefault();
      const prev = snapshotGraph();
      const newIds = [];
      clipboardNodes.forEach((src) => {
        const copy = { ...JSON.parse(JSON.stringify(src)), id: generateNodeId(), x: src.x + 28, y: src.y + 28 };
        activeWorkflow.nodes.push(copy);
        newIds.push(copy.id);
      });
      selectedNodeIds.clear();
      newIds.forEach((id) => selectedNodeIds.add(id));
      pushUndoSnapshot(prev);
      renderCanvasNodes();
    } else if ((event.key === "Delete" || event.key === "Backspace") && selectedConnectionId) {
      event.preventDefault();
      deleteSelectedConnection();
    } else if ((event.key === "Delete" || event.key === "Backspace") && selectedNodeIds.size) {
      event.preventDefault();
      deleteNodesByIds(new Set(selectedNodeIds));
    } else if (event.key === "?") {
      event.preventDefault();
      if (shortcutsDialog.open) {
        shortcutsDialog.close();
      } else {
        shortcutsDialog.showModal();
      }
    } else if (event.key === "Escape") {
      if (shortcutsDialog.open) {
        shortcutsDialog.close();
        return;
      }
      closeDrawers();
      openNodeMenuId = null;
      selectedNodeIds.clear();
      selectedConnectionId = null;
      connectState = null;
      renderCanvasNodes();
    }
  });

  workflowSearch.addEventListener("input", renderDashboard);
  workflowSort.addEventListener("change", renderDashboard);

  renderLibraryFilters();
  renderTaskLibrary();
  renderDashboard();
})();
