# Khmer TinyASR v0.3 — REST & WebSocket API Reference

Base URL (default): `http://127.0.0.1:8000`

## Authentication

When `KHMER_TINYASR_API_KEY` (or `--api-key`) is unset, all endpoints are open for local development.
When set, all `/v1/*` routes require one of:

- `Authorization: Bearer <your-key>`
- `X-API-Key: <your-key>`
- Query parameter `?api_key=<your-key>` on `WS /v1/realtime` (for browser `WebSocket` clients that cannot set custom headers)

`/health`, `/metrics`, `/`, and `/ui` remain accessible without authentication.

---

## REST Endpoints

### `GET /health`

Returns engine readiness, concurrency settings (`max_concurrent`, `active_jobs`, `queued_jobs`, `active_ws_sessions`), and runtime metadata.

### `GET /metrics`

Exposes Prometheus exposition metrics (`text/plain; version=0.0.4`):
- `khmer_tinyasr_transcribe_requests_total`
- `khmer_tinyasr_detect_requests_total`
- `khmer_tinyasr_errors_total`
- `khmer_tinyasr_active_jobs` / `khmer_tinyasr_queued_jobs` / `khmer_tinyasr_active_ws_sessions`
- `khmer_tinyasr_audio_seconds_total` / `khmer_tinyasr_inference_seconds_total`

### `GET /v1/models`

OpenAI-compatible model listing (`khmer-tinyasr-v1`, `en-km`, `whisper-1`).

### `POST /v1/audio/transcriptions`

Accepts either **`multipart/form-data`** (OpenAI Whisper-compatible) or **raw audio bytes** with query parameters.

| Parameter | Type | Default | Description |
|---|---|---|---|
| `file` | binary (multipart) | *required* | Audio file (`wav`, `mp3`, `ogg`, `flac`, `m4a`) |
| `language` | string | `km` | `km`, `en`, or `auto` (selects via `tinylid`) |
| `response_format` | string | `json` | `json`, `verbose_json`, `text`, **`srt`**, or **`vtt`** |
| `prompt` | string | `""` | Caller-supplied context text for BPE shallow-fusion biasing |
| `hotwords` | string | `""` | Comma/newline-separated or JSON array of explicit phrases to boost |
| `beam` | integer | `4` | Beam width (`1`–`8`; `4` = best accuracy, `1` = fastest greedy) |
| `mode` | string | `file` | `file` (full-context pass) or `streaming` (simulated live session) |
| `reference` | string | `""` | Optional expected Khmer text; adds `cer` summary in `verbose_json` |

#### Subtitle Formats (`srt` & `vtt`)

- `response_format=srt` returns `application/x-subrip; charset=utf-8`:
  ```srt
  1
  00:00:00,200 --> 00:00:04,120
  សួស្តីអ្នកទាំងអស់គ្នា ស្វាគមន៍មកកាន់ការសាកល្បង
  ```
- `response_format=vtt` returns `text/vtt; charset=utf-8`:
  ```vtt
  WEBVTT

  00:00:00.200 --> 00:00:04.120
  សួស្តីអ្នកទាំងអស់គ្នា ស្វាគមន៍មកកាន់ការសាកល្បង
  ```

### `POST /v1/audio/detect-language`

Detects whether spoken audio is Khmer (`km`) or English (`en`) via `tinylid` + Silero VAD.

---

## Real-Time WebSocket Streaming

### `WS /v1/realtime`

Stream live audio and receive low-latency Khmer transcription events backed by `tinyasr::Session` (Silero VAD + streaming Zipformer + full-context re-decode + neural end-of-turn detection).

#### Query Parameters

| Param | Default | Description |
|---|---|---|
| `language` | `km` | `km` or `en` |
| `beam` | `4` | Beam width for full-context re-decodes (`1`–`8`) |
| `sample_rate` | `16000` | Input PCM sample rate in Hz (`8000`–`96000`; auto-resampled to `16000`) |
| `format` | `pcm16` | Binary frame format: `pcm16` (signed 16-bit LE) or `f32` (32-bit LE float) |
| `low_cpu` | `false` | Reduce re-decode frequency on low-power devices |
| `prompt` | *(none)* | Optional context biasing text |
| `hotwords` | *(none)* | Optional comma-separated or JSON array of hotwords |
| `api_key` | *(none)* | Optional API key when `KHMER_TINYASR_API_KEY` is enabled |

#### Client → Server Messages

- **Binary frame**: raw mono PCM chunk (`pcm16` or `f32`)
- **Text JSON**: `{"type": "finish"}` — flush remaining audio, emit final `commit` + `done`, and close
- **Text JSON**: `{"type": "ping"}` — server replies `{"type": "pong"}`

#### Server → Client Messages

- `{"type": "ready", "language": "km", "beam": 4, "sample_rate": 16000, "input_sample_rate": 16000, "format": "pcm16", "chunk_ms": 320}`
- `{"type": "partial", "open": [...], "tail": [...], "open_text": "...", "tail_text": "..."}`
- `{"type": "eou", "at": 1.84, "p": 0.91}`
- `{"type": "commit", "words": [...], "text": "..."}`
- `{"type": "replace", "words": [...], "text": "..."}` (when `--paragraphs` is enabled)
- `{"type": "done"}`
- `{"type": "error", "message": "..."}`
