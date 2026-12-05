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

  window.FileFlowSpreadsheetComponents = {
    formatFileSize,
    renderMetadata
  };
})();
