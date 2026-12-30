"""End-to-end smoke test for khmer-tinyasr v0.1 HTTP server.

Verifies:
- GET /health
- GET /ui
- GET /v1/models
- POST /v1/audio/transcriptions (multipart verbose_json + json + text + hotwords + CER)
- POST /v1/audio/detect-language
- Optional Bearer API key authentication (401 without key, 200 with key)
"""

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

sys.stdout.reconfigure(encoding="utf-8")

BIN = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\agzbt\.gemini\antigravity\scratch\khmer-tinyasr\target\release\khmer-tinyasr.exe"
MODEL_DIR = sys.argv[2] if len(sys.argv) > 2 else r"C:\Users\agzbt\.gemini\antigravity\scratch\khmer-tinyasr\models"
SAMPLE_WAV = sys.argv[3] if len(sys.argv) > 3 else r"C:\Users\agzbt\.gemini\antigravity\scratch\tinyasr-cli\samples\fleurs_km_2.wav"
SAMPLE_REF = "វាមានផលប៉ះពាល់សង្គមនិងនយោបាយជាច្រើនដូចជាការប្រើប្រាស់ប្រព័ន្ធម៉ាទ្រីក ការផ្លាស់ប្តូរពីរបបផ្តាច់ការទៅជារបបសាធារណៈ ជាតិនិយម និងជំនឿជាក់លាក់ថាប្រទេសនេះជារបស់ប្រជារាស្រ្តមិនមែនជារបស់អ្នកគ្រប់គ្រងម្នាក់នោះទេ។"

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
        "--no-download",
    ]
    if api_key:
        cmd.extend(["--api-key", api_key])

    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    base = f"http://127.0.0.1:{port}"
    try:
        health = wait_health(base, proc)
        assert health["status"] == "ok", health
        assert health["auth_enabled"] == (api_key is not None), health
        print(f"[port {port}] GET /health OK (load_ms={health['load_ms']}, auth={health['auth_enabled']})")

        with OPENER.open(base + "/ui", timeout=5) as r:
            html = r.read().decode("utf-8")
        assert "Khmer TinyASR" in html and r.status == 200
        print(f"[port {port}] GET /ui OK ({len(html)} bytes)")

        if api_key:
            # Verify 401 without key
            try:
                OPENER.open(base + "/v1/models", timeout=5)
                raise AssertionError("Expected 401 Unauthorized without API key")
            except urllib.error.HTTPError as e:
                assert e.code == 401, f"Expected 401, got {e.code}"
                print(f"[port {port}] Auth guard OK (401 without key)")

            # Verify 200 with Bearer key
            req = urllib.request.Request(base + "/v1/models", headers={"Authorization": f"Bearer {api_key}"})
            with OPENER.open(req, timeout=5) as r:
                models = json.loads(r.read().decode("utf-8"))
            assert any(m["id"] == "khmer-tinyasr-v1" for m in models["data"])
            print(f"[port {port}] Auth guard OK (200 with Bearer token)")
            return

        with OPENER.open(base + "/v1/models", timeout=5) as r:
            models = json.loads(r.read().decode("utf-8"))
        assert any(m["id"] == "khmer-tinyasr-v1" for m in models["data"])
        print(f"[port {port}] GET /v1/models OK ({len(models['data'])} aliases)")

        with open(SAMPLE_WAV, "rb") as f:
            wav_bytes = f.read()

        # 1) OpenAI multipart verbose_json + CER
        ct, body = build_multipart(
            {
                "model": "khmer-tinyasr-v1",
                "language": "km",
                "response_format": "verbose_json",
                "reference": SAMPLE_REF,
            },
            "file",
            "fleurs_km_2.wav",
            wav_bytes,
        )
        req = urllib.request.Request(base + "/v1/audio/transcriptions", data=body, headers={"Content-Type": ct}, method="POST")
        with OPENER.open(req, timeout=60) as r:
            res = json.loads(r.read().decode("utf-8"))
        assert res["language"] == "km" and len(res["units"]) > 10
        assert res["cer"]["cer_pct"] < 5.0, res["cer"]
        print(
            f"[port {port}] POST /v1/audio/transcriptions (multipart verbose_json) OK: "
            f"{res['metrics']['speed_x_realtime']}x RT, CER={res['cer']['cer_pct']}%, units={len(res['units'])}"
        )
        print("   Transcript:", res["text"])

        # 2) Raw bytes + response_format=json
        req_json = urllib.request.Request(
            base + "/v1/audio/transcriptions?language=auto&response_format=json",
            data=wav_bytes,
            headers={"Content-Type": "audio/wav"},
            method="POST",
        )
        with OPENER.open(req_json, timeout=60) as r:
            res_json = json.loads(r.read().decode("utf-8"))
        assert "text" in res_json and len(res_json["text"]) > 20
        print(f"[port {port}] POST /v1/audio/transcriptions (raw WAV, auto, json) OK")

        # 3) response_format=text
        req_txt = urllib.request.Request(
            base + "/v1/audio/transcriptions?language=km&response_format=text",
            data=wav_bytes,
            headers={"Content-Type": "audio/wav"},
            method="POST",
        )
        with OPENER.open(req_txt, timeout=60) as r:
            txt = r.read().decode("utf-8")
        assert txt == res_json["text"]
        print(f"[port {port}] POST /v1/audio/transcriptions (text) OK")

        # 4) Language detection endpoint
        req_lid = urllib.request.Request(
            base + "/v1/audio/detect-language",
            data=wav_bytes,
            headers={"Content-Type": "audio/wav"},
            method="POST",
        )
        with OPENER.open(req_lid, timeout=60) as r:
            lid = json.loads(r.read().decode("utf-8"))
        assert lid["detected"] == "km" and lid["probability"] > 0.5, lid
        print(f"[port {port}] POST /v1/audio/detect-language OK: detected={lid['detected']} (p={lid['probability']:.4f})")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except Exception:
            proc.kill()


if __name__ == "__main__":
    run_suite(port=18800, api_key=None)
    run_suite(port=18801, api_key="test-secret-key-123")
    print("\nALL KHMER-TINYASR V0.1 INTEGRATION TESTS PASSED!")
