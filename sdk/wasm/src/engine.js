import { DEFAULT_URLS, fetchCachedArtifact } from "./cache.js";

/**
 * Reconstruct clean Khmer (or English) text from `tinyasr` word/syllable units.
 * @param {Array<{ text: string, join?: boolean }>} words
 * @returns {string}
 */
export function formatKhmerWords(words) {
  let out = "";
  if (!Array.isArray(words)) return out;
  for (let i = 0; i < words.length; i++) {
    const w = words[i];
    if (i > 0 && !w.join && !out.endsWith("\n") && out.length > 0) {
      out += " ";
    }
    out += w.text;
  }
  return out;
}

/**
 * Format timed Khmer units into SubRip (.srt) subtitles with clause-boundary backtracking.
 * @param {Array<{ text: string, start: number, end: number, join?: boolean }>} units
 * @returns {string}
 */
export function formatSrt(units) {
  const cues = [];
  let buf = [];
  let chars = 0;

  const flush = () => {
    if (!buf.length) return;
    const text = formatKhmerWords(buf).trim();
    if (text) {
      const start = Math.max(0, buf[0].start || 0);
      let end = Math.max(start, buf[buf.length - 1].end || start);
      if (end <= start) end = start + 0.25;
      cues.push({ index: cues.length + 1, start, end, text });
    }
    buf = [];
    chars = 0;
  };

  for (const u of units || []) {
    if (!u.text || !u.text.trim()) {
      if (u.text && u.text.includes("\n")) flush();
      continue;
    }
    if (buf.length) {
      const prev = buf[buf.length - 1];
      const gap = (u.start || 0) - (prev.end || 0);
      const span = (u.end || 0) - (buf[0].start || 0);
      const nextChars = chars + u.text.length + (u.join ? 0 : 1);
      if (gap >= 0.75 || (!u.join && (nextChars > 46 || span > 4.5))) {
        flush();
      } else if (nextChars > 62 || span > 6.0) {
        const minIdx = Math.max(1, Math.floor(buf.length / 4));
        let splitAt = -1;
        for (let i = buf.length - 1; i >= minIdx; i--) {
          if (!buf[i].join) {
            splitAt = i;
            break;
          }
        }
        if (splitAt > 0) {
          const rest = buf.slice(splitAt);
          buf = buf.slice(0, splitAt);
          flush();
          buf = rest;
          chars = buf.reduce((acc, x, i) => acc + x.text.length + (i > 0 && !x.join ? 1 : 0), 0);
        } else {
          flush();
        }
      }
    }
    chars += u.text.length + (buf.length && !u.join ? 1 : 0);
    buf.push(u);
    if (/[។៕.?!]$/.test(u.text.trim()) && chars >= 12) flush();
  }
  flush();

  const fmtTs = (sec) => {
    const totalMs = Math.round(Math.max(0, sec) * 1000);
    const ms = String(totalMs % 1000).padStart(3, "0");
    const totalS = Math.floor(totalMs / 1000);
    const s = String(totalS % 60).padStart(2, "0");
    const m = String(Math.floor(totalS / 60) % 60).padStart(2, "0");
    const h = String(Math.floor(totalS / 3600)).padStart(2, "0");
    return `${h}:${m}:${s},${ms}`;
  };

  return cues.map((c) => `${c.index}\n${fmtTs(c.start)} --> ${fmtTs(c.end)}\n${c.text}\n`).join("\n");
}

/**
 * Inline Web Worker source driving `tinyasr.wasm` (single-threaded SIMD128; works without COOP/COEP).
 */
export const WORKER_SOURCE = `
let x = null;
let MEM = null;
let M = 0;
let S = 0;

const mem = () => new Uint8Array(MEM.buffer);
function cstrRead(p) {
  if (!p) return "";
  const m = mem();
  let e = p;
  while (m[e]) e++;
  return new TextDecoder().decode(m.slice(p, e));
}
function putBytes(b) {
  const p = x.tinyasr_alloc(b.length);
  mem().set(b, p);
  return [p, b.length];
}
function putCstr(s) {
  return putBytes(new TextEncoder().encode(s + "\\0"));
}
function freeBuf(pair) {
  x.tinyasr_dealloc(pair[0], pair[1]);
}
function withPcm(f32, fn) {
  const p = x.tinyasr_alloc(f32.length * 4);
  new Float32Array(MEM.buffer, p, f32.length).set(f32);
  try { return fn(p); } finally { x.tinyasr_dealloc(p, f32.length * 4); }
}
function stopSession() {
  if (!S) return;
  const raw = cstrRead(x.tinyasr_session_finish(S));
  x.tinyasr_session_free(S);
  S = 0;
  if (raw) postMessage({ type: "events", ev: JSON.parse(raw) });
}

onmessage = async (ev) => {
  const m = ev.data;
  try {
    if (m.type === "init") {
      const t0 = performance.now();
      const now = () => performance.now() / 1000;
      const mod = new WebAssembly.Module(m.wasm);
      const inst = new WebAssembly.Instance(mod, { env: { now } });
      x = inst.exports;
      MEM = x.memory;

      const asr = putBytes(new Uint8Array(m.model));
      const vad = putBytes(new Uint8Array(m.vad));
      const err = x.tinyasr_alloc(512);
      mem()[err] = 0;
      M = x.tinyasr_load(asr[0], asr[1], vad[0], vad[1], err, 512);
      freeBuf(asr);
      freeBuf(vad);
      const errMsg = cstrRead(err);
      x.tinyasr_dealloc(err, 512);
      if (!M) throw new Error(errMsg || "tinyasr_load failed");

      postMessage({ type: "ready", loadMs: performance.now() - t0 });
    } else if (m.type === "start") {
      stopSession();
      const lang = putCstr(m.lang || "km");
      const err = x.tinyasr_alloc(512);
      mem()[err] = 0;
      S = x.tinyasr_session_new(M, lang[0], x.tinyasr_clock(), m.beam || 1, m.lowCpu ? 1 : 0, err, 512);
      freeBuf(lang);
      const errMsg = cstrRead(err);
      x.tinyasr_dealloc(err, 512);
      if (!S) throw new Error(errMsg || "tinyasr_session_new failed");
      postMessage({ type: "started" });
    } else if (m.type === "audio") {
      if (!S) return;
      const raw = cstrRead(withPcm(m.pcm, (p) => x.tinyasr_session_push(S, p, m.pcm.length)));
      if (raw) postMessage({ type: "events", ev: JSON.parse(raw) });
    } else if (m.type === "stop") {
      stopSession();
      postMessage({ type: "stopped" });
    } else if (m.type === "file") {
      stopSession();
      const t0 = performance.now();
      const totalSec = m.pcm.length / 16000;
      const lang = putCstr(m.lang || "km");
      const err = x.tinyasr_alloc(512);
      mem()[err] = 0;
      const f = x.tinyasr_file_new(M, lang[0], m.beam || 1, err, 512);
      freeBuf(lang);
      const errMsg = cstrRead(err);
      x.tinyasr_dealloc(err, 512);
      if (!f) throw new Error(errMsg || "tinyasr_file_new failed");

      const allWords = [];
      const drain = () => {
        for (let r; (r = x.tinyasr_file_next(f));) {
          const ws = JSON.parse(cstrRead(r));
          allWords.push(...ws);
          postMessage({ type: "events", ev: [{ type: "commit", words: ws }] });
          const pos = x.tinyasr_file_position(f);
          postMessage({ type: "file_progress", pct: totalSec > 0 ? Math.min(100, Math.round((pos / totalSec) * 100)) : 100 });
        }
      };

      for (let off = 0; off < m.pcm.length; off += 80000) {
        const chunk = m.pcm.subarray(off, Math.min(off + 80000, m.pcm.length));
        withPcm(chunk, (p) => x.tinyasr_file_push(f, p, chunk.length));
        drain();
      }
      x.tinyasr_file_finish(f);
      drain();
      x.tinyasr_file_free(f);

      const elapsed = (performance.now() - t0) / 1000;
      const rtf = totalSec > 0 ? elapsed / totalSec : 0;
      postMessage({ type: "file_done", words: allWords, elapsed, rtf, duration: totalSec });
    }
  } catch (err) {
    postMessage({ type: "error", message: String(err && err.message || err) });
  }
};
`;

/**
 * High-level browser WebAssembly Khmer ASR engine backed by an inline Web Worker + IndexedDB cache.
 */
export class KhmerWasmEngine {
  /**
   * @param {{ wasmUrl?: string, modelUrl?: string, vadUrl?: string }} [options]
   */
  constructor(options = {}) {
    this.wasmUrl = options.wasmUrl || DEFAULT_URLS.wasm;
    this.modelUrl = options.modelUrl || DEFAULT_URLS.model;
    this.vadUrl = options.vadUrl || DEFAULT_URLS.vad;
    this.worker = null;
    this.workerBlobUrl = null;
    this.ready = false;
    this._initPromise = null;
    this._onEvents = null;
    this._onError = null;
  }

  /**
   * Download (or load from IndexedDB) tinyasr.wasm, en-km.tzf, and silero_vad.onnx and initialize worker.
   * @param {(p: { stage: string, loaded: number, total: number, pct: number, cached: boolean }) => void} [onProgress]
   */
  async init(onProgress) {
    if (this.ready) return { cached: true, loadMs: 0 };
    if (this._initPromise) return this._initPromise;

    this._initPromise = (async () => {
      const [wasmRes, vadRes, modelRes] = await Promise.all([
        fetchCachedArtifact(this.wasmUrl, { stage: "tinyasr.wasm", unpackGzip: false, onProgress }),
        fetchCachedArtifact(this.vadUrl, { stage: "silero_vad.onnx", unpackGzip: true, onProgress }),
        fetchCachedArtifact(this.modelUrl, { stage: "en-km.tzf", unpackGzip: true, onProgress }),
      ]);

      const blob = new Blob([WORKER_SOURCE], { type: "text/javascript" });
      this.workerBlobUrl = URL.createObjectURL(blob);
      this.worker = new Worker(this.workerBlobUrl);

      const loadMs = await new Promise((resolve, reject) => {
        const onMsg = (ev) => {
          const d = ev.data;
          if (d.type === "ready") {
            this.worker.removeEventListener("message", onMsg);
            resolve(d.loadMs);
          } else if (d.type === "error") {
            this.worker.removeEventListener("message", onMsg);
            reject(new Error(d.message));
          }
        };
        this.worker.addEventListener("message", onMsg);
        // Clone ArrayBuffers before transferring so cached buffers stay intact if referenced
        const wasmCopy = wasmRes.buffer.slice(0);
        const vadCopy = vadRes.buffer.slice(0);
        const modelCopy = modelRes.buffer.slice(0);
        this.worker.postMessage(
          { type: "init", wasm: wasmCopy, vad: vadCopy, model: modelCopy },
          [wasmCopy, vadCopy, modelCopy]
        );
      });

      this.worker.addEventListener("message", (ev) => {
        const d = ev.data;
        if (d.type === "events" && this._onEvents) {
          this._onEvents(d.ev);
        } else if (d.type === "error" && this._onError) {
          this._onError(new Error(d.message));
        }
      });

      this.ready = true;
      return {
        cached: wasmRes.cached && vadRes.cached && modelRes.cached,
        loadMs,
      };
    })();

    try {
      return await this._initPromise;
    } catch (err) {
      this._initPromise = null;
      throw err;
    }
  }

  startSession({ lang = "km", beam = 1, lowCpu = false, onEvents, onError } = {}) {
    if (!this.ready) throw new Error("Engine not initialized; call init() first.");
    this._onEvents = onEvents || null;
    this._onError = onError || null;
    this.worker.postMessage({ type: "start", lang, beam, lowCpu });
  }

  pushAudio(pcm16kFloat32) {
    if (!this.ready) return;
    const copy = new Float32Array(pcm16kFloat32);
    this.worker.postMessage({ type: "audio", pcm: copy }, [copy.buffer]);
  }

  stopSession() {
    if (!this.ready) return Promise.resolve();
    return new Promise((resolve) => {
      const handler = (ev) => {
        if (ev.data.type === "stopped" || ev.data.type === "error") {
          this.worker.removeEventListener("message", handler);
          resolve();
        }
      };
      this.worker.addEventListener("message", handler);
      this.worker.postMessage({ type: "stop" });
    });
  }

  /**
   * Transcribe a decoded 16 kHz mono Float32Array in full-context file mode.
   */
  transcribePcm(pcm16k, { lang = "km", beam = 1, onEvents, onProgress } = {}) {
    if (!this.ready) return Promise.reject(new Error("Engine not initialized; call init() first."));
    this._onEvents = onEvents || null;
    return new Promise((resolve, reject) => {
      const handler = (ev) => {
        const d = ev.data;
        if (d.type === "file_progress") {
          onProgress?.(d.pct);
        } else if (d.type === "file_done") {
          this.worker.removeEventListener("message", handler);
          resolve({
            words: d.words,
            text: formatKhmerWords(d.words),
            elapsed: d.elapsed,
            rtf: d.rtf,
            duration: d.duration,
          });
        } else if (d.type === "error") {
          this.worker.removeEventListener("message", handler);
          reject(new Error(d.message));
        }
      };
      this.worker.addEventListener("message", handler);
      const copy = new Float32Array(pcm16k);
      this.worker.postMessage({ type: "file", pcm: copy, lang, beam }, [copy.buffer]);
    });
  }

  terminate() {
    if (this.worker) {
      this.worker.terminate();
      this.worker = null;
    }
    if (this.workerBlobUrl) {
      URL.revokeObjectURL(this.workerBlobUrl);
      this.workerBlobUrl = null;
    }
    this.ready = false;
    this._initPromise = null;
  }
}
