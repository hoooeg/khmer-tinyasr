import { floatToPcm16, formatUnits } from "./khmer.js";

export class KhmerTinyASRError extends Error {
  /**
   * @param {string} message
   * @param {number} status
   * @param {string} [code]
   */
  constructor(message, status, code = "api_error") {
    super(message);
    this.name = "KhmerTinyASRError";
    this.status = status;
    this.code = code;
  }
}

/**
 * Convert various binary inputs (Blob, File, ArrayBuffer, TypedArray, Node Buffer) into a Blob.
 * @param {Blob | ArrayBuffer | ArrayBufferView} audio
 * @returns {Blob}
 */
function toBlob(audio) {
  if (typeof Blob !== "undefined" && audio instanceof Blob) {
    return audio;
  }
  if (audio instanceof ArrayBuffer) {
    return new Blob([audio], { type: "application/octet-stream" });
  }
  if (ArrayBuffer.isView(audio)) {
    const bytes = new Uint8Array(audio.buffer, audio.byteOffset, audio.byteLength);
    return new Blob([bytes], { type: "application/octet-stream" });
  }
  throw new TypeError("Unsupported audio input: expected Blob, File, ArrayBuffer, or TypedArray/Buffer");
}

function normalizeBaseUrl(url) {
  return (url || "http://127.0.0.1:8000").replace(/\/+$/, "").replace(/\/v1$/, "");
}

function toWebSocketUrl(httpBase) {
  if (httpBase.startsWith("https://")) return "wss://" + httpBase.slice("https://".length);
  if (httpBase.startsWith("http://")) return "ws://" + httpBase.slice("http://".length);
  if (httpBase.startsWith("ws://") || httpBase.startsWith("wss://")) return httpBase;
  return "ws://" + httpBase;
}

/**
 * Real-time WebSocket transcription session backed by `WS /v1/realtime`.
 */
export class RealtimeSession {
  /**
   * @param {WebSocket} ws
   * @param {"pcm16" | "f32"} format
   */
  constructor(ws, format) {
    this.ws = ws;
    this.format = format;
    /** @type {Map<string, Set<Function>>} */
    this._listeners = new Map();
    /** @type {Set<Function>} */
    this._anyListeners = new Set();
    /** @type {Array<{ text: string, start: number, end: number, join: boolean }>} */
    this._committedUnits = [];
    this._readyEvent = null;
    this._done = false;
    this._lastError = null;

    this._readyPromise = new Promise((resolve, reject) => {
      this._resolveReady = resolve;
      this._rejectReady = reject;
    });
    this._donePromise = new Promise((resolve, reject) => {
      this._resolveDone = resolve;
      this._rejectDone = reject;
    });

    ws.binaryType = "arraybuffer";

    ws.addEventListener("message", (ev) => {
      let msg;
      try {
        msg = JSON.parse(typeof ev.data === "string" ? ev.data : new TextDecoder().decode(ev.data));
      } catch {
        return;
      }

      if (msg.type === "ready") {
        this._readyEvent = msg;
        this._resolveReady(msg);
      } else if (msg.type === "commit" && Array.isArray(msg.words)) {
        this._committedUnits.push(...msg.words);
      } else if (msg.type === "replace" && Array.isArray(msg.words)) {
        this._committedUnits = [...msg.words];
      } else if (msg.type === "error") {
        const err = new KhmerTinyASRError(msg.message || "WebSocket error", 400, "ws_error");
        this._lastError = err;
        if (!this._readyEvent) this._rejectReady(err);
      } else if (msg.type === "done") {
        this._done = true;
        this._resolveDone({
          text: formatUnits(this._committedUnits),
          units: [...this._committedUnits],
        });
      }

      this._emit(msg.type, msg);
    });

    ws.addEventListener("error", () => {
      const err = new KhmerTinyASRError("WebSocket connection error", 0, "ws_connection_error");
      this._lastError = err;
      if (!this._readyEvent) this._rejectReady(err);
      if (!this._done) this._rejectDone(err);
    });

    ws.addEventListener("close", () => {
      if (!this._done) {
        this._done = true;
        if (this._lastError) {
          this._rejectDone(this._lastError);
        } else {
          this._resolveDone({
            text: formatUnits(this._committedUnits),
            units: [...this._committedUnits],
          });
        }
      }
      if (!this._readyEvent) {
        this._rejectReady(this._lastError || new KhmerTinyASRError("WebSocket closed before ready", 0, "ws_closed"));
      }
    });
  }

  _emit(type, payload) {
    const set = this._listeners.get(type);
    if (set) {
      for (const fn of set) fn(payload);
    }
    for (const fn of this._anyListeners) fn(payload);
  }

  /**
   * Subscribe to a specific event type ("ready" | "partial" | "commit" | "replace" | "eou" | "done" | "error" | "pong").
   * @param {string} type
   * @param {(ev: any) => void} handler
   * @returns {() => void} Unsubscribe function
   */
  on(type, handler) {
    let set = this._listeners.get(type);
    if (!set) {
      set = new Set();
      this._listeners.set(type, set);
    }
    set.add(handler);
    return () => this.off(type, handler);
  }

  off(type, handler) {
    const set = this._listeners.get(type);
    if (set) set.delete(handler);
  }

  /**
   * Subscribe to all incoming server events.
   * @param {(ev: any) => void} handler
   * @returns {() => void}
   */
  onEvent(handler) {
    this._anyListeners.add(handler);
    return () => this._anyListeners.delete(handler);
  }

  /**
   * Wait until the server sends the `ready` handshake.
   */
  waitReady() {
    return this._readyPromise;
  }

  /**
   * Send signed 16-bit LE PCM bytes or Int16Array.
   * @param {Int16Array | ArrayBuffer | ArrayBufferView} chunk
   */
  sendPcm16(chunk) {
    if (this.ws.readyState !== 1) return;
    if (chunk instanceof ArrayBuffer) {
      this.ws.send(chunk);
    } else if (ArrayBuffer.isView(chunk)) {
      const view = new Uint8Array(chunk.buffer, chunk.byteOffset, chunk.byteLength);
      this.ws.send(view);
    } else {
      throw new TypeError("Expected Int16Array, Uint8Array, or ArrayBuffer");
    }
  }

  /**
   * Send mono Float32Array audio. Automatically converts to PCM16 if session format is "pcm16".
   * @param {Float32Array} samples
   */
  sendFloat32(samples) {
    if (this.ws.readyState !== 1) return;
    if (this.format === "f32") {
      const view = new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
      this.ws.send(view);
    } else {
      const pcm = floatToPcm16(samples);
      this.ws.send(new Uint8Array(pcm.buffer, pcm.byteOffset, pcm.byteLength));
    }
  }

  ping() {
    if (this.ws.readyState === 1) {
      this.ws.send(JSON.stringify({ type: "ping" }));
    }
  }

  /**
   * Signal end-of-audio and resolve with the final committed Khmer transcript & units.
   */
  finish() {
    if (this.ws.readyState === 1) {
      this.ws.send(JSON.stringify({ type: "finish" }));
    }
    return this._donePromise;
  }

  close() {
    try {
      this.ws.close();
    } catch {
      // ignore
    }
  }
}

/**
 * Zero-dependency universal client for Khmer TinyASR servers (Browser & Node.js).
 */
export class KhmerTinyASR {
  /**
   * @param {{ baseUrl?: string, apiKey?: string, fetch?: typeof fetch, WebSocket?: typeof WebSocket }} [options]
   */
  constructor(options = {}) {
    this.baseUrl = normalizeBaseUrl(options.baseUrl);
    this.apiKey = options.apiKey || "";
    this._fetch = options.fetch || globalThis.fetch;
    this._WebSocket = options.WebSocket || globalThis.WebSocket;

    if (typeof this._fetch !== "function") {
      throw new Error("Global fetch() is not available; pass a custom `fetch` in KhmerTinyASR options.");
    }
  }

  _authHeaders(extra = {}) {
    const headers = { ...extra };
    if (this.apiKey) {
      headers["Authorization"] = `Bearer ${this.apiKey}`;
    }
    return headers;
  }

  async _checkError(res) {
    if (res.ok) return;
    let message = `HTTP ${res.status}`;
    let code = "api_error";
    try {
      const data = await res.json();
      if (data?.error?.message) message = data.error.message;
      if (data?.error?.code) code = data.error.code;
    } catch {
      try {
        const txt = await res.text();
        if (txt) message = txt;
      } catch {
        // ignore
      }
    }
    throw new KhmerTinyASRError(message, res.status, code);
  }

  _buildAudioForm(audio, params = {}, responseFormat = "verbose_json") {
    const form = new FormData();
    const blob = toBlob(audio);
    const filename = params.filename || (typeof File !== "undefined" && audio instanceof File ? audio.name : "audio.wav");
    form.append("file", blob, filename);
    form.append("model", params.model || "khmer-tinyasr-v1");
    form.append("language", params.language || "km");
    form.append("response_format", responseFormat);

    if (params.mode) form.append("mode", params.mode);
    if (params.beam != null) form.append("beam", String(params.beam));
    if (params.prompt) form.append("prompt", params.prompt);
    if (Array.isArray(params.hotwords) && params.hotwords.length > 0) {
      form.append("hotwords", JSON.stringify(params.hotwords));
    }
    if (params.reference) form.append("reference", params.reference);
    return form;
  }

  /**
   * Check server health and loaded model metadata.
   * @param {AbortSignal} [signal]
   */
  async health(signal) {
    const res = await this._fetch(`${this.baseUrl}/health`, { method: "GET", signal });
    await this._checkError(res);
    return res.json();
  }

  /**
   * List available model aliases (`/v1/models`).
   * @param {AbortSignal} [signal]
   */
  async listModels(signal) {
    const res = await this._fetch(`${this.baseUrl}/v1/models`, {
      method: "GET",
      headers: this._authHeaders(),
      signal,
    });
    await this._checkError(res);
    const body = await res.json();
    return body.data || [];
  }

  /**
   * Transcribe audio and return full structured JSON (text, Khmer syllable units, tinylid, metrics, optional CER).
   * @param {Blob | ArrayBuffer | ArrayBufferView} audio
   * @param {object} [params]
   */
  async transcribe(audio, params = {}) {
    const form = this._buildAudioForm(audio, params, "verbose_json");
    const res = await this._fetch(`${this.baseUrl}/v1/audio/transcriptions`, {
      method: "POST",
      headers: this._authHeaders(),
      body: form,
      signal: params.signal,
    });
    await this._checkError(res);
    return res.json();
  }

  /**
   * Transcribe audio and return plain Khmer/English text only.
   * @param {Blob | ArrayBuffer | ArrayBufferView} audio
   * @param {object} [params]
   */
  async transcribeText(audio, params = {}) {
    const form = this._buildAudioForm(audio, params, "text");
    const res = await this._fetch(`${this.baseUrl}/v1/audio/transcriptions`, {
      method: "POST",
      headers: this._authHeaders(),
      body: form,
      signal: params.signal,
    });
    await this._checkError(res);
    return res.text();
  }

  /**
   * Generate Khmer `.srt` or `.vtt` subtitles directly from audio.
   * @param {Blob | ArrayBuffer | ArrayBufferView} audio
   * @param {"srt" | "vtt"} [format="srt"]
   * @param {object} [params]
   */
  async subtitles(audio, format = "srt", params = {}) {
    if (format !== "srt" && format !== "vtt") {
      throw new KhmerTinyASRError(`Unsupported subtitle format '${format}'; use 'srt' or 'vtt'.`, 400, "invalid_format");
    }
    const form = this._buildAudioForm(audio, params, format);
    const res = await this._fetch(`${this.baseUrl}/v1/audio/transcriptions`, {
      method: "POST",
      headers: this._authHeaders(),
      body: form,
      signal: params.signal,
    });
    await this._checkError(res);
    return res.text();
  }

  /**
   * Detect spoken language (`km` vs `en`) via `tinylid` + Silero VAD.
   * @param {Blob | ArrayBuffer | ArrayBufferView} audio
   * @param {{ filename?: string, signal?: AbortSignal }} [options]
   */
  async detectLanguage(audio, options = {}) {
    const form = new FormData();
    const blob = toBlob(audio);
    const filename = options.filename || (typeof File !== "undefined" && audio instanceof File ? audio.name : "audio.wav");
    form.append("file", blob, filename);

    const res = await this._fetch(`${this.baseUrl}/v1/audio/detect-language`, {
      method: "POST",
      headers: this._authHeaders(),
      body: form,
      signal: options.signal,
    });
    await this._checkError(res);
    return res.json();
  }

  /**
   * Open a real-time WebSocket streaming session (`WS /v1/realtime`).
   * @param {object} [params]
   * @returns {RealtimeSession}
   */
  connectRealtime(params = {}) {
    if (typeof this._WebSocket !== "function") {
      throw new Error("Global WebSocket is not available; pass a custom `WebSocket` constructor in KhmerTinyASR options.");
    }
    const format = params.format === "f32" ? "f32" : "pcm16";
    const qs = new URLSearchParams({
      language: params.language || "km",
      beam: String(params.beam ?? 4),
      sample_rate: String(params.sampleRate ?? 16000),
      format,
    });
    if (params.lowCpu) qs.set("low_cpu", "true");
    if (params.prompt) qs.set("prompt", params.prompt);
    if (Array.isArray(params.hotwords) && params.hotwords.length > 0) {
      qs.set("hotwords", JSON.stringify(params.hotwords));
    }
    if (this.apiKey) {
      qs.set("api_key", this.apiKey);
    }

    const wsUrl = `${toWebSocketUrl(this.baseUrl)}/v1/realtime?${qs.toString()}`;
    const ws = new this._WebSocket(wsUrl);
    return new RealtimeSession(ws, format);
  }
}
