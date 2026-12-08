(() => {
  const LOCAL_HOSTNAMES = new Set(["127.0.0.1", "localhost", "::1", "[::1]", ""]);
  const PLACEHOLDER_RE = /YOUR-BACKEND-DOMAIN/i;

  function normalizeBase(url) {
    return String(url || "").trim().replace(/\/+$/, "");
  }

  function isLocalEnvironment() {
    if (typeof window === "undefined") return true;
    if (window.location.protocol === "file:") return true;
    return LOCAL_HOSTNAMES.has(window.location.hostname);
  }

  function resolveConfig() {
    if (typeof window !== "undefined" && window.FILEFLOW_API_BASE) {
      const explicit = normalizeBase(window.FILEFLOW_API_BASE);
      if (explicit && !PLACEHOLDER_RE.test(explicit)) {
        return { base: explicit, configured: true, source: "window" };
      }
    }

    if (typeof document !== "undefined") {
      const meta = document.querySelector('meta[name="fileflow-api-base"]');
      const content = normalizeBase(meta ? meta.getAttribute("content") : "");
      if (content && !PLACEHOLDER_RE.test(content)) {
        return { base: content, configured: true, source: "meta" };
      }
    }

    if (isLocalEnvironment()) {
      const isAxumOrigin =
        typeof window !== "undefined" &&
        window.location.protocol !== "file:" &&
        window.location.port === "3000";
      return {
        base: isAxumOrigin ? "" : "http://127.0.0.1:3000",
        configured: true,
        source: isAxumOrigin ? "same-origin" : "local-fallback"
      };
    }

    return {
      base: "",
      configured: false,
      source: "unconfigured",
      error:
        "Backend API URL is not configured for this deployment. Set window.FILEFLOW_API_BASE or <meta name=\"fileflow-api-base\" content=\"https://...\">."
    };
  }

  function resolveBaseUrl() {
    return resolveConfig().base;
  }

  function buildUrl(path) {
    const cleanPath = String(path || "");
    const { base } = resolveConfig();
    if (!base) return cleanPath;
    return cleanPath.startsWith("/") ? `${base}${cleanPath}` : `${base}/${cleanPath}`;
  }

  function getCandidates() {
    const cfg = resolveConfig();
    if (!cfg.configured) return [];
    const list = [];
    if (cfg.source === "window" || cfg.source === "meta") {
      list.push(cfg.base);
      return list;
    }
    if (typeof window !== "undefined" && window.location.protocol !== "file:") {
      list.push("");
    }
    if (!list.includes("http://127.0.0.1:3000")) {
      list.push("http://127.0.0.1:3000");
    }
    return list;
  }

  window.FileFlowApi = {
    resolveConfig,
    resolveBaseUrl,
    buildUrl,
    getCandidates,
    isLocalEnvironment
  };
})();
