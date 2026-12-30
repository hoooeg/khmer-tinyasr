"""Plain HTTP Khmer transcription in Python (no OpenAI SDK required).

Uses `requests` if installed, otherwise falls back to Python's standard library.
Usage: python transcribe.py <audio_file> [language=km] [format=verbose_json]
"""

import json
import os
import sys
import urllib.request
import uuid

if len(sys.argv) < 2:
    print("Usage: python transcribe.py <audio_file> [language=km] [format=verbose_json|json|text|srt|vtt]")
    sys.exit(1)

audio_path = sys.argv[1]
language = sys.argv[2] if len(sys.argv) > 2 else "km"
response_format = sys.argv[3] if len(sys.argv) > 3 else "verbose_json"

base_url = os.environ.get("KHMER_TINYASR_URL", "http://127.0.0.1:8000").rstrip("/")
api_key = os.environ.get("KHMER_TINYASR_API_KEY", "").strip()
headers = {"Authorization": f"Bearer {api_key}"} if api_key else {}

sys.stdout.reconfigure(encoding="utf-8")

try:
    import requests  # type: ignore

    with open(audio_path, "rb") as f:
        resp = requests.post(
            f"{base_url}/v1/audio/transcriptions",
            headers=headers,
            files={"file": (os.path.basename(audio_path), f)},
            data={"language": language, "response_format": response_format},
            timeout=120,
        )
    resp.raise_for_status()
    raw_text = resp.text
except ImportError:
    boundary = "----KhmerTinyASRBoundary" + uuid.uuid4().hex
    with open(audio_path, "rb") as f:
        audio_bytes = f.read()
    parts = []
    for k, v in [("language", language), ("response_format", response_format)]:
        parts.append(
            f"--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n".encode("utf-8")
        )
    parts.append(
        f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{os.path.basename(audio_path)}\"\r\n"
        f"Content-Type: application/octet-stream\r\n\r\n".encode("utf-8")
        + audio_bytes
        + f"\r\n--{boundary}--\r\n".encode("utf-8")
    )
    req_headers = {**headers, "Content-Type": f"multipart/form-data; boundary={boundary}"}
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({})) if base_url.startswith("http://127.0.0.1") else urllib.request.build_opener()
    req = urllib.request.Request(f"{base_url}/v1/audio/transcriptions", data=b"".join(parts), headers=req_headers, method="POST")
    with opener.open(req, timeout=120) as r:
        raw_text = r.read().decode("utf-8")

if response_format in ("json", "verbose_json"):
    data = json.loads(raw_text)
    print("Text :", data.get("text", ""))
    if "metrics" in data:
        print(f"Speed: {data['metrics']['speed_x_realtime']}x RT ({data['duration']}s audio)")
else:
    print(raw_text)
