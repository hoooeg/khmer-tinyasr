# `khmer-tinyasr` — Python SDK

Zero-dependency Python client SDK for **[Khmer TinyASR](https://github.com/hoooeg/khmer-tinyasr)** (Python 3.9+, pure standard library — no C compiler, no `requests`, no `websockets` required).

- **Typed dataclasses + `py.typed`** (PEP 561)
- **REST API:** `transcribe()`, `transcribe_text()`, `subtitles("srt" | "vtt")`, `detect_language()`, `health()`, `list_models()`
- **Real-Time WebSocket Streaming:** `connect_realtime()` supporting both `ws://` and `wss://`
- **Khmer Helpers:** `format_units()`, `normalize_khmer()`, `compute_cer()`

---

## Install (Local / From Repo)

```bash
pip install ./sdk/python
```

---

## Quickstart

```python
from khmer_tinyasr import KhmerTinyASR

asr = KhmerTinyASR(
    base_url="http://127.0.0.1:8000",
    # api_key="your-secret-key",  # optional
)

# 1. Structured Khmer transcription with syllable timestamps
res = asr.transcribe("khmer.wav", language="km", beam=4, hotwords=["ភ្នំពេញ"])
print(res.text)
print(f"Speed: {res.metrics.speed_x_realtime}x RT")
for u in res.units[:5]:
    print(f"[{u.start:.2f}s - {u.end:.2f}s] join={u.join} {u.text}")

# 2. Khmer SRT or WebVTT subtitles
srt = asr.subtitles("khmer.wav", format="srt", language="km")
with open("khmer.srt", "w", encoding="utf-8") as f:
    f.write(srt)

# 3. Language detection (km vs en)
lid = asr.detect_language("khmer.wav")
print(lid.detected, lid.probability)
```

---

## Real-Time WebSocket Streaming

```python
from khmer_tinyasr import KhmerTinyASR

asr = KhmerTinyASR("http://127.0.0.1:8000")

with asr.connect_realtime(language="km", beam=4, sample_rate=16000, format="pcm16") as ws:
    # Stream 16 kHz mono signed-16-bit PCM chunks:
    # ws.send_pcm(chunk_bytes)
    result = ws.finish()
    print(result.text)
```

---

## Running Tests

```bash
# Unit tests (no server required)
PYTHONPATH=src python -m unittest discover -s tests -v

# Unit + live integration tests against a running Khmer TinyASR server
KHMER_TINYASR_TEST_URL=http://127.0.0.1:8000 KHMER_TINYASR_TEST_WAV=path/to/khmer.wav \
  PYTHONPATH=src python -m unittest discover -s tests -v
```
