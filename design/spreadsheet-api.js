(() => {
  const DEFAULT_MAX_FILE_SIZE_BYTES = 50 * 1024 * 1024; // 50 MB (matches src/config.rs DEFAULT_MAX_FILE_SIZE_BYTES)
  const SUPPORTED_EXTENSIONS = new Set(["xlsx", "xls", "csv"]);

  /**
   * Maps HTTP status codes and network failures to user-friendly messages.
   * Never exposes raw stack traces.
   */
  function mapHttpError(status, serverMessage) {
    const detail = serverMessage && typeof serverMessage === "string" ? ` ${serverMessage}` : "";
    switch (status) {
      case 400:
        return `Invalid request parameters.${detail || " Please check your file and selected options."}`;
      case 404:
        return detail || "The requested file, result, or spreadsheet endpoint was not found. Check your backend API URL configuration.";
      case 405:
      case 501:
        return "The backend server rejected this request method or endpoint. Verify the FileFlow backend version and API URL.";
      case 413:
        return "File is too large. Maximum allowed size is 50 MB.";
      case 415:
        return "Unsupported file format. Please upload an XLSX, XLS, or CSV file.";
      case 422:
        return `Invalid calculation configuration.${detail || " Verify column selections and numeric policy."}`;
      case 429:
        return "Too many requests. Please wait a moment and try again.";
      case 500:
      case 502:
      case 503:
        return "The processing server encountered an error. Please try again later.";
      default:
        return status
          ? `Request failed (status ${status}).${detail}`
          : "Network error: unable to reach the FileFlow backend.";
    }
  }

  class SpreadsheetApiError extends Error {
    constructor(message, status = 0, code = "API_ERROR") {
      super(message);
      this.name = "SpreadsheetApiError";
      this.status = status;
      this.code = code;
    }
  }

  function createClient(baseUrl) {
    const resolved = baseUrl !== undefined
      ? String(baseUrl || "")
      : (window.FileFlowApi ? window.FileFlowApi.resolveBaseUrl() : "");
    const normalizeBase = resolved.replace(/\/+$/, "");

    async function requestJson(path, options = {}) {
      if (baseUrl === undefined && window.FileFlowApi && !window.FileFlowApi.resolveConfig().configured) {
        throw new SpreadsheetApiError(window.FileFlowApi.resolveConfig().error, 0, "UNCONFIGURED");
      }
      let response;
      try {
        response = await fetch(`${normalizeBase}${path}`, options);
      } catch (err) {
        if (err && err.name === "AbortError") {
          throw new SpreadsheetApiError("Request cancelled.", 0, "ABORTED");
        }
        throw new SpreadsheetApiError(mapHttpError(0), 0, "NETWORK_ERROR");
      }

      let payload = null;
      const contentType = response.headers.get("content-type") || "";
      if (contentType.includes("application/json")) {
        try {
          payload = await response.json();
        } catch {
          payload = null;
        }
      }

      if (!response.ok) {
        const msg = payload && (payload.message || payload.error || payload.detail);
        throw new SpreadsheetApiError(mapHttpError(response.status, msg), response.status, "HTTP_ERROR");
      }

      return payload;
    }

    return {
      MAX_FILE_SIZE_BYTES: DEFAULT_MAX_FILE_SIZE_BYTES,
      SUPPORTED_EXTENSIONS,

      /**
       * Checks backend health (`GET /health` in src/http/health.rs).
       */
      async checkHealth(signal) {
        return requestJson("/health", { method: "GET", signal });
      },

      /**
       * Uploads a spreadsheet file via multipart FormData with progress callback.
       * Expected future endpoint: POST /api/spreadsheet/upload
       */
      uploadFile(file, { onProgress, signal } = {}) {
        return new Promise((resolve, reject) => {
          const xhr = new XMLHttpRequest();
          xhr.open("POST", `${normalizeBase}/api/spreadsheet/upload`);

          if (signal) {
            if (signal.aborted) {
              reject(new SpreadsheetApiError("Upload cancelled.", 0, "ABORTED"));
              return;
            }
            signal.addEventListener("abort", () => xhr.abort(), { once: true });
          }

          xhr.upload.addEventListener("progress", (event) => {
            if (event.lengthComputable && typeof onProgress === "function") {
              onProgress(Math.round((event.loaded / event.total) * 100));
            }
          });

          xhr.addEventListener("load", () => {
            let payload = null;
            try {
              payload = xhr.responseText ? JSON.parse(xhr.responseText) : null;
            } catch {
              payload = null;
            }
            if (xhr.status >= 200 && xhr.status < 300) {
              resolve(payload);
            } else {
              const msg = payload && (payload.message || payload.error || payload.detail);
              reject(new SpreadsheetApiError(mapHttpError(xhr.status, msg), xhr.status, "HTTP_ERROR"));
            }
          });

          xhr.addEventListener("error", () => {
            reject(new SpreadsheetApiError(mapHttpError(0), 0, "NETWORK_ERROR"));
          });

          xhr.addEventListener("abort", () => {
            reject(new SpreadsheetApiError("Upload cancelled.", 0, "ABORTED"));
          });

          const formData = new FormData();
          formData.append("file", file);
          xhr.send(formData);
        });
      },

      /**
       * Fetches workbook metadata (worksheets, row/column counts, headers, types).
       */
      async fetchMetadata(fileId, signal) {
        return requestJson(`/api/spreadsheet/${encodeURIComponent(fileId)}/metadata`, {
          method: "GET",
          signal
        });
      },

      /**
       * Fetches paginated/limited worksheet rows for preview.
       */
      async fetchPreview(fileId, { worksheet, offset = 0, limit = 100, search = "" } = {}, signal) {
        const params = new URLSearchParams({
          offset: String(offset),
          limit: String(limit)
        });
        if (worksheet) params.set("worksheet", worksheet);
        if (search) params.set("search", search);
        return requestJson(`/api/spreadsheet/${encodeURIComponent(fileId)}/preview?${params.toString()}`, {
          method: "GET",
          signal
        });
      },

      /**
       * Submits a CalculationConfig matching Rust's CalculationConfig / CalculationOperation.
       */
      async submitCalculation(fileId, calculationConfig, signal) {
        return requestJson(`/api/spreadsheet/${encodeURIComponent(fileId)}/calculate`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(calculationConfig),
          signal
        });
      },

      /**
       * Fetches calculation results by job/result ID.
       */
      async fetchResults(jobId, signal) {
        return requestJson(`/api/spreadsheet/results/${encodeURIComponent(jobId)}`, {
          method: "GET",
          signal
        });
      },

      /**
       * Downloads generated XLSX or CSV output as a Blob.
       */
      async downloadOutput(jobId, format = "xlsx", signal) {
        let response;
        try {
          response = await fetch(
            `${normalizeBase}/api/spreadsheet/results/${encodeURIComponent(jobId)}/download?format=${encodeURIComponent(format)}`,
            { method: "GET", signal }
          );
        } catch (err) {
          if (err && err.name === "AbortError") {
            throw new SpreadsheetApiError("Download cancelled.", 0, "ABORTED");
          }
          throw new SpreadsheetApiError(mapHttpError(0), 0, "NETWORK_ERROR");
        }

        if (!response.ok) {
          throw new SpreadsheetApiError(mapHttpError(response.status), response.status, "HTTP_ERROR");
        }

        return response.blob();
      }
    };
  }

  /**
   * Documents backend-supported CalculationOperation mappings from
   * src/engines/spreadsheet_calculator/mod.rs & mathematical.rs.
   */
  const BACKEND_CAPABILITIES = {
    formats: ["xlsx", "xls", "csv"],
    maxFileSizeBytes: DEFAULT_MAX_FILE_SIZE_BYTES,
    httpEndpointsExposed: false, // Only GET /health is currently registered in src/http/mod.rs
    implementedOperations: {
      mathematical: [
        "Sum", "Average", "Minimum", "Maximum",
        "CountNumeric", "CountNonEmpty",
        "Difference", "Multiplication", "Division", "Percentage",
        "RunningTotal", "Ranking", "WeightedAverage",
        "VariancePopulation", "VarianceSample",
        "StandardDeviationPopulation", "StandardDeviationSample"
      ],
      conditional: [],
      categorical: [],
      statisticalInMathematical: [
        "VariancePopulation", "VarianceSample",
        "StandardDeviationPopulation", "StandardDeviationSample"
      ],
      formulaBuilder: []
    }
  };

  window.FileFlowSpreadsheetApi = {
    createClient,
    SpreadsheetApiError,
    BACKEND_CAPABILITIES,
    mapHttpError
  };
})();
