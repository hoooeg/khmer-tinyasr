/**
 * Persistent IndexedDB model cache and streaming fetch + gunzip helper
 * with same-origin Cloudflare Worker proxy + automatic CDN fallback mirrors.
 */

export const UPSTREAM_REV = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84";

const isHttpOrigin =
  typeof window !== "undefined" &&
  (window.location.protocol === "https:" || window.location.protocol === "http:");

export const DEFAULT_URLS = {
  wasm: [
    ...(isHttpOrigin ? ["/models/tinyasr.wasm"] : []),
    `https://cdn.jsdelivr.net/gh/dkaraush/tinyasr@${UPSTREAM_REV}/web/tinyasr.wasm`,
    `https://raw.githubusercontent.com/dkaraush/tinyasr/${UPSTREAM_REV}/web/tinyasr.wasm`,
  ],
  model: [
    ...(isHttpOrigin ? ["/models/en-km.tzf.gz"] : []),
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/en-km.tzf.gz",
  ],
  vad: [
    ...(isHttpOrigin ? ["/models/silero_vad.onnx.gz"] : []),
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/silero_vad.onnx.gz",
    `https://raw.githubusercontent.com/dkaraush/tinyasr/${UPSTREAM_REV}/models/silero_vad.onnx`,
  ],
};

const DB_NAME = "khmer-tinyasr-wasm-cache";
const DB_VERSION = 1;
const STORE_NAME = "artifacts";

function openDb() {
  return new Promise((resolve, reject) => {
    if (typeof indexedDB === "undefined") {
      resolve(null);
      return;
    }
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

export async function cacheGet(key) {
  const db = await openDb().catch(() => null);
  if (!db) return null;
  return new Promise((resolve) => {
    const tx = db.transaction(STORE_NAME, "readonly");
    const req = tx.objectStore(STORE_NAME).get(key);
    req.onsuccess = () => resolve(req.result || null);
    req.onerror = () => resolve(null);
  });
}

export async function cacheSet(key, arrayBuffer) {
  const db = await openDb().catch(() => null);
  if (!db) return;
  return new Promise((resolve) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.objectStore(STORE_NAME).put(arrayBuffer, key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => resolve();
  });
}

export async function clearModelCache() {
  const db = await openDb().catch(() => null);
  if (!db) return;
  return new Promise((resolve) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.objectStore(STORE_NAME).clear();
    tx.oncomplete = () => resolve();
    tx.onerror = () => resolve();
  });
}

export async function gunzipIfNeeded(buf) {
  const head = new Uint8Array(buf, 0, Math.min(2, buf.byteLength));
  if (head[0] !== 0x1f || head[1] !== 0x8b) {
    return buf;
  }
  if (typeof DecompressionStream === "undefined") {
    throw new Error("This browser does not support DecompressionStream('gzip').");
  }
  const stream = new Blob([buf]).stream().pipeThrough(new DecompressionStream("gzip"));
  return new Response(stream).arrayBuffer();
}

async function fetchOne(url, stage, onProgress) {
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} ${res.statusText}`);
  }
  const ct = (res.headers.get("content-type") || "").toLowerCase();
  if (ct.includes("text/html")) {
    throw new Error(`unexpected HTML response (${ct})`);
  }

  const total = Number(res.headers.get("content-length") || 0);
  if (res.body && typeof res.body.getReader === "function") {
    const reader = res.body.getReader();
    const chunks = [];
    let loaded = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      chunks.push(value);
      loaded += value.byteLength;
      const pct = total > 0 ? Math.min(99, Math.round((loaded / total) * 100)) : 0;
      onProgress?.({ stage, loaded, total, pct, cached: false });
    }
    const merged = new Uint8Array(loaded);
    let off = 0;
    for (const c of chunks) {
      merged.set(c, off);
      off += c.byteLength;
    }
    return merged.buffer;
  }
  return res.arrayBuffer();
}

export async function fetchCachedArtifact(urlOrUrls, opts = {}) {
  const urls = Array.isArray(urlOrUrls) ? urlOrUrls : [urlOrUrls];
  const stage = opts.stage || urls[0];
  const unpackGzip = opts.unpackGzip !== false;
  const cacheKey = `${unpackGzip ? "unpacked" : "raw"}::${stage}::${UPSTREAM_REV}`;

  const hit = await cacheGet(cacheKey);
  if (hit && hit.byteLength > 0) {
    opts.onProgress?.({ stage, loaded: hit.byteLength, total: hit.byteLength, pct: 100, cached: true });
    return { buffer: hit, cached: true };
  }

  const errors = [];
  for (const url of urls) {
    try {
      const rawBuf = await fetchOne(url, stage, opts.onProgress);
      if (!rawBuf || rawBuf.byteLength === 0) {
        throw new Error("empty response");
      }
      const finalBuf = unpackGzip ? await gunzipIfNeeded(rawBuf) : rawBuf;
      await cacheSet(cacheKey, finalBuf);
      opts.onProgress?.({ stage, loaded: finalBuf.byteLength, total: finalBuf.byteLength, pct: 100, cached: false });
      return { buffer: finalBuf, cached: false };
    } catch (err) {
      errors.push(`${url} (${err?.message || err})`);
    }
  }

  throw new Error(`Could not download ${stage}: ${errors.join(" | ")}`);
}
