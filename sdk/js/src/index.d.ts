export type LanguageCode = "km" | "en" | "auto";
export type StreamLanguageCode = "km" | "en";
export type DecodeMode = "file" | "streaming";
export type SubtitleFormat = "srt" | "vtt";
export type PcmFormat = "pcm16" | "f32";
export type AudioInput = Blob | ArrayBuffer | ArrayBufferView;

export interface KhmerTinyASROptions {
  /** Base URL of the Khmer TinyASR server (default: "http://127.0.0.1:8000"). */
  baseUrl?: string;
  /** Optional API key when KHMER_TINYASR_API_KEY is enabled on the server. */
  apiKey?: string;
  /** Optional custom fetch implementation (defaults to globalThis.fetch). */
  fetch?: typeof fetch;
  /** Optional custom WebSocket constructor (defaults to globalThis.WebSocket). */
  WebSocket?: typeof WebSocket;
}

export interface HealthResponse {
  status: string;
  service: string;
  version: string;
  tinyasr_version: number;
  model: string;
  languages: string[];
  threads: number;
  paragraphs: boolean;
  load_ms: number;
  auth_enabled: boolean;
  max_upload_mb: number;
}

export interface ModelInfo {
  id: string;
  object: string;
  created: number;
  owned_by: string;
}

export interface Unit {
  text: string;
  start: number;
  end: number;
  join: boolean;
}

export interface OpenAiWord {
  word: string;
  start: number;
  end: number;
}

export interface LidResult {
  detected: string;
  probability: number;
}

export interface InferenceMetrics {
  inference_sec: number;
  realtime_factor: number;
  speed_x_realtime: number;
}

export interface CerReport {
  cer_pct: number;
  edits: number;
  ref_chars: number;
}

export interface VerboseTranscription {
  task: "transcribe";
  language: string;
  duration: number;
  text: string;
  words: OpenAiWord[];
  language_detection: LidResult | null;
  mode: DecodeMode;
  beam: number;
  metrics: InferenceMetrics;
  units: Unit[];
  reference?: string;
  cer?: CerReport;
}

export interface DetectLanguageResult {
  detected: string | null;
  probability: number | null;
  candidates: string[];
  duration: number;
}

export interface TranscribeParams {
  language?: LanguageCode;
  mode?: DecodeMode;
  beam?: number;
  prompt?: string;
  hotwords?: string[];
  reference?: string;
  model?: string;
  filename?: string;
  signal?: AbortSignal;
}

export interface DetectLanguageOptions {
  filename?: string;
  signal?: AbortSignal;
}

export interface RealtimeParams {
  language?: StreamLanguageCode;
  beam?: number;
  sampleRate?: number;
  format?: PcmFormat;
  lowCpu?: boolean;
  prompt?: string;
  hotwords?: string[];
}

export interface ReadyEvent {
  type: "ready";
  language: string;
  beam: number;
  sample_rate: number;
  input_sample_rate: number;
  format: PcmFormat;
  chunk_ms: number;
}

export interface PartialEvent {
  type: "partial";
  open: Unit[];
  tail: Unit[];
  open_text: string;
  tail_text: string;
}

export interface CommitEvent {
  type: "commit";
  words: Unit[];
  text: string;
}

export interface ReplaceEvent {
  type: "replace";
  words: Unit[];
  text: string;
}

export interface EouEvent {
  type: "eou";
  at: number;
  p: number;
}

export interface DoneEvent {
  type: "done";
}

export interface PongEvent {
  type: "pong";
}

export interface ErrorEventMessage {
  type: "error";
  message: string;
}

export type RealtimeEvent =
  | ReadyEvent
  | PartialEvent
  | CommitEvent
  | ReplaceEvent
  | EouEvent
  | DoneEvent
  | PongEvent
  | ErrorEventMessage;

export interface RealtimeEventMap {
  ready: ReadyEvent;
  partial: PartialEvent;
  commit: CommitEvent;
  replace: ReplaceEvent;
  eou: EouEvent;
  done: DoneEvent;
  pong: PongEvent;
  error: ErrorEventMessage;
}

export interface RealtimeFinalResult {
  text: string;
  units: Unit[];
}

export class KhmerTinyASRError extends Error {
  readonly status: number;
  readonly code: string;
  constructor(message: string, status: number, code?: string);
}

export class RealtimeSession {
  readonly ws: WebSocket;
  readonly format: PcmFormat;
  on<K extends keyof RealtimeEventMap>(type: K, handler: (ev: RealtimeEventMap[K]) => void): () => void;
  off<K extends keyof RealtimeEventMap>(type: K, handler: (ev: RealtimeEventMap[K]) => void): void;
  onEvent(handler: (ev: RealtimeEvent) => void): () => void;
  waitReady(): Promise<ReadyEvent>;
  sendPcm16(chunk: Int16Array | ArrayBuffer | ArrayBufferView): void;
  sendFloat32(samples: Float32Array): void;
  ping(): void;
  finish(): Promise<RealtimeFinalResult>;
  close(): void;
}

export class KhmerTinyASR {
  readonly baseUrl: string;
  readonly apiKey: string;
  constructor(options?: KhmerTinyASROptions);
  health(signal?: AbortSignal): Promise<HealthResponse>;
  listModels(signal?: AbortSignal): Promise<ModelInfo[]>;
  transcribe(audio: AudioInput, params?: TranscribeParams): Promise<VerboseTranscription>;
  transcribeText(audio: AudioInput, params?: TranscribeParams): Promise<string>;
  subtitles(audio: AudioInput, format?: SubtitleFormat, params?: TranscribeParams): Promise<string>;
  detectLanguage(audio: AudioInput, options?: DetectLanguageOptions): Promise<DetectLanguageResult>;
  connectRealtime(params?: RealtimeParams): RealtimeSession;
}

export interface MicStreamOptions extends RealtimeParams {
  audioConstraints?: MediaTrackConstraints | boolean;
  bufferSize?: number;
  keepAudio?: boolean;
  onReady?: (ev: ReadyEvent) => void;
  onPartial?: (ev: PartialEvent) => void;
  onCommit?: (ev: CommitEvent) => void;
  onReplace?: (ev: ReplaceEvent) => void;
  onEou?: (ev: EouEvent) => void;
  onError?: (ev: ErrorEventMessage) => void;
  onLevel?: (rms01: number) => void;
}

export interface MicStreamHandle {
  session: RealtimeSession;
  stop(): Promise<RealtimeFinalResult & { wavBlob: Blob }>;
}

export function startMicStream(client: KhmerTinyASR, options?: MicStreamOptions): Promise<MicStreamHandle>;
export function formatUnits(units: ReadonlyArray<Pick<Unit, "text" | "join">>): string;
export function resampleLinear(input: Float32Array, srcRate: number, dstRate?: number): Float32Array;
export function floatToPcm16(samples: Float32Array): Int16Array;
export function encodeWav16k(samples: Float32Array, sampleRate?: number): Uint8Array;
