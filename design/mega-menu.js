(() => {
  const catalog = window.FileFlowCatalog;
  if (!catalog || !Array.isArray(catalog.categories)) return;

  const header = document.querySelector(".site-header");
  const trigger = document.getElementById("all-tasks-trigger");
  const mobileNav = document.querySelector(".mobile-nav");
  if (!header || !trigger) return;

  const CALCULATOR_ICON =
    '<svg viewBox="0 0 24 24" fill="none"><rect x="4.5" y="3.5" width="15" height="17" rx="2" stroke="currentColor" stroke-width="1.55"/><path d="M8 7.5h8M8 12h2m4 0h2M8 15.5h2m4 0h2" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>';

  function buildMegaGroups() {
    const groups = [];
    let calcTask = null;

    for (const cat of catalog.categories) {
      const normalTasks = [];
      for (const task of cat.tasks) {
        if (task.id === "spreadsheet.calculator") {
          calcTask = task;
        } else {
          normalTasks.push(task);
        }
      }
      const titleMap = {
        pdf: "PDF Tools",
        image: "Image Tools",
        sheet: "Spreadsheet Tools",
        csv: "CSV Tools",
        doc: "Word & Document Tools",
        ppt: "PowerPoint Tools",
        archive: "Archive Tools",
        text: "Text Tools"
      };
      groups.push({
        id: cat.id,
        title: titleMap[cat.id] || cat.title,
        icon: cat.icon,
        tasks: normalTasks
      });
    }

    if (calcTask) {
      groups.push({
        id: "calculator",
        title: "Calculators",
        icon: CALCULATOR_ICON,
        tasks: [calcTask]
      });
    }

    return groups;
  }

  const groups = buildMegaGroups();
  const totalCount = groups.reduce((sum, g) => sum + g.tasks.length, 0);
  let liveTasksMap = null;
  let isOpen = false;
  let hoverOpenTimer = null;
  let hoverCloseTimer = null;

  function taskHref(task) {
    return task.href || `task.html?id=${encodeURIComponent(task.id)}`;
  }

  function createMenuPanel() {
    const panel = document.createElement("div");
    panel.id = "all-tasks-mega-menu";
    panel.className = "mega-menu";
    panel.setAttribute("role", "region");
    panel.setAttribute("aria-label", "All FileFlow tasks");
    panel.hidden = true;

    const inner = document.createElement("div");
    inner.className = "shell mega-menu-inner";

    const topBar = document.createElement("div");
    topBar.className = "mega-menu-topbar";

    const searchWrap = document.createElement("label");
    searchWrap.className = "mega-search-field";
    searchWrap.innerHTML =
      '<svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><circle cx="9" cy="9" r="5.5" stroke="currentColor" stroke-width="1.6"/><path d="m13.2 13.2 3.5 3.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>';

    const searchInput = document.createElement("input");
    searchInput.type = "search";
    searchInput.id = "mega-menu-search";
    searchInput.placeholder = `Search all ${totalCount} tools by name or category…`;
    searchInput.autocomplete = "off";
    searchInput.setAttribute("aria-label", "Search all tasks");
    searchWrap.append(searchInput);

    const metaRow = document.createElement("div");
    metaRow.className = "mega-menu-meta";

    const countBadge = document.createElement("span");
    countBadge.className = "mega-count-badge";
    countBadge.textContent = `${totalCount} tools`;

    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "mega-close-btn";
    closeBtn.setAttribute("aria-label", "Close All Tasks menu");
    closeBtn.innerHTML =
      '<svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m5 5 10 10M15 5 5 15" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>';
    closeBtn.addEventListener("click", () => closeMenu(true));

    metaRow.append(countBadge, closeBtn);
    topBar.append(searchWrap, metaRow);

    const grid = document.createElement("div");
    grid.className = "mega-menu-grid";

    const emptyState = document.createElement("div");
    emptyState.className = "mega-menu-empty";
    emptyState.hidden = true;
    emptyState.innerHTML =
      "<p><strong>No matching tools found.</strong> Try searching by format (PDF, PNG, XLSX, CSV) or clear your filter.</p>";

    function renderGrid(query = "") {
      const q = query.trim().toLowerCase();
      grid.replaceChildren();
      let visibleCount = 0;

      for (const group of groups) {
        const catMatches = q && group.title.toLowerCase().includes(q);
        const filtered = group.tasks.filter((t) => {
          if (!q || catMatches) return true;
          return (
            t.name.toLowerCase().includes(q) ||
            t.id.toLowerCase().includes(q) ||
            t.desc.toLowerCase().includes(q)
          );
        });
        if (filtered.length === 0) continue;
        visibleCount += filtered.length;

        const col = document.createElement("section");
        col.className = "mega-col";
        col.setAttribute("aria-label", group.title);

        const colHead = document.createElement("div");
        colHead.className = "mega-col-head";
        const colTitle = document.createElement("h3");
        colTitle.textContent = group.title;
        const colCount = document.createElement("span");
        colCount.className = "mega-col-count";
        colCount.textContent = String(filtered.length);
        colHead.append(colTitle, colCount);

        const list = document.createElement("ul");
        list.className = "mega-task-list";

        for (const task of filtered) {
          const li = document.createElement("li");
          const link = document.createElement("a");
          link.className = "mega-task-link";
          link.href = taskHref(task);
          link.title = task.desc;

          const iconSpan = document.createElement("span");
          iconSpan.className = `mega-task-icon icon-${group.id}`;
          iconSpan.setAttribute("aria-hidden", "true");
          iconSpan.innerHTML = group.icon;

          const nameSpan = document.createElement("span");
          nameSpan.className = "mega-task-name";
          nameSpan.textContent = task.name;

          link.append(iconSpan, nameSpan);

          if (liveTasksMap && liveTasksMap.has(task.id)) {
            const live = liveTasksMap.get(task.id);
            if (live.workflowCompatible === false) {
              const tag = document.createElement("span");
              tag.className = "mega-task-pending";
              tag.textContent = "Pending";
              link.append(tag);
            }
          }

          link.addEventListener("click", () => closeMenu(false));
          li.append(link);
          list.append(li);
        }

        col.append(colHead, list);
        grid.append(col);
      }

      emptyState.hidden = visibleCount > 0;
      countBadge.textContent = q
        ? `${visibleCount} of ${totalCount} tools`
        : `${totalCount} tools`;
    }

    searchInput.addEventListener("input", () => renderGrid(searchInput.value));
    renderGrid("");

    inner.append(topBar, grid, emptyState);
    panel.append(inner);
    header.append(panel);

    return { panel, searchInput, renderGrid };
  }

  const { panel, searchInput, renderGrid } = createMenuPanel();

  function openMenu(focusSearch = false) {
    if (isOpen) return;
    isOpen = true;
    panel.hidden = false;
    trigger.setAttribute("aria-expanded", "true");
    header.classList.add("is-mega-open");
    if (focusSearch) {
      requestAnimationFrame(() => searchInput.focus());
    }
  }

  function closeMenu(restoreFocus = false) {
    if (!isOpen) return;
    isOpen = false;
    panel.hidden = true;
    trigger.setAttribute("aria-expanded", "false");
    header.classList.remove("is-mega-open");
    if (restoreFocus) trigger.focus();
  }

  trigger.addEventListener("click", (event) => {
    event.preventDefault();
    if (isOpen) {
      closeMenu(false);
    } else {
      openMenu(true);
    }
  });

  if (window.matchMedia("(hover: hover)").matches) {
    const scheduleOpen = () => {
      clearTimeout(hoverCloseTimer);
      clearTimeout(hoverOpenTimer);
      hoverOpenTimer = setTimeout(() => openMenu(false), 140);
    };
    const scheduleClose = () => {
      clearTimeout(hoverOpenTimer);
      clearTimeout(hoverCloseTimer);
      hoverCloseTimer = setTimeout(() => {
        if (!panel.contains(document.activeElement) && document.activeElement !== trigger) {
          closeMenu(false);
        }
      }, 220);
    };
    trigger.addEventListener("mouseenter", scheduleOpen);
    trigger.addEventListener("mouseleave", scheduleClose);
    panel.addEventListener("mouseenter", () => clearTimeout(hoverCloseTimer));
    panel.addEventListener("mouseleave", scheduleClose);
  }

  document.addEventListener("pointerdown", (event) => {
    if (!isOpen) return;
    if (!panel.contains(event.target) && !trigger.contains(event.target)) {
      closeMenu(false);
    }
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && isOpen) {
      event.preventDefault();
      closeMenu(true);
    }
  });

  // Build collapsible mobile category accordion inside .mobile-nav
  function initMobileAccordion() {
    if (!mobileNav) return;
    const oldLink = mobileNav.querySelector('a[href="all-tasks.html"]');
    if (!oldLink) return;

    const accordion = document.createElement("details");
    accordion.className = "mobile-mega-accordion";

    const summary = document.createElement("summary");
    summary.className = "nav-link mobile-mega-summary";
    summary.innerHTML = `<span>All tasks</span><span class="availability-label">${totalCount} tools</span>`;

    const body = document.createElement("div");
    body.className = "mobile-mega-body";

    const mobileSearch = document.createElement("input");
    mobileSearch.type = "search";
    mobileSearch.className = "mobile-mega-search";
    mobileSearch.placeholder = "Filter tasks…";
    mobileSearch.setAttribute("aria-label", "Filter mobile tasks");

    const listWrap = document.createElement("div");
    listWrap.className = "mobile-mega-groups";

    function renderMobileGroups(query = "") {
      const q = query.trim().toLowerCase();
      listWrap.replaceChildren();
      for (const group of groups) {
        const filtered = group.tasks.filter(
          (t) =>
            !q ||
            group.title.toLowerCase().includes(q) ||
            t.name.toLowerCase().includes(q) ||
            t.id.toLowerCase().includes(q)
        );
        if (filtered.length === 0) continue;

        const catDetails = document.createElement("details");
        catDetails.className = "mobile-cat-details";
        if (q) catDetails.open = true;

        const catSummary = document.createElement("summary");
        catSummary.textContent = `${group.title} (${filtered.length})`;

        const ul = document.createElement("ul");
        ul.className = "mobile-cat-links";
        for (const task of filtered) {
          const li = document.createElement("li");
          const a = document.createElement("a");
          a.href = taskHref(task);
          a.textContent = task.name;
          li.append(a);
          ul.append(li);
        }
        catDetails.append(catSummary, ul);
        listWrap.append(catDetails);
      }
    }

    mobileSearch.addEventListener("input", () => renderMobileGroups(mobileSearch.value));
    renderMobileGroups("");
    body.append(mobileSearch, listWrap);
    accordion.append(summary, body);
    oldLink.replaceWith(accordion);
  }

  initMobileAccordion();

  // Optionally sync live availability from /api/tasks without blocking render
  (async () => {
    const apiCfg = window.FileFlowApi ? window.FileFlowApi.resolveConfig() : { base: "", configured: true };
    if (!apiCfg.configured) return;
    const base = apiCfg.base;
    try {
      const res = await fetch(`${base}/api/tasks`, { method: "GET" });
      if (!res.ok) return;
      const json = await res.json();
      if (json?.success && Array.isArray(json.data?.tasks)) {
        liveTasksMap = new Map(json.data.tasks.map((t) => [t.taskId, t]));
        renderGrid(searchInput.value);
      }
    } catch {
      // Offline fallback already rendered from FileFlowCatalog
    }
  })();
})();
