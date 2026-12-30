# Zero-SDK Plain HTTP Examples

You don’t need the OpenAI SDK or any client library to call **Khmer TinyASR** — it’s a standard `multipart/form-data` HTTP API (`POST /v1/audio/transcriptions`).

| Language | File | Dependencies | Run |
|---|---|---|---|
| **JavaScript / Node 18+** | [`transcribe.mjs`](transcribe.mjs) | None (native `fetch` + `FormData`) | `node transcribe.mjs khmer.wav` |
| **Python 3** | [`transcribe.py`](transcribe.py) | None (uses `requests` if installed, else stdlib `urllib`) | `python transcribe.py khmer.wav` |
| **Go 1.20+** | [`main.go`](main.go) | None (standard library `net/http`) | `go run main.go khmer.wav` |
| **PHP 8+** | [`transcribe.php`](transcribe.php) | None (built-in `curl` extension) | `php transcribe.php khmer.wav` |

### Environment Variables (All Examples)

- `KHMER_TINYASR_URL` — Server URL (default: `http://127.0.0.1:8000`)
- `KHMER_TINYASR_API_KEY` — Optional Bearer token if auth is enabled on the server
