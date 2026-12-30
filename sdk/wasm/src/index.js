import { defineKhmerTinyASRElement } from "./element.js";

export { KhmerTinyASRElement, defineKhmerTinyASRElement } from "./element.js";
export { KhmerWasmEngine, WORKER_SOURCE, formatKhmerWords, formatSrt } from "./engine.js";
export {
  DEFAULT_URLS,
  UPSTREAM_REV,
  cacheGet,
  cacheSet,
  clearModelCache,
  fetchCachedArtifact,
  gunzipIfNeeded,
} from "./cache.js";

// Auto-register <khmer-tinyasr> when imported in a browser
defineKhmerTinyASRElement("khmer-tinyasr");
