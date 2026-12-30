export const UPSTREAM_REV: string;

export const DEFAULT_URLS: {
  wasm: string;
  model: string;
  vad: string;
};

export interface WordUnit {
  text: string;
  start: number;
  end: number;
  join?: boolean;
}

export interface DownloadProgress {
  stage: string;
  loaded: number;
  total: number;
  pct: number;
  cached: boolean;
}

export interface WasmEngineOptions {
  wasmUrl?: string;
  modelUrl?: string;
  vadUrl?: string;
}

export interface WasmFileResult {
  words: WordUnit[];
  text: string;
  elapsed: number;
  rtf: number;
  duration: number;
}

export class KhmerWasmEngine {
  readonly wasmUrl: string;
  readonly modelUrl: string;
  readonly vadUrl: string;
  readonly ready: boolean;

  constructor(options?: WasmEngineOptions);
  init(onProgress?: (progress: DownloadProgress) => void): Promise<{ cached: boolean; loadMs: number }>;
  startSession(options?: {
    lang?: "km" | "en";
    beam?: number;
    lowCpu?: boolean;
    onEvents?: (events: any[]) => void;
    onError?: (err: Error) => void;
  }): void;
  pushAudio(pcm16kFloat32: Float32Array): void;
  stopSession(): Promise<void>;
  transcribePcm(
    pcm16k: Float32Array,
    options?: {
      lang?: "km" | "en";
      beam?: number;
      onEvents?: (events: any[]) => void;
      onProgress?: (pct: number) => void;
    }
  ): Promise<WasmFileResult>;
  terminate(): void;
}

export class KhmerTinyASRElement extends HTMLElement {
  readonly value: string;
  readonly text: string;
  readonly words: WordUnit[];
  preload(): Promise<void>;
  transcribeFile(file: File | Blob): Promise<WasmFileResult>;
  clear(): void;
  clearCache(): Promise<void>;
}

export function defineKhmerTinyASRElement(tagName?: string): void;
export function formatKhmerWords(words: ReadonlyArray<Pick<WordUnit, "text" | "join">>): string;
export function formatSrt(units: ReadonlyArray<WordUnit>): string;
export function gunzipIfNeeded(buf: ArrayBuffer): Promise<ArrayBuffer>;
export function clearModelCache(): Promise<void>;
export function fetchCachedArtifact(
  url: string,
  opts?: { stage?: string; unpackGzip?: boolean; onProgress?: (p: DownloadProgress) => void }
): Promise<{ buffer: ArrayBuffer; cached: boolean }>;

declare global {
  interface HTMLElementTagNameMap {
    "khmer-tinyasr": KhmerTinyASRElement;
  }
}
