# Khmer TinyASR (`v0.1`)

**Open-source, CPU-only Khmer speech-to-text server and CLI** powered by [`dkaraush/tinyasr`](https://github.com/dkaraush/tinyasr) (`en-km.tzf`, INT4 Zipformer).

Drop-in compatible with OpenAI Whisper SDKs — zero GPU required, ~30 MiB model download, **60–70× realtime** on standard desktop CPUs, with native **Khmer syllable timestamps**, **`km`/`en` language detection (`tinylid`)**, **caller-supplied hotwords/prompt biasing**, and an **embedded Web Test Studio (`/ui`)**.

---

## Features (`v0.1` MVP)

- **Single native Rust binary + Docker image** — keeps `en-km.tzf`, Silero VAD, and `tinylid` hot in RAM (~120–150 MiB).
- **OpenAI-compatible REST API** — `POST /v1/audio/transcriptions` (`json`, `verbose_json`, `text`) works with the official Python, TypeScript/Node, Go, and PHP OpenAI SDKs, n8n, Dify, and LangChain.
- **Pure-Rust audio decoding** — accepts WAV, MP3, OGG/Vorbis, FLAC, and M4A/AAC directly without `ffmpeg`, auto-downmixing and resampling to 16 kHz mono.
- **Khmer syllable timestamps** — returns per-syllable `{ text, start, end, join }` units for accurate Khmer word reconstruction and audio-synced highlighting.
- **Caller-supplied context biasing** — pass `prompt` or `hotwords` per request to boost custom Khmer or English proper nouns.
- **Automatic model downloader** — fetches and SHA-256 verifies `en-km.tzf.gz`, `silero_vad.onnx.gz`, `tinylid.bin.gz`, and `tinypar.tpar.gz` from Hugging Face (with GitHub fallback).
- **Production-ready controls** — optional Bearer / `X-API-Key` auth (`KHMER_TINYASR_API_KEY`, off by default), configurable CORS, upload size limits, and `/health` probe.
- **Built-in Web Studio (`/ui`)** — record from your mic, upload files, inspect syllable timestamps, and test CER locally.

---

## Quickstart

### 1. Run with Docker

```bash
docker compose up --build
```

Or directly:

```bash
docker build -t khmer-tinyasr:v0.1 .
docker run -p 8000:8000 -v khmer_tinyasr_models:/models khmer-tinyasr:v0.1
```

Open the built-in Studio at **http://localhost:8000/ui**.

### 2. Build & Run from Source (Rust 2024 edition)

```bash
cargo build --release --bin khmer-tinyasr

# Pre-download models (optional — also happens automatically on first serve)
./target/release/khmer-tinyasr models pull --model-dir ./models

# Start the HTTP server
./target/release/khmer-tinyasr serve --host 127.0.0.1 --port 8000 --model-dir ./models --threads 4
```

### 3. Transcribe a File via CLI

```bash
./target/release/khmer-tinyasr transcribe sample.wav --lang km --model-dir ./models
```

---

## API Usage

### cURL

```bash
curl -X POST http://127.0.0.1:8000/v1/audio/transcriptions \
  -F "file=@khmer.wav" \
  -F "language=km" \
  -F "response_format=verbose_json"
```

### Python (OpenAI SDK)

```python
from openai import OpenAI

client = OpenAI(base_url="http://127.0.0.1:8000/v1", api_key="local")

with open("khmer.wav", "rb") as f:
    res = client.audio.transcriptions.create(
        model="khmer-tinyasr-v1",
        file=f,
        language="km",
        response_format="verbose_json",
    )

print(res.text)
```

### Node.js / TypeScript (OpenAI SDK)

```ts
import fs from "fs";
import OpenAI from "openai";

const client = new OpenAI({ baseURL: "http://127.0.0.1:8000/v1", apiKey: "local" });

const res = await client.audio.transcriptions.create({
  model: "khmer-tinyasr-v1",
  file: fs.createReadStream("khmer.wav"),
  language: "km",
});

console.log(res.text);
```

See [docs/api.md](docs/api.md) for full REST parameters, response schemas, authentication, and Khmer syllable reconstruction details, plus runnable scripts in `examples/`.

---

## Configuration (Environment Variables / CLI Flags)

| Env Var | CLI Flag | Default | Description |
|---|---|---|---|
| `KHMER_TINYASR_HOST` | `--host` | `127.0.0.1` | Bind host (`0.0.0.0` in Docker) |
| `KHMER_TINYASR_PORT` | `--port` | `8000` | Listen port |
| `KHMER_TINYASR_MODEL_DIR` | `--model-dir` | `./models` | Directory to cache/load unpacked models |
| `KHMER_TINYASR_THREADS` | `--threads` | `4` | CPU threads for ASR & `tinylid` |
| `KHMER_TINYASR_API_KEY` | `--api-key` | *(unset)* | Optional Bearer / `X-API-Key` auth for `/v1/*` |
| `KHMER_TINYASR_CORS_ORIGIN` | `--cors-origin` | `*` | Allowed CORS origins (`*` or comma-separated) |
| `KHMER_TINYASR_MAX_UPLOAD_MB` | `--max-upload-mb` | `50` | Max audio payload size in MB |
| `KHMER_TINYASR_NO_DOWNLOAD` | `--no-download` | `false` | Fail instead of downloading missing models |
| `KHMER_TINYASR_PARAGRAPHS` | `--paragraphs` | `false` | Enable `tinypar` paragraph formatting (>300 chars) |

---

## License & Attribution

Licensed under the **Apache License, Version 2.0** (see [LICENSE](LICENSE) and [NOTICE](NOTICE)).

- Core ASR engine and Khmer INT4 model (`en-km.tzf`): [`dkaraush/tinyasr`](https://github.com/dkaraush/tinyasr) / [`TelegramMessenger/TinyASR`](https://huggingface.co/TelegramMessenger/TinyASR) (Apache-2.0)
- Training corpus attribution: [ESPnet YODAS v3](https://huggingface.co/datasets/espnet/yodas3) (CC BY 3.0)
- Voice activity detection: [Silero VAD](https://github.com/snakers4/silero-vad) (MIT)
