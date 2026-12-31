# Security Policy

## Supported Versions

Security updates are applied to the latest minor release on `main`:

| Version | Supported |
| --- | --- |
| `0.3.x` | Yes |
| `< 0.3.0` | No |

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues.**

Instead, please report them privately using GitHub's built-in Private Vulnerability Reporting:

- **Report privately:** <https://github.com/hoooeg/khmer-tinyasr/security/advisories/new>

Please include as much of the following as possible:

- Affected component (`khmer-tinyasr-server`, `khmer-tinyasr-core`, `sdk/js`, `sdk/python`, `sdk/wasm`, Docker image, etc.)
- Khmer TinyASR version or commit SHA
- Steps to reproduce or a minimal proof of concept
- Potential impact (e.g. crash/DoS via malformed audio, authentication bypass, memory exhaustion)

### Response Timeline

- **Acknowledgment:** within 72 hours
- **Triage & status update:** within 7 days
- **Fix & coordinated disclosure:** as soon as a verified patch is ready

---

## Production Hardening Recommendations

When exposing `khmer-tinyasr serve` beyond `localhost`:

1. **Enable API authentication:** Set `KHMER_TINYASR_API_KEY` (or `--api-key`) and always terminate TLS (`https://` / `wss://`) at a reverse proxy (Nginx, Caddy, Cloudflare, etc.).
2. **Restrict CORS:** Set `--cors-origin` to your explicit frontend origin(s) instead of `*`.
3. **Protect `/metrics`:** `/metrics` is intentionally unauthenticated for Prometheus scrapers — restrict it at your reverse proxy or firewall so it is not publicly exposed.
4. **Keep resource limits enabled:** Configure `--max-upload-mb`, `--max-audio-sec`, `--max-concurrent`, `--max-ws-sessions`, and `--ws-idle-timeout-sec` appropriate for your server RAM and CPU budget.
5. **Verify model checksums:** Keep default SHA-256 verification enabled when downloading model weights (`khmer-tinyasr models pull`), or pre-stage verified models with `--no-download`.
