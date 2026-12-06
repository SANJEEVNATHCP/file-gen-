(() => {
  const categories = window.FileFlowCatalog ? window.FileFlowCatalog.categories : [];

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

  const requestedCategory = new URLSearchParams(window.location.search).get("category");
  let activeCategory = categories.some((category) => category.id === requestedCategory)
    ? requestedCategory
    : "all";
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
    const card = document.createElement("a");
    card.href = task.href || `task.html?id=${encodeURIComponent(task.id)}`;
    card.className = "catalog-card";
    card.dataset.processorId = task.id;
    card.dataset.taskName = task.name;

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

    card.append(top, title, desc);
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
    if (!card || card.tagName === "A") return;
    const processorId = card.dataset.processorId;
    const taskName = card.dataset.taskName;
    const wasSelected = selectedTaskId === processorId;
    selectedTaskId = wasSelected ? null : processorId;
    renderCatalog();
    if (catalogStatusEl) {
      catalogStatusEl.textContent = wasSelected
        ? "Task selection cleared. Processing is not connected yet."
        : `${taskName} (${processorId}) selected. Task setup and processing are unavailable in this frontend preview.`;
    }
  });

  renderFilterPills();
  renderCatalog();
})();
