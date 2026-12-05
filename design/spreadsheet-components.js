(() => {
  function formatFileSize(bytes) {
    if (typeof bytes !== "number" || Number.isNaN(bytes)) return "—";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function renderMetadata(containerGrid, headersWrap, worksheetSelect, metadata) {
    if (!metadata) {
      containerGrid.hidden = true;
      headersWrap.hidden = true;
      containerGrid.replaceChildren();
      headersWrap.replaceChildren();
      worksheetSelect.innerHTML = '<option value="">No workbook loaded</option>';
      worksheetSelect.disabled = true;
      return;
    }

    const sheets = Array.isArray(metadata.worksheets) ? metadata.worksheets : [];
    worksheetSelect.replaceChildren(
      ...sheets.map((name) => {
        const opt = document.createElement("option");
        opt.value = name;
        opt.textContent = name;
        return opt;
      })
    );
    worksheetSelect.disabled = sheets.length === 0;
    if (metadata.activeWorksheet) {
      worksheetSelect.value = metadata.activeWorksheet;
    }

    const stats = [
      { label: "Filename", value: metadata.filename || "—" },
      { label: "File size", value: formatFileSize(metadata.sizeBytes) },
      { label: "Total rows", value: metadata.totalRows != null ? String(metadata.totalRows) : "—" },
      { label: "Total columns", value: metadata.totalColumns != null ? String(metadata.totalColumns) : "—" }
    ];

    containerGrid.replaceChildren(
      ...stats.map((s) => {
        const div = document.createElement("div");
        div.className = "sc-meta-stat";
        const lbl = document.createElement("span");
        lbl.className = "sc-meta-label";
        lbl.textContent = s.label;
        const val = document.createElement("span");
        val.className = "sc-meta-val";
        val.textContent = s.value;
        div.append(lbl, val);
        return div;
      })
    );
    containerGrid.hidden = false;

    const columns = Array.isArray(metadata.columns) ? metadata.columns : [];
    if (columns.length > 0) {
      headersWrap.replaceChildren(
        ...columns.map((col) => {
          const chip = document.createElement("span");
          chip.className = "sc-header-chip";
          chip.textContent = col.name || `Column ${col.index}`;
          if (col.detectedType) {
            const type = document.createElement("span");
            type.className = "sc-header-type";
            type.textContent = col.detectedType;
            chip.append(type);
          }
          return chip;
        })
      );
      headersWrap.hidden = false;
    } else {
      headersWrap.hidden = true;
    }
  }

  function renderPreviewTable(thead, tbody, previewData, selectedColumnIndex) {
    if (!previewData || !Array.isArray(previewData.headers)) {
      thead.replaceChildren();
      tbody.replaceChildren();
      return;
    }

    const headerRow = document.createElement("tr");
    const numTh = document.createElement("th");
    numTh.className = "sc-row-num-col";
    numTh.scope = "col";
    numTh.textContent = "#";
    headerRow.append(numTh);

    previewData.headers.forEach((colName, idx) => {
      const colIndex = idx + 1;
      const th = document.createElement("th");
      th.scope = "col";
      th.dataset.colIndex = String(colIndex);
      th.tabIndex = 0;
      th.title = `Select column ${colName || colIndex}`;
      if (selectedColumnIndex === colIndex) th.classList.add("is-selected-col");
      th.textContent = colName || `Column ${colIndex}`;
      headerRow.append(th);
    });
    thead.replaceChildren(headerRow);

    const offset = previewData.offset || 0;
    const rows = Array.isArray(previewData.rows) ? previewData.rows : [];
    const bodyRows = rows.map((row, rIdx) => {
      const tr = document.createElement("tr");
      const numTd = document.createElement("td");
      numTd.className = "sc-row-num-col";
      numTd.textContent = String(offset + rIdx + 1);
      tr.append(numTd);

      previewData.headers.forEach((_, cIdx) => {
        const colIndex = cIdx + 1;
        const td = document.createElement("td");
        if (selectedColumnIndex === colIndex) td.classList.add("is-selected-col");
        const val = Array.isArray(row) ? row[cIdx] : null;
        td.textContent = val === null || val === undefined ? "" : String(val);
        tr.append(td);
      });
      return tr;
    });
    tbody.replaceChildren(...bodyRows);
  }

  function formatResultNumber(val, precision = 2, rounding = "half_up") {
    if (val === null || val === undefined || Number.isNaN(Number(val))) return "—";
    const num = Number(val);
    if (rounding === "none") return String(num);
    return num.toLocaleString(undefined, {
      minimumFractionDigits: 0,
      maximumFractionDigits: Number(precision)
    });
  }

  function renderResultTable(thead, tbody, headers, rows) {
    const trHead = document.createElement("tr");
    headers.forEach((h) => {
      const th = document.createElement("th");
      th.scope = "col";
      th.textContent = String(h);
      trHead.append(th);
    });
    thead.replaceChildren(trHead);

    tbody.replaceChildren(
      ...rows.slice(0, 100).map((row) => {
        const tr = document.createElement("tr");
        headers.forEach((_, i) => {
          const td = document.createElement("td");
          const cell = Array.isArray(row) ? row[i] : null;
          td.textContent = cell === null || cell === undefined ? "" : String(cell);
          tr.append(td);
        });
        return tr;
      })
    );
  }

  window.FileFlowSpreadsheetComponents = {
    formatFileSize,
    formatResultNumber,
    renderMetadata,
    renderPreviewTable,
    renderResultTable
  };
})();
