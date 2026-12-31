# Changelog

All notable changes to **Khmer TinyASR** are documented here.

## [0.3.0] — 2026-12-31

### Added
- **TypeScript / JavaScript Client SDK (`sdk/js`)**: Zero-dependency universal ESM package for Browser & Node.js 18+ with full `.d.ts` declarations, REST methods (`transcribe`, `transcribeText`, `subtitles`, `detectLanguage`, `health`, `listModels`), real-time WebSocket client (`connectRealtime`), and 1-call browser mic helper (`startMicStream`).
- **Python Client SDK (`sdk/python`)**: Zero-dependency Python 3.9+ package (`pyproject.toml`, `py.typed`, frozen dataclasses), pure-stdlib `ws://`/`wss://` WebSocket streaming client with RFC 6455 fragmented frame reassembly, and local `format_srt()` / `format_vtt()` Khmer subtitle formatters.
- **Offline Browser WebAssembly Component (`sdk/wasm`)**: Drop-in SSR-safe `<khmer-tinyasr>` Shadow DOM Web Component and `KhmerWasmEngine` running `tinyasr.wasm` + `en-km.tzf` + Silero VAD in an inline Blob Worker with persistent IndexedDB offline caching (verified ~8.5× realtime with zero backend).
- **Native Pure-Rust OGG/Opus Decoding**: Integrated `opus-decoder` (FFI-free, zero `ffmpeg`) with RFC 7845 `OpusHead` parsing and pre-skip trimming for Telegram `.oga`/`.ogg` voice notes and WhatsApp `.opus` audio.
- **Telegram Khmer Voice-Note Bot (`examples/telegram-bot`)**: Zero-dependency Python bot with concurrent `ThreadPoolExecutor` workers, single-pass `.srt` subtitle attachments, `/lang km|en|auto`, `/srt`, optional `ALLOWED_CHAT_IDS`, and Docker Compose stack.
- **Zero-SDK Plain HTTP Examples (`examples/http`)**: Minimal copy-paste examples in JavaScript (`fetch`), Python (`requests` / `urllib`), Go (`net/http`), and PHP (`cURL`).
- **Production Hardening & Batch CLI**:
  - REST concurrency queue (`--max-concurrent` / `KHMER_TINYASR_MAX_CONCURRENT`)
  - WebSocket session cap (`--max-ws-sessions`, HTTP `503` when full) and idle timeout (`--ws-idle-timeout-sec`)
  - Decoded audio duration OOM guard (`--max-audio-sec`, default `3600s`)
  - Lock-free Prometheus metrics endpoint (`GET /metrics`)
  - Batch folder transcription CLI (`khmer-tinyasr batch <dir>`) supporting JSONL, `.txt`, `.srt`, and `.vtt`

### Fixed & Improved
- Switched `WS /v1/realtime` internal worker channel from blocking `std::sync::mpsc` to async `tokio::sync::mpsc`, preventing Tokio runtime starvation under backpressure.
- Skipped redundant `tinylid` inference when `language=km` or `language=en` is explicitly set (still runs on `language=auto` or `detect_language=true`).
- Implemented constant-time API key comparison in `require_api_key` and removed duplicate `?api_key=` query param from Python WebSocket URLs.
- Hardened model unpacking (`replace_file`) on Windows against pre-existing/partial target files.
- Updated example Khmer text in docs and smoke tests to neutral greetings; expanded CI to run JS, Python, and WASM SDK tests automatically.

## [0.2.0] — 2026-12-30

- Added live WebSocket streaming (`WS /v1/realtime`) with `partial`, `commit`, `replace`, and `eou` events.
- Added native Khmer `.srt` and `.vtt` subtitle export with clause-boundary backtracking (REST, CLI, and `/ui`).
- Added batch Khmer CER evaluation CLI (`khmer-tinyasr eval`).
- Added GitHub Actions CI, multi-platform prebuilt releases (Linux, Windows, macOS + `SHA256SUMS.txt`), and GHCR Docker publishing.

## [0.1.0] — 2026-12-30

- Initial MVP: Single Rust binary & Docker image with hot-in-RAM `en-km.tzf`, Silero VAD, `tinylid`, pure-Rust audio decoding, OpenAI-compatible REST API (`/v1/audio/transcriptions`), optional API key auth + CORS, auto Hugging Face model downloader, and embedded `/ui` Khmer Test Studio.
