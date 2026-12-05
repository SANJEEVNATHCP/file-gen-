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
  const mathForm = document.getElementById("sc-math-form");
  const mathOp = document.getElementById("sc-math-op");
  const mathCol1 = document.getElementById("sc-math-col1");
  const mathCol1Label = document.getElementById("sc-math-col1-label");
  const mathCol2Wrap = document.getElementById("sc-math-col2-wrap");
  const mathCol2 = document.getElementById("sc-math-col2");
  const mathCol2Label = document.getElementById("sc-math-col2-label");
  const mathExtraRow = document.getElementById("sc-math-extra-row");
  const mathRankWrap = document.getElementById("sc-math-rank-wrap");
  const mathRankOrder = document.getElementById("sc-math-rank-order");
  const mathScopeWrap = document.getElementById("sc-math-scope-wrap");
  const mathScope = document.getElementById("sc-math-scope");
  const mathMissing = document.getElementById("sc-math-missing");
  const mathInvalid = document.getElementById("sc-math-invalid");
  const mathPrecision = document.getElementById("sc-math-precision");
  const mathRounding = document.getElementById("sc-math-rounding");
  const hasHeadersInput = document.getElementById("sc-has-headers");
  const mathError = document.getElementById("sc-math-error");
  const runCalcBtn = document.getElementById("sc-run-calc-btn");
  const resultsEmpty = document.getElementById("sc-results-empty");

  const condForm = document.getElementById("sc-cond-form");
  const condOp = document.getElementById("sc-cond-op");
  const condTargetWrap = document.getElementById("sc-cond-target-wrap");
  const condTargetCol = document.getElementById("sc-cond-target-col");
  const condCombinator = document.getElementById("sc-cond-combinator");
  const addCondBtn = document.getElementById("sc-add-cond-btn");
  const condListEl = document.getElementById("sc-cond-list");
  const condError = document.getElementById("sc-cond-error");
  const runCondBtn = document.getElementById("sc-run-cond-btn");

  const catForm = document.getElementById("sc-cat-form");
  const catOp = document.getElementById("sc-cat-op");
  const catGroupCol = document.getElementById("sc-cat-group-col");
  const catValWrap = document.getElementById("sc-cat-val-wrap");
  const catValCol = document.getElementById("sc-cat-val-col");
  const catCase = document.getElementById("sc-cat-case");
  const catSort = document.getElementById("sc-cat-sort");
  const catRareWrap = document.getElementById("sc-cat-rare-wrap");
  const catRareThreshold = document.getElementById("sc-cat-rare-threshold");
  const catMapWrap = document.getElementById("sc-cat-map-wrap");
  const addMapBtn = document.getElementById("sc-add-map-btn");
  const catMapListEl = document.getElementById("sc-cat-map-list");
  const catTrim = document.getElementById("sc-cat-trim");
  const catError = document.getElementById("sc-cat-error");
  const runCatBtn = document.getElementById("sc-run-cat-btn");

  const statForm = document.getElementById("sc-stat-form");
  const statOp = document.getElementById("sc-stat-op");
  const statCol1 = document.getElementById("sc-stat-col1");
  const statCol2Wrap = document.getElementById("sc-stat-col2-wrap");
  const statCol2 = document.getElementById("sc-stat-col2");
  const statPctWrap = document.getElementById("sc-stat-pct-wrap");
  const statPct = document.getElementById("sc-stat-pct");
  const statScopeWrap = document.getElementById("sc-stat-scope-wrap");
  const statScope = document.getElementById("sc-stat-scope");
  const statOutlierWrap = document.getElementById("sc-stat-outlier-wrap");
  const statOutlierMethod = document.getElementById("sc-stat-outlier-method");
  const statError = document.getElementById("sc-stat-error");
  const runStatBtn = document.getElementById("sc-run-stat-btn");

  const formulaForm = document.getElementById("sc-formula-form");
  const fnSelect = document.getElementById("sc-fn-select");
  const fnMode = document.getElementById("sc-fn-mode");
  const fnCol1 = document.getElementById("sc-fn-col1");
  const fnCol1Label = document.getElementById("sc-fn-col1-label");
  const fnCol2Wrap = document.getElementById("sc-fn-col2-wrap");
  const fnCol2 = document.getElementById("sc-fn-col2");
  const fnDigitsWrap = document.getElementById("sc-fn-digits-wrap");
  const fnDigits = document.getElementById("sc-fn-digits");
  const fnCriteriaRow = document.getElementById("sc-fn-criteria-row");
  const fnCriteria = document.getElementById("sc-fn-criteria");
  const fnIfTrueWrap = document.getElementById("sc-fn-if-true-wrap");
  const fnIfTrue = document.getElementById("sc-fn-if-true");
  const fnIfFalseWrap = document.getElementById("sc-fn-if-false-wrap");
  const fnIfFalse = document.getElementById("sc-fn-if-false");
  const formulaPreview = document.getElementById("sc-formula-preview");
  const formulaModeNote = document.getElementById("sc-formula-mode-note");
  const formulaError = document.getElementById("sc-formula-error");
  const runFormulaBtn = document.getElementById("sc-run-formula-btn");

  const resultsBody = document.getElementById("sc-results-body");
  const resultHero = document.getElementById("sc-result-hero");
  const resultOpLabel = document.getElementById("sc-result-op-label");
  const resultScalar = document.getElementById("sc-result-scalar");
  const resultMetrics = document.getElementById("sc-result-metrics");
  const resultWarnings = document.getElementById("sc-result-warnings");
  const resultTableWrap = document.getElementById("sc-result-table-wrap");
  const resultThead = document.getElementById("sc-result-thead");
  const resultTbody = document.getElementById("sc-result-tbody");
  const downloadXlsxBtn = document.getElementById("sc-download-xlsx");
  const downloadCsvBtn = document.getElementById("sc-download-csv");
  const downloadError = document.getElementById("sc-download-error");
  const resAnotherBtn = document.getElementById("sc-res-another");
  const resEditBtn = document.getElementById("sc-res-edit");
  const resStartOverBtn = document.getElementById("sc-res-start-over");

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
  let currentResult = null;
  let previewOffset = 0;
  let selectedColumnIndex = null;
  let previewSearchTimer = 0;
  let activeUploadController = null;
  let activeCategory = "mathematical";
  let conditionRows = [{ id: 1, column: "1", operator: "=", value: "" }];
  let nextCondId = 2;
  let mappingRows = [{ id: 1, from: "", to: "" }];
  let nextMapId = 2;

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
    syncMathColumns();
    syncMathFormState();
    syncConditionalAndCategorical();
    syncStatAndFormula();
    syncPreviewUI();
  }

  function colIndexToLetter(idx) {
    let n = Number(idx) || 1;
    let out = "";
    while (n > 0) {
      const rem = (n - 1) % 26;
      out = String.fromCharCode(65 + rem) + out;
      n = Math.floor((n - 1) / 26);
    }
    return out;
  }

  function syncStatAndFormula() {
    const cols = getWorkbookColumns();
    const hasWorkbook = Boolean(currentFileId && cols.length);

    if (!cols.length) {
      [statCol1, statCol2, fnCol1, fnCol2].forEach((sel) => {
        sel.innerHTML = '<option value="">Select workbook first</option>';
        sel.disabled = true;
      });
    } else {
      const populate = (sel, fallbackIdx) => {
        const prev = sel.value;
        sel.replaceChildren(
          ...cols.map((c) => {
            const opt = document.createElement("option");
            opt.value = String(c.index);
            opt.textContent = c.name ? `${c.name} (Col ${c.index})` : `Column ${c.index}`;
            if (String(c.index) === String(prev || fallbackIdx)) opt.selected = true;
            return opt;
          })
        );
        sel.disabled = false;
      };
      populate(statCol1, cols[1] ? cols[1].index : cols[0].index);
      populate(statCol2, cols[0].index);
      populate(fnCol1, cols[1] ? cols[1].index : cols[0].index);
      populate(fnCol2, cols[1] ? cols[1].index : cols[0].index);
    }

    const sop = statOp.value;
    statCol2Wrap.hidden = sop !== "correlation";
    statPctWrap.hidden = sop !== "percentiles";
    statScopeWrap.hidden = sop !== "variance" && sop !== "standard_deviation";
    statOutlierWrap.hidden = sop !== "outlier_detection";
    runStatBtn.disabled = !hasWorkbook;

    const fn = fnSelect.value;
    fnCol1Label.textContent = fn === "SUMIF" || fn === "COUNTIF" ? "Criteria column" : fn === "ROUND" || fn === "ABS" ? "Target cell / column" : "Target column / range";
    fnCol2Wrap.hidden = fn !== "SUMIF";
    fnDigitsWrap.hidden = fn !== "ROUND";
    fnCriteriaRow.hidden = fn !== "IF" && fn !== "COUNTIF" && fn !== "SUMIF";
    fnIfTrueWrap.hidden = fn !== "IF";
    fnIfFalseWrap.hidden = fn !== "IF";
    runFormulaBtn.disabled = !hasWorkbook;

    updateFormulaPreview();
  }

  function updateFormulaPreview() {
    const fn = fnSelect.value;
    const totalRows = currentMetadata && currentMetadata.totalRows ? currentMetadata.totalRows : 100;
    const startRow = hasHeadersInput.checked ? 2 : 1;
    const endRow = Math.max(startRow, totalRows);
    const col1 = colIndexToLetter(fnCol1.value || 1);
    const col2 = colIndexToLetter(fnCol2.value || 1);
    const range1 = `${col1}${startRow}:${col1}${endRow}`;
    const range2 = `${col2}${startRow}:${col2}${endRow}`;
    const criteria = (fnCriteria.value || '">0"').trim();

    let formula = `=${fn}(${range1})`;
    if (fn === "ROUND") {
      formula = `=ROUND(${col1}${startRow}, ${fnDigits.value || 2})`;
    } else if (fn === "ABS") {
      formula = `=ABS(${col1}${startRow})`;
    } else if (fn === "COUNTIF") {
      formula = `=COUNTIF(${range1}, ${criteria})`;
    } else if (fn === "SUMIF") {
      formula = `=SUMIF(${range1}, ${criteria}, ${range2})`;
    } else if (fn === "IF") {
      const condExpr = criteria.startsWith(">") || criteria.startsWith("<") || criteria.startsWith("=")
        ? `${col1}${startRow}${criteria}`
        : `${col1}${startRow}=${criteria}`;
      formula = `=IF(${condExpr}, ${fnIfTrue.value || '"Yes"'}, ${fnIfFalse.value || '"No"'})`;
    }

    formulaPreview.textContent = formula;
    formulaModeNote.textContent = fnMode.value === "formula"
      ? "The generated formula will be inserted into the output workbook."
      : "Result will be returned as a calculated value by the backend.";
  }

  function syncConditionalAndCategorical() {
    const cols = getWorkbookColumns();
    const hasWorkbook = Boolean(currentFileId && cols.length);

    if (!cols.length) {
      condTargetCol.innerHTML = '<option value="">Select workbook first</option>';
      catGroupCol.innerHTML = '<option value="">Select workbook first</option>';
      catValCol.innerHTML = '<option value="">Select column</option>';
      condTargetCol.disabled = true;
      catGroupCol.disabled = true;
      catValCol.disabled = true;
    } else {
      const populate = (selectEl, fallbackIdx) => {
        const prev = selectEl.value;
        selectEl.replaceChildren(
          ...cols.map((c) => {
            const opt = document.createElement("option");
            opt.value = String(c.index);
            opt.textContent = c.name ? `${c.name} (Col ${c.index})` : `Column ${c.index}`;
            if (String(c.index) === String(prev || fallbackIdx)) opt.selected = true;
            return opt;
          })
        );
        selectEl.disabled = false;
      };
      populate(condTargetCol, cols[1] ? cols[1].index : cols[0].index);
      populate(catGroupCol, cols[0].index);
      populate(catValCol, cols[1] ? cols[1].index : cols[0].index);
    }

    condTargetWrap.hidden = condOp.value === "conditional_count";
    runCondBtn.disabled = !hasWorkbook;

    const catNeedsValue = ["sum_by_category", "average_by_category", "minmax_by_category", "category_comparison"].includes(catOp.value);
    catValWrap.hidden = !catNeedsValue;
    catRareWrap.hidden = catOp.value !== "rare_category_detection";
    catMapWrap.hidden = catOp.value !== "category_mapping";
    runCatBtn.disabled = !hasWorkbook;

    renderConditionRows();
    renderMappingRows();
  }

  function renderConditionRows() {
    const cols = getWorkbookColumns();
    const ops = [
      { value: "=", label: "Equals (=)" },
      { value: "!=", label: "Not equal (!=)" },
      { value: ">", label: "Greater (>)" },
      { value: ">=", label: "Greater or equal (>=)" },
      { value: "<", label: "Less (<)" },
      { value: "<=", label: "Less or equal (<=)" },
      { value: "contains", label: "Contains" },
      { value: "starts_with", label: "Starts with" },
      { value: "is_empty", label: "Is empty" },
      { value: "is_not_empty", label: "Is not empty" }
    ];

    condListEl.replaceChildren(
      ...conditionRows.map((row) => {
        const div = document.createElement("div");
        div.className = "sc-repeat-row";
        div.dataset.condId = String(row.id);

        const colSel = document.createElement("select");
        colSel.dataset.field = "column";
        colSel.setAttribute("aria-label", "Condition column");
        if (!cols.length) {
          colSel.innerHTML = '<option value="">No columns</option>';
          colSel.disabled = true;
        } else {
          cols.forEach((c) => {
            const opt = document.createElement("option");
            opt.value = String(c.index);
            opt.textContent = c.name || `Col ${c.index}`;
            if (String(c.index) === String(row.column)) opt.selected = true;
            colSel.append(opt);
          });
        }

        const opSel = document.createElement("select");
        opSel.dataset.field = "operator";
        opSel.setAttribute("aria-label", "Comparison operator");
        ops.forEach((o) => {
          const opt = document.createElement("option");
          opt.value = o.value;
          opt.textContent = o.label;
          if (o.value === row.operator) opt.selected = true;
          opSel.append(opt);
        });

        const valInput = document.createElement("input");
        valInput.type = "text";
        valInput.dataset.field = "value";
        valInput.placeholder = "Value...";
        valInput.value = row.value || "";
        valInput.setAttribute("aria-label", "Comparison value");
        valInput.disabled = row.operator === "is_empty" || row.operator === "is_not_empty";

        const rmBtn = document.createElement("button");
        rmBtn.type = "button";
        rmBtn.className = "sc-btn-sm is-danger";
        rmBtn.dataset.removeCond = String(row.id);
        rmBtn.textContent = "Remove";
        rmBtn.disabled = conditionRows.length <= 1;

        div.append(colSel, opSel, valInput, rmBtn);
        return div;
      })
    );
  }

  function renderMappingRows() {
    catMapListEl.replaceChildren(
      ...mappingRows.map((row) => {
        const div = document.createElement("div");
        div.className = "sc-repeat-row is-mapping";
        div.dataset.mapId = String(row.id);

        const fromInput = document.createElement("input");
        fromInput.type = "text";
        fromInput.dataset.mapField = "from";
        fromInput.placeholder = "Original value";
        fromInput.value = row.from || "";
        fromInput.setAttribute("aria-label", "Original category value");

        const arrow = document.createElement("span");
        arrow.className = "sc-map-arrow";
        arrow.textContent = "→";
        arrow.setAttribute("aria-hidden", "true");

        const toInput = document.createElement("input");
        toInput.type = "text";
        toInput.dataset.mapField = "to";
        toInput.placeholder = "Mapped value";
        toInput.value = row.to || "";
        toInput.setAttribute("aria-label", "Mapped category value");

        const rmBtn = document.createElement("button");
        rmBtn.type = "button";
        rmBtn.className = "sc-btn-sm is-danger";
        rmBtn.dataset.removeMap = String(row.id);
        rmBtn.textContent = "Remove";
        rmBtn.disabled = mappingRows.length <= 1;

        div.append(fromInput, arrow, toInput, rmBtn);
        return div;
      })
    );
  }

  function getWorkbookColumns() {
    if (currentMetadata && Array.isArray(currentMetadata.columns) && currentMetadata.columns.length) {
      return currentMetadata.columns;
    }
    if (currentPreview && Array.isArray(currentPreview.headers)) {
      return currentPreview.headers.map((name, idx) => ({ index: idx + 1, name }));
    }
    return [];
  }

  function syncMathColumns() {
    const cols = getWorkbookColumns();
    const prev1 = mathCol1.value;
    const prev2 = mathCol2.value;

    if (!cols.length) {
      mathCol1.innerHTML = '<option value="">Select workbook first</option>';
      mathCol2.innerHTML = '<option value="">Select column</option>';
      mathCol1.disabled = true;
      mathCol2.disabled = true;
      return;
    }

    const buildOpts = (selectedVal) =>
      cols.map((c) => {
        const opt = document.createElement("option");
        opt.value = String(c.index);
        opt.textContent = c.name ? `${c.name} (Col ${c.index})` : `Column ${c.index}`;
        if (String(c.index) === String(selectedVal)) opt.selected = true;
        return opt;
      });

    mathCol1.replaceChildren(...buildOpts(selectedColumnIndex || prev1 || cols[0].index));
    mathCol2.replaceChildren(...buildOpts(prev2 || (cols[1] ? cols[1].index : cols[0].index)));
    mathCol1.disabled = false;
    mathCol2.disabled = false;
  }

  function syncMathFormState() {
    const op = mathOp.value;
    const needsSecond = ["Difference", "Multiplication", "Division", "Percentage", "WeightedAverage"].includes(op);
    const isRank = op === "Ranking";
    const isSpread = op === "Variance" || op === "StandardDeviation";

    mathCol1Label.textContent = op === "WeightedAverage" ? "Value column" : needsSecond ? "Column A" : "Target column";
    mathCol2Label.textContent = op === "WeightedAverage" ? "Weight column" : "Column B";
    mathCol2Wrap.hidden = !needsSecond;

    mathRankWrap.hidden = !isRank;
    mathScopeWrap.hidden = !isSpread;
    mathExtraRow.hidden = !isRank && !isSpread;

    const hasWorkbook = Boolean(currentFileId && getWorkbookColumns().length);
    runCalcBtn.disabled = !hasWorkbook;
    mathError.hidden = true;
  }

  function buildMathCalculationConfig() {
    const op = mathOp.value;
    const col1Idx = Number(mathCol1.value);
    const col2Idx = Number(mathCol2.value);
    const cols = getWorkbookColumns();
    const toSelector = (idx) => {
      const found = cols.find((c) => c.index === idx);
      return hasHeadersInput.checked && found && found.name
        ? { Name: found.name }
        : { Index: idx };
    };

    let operation;
    if (op === "Variance") {
      operation = {
        Aggregate: {
          metric: mathScope.value === "Population" ? "VariancePopulation" : "VarianceSample",
          column: toSelector(col1Idx)
        }
      };
    } else if (op === "StandardDeviation") {
      operation = {
        Aggregate: {
          metric: mathScope.value === "Population" ? "StandardDeviationPopulation" : "StandardDeviationSample",
          column: toSelector(col1Idx)
        }
      };
    } else if (["Sum", "Average", "Minimum", "Maximum", "CountNumeric", "CountNonEmpty"].includes(op)) {
      operation = { Aggregate: { metric: op, column: toSelector(col1Idx) } };
    } else if (["Difference", "Multiplication", "Division", "Percentage"].includes(op)) {
      operation = { Pairwise: { metric: op, left: toSelector(col1Idx), right: toSelector(col2Idx) } };
    } else if (op === "RunningTotal") {
      operation = { RunningTotal: { column: toSelector(col1Idx) } };
    } else if (op === "Ranking") {
      operation = { Ranking: { column: toSelector(col1Idx), order: mathRankOrder.value } };
    } else if (op === "WeightedAverage") {
      operation = { WeightedAverage: { value_column: toSelector(col1Idx), weight_column: toSelector(col2Idx) } };
    }

    return {
      worksheet: worksheetSelect.value || null,
      has_headers: hasHeadersInput.checked,
      numeric_policy: {
        missing: mathMissing.value,
        invalid: mathInvalid.value
      },
      precision: Number(mathPrecision.value),
      rounding: mathRounding.value,
      operation
    };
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
    currentResult = null;
    renderCalculationResult(null);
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
    if (selectedColumnIndex && !mathCol1.disabled) {
      mathCol1.value = String(selectedColumnIndex);
    }
    syncPreviewUI();
  }

  mathCol1.addEventListener("change", () => {
    const idx = Number(mathCol1.value);
    if (idx) {
      selectedColumnIndex = idx;
      syncPreviewUI();
    }
  });

  mathOp.addEventListener("change", syncMathFormState);

  function renderCalculationResult(result, { precision = 2, rounding = "half_up" } = {}) {
    currentResult = result;
    downloadError.hidden = true;

    if (!result) {
      resultsEmpty.hidden = false;
      resultsBody.hidden = true;
      downloadXlsxBtn.disabled = true;
      downloadCsvBtn.disabled = true;
      return;
    }

    resultsEmpty.hidden = true;
    resultsBody.hidden = false;

    const scalar = result.values && "Scalar" in result.values ? result.values.Scalar : null;
    if (scalar !== null && scalar !== undefined) {
      resultHero.hidden = false;
      resultOpLabel.textContent = result.operation || "Result";
      resultScalar.textContent = components.formatResultNumber(scalar, precision, rounding);
    } else {
      resultHero.hidden = true;
    }

    const metricCards = [
      { label: "Operation", value: result.operation || "—" },
      { label: "Worksheet", value: result.worksheet || "—" },
      { label: "Processed rows", value: result.processed_rows != null ? String(result.processed_rows) : "—" },
      { label: "Input rows", value: result.input_rows != null ? String(result.input_rows) : "—" }
    ];
    if (result.durationMs != null) {
      metricCards.push({ label: "Duration", value: `${result.durationMs} ms` });
    }
    if (result.metrics && typeof result.metrics === "object") {
      Object.entries(result.metrics).forEach(([k, v]) => {
        metricCards.push({ label: k, value: typeof v === "number" ? components.formatResultNumber(v, precision, rounding) : String(v) });
      });
    }

    resultMetrics.replaceChildren(
      ...metricCards.map((m) => {
        const div = document.createElement("div");
        div.className = "sc-meta-stat";
        const lbl = document.createElement("span");
        lbl.className = "sc-meta-label";
        lbl.textContent = m.label;
        const val = document.createElement("span");
        val.className = "sc-meta-val";
        val.textContent = m.value;
        div.append(lbl, val);
        return div;
      })
    );

    const warnMsgs = [];
    if (Array.isArray(result.warnings)) warnMsgs.push(...result.warnings);
    if (Array.isArray(result.header_issues) && result.header_issues.length) {
      warnMsgs.push(`${result.header_issues.length} header issue(s) detected in worksheet.`);
    }
    if (warnMsgs.length) {
      resultWarnings.hidden = false;
      resultWarnings.textContent = warnMsgs.join(" ");
    } else {
      resultWarnings.hidden = true;
    }

    if (result.table && Array.isArray(result.table.headers) && Array.isArray(result.table.rows)) {
      resultTableWrap.hidden = false;
      components.renderResultTable(resultThead, resultTbody, result.table.headers, result.table.rows);
    } else if (result.values && Array.isArray(result.values.Rows)) {
      resultTableWrap.hidden = false;
      components.renderResultTable(
        resultThead,
        resultTbody,
        ["Row", "Calculated Value"],
        result.values.Rows.map((v, i) => [i + 1, v === null ? "—" : components.formatResultNumber(v, precision, rounding)])
      );
    } else if (result.values && Array.isArray(result.values.Ranks)) {
      resultTableWrap.hidden = false;
      components.renderResultTable(
        resultThead,
        resultTbody,
        ["Row", "Rank"],
        result.values.Ranks.map((v, i) => [i + 1, v === null ? "—" : v])
      );
    } else {
      resultTableWrap.hidden = true;
    }

    const jobId = result.jobId || result.job_id;
    const formats = Array.isArray(result.supportedDownloads) ? result.supportedDownloads : ["xlsx", "csv"];
    downloadXlsxBtn.disabled = !jobId || !formats.includes("xlsx");
    downloadCsvBtn.disabled = !jobId || !formats.includes("csv");
  }

  async function handleDownload(format) {
    if (!currentResult) return;
    const jobId = currentResult.jobId || currentResult.job_id;
    if (!jobId) return;
    downloadError.hidden = true;
    try {
      const blob = await api.downloadOutput(jobId, format);
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      const base = (currentFile ? currentFile.name.replace(/\.[^.]+$/, "") : "fileflow-result");
      a.download = `${base}-result.${format}`;
      a.click();
      URL.revokeObjectURL(url);
    } catch (err) {
      downloadError.textContent = err.message || `Unable to download ${format.toUpperCase()} output.`;
      downloadError.hidden = false;
    }
  }

  downloadXlsxBtn.addEventListener("click", () => handleDownload("xlsx"));
  downloadCsvBtn.addEventListener("click", () => handleDownload("csv"));

  resAnotherBtn.addEventListener("click", () => renderCalculationResult(null));
  resEditBtn.addEventListener("click", () => {
    const calcCard = document.getElementById("sc-calc-card");
    if (calcCard) calcCard.scrollIntoView({ behavior: "smooth", block: "start" });
  });
  resStartOverBtn.addEventListener("click", () => clearDialog.showModal());

  mathForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    mathError.hidden = true;

    if (!currentFileId || !getWorkbookColumns().length) {
      mathError.textContent = "Please upload a workbook first.";
      mathError.hidden = false;
      return;
    }

    const op = mathOp.value;
    const needsSecond = ["Difference", "Multiplication", "Division", "Percentage", "WeightedAverage"].includes(op);
    if (!mathCol1.value || (needsSecond && !mathCol2.value)) {
      mathError.textContent = "Please select the required column(s) before running.";
      mathError.hidden = false;
      return;
    }

    const config = buildMathCalculationConfig();
    runCalcBtn.disabled = true;
    runCalcBtn.textContent = "Calculating…";
    try {
      const result = await api.submitCalculation(currentFileId, config);
      renderCalculationResult(result, {
        precision: Number(mathPrecision.value),
        rounding: mathRounding.value
      });
    } catch (err) {
      mathError.textContent = err.message || "Unable to execute calculation.";
      mathError.hidden = false;
    } finally {
      runCalcBtn.disabled = false;
      runCalcBtn.textContent = "Run calculation";
    }
  });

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

  addCondBtn.addEventListener("click", () => {
    const cols = getWorkbookColumns();
    conditionRows.push({
      id: nextCondId++,
      column: cols.length ? String(cols[0].index) : "1",
      operator: "=",
      value: ""
    });
    renderConditionRows();
  });

  condListEl.addEventListener("input", (event) => {
    const rowEl = event.target.closest(".sc-repeat-row");
    if (!rowEl) return;
    const row = conditionRows.find((r) => String(r.id) === rowEl.dataset.condId);
    if (!row) return;
    const field = event.target.dataset.field;
    if (field) row[field] = event.target.value;
    if (field === "operator") renderConditionRows();
  });

  condListEl.addEventListener("click", (event) => {
    const rmBtn = event.target.closest("button[data-remove-cond]");
    if (!rmBtn || conditionRows.length <= 1) return;
    conditionRows = conditionRows.filter((r) => String(r.id) !== rmBtn.dataset.removeCond);
    renderConditionRows();
  });

  condOp.addEventListener("change", syncConditionalAndCategorical);

  condForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    condError.hidden = true;
    const missingVal = conditionRows.some(
      (r) => r.operator !== "is_empty" && r.operator !== "is_not_empty" && !String(r.value).trim()
    );
    if (missingVal) {
      condError.textContent = "Please enter a value for each active condition.";
      condError.hidden = false;
      return;
    }
    const payload = {
      worksheet: worksheetSelect.value || null,
      has_headers: hasHeadersInput.checked,
      operation: {
        Conditional: {
          metric: condOp.value,
          target_column: condOp.value === "conditional_count" ? null : { Index: Number(condTargetCol.value) },
          combinator: condCombinator.value,
          conditions: conditionRows.map((r) => ({
            column: { Index: Number(r.column) },
            operator: r.operator,
            value: r.value
          }))
        }
      }
    };
    runCondBtn.disabled = true;
    runCondBtn.textContent = "Calculating…";
    try {
      const res = await api.submitCalculation(currentFileId, payload);
      renderCalculationResult(res);
    } catch (err) {
      condError.textContent = err.message || "Conditional calculation failed.";
      condError.hidden = false;
    } finally {
      runCondBtn.disabled = false;
      runCondBtn.textContent = "Run conditional calculation";
    }
  });

  addMapBtn.addEventListener("click", () => {
    mappingRows.push({ id: nextMapId++, from: "", to: "" });
    renderMappingRows();
  });

  catMapListEl.addEventListener("input", (event) => {
    const rowEl = event.target.closest(".sc-repeat-row");
    if (!rowEl) return;
    const row = mappingRows.find((r) => String(r.id) === rowEl.dataset.mapId);
    if (!row) return;
    const field = event.target.dataset.mapField;
    if (field) row[field] = event.target.value;
  });

  catMapListEl.addEventListener("click", (event) => {
    const rmBtn = event.target.closest("button[data-remove-map]");
    if (!rmBtn || mappingRows.length <= 1) return;
    mappingRows = mappingRows.filter((r) => String(r.id) !== rmBtn.dataset.removeMap);
    renderMappingRows();
  });

  catOp.addEventListener("change", syncConditionalAndCategorical);

  catForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    catError.hidden = true;
    if (catOp.value === "category_mapping") {
      const incomplete = mappingRows.some((m) => !m.from.trim() || !m.to.trim());
      if (incomplete) {
        catError.textContent = "Please fill in both Original and Mapped values for each rule.";
        catError.hidden = false;
        return;
      }
    }
    const payload = {
      worksheet: worksheetSelect.value || null,
      has_headers: hasHeadersInput.checked,
      operation: {
        Categorical: {
          metric: catOp.value,
          group_column: { Index: Number(catGroupCol.value) },
          value_column: catValWrap.hidden ? null : { Index: Number(catValCol.value) },
          trim_whitespace: catTrim.checked,
          case_normalization: catCase.value,
          sort: catSort.value,
          rare_threshold: catOp.value === "rare_category_detection" ? Number(catRareThreshold.value) : null,
          mappings: catOp.value === "category_mapping" ? mappingRows.map((m) => ({ from: m.from, to: m.to })) : null
        }
      }
    };
    runCatBtn.disabled = true;
    runCatBtn.textContent = "Analyzing…";
    try {
      const res = await api.submitCalculation(currentFileId, payload);
      renderCalculationResult(res);
    } catch (err) {
      catError.textContent = err.message || "Categorical analysis failed.";
      catError.hidden = false;
    } finally {
      runCatBtn.disabled = false;
      runCatBtn.textContent = "Run categorical analysis";
    }
  });

  statOp.addEventListener("change", syncStatAndFormula);

  statForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    statError.hidden = true;
    const sop = statOp.value;
    if (sop === "percentiles") {
      const p = Number(statPct.value);
      if (!Number.isFinite(p) || p < 1 || p > 99) {
        statError.textContent = "Percentile must be between 1 and 99.";
        statError.hidden = false;
        return;
      }
    }
    const payload = {
      worksheet: worksheetSelect.value || null,
      has_headers: hasHeadersInput.checked,
      operation: {
        Statistical: {
          metric: sop,
          column: { Index: Number(statCol1.value) },
          second_column: sop === "correlation" ? { Index: Number(statCol2.value) } : null,
          percentile: sop === "percentiles" ? Number(statPct.value) : null,
          scope: sop === "variance" || sop === "standard_deviation" ? statScope.value : null,
          outlier_method: sop === "outlier_detection" ? statOutlierMethod.value : null
        }
      }
    };
    runStatBtn.disabled = true;
    runStatBtn.textContent = "Analyzing…";
    try {
      const res = await api.submitCalculation(currentFileId, payload);
      renderCalculationResult(res);
    } catch (err) {
      statError.textContent = err.message || "Statistical analysis failed.";
      statError.hidden = false;
    } finally {
      runStatBtn.disabled = false;
      runStatBtn.textContent = "Run statistical analysis";
    }
  });

  [fnSelect, fnMode, fnCol1, fnCol2, fnDigits, fnCriteria, fnIfTrue, fnIfFalse].forEach((el) => {
    el.addEventListener("input", () => {
      syncStatAndFormula();
    });
    el.addEventListener("change", () => {
      syncStatAndFormula();
    });
  });

  formulaForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    formulaError.hidden = true;
    const fn = fnSelect.value;
    if ((fn === "IF" || fn === "COUNTIF" || fn === "SUMIF") && !fnCriteria.value.trim()) {
      formulaError.textContent = `Please enter a criteria expression for ${fn}.`;
      formulaError.hidden = false;
      return;
    }
    const payload = {
      worksheet: worksheetSelect.value || null,
      has_headers: hasHeadersInput.checked,
      operation: {
        Formula: {
          function: fn,
          formula: formulaPreview.textContent,
          output_mode: fnMode.value
        }
      }
    };
    runFormulaBtn.disabled = true;
    runFormulaBtn.textContent = "Applying…";
    try {
      const res = await api.submitCalculation(currentFileId, payload);
      renderCalculationResult(res);
    } catch (err) {
      formulaError.textContent = err.message || "Formula execution failed.";
      formulaError.hidden = false;
    } finally {
      runFormulaBtn.disabled = false;
      runFormulaBtn.textContent = "Validate & apply formula";
    }
  });

  catTabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      activeCategory = tab.dataset.scCat;
      catTabs.forEach((t) => t.setAttribute("aria-selected", String(t === tab)));
      mathForm.hidden = activeCategory !== "mathematical";
      condForm.hidden = activeCategory !== "conditional";
      catForm.hidden = activeCategory !== "categorical";
      statForm.hidden = activeCategory !== "statistical";
      formulaForm.hidden = activeCategory !== "formula";
      configPlaceholder.hidden = true;
    });
  });

  document.querySelectorAll(".sc-collapse-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = document.getElementById(btn.dataset.collapseTarget);
      if (!target) return;
      const collapsed = target.classList.toggle("is-collapsed");
      btn.setAttribute("aria-expanded", String(!collapsed));
      btn.textContent = collapsed ? "Expand" : "Toggle";
    });
  });

  syncWorkspaceState();
  checkBackendStatus();
})();
