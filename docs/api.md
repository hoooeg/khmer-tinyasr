# Khmer TinyASR v0.1 — REST API Reference

Base URL (default): `http://127.0.0.1:8000`

## Authentication

When `KHMER_TINYASR_API_KEY` (or `--api-key`) is unset, all endpoints are open for local development.
When set, all `/v1/*` routes require one of:

- `Authorization: Bearer <your-key>`
- `X-API-Key: <your-key>`

`/health`, `/`, and `/ui` remain accessible without authentication.

---

## Endpoints

### `GET /health`

Returns engine readiness and runtime metadata:

```json
{
  "status": "ok",
  "service": "khmer-tinyasr",
  "version": "0.1.0",
  "tinyasr_version": 10,
  "model": "en-km.tzf",
  "languages": ["en", "km"],
  "threads": 4,
  "paragraphs": false,
  "load_ms": 235.4,
  "auth_enabled": false,
  "max_upload_mb": 50
}
```

### `GET /v1/models`

OpenAI-compatible model listing (`khmer-tinyasr-v1`, `en-km`, `whisper-1`).

---

### `POST /v1/audio/transcriptions`

Accepts either **`multipart/form-data`** (OpenAI Whisper-compatible) or **raw audio bytes** with query parameters.

#### Parameters

| Parameter | Type | Default | Description |
|---|---|---|---|
| `file` | binary (multipart) | *required* | Audio file (`wav`, `mp3`, `ogg`, `flac`, `m4a`) |
| `language` | string | `km` | `km`, `en`, or `auto` (selects via `tinylid`) |
| `response_format` | string | `json` | `json`, `verbose_json`, or `text` |
| `prompt` | string | `""` | Caller-supplied context text for BPE shallow-fusion biasing |
| `hotwords` | string | `""` | Comma/newline-separated or JSON array of explicit phrases to boost |
| `beam` | integer | `4` | Beam width (`1`–`8`; `4` = best accuracy, `1` = fastest greedy) |
| `mode` | string | `file` | `file` (full-context pass) or `streaming` (simulated live session) |
| `reference` | string | `""` | Optional expected Khmer text; adds `cer` summary in `verbose_json` |

#### `response_format=json` (Default)

```json
{
  "text": "វាមានផលប៉ះពាល់សង្គម និងនយោបាយជាច្រើន"
}
```

#### `response_format=verbose_json`

Includes standard OpenAI `words` plus Khmer-specific `units` (with `join` flags), `language_detection`, and `metrics`:

```json
{
  "task": "transcribe",
  "language": "km",
  "duration": 9.54,
  "text": "ការដើមឡើយសម្លៀកបំពាក់...",
  "words": [
    { "word": "ការ", "start": 1.36, "end": 1.4 },
    { "word": "ដើម", "start": 1.72, "end": 1.88 }
  ],
  "language_detection": {
    "detected": "km",
    "probability": 0.9452
  },
  "mode": "file",
  "beam": 4,
  "metrics": {
    "inference_sec": 0.146,
    "realtime_factor": 0.0153,
    "speed_x_realtime": 65.2
  },
  "units": [
    { "text": "ការ", "start": 1.36, "end": 1.4, "join": false },
    { "text": "ដើម", "start": 1.72, "end": 1.88, "join": true }
  ]
}
```

#### Reconstructing Khmer Text from `units`

Khmer has no spaces between words; concatenate units directly when `join === true` and insert a space when `join === false` (after the first unit):

```js
let out = "";
for (const [i, u] of res.units.entries()) {
  if (i > 0 && !u.join && !out.endsWith("\n")) out += " ";
  out += u.text;
}
```

---

### `POST /v1/audio/detect-language`

Detects whether spoken audio is Khmer (`km`) or English (`en`) via `tinylid` + Silero VAD:

```json
{
  "detected": "km",
  "probability": 0.9452,
  "candidates": ["en", "km"],
  "duration": 22.32
}
```
