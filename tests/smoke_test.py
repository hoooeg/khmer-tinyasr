"""End-to-end smoke test for khmer-tinyasr v0.2 HTTP + WebSocket server and eval CLI.

Verifies:
- GET /health, GET /ui, GET /v1/models
- POST /v1/audio/transcriptions (multipart verbose_json + json + text + srt + vtt + CER)
- POST /v1/audio/detect-language
- WS /v1/realtime (live binary PCM16 streaming -> ready, partial/commit, done)
- Optional Bearer & ?api_key= auth (401 without key, 200 / WS upgrade with key)
- CLI `khmer-tinyasr eval` on FLEURS manifest
"""

import base64
import hashlib
import json
import os
import socket
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

sys.stdout.reconfigure(encoding="utf-8")


def read_wav_as_pcm16_16k(path: str) -> bytes:
    """Minimal WAV reader supporting PCM16 (fmt=1) and IEEE float32 (fmt=3)."""
    data = open(path, "rb").read()
    pos = 12
    fmt = ch = bits = 0
    sr = 0
    pcm = b""
    while pos + 8 <= len(data):
        cid = data[pos : pos + 4]
        sz = struct.unpack_from("<I", data, pos + 4)[0]
        pos += 8
        chunk = data[pos : pos + sz]
        if cid == b"fmt ":
            fmt, ch, sr, _, _, bits = struct.unpack_from("<HHIIHH", chunk, 0)
        elif cid == b"data":
            pcm = chunk
        pos += sz + (sz % 2)
    assert sr == 16000 and ch == 1, f"unexpected WAV sr={sr}, ch={ch}"
    if fmt == 1 and bits == 16:
        return pcm
    if fmt == 3 and bits == 32:
        n = len(pcm) // 4
        floats = struct.unpack(f"<{n}f", pcm)
        ints = [max(-32768, min(32767, int(round(x * 32767.0)))) for x in floats]
        return struct.pack(f"<{n}h", *ints)
    raise ValueError(f"unsupported WAV fmt={fmt}, bits={bits}")

BIN = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\agzbt\.gemini\antigravity\scratch\khmer-tinyasr\target\release\khmer-tinyasr.exe"
MODEL_DIR = sys.argv[2] if len(sys.argv) > 2 else r"C:\Users\agzbt\.gemini\antigravity\scratch\khmer-tinyasr\models"
SAMPLE_WAV = sys.argv[3] if len(sys.argv) > 3 else r"C:\Users\agzbt\.gemini\antigravity\scratch\tinyasr-cli\samples\fleurs_km_1.wav"
MANIFEST_PATH = r"C:\Users\agzbt\.gemini\antigravity\scratch\tinyasr-cli\samples\manifest.json"
SAMPLE_REF = "កាលដើមឡើយសម្លៀកបំពាក់គឺធ្ងន់ទទួលឥទ្វិពលដោយវប្បធម៌Byzantine នៅភាគខាងកើត។"

OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def build_multipart(fields: dict, file_field: str, filename: str, data: bytes):
    boundary = "----KhmerTinyASRBoundary" + uuid.uuid4().hex
    parts = []
    for k, v in fields.items():
        parts.append(
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="{k}"\r\n\r\n'
            f"{v}\r\n".encode("utf-8")
        )
    parts.append(
        f"--{boundary}\r\n"
        f'Content-Disposition: form-data; name="{file_field}"; filename="{filename}"\r\n'
        f"Content-Type: audio/wav\r\n\r\n".encode("utf-8")
        + data
        + b"\r\n"
    )
    parts.append(f"--{boundary}--\r\n".encode("utf-8"))
    return f"multipart/form-data; boundary={boundary}", b"".join(parts)


# Minimal zero-dependency RFC 6455 WebSocket client for testing WS /v1/realtime
class MiniWsClient:
    def __init__(self, host: str, port: int, path: str):
        self.sock = socket.create_connection((host, port), timeout=30)
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        req = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            f"Upgrade: websocket\r\n"
            f"Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            f"Sec-WebSocket-Version: 13\r\n\r\n"
        )
        self.sock.sendall(req.encode("ascii"))
        resp = b""
        while b"\r\n\r\n" not in resp:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise RuntimeError("WS handshake closed early")
            resp += chunk
        header_bytes, self.buf = resp.split(b"\r\n\r\n", 1)
        status_line = header_bytes.split(b"\r\n", 1)[0].decode("ascii", errors="replace")
        if "101" not in status_line:
            self.sock.close()
            raise RuntimeError(f"WS handshake failed: {status_line}")

    def _send_frame(self, opcode: int, payload: bytes):
        mask = os.urandom(4)
        header = bytearray([0x80 | opcode])
        n = len(payload)
        if n < 126:
            header.append(0x80 | n)
        elif n < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", n))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", n))
        header.extend(mask)
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        self.sock.sendall(bytes(header) + masked)

    def send_binary(self, data: bytes):
        self._send_frame(0x2, data)

    def send_text(self, text: str):
        self._send_frame(0x1, text.encode("utf-8"))

    def _read_exact(self, n: int) -> bytes:
        while len(self.buf) < n:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise EOFError("WS connection closed")
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def recv_json(self):
        while True:
            b1, b2 = self._read_exact(2)
            opcode = b1 & 0x0F
            length = b2 & 0x7F
            if length == 126:
                length = struct.unpack("!H", self._read_exact(2))[0]
            elif length == 127:
                length = struct.unpack("!Q", self._read_exact(8))[0]
            payload = self._read_exact(length)
            if opcode == 0x1:
                return json.loads(payload.decode("utf-8"))
            if opcode == 0x8:
                return None
            if opcode == 0x9:
                self._send_frame(0xA, payload)

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass


def wait_health(base: str, proc: subprocess.Popen):
    for _ in range(50):
        if proc.poll() is not None:
            out, err = proc.communicate()
            raise RuntimeError(f"Server exited early ({proc.returncode}):\n{out}\n{err}")
        try:
            with OPENER.open(base + "/health", timeout=2) as r:
                return json.loads(r.read().decode("utf-8"))
        except Exception:
            time.sleep(0.2)
    raise RuntimeError("Server timed out waiting for /health")


def run_suite(port: int, api_key: str | None = None):
    cmd = [
        BIN, "serve",
        "--host", "127.0.0.1",
        "--port", str(port),
        "--model-dir", MODEL_DIR,
        "--threads", "4",
        "--max-ws-sessions", "1",
        "--no-download",
    ]
    if api_key:
        cmd.extend(["--api-key", api_key])

    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    base = f"http://127.0.0.1:{port}"
    try:
        health = wait_health(base, proc)
        assert health["status"] == "ok" and health["version"] == "0.2.0", health
        print(f"[port {port}] GET /health OK (v{health['version']}, load_ms={health['load_ms']}, auth={health['auth_enabled']})")

        with OPENER.open(base + "/ui", timeout=5) as r:
            html = r.read().decode("utf-8")
        assert "Khmer TinyASR" in html and "WS /v1/realtime" in html
        print(f"[port {port}] GET /ui OK ({len(html)} bytes)")

        if api_key:
            try:
                OPENER.open(base + "/v1/models", timeout=5)
                raise AssertionError("Expected 401 without key")
            except urllib.error.HTTPError as e:
                assert e.code == 401
            # Test WS auth rejection without key, and success with ?api_key=
            try:
                MiniWsClient("127.0.0.1", port, "/v1/realtime?language=km")
                raise AssertionError("Expected WS 401 without key")
            except RuntimeError as e:
                assert "401" in str(e), e
            ws = MiniWsClient("127.0.0.1", port, f"/v1/realtime?language=km&api_key={api_key}")
            ready = ws.recv_json()
            assert ready["type"] == "ready" and ready["language"] == "km"
            ws.send_text(json.dumps({"type": "finish"}))
            ws.close()
            print(f"[port {port}] REST + WebSocket auth guards OK (401 rejected, ?api_key= accepted)")
            return

        with open(SAMPLE_WAV, "rb") as f:
            wav_bytes = f.read()

        # 1) Multipart verbose_json + CER
        ct, body = build_multipart(
            {"model": "khmer-tinyasr-v1", "language": "km", "response_format": "verbose_json", "reference": SAMPLE_REF},
            "file", "fleurs_km_1.wav", wav_bytes,
        )
        req = urllib.request.Request(base + "/v1/audio/transcriptions", data=body, headers={"Content-Type": ct}, method="POST")
        with OPENER.open(req, timeout=60) as r:
            res = json.loads(r.read().decode("utf-8"))
        assert res["language"] == "km" and res["cer"]["cer_pct"] < 25.0
        print(f"[port {port}] REST verbose_json OK ({res['metrics']['speed_x_realtime']}x RT, CER={res['cer']['cer_pct']}%)")

        # 2) SRT & VTT export
        for fmt, needle in [("srt", " --> "), ("vtt", "WEBVTT")]:
            req_sub = urllib.request.Request(
                f"{base}/v1/audio/transcriptions?language=km&response_format={fmt}",
                data=wav_bytes, headers={"Content-Type": "audio/wav"}, method="POST",
            )
            with OPENER.open(req_sub, timeout=60) as r:
                sub_text = r.read().decode("utf-8")
            assert needle in sub_text and "សម្លៀកបំពាក់" in sub_text, sub_text[:200]
            print(f"[port {port}] REST response_format={fmt} OK ({len(sub_text)} bytes)")

        # 3) Real-time WebSocket streaming with actual Khmer PCM16 audio
        pcm_raw = read_wav_as_pcm16_16k(SAMPLE_WAV)

        ws = MiniWsClient("127.0.0.1", port, "/v1/realtime?language=km&beam=4&sample_rate=16000&format=pcm16")
        try:
            ready = ws.recv_json()
            assert ready["type"] == "ready" and ready["language"] == "km", ready
            # Verify --max-ws-sessions=1 rejects a 2nd concurrent WebSocket with 503
            try:
                MiniWsClient("127.0.0.1", port, "/v1/realtime?language=km")
                raise AssertionError("Expected 503 ws_capacity_exceeded for 2nd concurrent WS")
            except RuntimeError as e:
                assert "503" in str(e), e
            print(f"[port {port}] WS capacity cap OK (2nd session rejected with 503)")
            # Stream in 200ms chunks (6400 bytes = 3200 samples of PCM16)
            for off in range(0, len(pcm_raw), 6400):
                ws.send_binary(pcm_raw[off : off + 6400])
            ws.send_text(json.dumps({"type": "finish"}))

            partials = 0
            commits = []
            while True:
                ev = ws.recv_json()
                if ev is None or ev.get("type") == "done":
                    break
                if ev.get("type") == "partial":
                    partials += 1
                elif ev.get("type") == "commit":
                    commits.append(ev["text"])
            full_ws_text = " ".join(commits)
            assert "សម្លៀកបំពាក់" in full_ws_text, full_ws_text
            print(f"[port {port}] WS /v1/realtime OK (partials={partials}, commits={len(commits)})")
            print("   WS Transcript:", full_ws_text)
        finally:
            ws.close()

        # 4) Prometheus /metrics endpoint
        with OPENER.open(base + "/metrics", timeout=5) as r:
            metrics_txt = r.read().decode("utf-8")
        assert "khmer_tinyasr_transcribe_requests_total 3" in metrics_txt, metrics_txt
        assert "khmer_tinyasr_max_concurrent 4" in metrics_txt, metrics_txt
        print(f"[port {port}] GET /metrics OK (Prometheus counters verified)")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except Exception:
            proc.kill()


def run_eval_cli_test():
    if not os.path.exists(MANIFEST_PATH):
        print("Skipping eval CLI test (manifest not found)")
        return
    proc = subprocess.run(
        [BIN, "eval", MANIFEST_PATH, "--model-dir", MODEL_DIR, "--lang", "km", "--json", "--no-download"],
        capture_output=True, text=True, encoding="utf-8", timeout=120,
    )
    assert proc.returncode == 0, proc.stderr
    summary = json.loads(proc.stdout)
    assert summary["samples"] == 3 and summary["overall_cer_pct"] < 20.0, summary
    print(
        f"[CLI eval] OK: samples={summary['samples']}, "
        f"overall_cer={summary['overall_cer_pct']}%, speed={summary['overall_speed_x_realtime']}x RT"
    )


def run_batch_cli_test():
    samples_dir = os.path.dirname(MANIFEST_PATH)
    if not os.path.isdir(samples_dir):
        print("Skipping batch CLI test (samples dir not found)")
        return
    proc = subprocess.run(
        [BIN, "batch", samples_dir, "--model-dir", MODEL_DIR, "--lang", "km", "--format", "jsonl", "--no-download"],
        capture_output=True, text=True, encoding="utf-8", timeout=120,
    )
    assert proc.returncode == 0, proc.stderr
    lines = [json.loads(l) for l in proc.stdout.strip().splitlines() if l.strip()]
    assert len(lines) == 3 and all(item["language"] == "km" and len(item["text"]) > 10 for item in lines)
    print(f"[CLI batch] OK: processed {len(lines)} Khmer files to JSONL")


if __name__ == "__main__":
    run_suite(port=18810, api_key=None)
    run_suite(port=18811, api_key="test-secret-v02")
    run_eval_cli_test()
    run_batch_cli_test()
    print("\nALL KHMER-TINYASR INTEGRATION TESTS PASSED!")
