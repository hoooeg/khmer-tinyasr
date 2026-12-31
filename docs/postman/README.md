# Postman Collection for Khmer TinyASR

Ready-to-import Postman v2.1 collection covering all REST endpoints (plus automated `pm.test(...)` assertions) and WebSocket test instructions.

## Files

- `khmer-tinyasr.postman_collection.json` — All REST endpoints grouped into 6 folders with built-in test assertions.
- `khmer-tinyasr.local.postman_environment.json` — Optional local environment (`base_url`, `api_key`, `language`).

## How to Import & Test

1. Start your local Khmer TinyASR server:
   ```powershell
   khmer-tinyasr serve --port 8000
   ```
   *(Or with auth enabled: `khmer-tinyasr serve --port 8000 --api-key dev-secret`)*

2. Open **Postman → Import** and drop in:
   - `khmer-tinyasr.postman_collection.json`
   - *(Optional)* `khmer-tinyasr.local.postman_environment.json` (select **Khmer TinyASR (Local)** in the top-right environment dropdown).

3. If `--api-key` is enabled on your server, set `api_key` in the collection/environment variables — the collection pre-request script automatically adds `Authorization: Bearer <api_key>` to every request.

4. For upload requests (`3. Transcription`, `4. Raw Binary`, `5. Language Detection`), open the **Body** tab and pick any local audio file (`.wav`, `.mp3`, `.ogg`, `.oga`, `.flac`, `.m4a`, or `.webm`).

## Testing Live WebSocket (`WS /v1/realtime`) in Postman

Postman's Collection v2.1 JSON format only stores HTTP requests, so test the live streaming endpoint using Postman's built-in WebSocket tab:

1. Click **New → WebSocket**.
2. Enter URL:
   ```text
   ws://127.0.0.1:8000/v1/realtime?language=km&sample_rate=16000&format=pcm16
   ```
   *(If auth is enabled, append `&api_key=YOUR_KEY` or add header `Authorization: Bearer YOUR_KEY`.)*
3. Click **Connect** — you immediately receive a `{"type": "ready", ...}` handshake JSON message.
4. Test control messages:
   - Send `{"type": "ping"}` → server replies `{"type": "pong"}`.
   - Send binary **16 kHz mono PCM16** audio chunks → server streams `partial`, `eou`, and `commit` events.
   - Send `{"type": "finish"}` → server flushes remaining audio and sends `done`.
