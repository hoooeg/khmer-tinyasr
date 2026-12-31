# Khmer TinyASR

[![CI](https://github.com/hoooeg/khmer-tinyasr/actions/workflows/ci.yml/badge.svg)](https://github.com/hoooeg/khmer-tinyasr/actions/workflows/ci.yml)
[![Release](https://github.com/hoooeg/khmer-tinyasr/actions/workflows/release.yml/badge.svg)](https://github.com/hoooeg/khmer-tinyasr/releases)
[![Live Demo](https://img.shields.io/badge/Live%20Demo-Try%20in%20Browser-f97316.svg)](https://khmer-tinyasr.agz-btq.workers.dev/)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)

**Open-source, CPU-only Khmer speech-to-text server, real-time WebSocket engine, subtitle generator, and CLI** powered by [`dkaraush/tinyasr`](https://github.com/dkaraush/tinyasr) (`en-km.tzf`, INT4 Zipformer).

> **Try it live in your browser (100% offline WASM — no install needed):** [khmer-tinyasr.agz-btq.workers.dev](https://khmer-tinyasr.agz-btq.workers.dev/)

Drop-in compatible with OpenAI Whisper SDKs — zero GPU required, ~30 MiB model download, **60–70× realtime** on standard desktop CPUs, with **live WebSocket streaming**, **`.srt`/`.vtt` Khmer subtitle export**, **`km`/`en` language detection (`tinylid`)**, **batch CER benchmarking (`eval`)**, and an **embedded Web Studio (`/ui`)**.

---

## Features (`v0.3.0`)

- **Single native Rust binary + Docker image** — keeps `en-km.tzf`, Silero VAD, and `tinylid` hot in RAM (~120–150 MiB).
- **OpenAI-compatible REST API** — `POST /v1/audio/transcriptions` (`json`, `verbose_json`, `text`, **`srt`**, **`vtt`**) works with official Python, TypeScript/Node, Go, and PHP OpenAI SDKs, n8n, Dify, and LangChain.
- **Real-Time WebSocket Streaming (`WS /v1/realtime`)** — stream 16 kHz PCM16 or float32 audio chunks and receive live `partial`, `commit`, `replace`, and `eou` (end-of-turn) JSON events.
- **Native Khmer Subtitles (`.srt` / `.vtt`)** — groups Khmer syllable timestamps into clean, readable cues without splitting mid-syllable.
- **Khmer Evaluation CLI (`khmer-tinyasr eval`)** — benchmark normalized Khmer CER & realtime speed across JSON manifests or TSV datasets.
- **Pure-Rust audio decoding** — accepts WAV, MP3, **OGG/Opus (Telegram voice notes)**, OGG/Vorbis, FLAC, and M4A/AAC directly without `ffmpeg`, auto-downmixing and resampling to 16 kHz mono.
- **Caller-supplied context biasing** — pass `prompt` or `hotwords` per request (REST or WebSocket) to boost custom Khmer or English proper nouns.
- **Production-ready controls** — optional Bearer / `X-API-Key` auth (`KHMER_TINYASR_API_KEY`, off by default), configurable CORS, upload size limits, concurrency semaphore (`KHMER_TINYASR_MAX_CONCURRENT`), `/health` probe, and Prometheus `/metrics`.
- **Built-in Web Studio (`/ui`)** — live WebSocket Khmer dictation, file uploads, click-to-seek Khmer syllable timestamps, 1-click `.srt`/`.vtt` download, and CER checker.

---

## Quickstart

### 1. Run Prebuilt Docker Image (No Rust Needed)

```bash
docker run -p 8000:8000 \
  -v khmer_tinyasr_models:/models \
  ghcr.io/hoooeg/khmer-tinyasr:latest
```

Or build locally with Docker Compose:

```bash
docker compose up --build
```

Open the built-in Studio at **http://localhost:8000/ui**.

### 2. Download Prebuilt Binary (Linux / Windows / macOS)

Download the latest archive from [GitHub Releases](https://github.com/hoooeg/khmer-tinyasr/releases), extract it, and run:

```bash
./khmer-tinyasr serve --host 127.0.0.1 --port 8000
```

Models (`en-km.tzf`, `silero_vad.onnx`, `tinylid.bin`, `tinypar.tpar`) are downloaded and SHA-256 verified automatically on first startup.

### 3. Build & Run from Source (Rust 2024 edition)

```bash
cargo build --release --bin khmer-tinyasr

# Pre-download models (optional — also happens automatically on first serve)
./target/release/khmer-tinyasr models pull --model-dir ./models

# Start the HTTP + WebSocket server
./target/release/khmer-tinyasr serve --host 127.0.0.1 --port 8000 --model-dir ./models --threads 4
```

### 4. CLI: Transcribe, Subtitles & CER Evaluation

```bash
# Plain Khmer transcript
./target/release/khmer-tinyasr transcribe sample.wav --lang km

# Export Khmer SRT or WebVTT subtitles
./target/release/khmer-tinyasr transcribe video_audio.mp3 --lang km --format srt > output.srt
./target/release/khmer-tinyasr transcribe video_audio.mp3 --lang km --format vtt > output.vtt

# Benchmark Khmer CER on a JSON manifest or TSV file
./target/release/khmer-tinyasr eval dataset.json --lang km

# Batch-transcribe an entire folder of Khmer audio files (JSONL or per-file .srt/.vtt/.txt)
./target/release/khmer-tinyasr batch ./recordings --lang km --format jsonl --out transcripts.jsonl
./target/release/khmer-tinyasr batch ./recordings --lang km --format srt --out ./subtitles
```

---

## API Usage

### cURL (JSON or Subtitles)

```bash
# Verbose JSON with Khmer syllable timestamps
curl -X POST http://127.0.0.1:8000/v1/audio/transcriptions \
  -F "file=@khmer.wav" \
  -F "language=km" \
  -F "response_format=verbose_json"

# Export SRT subtitles directly
curl -X POST http://127.0.0.1:8000/v1/audio/transcriptions \
  -F "file=@khmer.wav" \
  -F "language=km" \
  -F "response_format=srt" > khmer.srt
```

### Real-Time WebSocket (`WS /v1/realtime`)

```js
const ws = new WebSocket("ws://127.0.0.1:8000/v1/realtime?language=km&beam=4&sample_rate=16000&format=pcm16");
ws.onmessage = (e) => {
  const ev = JSON.parse(e.data);
  if (ev.type === "partial") console.log("LIVE:", ev.open_text, ev.tail_text);
  if (ev.type === "commit") console.log("FINAL:", ev.text);
};
// Stream Int16Array PCM frames via ws.send(int16.buffer), then finish:
// ws.send(JSON.stringify({ type: "finish" }));
```

### TypeScript / JavaScript Client SDK (`sdk/js`)

Zero-dependency universal client for Browser & Node.js 18+ (see [sdk/js/README.md](sdk/js/README.md)):

```ts
import { KhmerTinyASR, startMicStream } from "./sdk/js/src/index.js";

const asr = new KhmerTinyASR({ baseUrl: "http://127.0.0.1:8000" });
const res = await asr.transcribe(audioBytes, { language: "km" });
const srt = await asr.subtitles(audioBytes, "srt", { language: "km" });
```

### Python Client SDK (`sdk/python`)

Zero-dependency Python 3.9+ package with typed dataclasses and pure-stdlib WebSocket streaming (see [sdk/python/README.md](sdk/python/README.md)):

```python
from khmer_tinyasr import KhmerTinyASR

asr = KhmerTinyASR("http://127.0.0.1:8000")
res = asr.transcribe("khmer.wav", language="km")
srt = asr.subtitles("khmer.wav", format="srt", language="km")
```

### Offline Browser WebAssembly Component (`sdk/wasm`)

Zero-backend `<khmer-tinyasr>` Web Component that runs `tinyasr.wasm` + `en-km.tzf` directly in the browser with IndexedDB caching (see [sdk/wasm/README.md](sdk/wasm/README.md)):

```html
<script type="module" src="./sdk/wasm/src/index.js"></script>
<khmer-tinyasr lang="km" beam="1" theme="dark"></khmer-tinyasr>
```

### Python & Node.js (OpenAI SDK Drop-In)

See runnable scripts in `examples/http/` (zero-SDK JS `fetch`, Python, Go, PHP), `examples/telegram-bot/`, `examples/openai-python/`, `examples/openai-node/`, `examples/curl/`, and `examples/browser-realtime/`, plus the complete reference in [docs/api.md](docs/api.md).

---

## Configuration (Environment Variables / CLI Flags)

| Env Var | CLI Flag | Default | Description |
|---|---|---|---|
| `KHMER_TINYASR_HOST` | `--host` | `127.0.0.1` | Bind host (`0.0.0.0` in Docker) |
| `KHMER_TINYASR_PORT` | `--port` | `8000` | Listen port |
| `KHMER_TINYASR_MODEL_DIR` | `--model-dir` | `./models` | Directory to cache/load unpacked models |
| `KHMER_TINYASR_THREADS` | `--threads` | `4` | CPU threads for ASR & `tinylid` |
| `KHMER_TINYASR_API_KEY` | `--api-key` | *(unset)* | Optional Bearer / `X-API-Key` (or `?api_key=` for WS) auth on `/v1/*` |
| `KHMER_TINYASR_CORS_ORIGIN` | `--cors-origin` | `*` | Allowed CORS origins (`*` or comma-separated) |
| `KHMER_TINYASR_MAX_UPLOAD_MB` | `--max-upload-mb` | `50` | Max audio payload size in MB |
| `KHMER_TINYASR_MAX_AUDIO_SEC` | `--max-audio-sec` | `3600` | Max decoded audio duration in seconds (`0` = unlimited) |
| `KHMER_TINYASR_MAX_CONCURRENT` | `--max-concurrent` | `4` | Max concurrent REST inference jobs (queued via Semaphore) |
| `KHMER_TINYASR_MAX_WS_SESSIONS` | `--max-ws-sessions` | `16` | Max concurrent WebSocket streaming sessions (`503` when full) |
| `KHMER_TINYASR_WS_IDLE_TIMEOUT_SEC` | `--ws-idle-timeout-sec` | `60` | Idle timeout (seconds) for inactive WebSocket sessions |
| `KHMER_TINYASR_NO_DOWNLOAD` | `--no-download` | `false` | Fail instead of downloading missing models |
| `KHMER_TINYASR_PARAGRAPHS` | `--paragraphs` | `false` | Enable `tinypar` paragraph formatting (>300 chars) |

---

## CI & Automated Releases

GitHub Actions handles testing, cross-platform builds, and container publishing automatically (no local Mac or Docker build needed):

- **CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)):** Runs `cargo test --workspace`, release builds on **Ubuntu** & **Windows**, and a Docker build check on every push/PR to `main`.
- **Releases ([`.github/workflows/release.yml`](.github/workflows/release.yml)):** Pushing a `v*` tag (e.g. `git tag -a v0.2.1 -m "v0.2.1" && git push origin v0.2.1`) builds standalone binaries for **Linux (`x86_64`)**, **Windows (`x86_64`)**, and **macOS (`arm64`)** with `SHA256SUMS.txt`, creates a GitHub Release, and publishes `ghcr.io/hoooeg/khmer-tinyasr`.

---

## License & Attribution

Licensed under the **Apache License, Version 2.0** (see [LICENSE](LICENSE) and [NOTICE](NOTICE)).

- Core ASR engine and Khmer INT4 model (`en-km.tzf`): [`dkaraush/tinyasr`](https://github.com/dkaraush/tinyasr) / [`TelegramMessenger/TinyASR`](https://huggingface.co/TelegramMessenger/TinyASR) (Apache-2.0)
- Training corpus attribution: [ESPnet YODAS v3](https://huggingface.co/datasets/espnet/yodas3) (CC BY 3.0)
- Voice activity detection: [Silero VAD](https://github.com/snakers4/silero-vad) (MIT)
