import { clearModelCache } from "./cache.js";
import { KhmerWasmEngine, formatKhmerWords, formatSrt } from "./engine.js";

function resampleLinear(input, srcRate, dstRate = 16000) {
  if (!input.length || srcRate === dstRate) return input;
  const ratio = srcRate / dstRate;
  const outLen = Math.round(input.length / ratio);
  const out = new Float32Array(outLen);
  for (let i = 0; i < outLen; i++) {
    const pos = i * ratio;
    const idx = Math.floor(pos);
    const frac = pos - idx;
    const a = input[idx] || 0;
    const b = input[idx + 1] ?? a;
    out[i] = a + (b - a) * frac;
  }
  return out;
}

async function decodeMediaTo16kPcm(file) {
  const arr = await file.arrayBuffer();
  const AudioCtx = globalThis.AudioContext || globalThis.webkitAudioContext;
  const ctx = new AudioCtx();
  try {
    const decoded = await ctx.decodeAudioData(arr);
    const len = Math.max(1, Math.ceil(decoded.duration * 16000));
    const offline = new OfflineAudioContext(1, len, 16000);
    const src = offline.createBufferSource();
    src.buffer = decoded;
    src.connect(offline.destination);
    src.start(0);
    const rendered = await offline.startRendering();
    return rendered.getChannelData(0);
  } finally {
    await ctx.close();
  }
}

const TEMPLATE_HTML = `
<style>
  :host {
    display: block;
    font-family: "Inter", system-ui, -apple-system, "Segoe UI", sans-serif;
    --bg: #141821;
    --card: #181d28;
    --border: #273043;
    --text: #eef2f8;
    --muted: #9aa7bd;
    --faint: #67748b;
    --accent: #4f8cff;
    --green: #2dd4a4;
    --red: #ff5c6c;
    --km-font: "Kantumruy Pro", "Khmer OS Battambang", "Leelawadee UI", "Noto Sans Khmer", sans-serif;
  }
  :host([theme="light"]) {
    --bg: #f6f7f9;
    --card: #ffffff;
    --border: #dde2ec;
    --text: #141821;
    --muted: #526075;
    --faint: #8492a6;
    --accent: #2563eb;
    --green: #0d9488;
    --red: #dc2626;
  }
  * { box-sizing: border-box; }
  .wrap {
    background: var(--card);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 16px;
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    margin-bottom: 12px;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 10px;
    font-weight: 700;
    font-size: 15px;
  }
  .pill {
    font-size: 11px;
    font-weight: 600;
    padding: 3px 9px;
    border-radius: 999px;
    background: rgba(45, 212, 164, 0.14);
    color: var(--green);
    border: 1px solid rgba(45, 212, 164, 0.28);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin-bottom: 12px;
  }
  button, select, label.file-btn {
    font: 600 13px inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 9px;
    padding: 8px 13px;
    cursor: pointer;
    transition: border-color 0.15s, opacity 0.15s;
  }
  button:hover:not(:disabled), label.file-btn:hover { border-color: var(--accent); }
  button:disabled, select:disabled { opacity: 0.45; cursor: not-allowed; }
  button.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
  button.recording { background: var(--red); border-color: var(--red); color: #fff; }
  label.file-btn input { display: none; }
  .status {
    font-size: 12px;
    color: var(--muted);
    margin-bottom: 10px;
    min-height: 18px;
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  progress { width: 140px; height: 7px; accent-color: var(--accent); }
  .out {
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 14px 16px;
    min-height: 110px;
    max-height: 360px;
    overflow-y: auto;
    font-family: var(--km-font);
    font-size: 20px;
    line-height: 1.9;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .empty { font-family: inherit; font-size: 13px; color: var(--faint); }
  .open { color: #7db0ff; }
  .tail { color: var(--faint); }
  .foot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin-top: 10px;
  }
  .foot-note { font-size: 11px; color: var(--faint); }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; }
</style>
<div class="wrap">
  <div class="top">
    <div class="title">
      <span>Khmer TinyASR</span>
      <span class="pill">100% Offline WASM</span>
    </div>
    <select id="lang" aria-label="Language">
      <option value="km">km — ខ្មែរ (Khmer)</option>
      <option value="en">en — English</option>
    </select>
  </div>
  <div class="bar">
    <button id="mic" class="primary">● Record</button>
    <label class="file-btn">Upload Audio<input type="file" id="file" accept="audio/*,video/*"></label>
    <button id="clear">Clear</button>
  </div>
  <div class="status" id="status">Ready — click Record or Upload Audio (downloads ~32 MB Khmer model once and caches offline in IndexedDB).</div>
  <div class="out" id="out"><span class="empty">Khmer transcript appears here — no server required.</span></div>
  <div class="foot">
    <span class="foot-note">Powered by tinyasr.wasm + en-km.tzf (IndexedDB cached)</span>
    <div class="actions">
      <button id="srt" disabled>Download .srt</button>
      <button id="copy" disabled>Copy</button>
    </div>
  </div>
</div>
`;

const BaseHTMLElement = typeof HTMLElement !== "undefined" ? HTMLElement : class {};

export class KhmerTinyASRElement extends BaseHTMLElement {
  static get observedAttributes() {
    return ["lang", "beam", "theme", "wasm-url", "model-url", "vad-url", "autoload"];
  }

  constructor() {
    super();
    this.attachShadow({ mode: "open" });
    this.shadowRoot.innerHTML = TEMPLATE_HTML;

    this._engine = null;
    this._committed = [];
    this._open = [];
    this._tail = [];
    this._recording = false;
    this._audioCtx = null;
    this._stream = null;
    this._source = null;
    this._node = null;

    this._elMic = this.shadowRoot.getElementById("mic");
    this._elFile = this.shadowRoot.getElementById("file");
    this._elLang = this.shadowRoot.getElementById("lang");
    this._elClear = this.shadowRoot.getElementById("clear");
    this._elStatus = this.shadowRoot.getElementById("status");
    this._elOut = this.shadowRoot.getElementById("out");
    this._elCopy = this.shadowRoot.getElementById("copy");
    this._elSrt = this.shadowRoot.getElementById("srt");

    this._elMic.addEventListener("click", () => this._toggleMic());
    this._elFile.addEventListener("change", (e) => {
      if (e.target.files?.[0]) this.transcribeFile(e.target.files[0]);
      e.target.value = "";
    });
    this._elClear.addEventListener("click", () => this.clear());
    this._elCopy.addEventListener("click", () => this._copy());
    this._elSrt.addEventListener("click", () => this._downloadSrt());
  }

  connectedCallback() {
    const lang = this.getAttribute("lang");
    if (lang === "en" || lang === "km") this._elLang.value = lang;
    if (this.hasAttribute("autoload")) {
      this.preload().catch(() => {});
    }
  }

  disconnectedCallback() {
    this._stopMicInternal().catch(() => {});
    if (this._engine) {
      this._engine.terminate();
      this._engine = null;
    }
  }

  attributeChangedCallback(name, _oldVal, newVal) {
    if (name === "lang" && (newVal === "km" || newVal === "en") && this._elLang) {
      this._elLang.value = newVal;
    }
  }

  get value() {
    return formatKhmerWords(this._committed);
  }

  get text() {
    return this.value;
  }

  get words() {
    return [...this._committed];
  }

  _emit(name, detail) {
    this.dispatchEvent(new CustomEvent(name, { detail, bubbles: true, composed: true }));
  }

  _setStatus(text, pct = null) {
    if (pct != null && pct >= 0 && pct < 100) {
      this._elStatus.innerHTML = `<span>${this._esc(text)}</span><progress max="100" value="${pct}"></progress>`;
    } else {
      this._elStatus.textContent = text;
    }
  }

  _esc(s) {
    return String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  }

  _renderOut() {
    const cText = formatKhmerWords(this._committed);
    const oText = formatKhmerWords(this._open);
    const tText = formatKhmerWords(this._tail);
    if (!cText && !oText && !tText) {
      this._elOut.innerHTML = `<span class="empty">Khmer transcript appears here — no server required.</span>`;
    } else {
      let html = "";
      if (cText) html += `<span>${this._esc(cText)}</span>`;
      if (oText) html += `${cText ? " " : ""}<span class="open">${this._esc(oText)}</span>`;
      if (tText) html += `${cText || oText ? " " : ""}<span class="tail">${this._esc(tText)}</span>`;
      this._elOut.innerHTML = html;
      this._elOut.scrollTop = this._elOut.scrollHeight;
    }
    this._elCopy.disabled = !cText;
    this._elSrt.disabled = !this._committed.length;
  }

  _handleEvents(events) {
    for (const ev of events) {
      if (ev.type === "partial") {
        this._open = ev.open || [];
        this._tail = ev.tail || [];
        this._renderOut();
        this._emit("khmer-partial", {
          open: this._open,
          tail: this._tail,
          openText: formatKhmerWords(this._open),
          tailText: formatKhmerWords(this._tail),
        });
      } else if (ev.type === "commit") {
        const ws = ev.words || [];
        this._committed.push(...ws);
        this._open = [];
        this._tail = [];
        this._renderOut();
        this._emit("khmer-commit", {
          words: ws,
          text: formatKhmerWords(ws),
          fullText: this.value,
        });
      } else if (ev.type === "replace") {
        this._committed = ev.words || [];
        this._open = [];
        this._tail = [];
        this._renderOut();
      }
    }
  }

  async preload() {
    if (this._engine?.ready) return;
    this._engine = new KhmerWasmEngine({
      wasmUrl: this.getAttribute("wasm-url") || undefined,
      modelUrl: this.getAttribute("model-url") || undefined,
      vadUrl: this.getAttribute("vad-url") || undefined,
    });
    try {
      const info = await this._engine.init((p) => {
        const label = p.cached ? `Loading cached ${p.stage}…` : `Downloading ${p.stage} (${p.pct}%)…`;
        this._setStatus(label, p.cached ? null : p.pct);
        this._emit("khmer-progress", p);
      });
      this._setStatus(
        info.cached
          ? `Offline Khmer model ready (loaded from cache in ${info.loadMs.toFixed(0)} ms).`
          : `Khmer model downloaded & cached offline (loaded in ${info.loadMs.toFixed(0)} ms).`
      );
      this._emit("khmer-ready", info);
    } catch (err) {
      const msg = String(err?.message || err);
      this._setStatus(`Error: ${msg}`);
      this._emit("khmer-error", { message: msg });
      throw err;
    }
  }

  async _toggleMic() {
    if (this._recording) {
      await this._stopMicInternal();
      return;
    }
    try {
      this._elMic.disabled = true;
      await this.preload();
      const lang = this._elLang.value || "km";
      const beam = Number(this.getAttribute("beam") || 1);

      this._stream = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true },
      });
      const AudioCtx = globalThis.AudioContext || globalThis.webkitAudioContext;
      this._audioCtx = new AudioCtx();
      const srcRate = this._audioCtx.sampleRate;
      this._source = this._audioCtx.createMediaStreamSource(this._stream);
      this._node = this._audioCtx.createScriptProcessor(4096, 1, 1);

      this._engine.startSession({
        lang,
        beam,
        onEvents: (evs) => this._handleEvents(evs),
        onError: (err) => {
          this._setStatus(`Error: ${err.message}`);
          this._emit("khmer-error", { message: err.message });
        },
      });

      this._node.onaudioprocess = (ev) => {
        if (!this._recording) return;
        const raw = new Float32Array(ev.inputBuffer.getChannelData(0));
        this._engine.pushAudio(resampleLinear(raw, srcRate, 16000));
      };
      this._source.connect(this._node);
      this._node.connect(this._audioCtx.destination);

      this._recording = true;
      this._elMic.disabled = false;
      this._elMic.textContent = "■ Stop";
      this._elMic.classList.remove("primary");
      this._elMic.classList.add("recording");
      this._setStatus(`Listening offline (${lang})…`);
    } catch (err) {
      this._elMic.disabled = false;
      const msg = String(err?.message || err);
      this._setStatus(`Microphone error: ${msg}`);
      this._emit("khmer-error", { message: msg });
    }
  }

  async _stopMicInternal() {
    if (!this._recording) return;
    this._recording = false;
    this._elMic.textContent = "● Record";
    this._elMic.classList.remove("recording");
    this._elMic.classList.add("primary");

    try { this._node?.disconnect(); } catch {}
    try { this._source?.disconnect(); } catch {}
    this._stream?.getTracks().forEach((t) => t.stop());
    try { await this._audioCtx?.close(); } catch {}
    this._node = this._source = this._stream = this._audioCtx = null;

    if (this._engine?.ready) {
      this._setStatus("Finalizing…");
      await this._engine.stopSession();
      this._setStatus(`Done · ${this._committed.length} Khmer units.`);
      this._emit("khmer-done", { text: this.value, words: this.words });
    }
  }

  async transcribeFile(file) {
    try {
      await this._stopMicInternal();
      this.clear();
      await this.preload();
      this._setStatus(`Decoding ${file.name || "audio"}…`);
      const pcm = await decodeMediaTo16kPcm(file);
      const lang = this._elLang.value || "km";
      const beam = Number(this.getAttribute("beam") || 1);
      this._setStatus(`Transcribing offline (${lang})…`, 0);

      const res = await this._engine.transcribePcm(pcm, {
        lang,
        beam,
        onEvents: (evs) => this._handleEvents(evs),
        onProgress: (pct) => this._setStatus(`Transcribing offline (${pct}%)…`, pct),
      });

      const speed = res.rtf > 0 ? `${(1 / res.rtf).toFixed(1)}× RT` : "";
      this._setStatus(`Done · ${res.duration.toFixed(1)}s audio in ${res.elapsed.toFixed(2)}s (${speed})`);
      this._emit("khmer-done", res);
      return res;
    } catch (err) {
      const msg = String(err?.message || err);
      this._setStatus(`Error: ${msg}`);
      this._emit("khmer-error", { message: msg });
      throw err;
    }
  }

  clear() {
    this._committed = [];
    this._open = [];
    this._tail = [];
    this._renderOut();
  }

  async clearCache() {
    await clearModelCache();
    this._setStatus("Offline IndexedDB model cache cleared.");
  }

  async _copy() {
    if (!this.value) return;
    try {
      await navigator.clipboard.writeText(this.value);
      this._elCopy.textContent = "Copied!";
      setTimeout(() => (this._elCopy.textContent = "Copy"), 1300);
    } catch {}
  }

  _downloadSrt() {
    if (!this._committed.length) return;
    const srt = formatSrt(this._committed);
    const blob = new Blob([srt], { type: "application/x-subrip;charset=utf-8" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = "khmer-tinyasr.srt";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
}

export function defineKhmerTinyASRElement(tagName = "khmer-tinyasr") {
  if (typeof customElements !== "undefined" && !customElements.get(tagName)) {
    customElements.define(tagName, KhmerTinyASRElement);
  }
}
