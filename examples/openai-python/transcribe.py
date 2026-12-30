"""Drop-in Khmer transcription using the official OpenAI Python SDK.

Install: pip install openai
Run:     python transcribe.py path/to/khmer.wav
"""

import os
import sys
from openai import OpenAI

if len(sys.argv) < 2:
    print("Usage: python transcribe.py <audio_file> [language=km]")
    sys.exit(1)

audio_path = sys.argv[1]
language = sys.argv[2] if len(sys.argv) > 2 else "km"
base_url = os.environ.get("KHMER_TINYASR_URL", "http://127.0.0.1:8000/v1")
api_key = os.environ.get("KHMER_TINYASR_API_KEY", "local")

client = OpenAI(base_url=base_url, api_key=api_key)

with open(audio_path, "rb") as f:
    res = client.audio.transcriptions.create(
        model="khmer-tinyasr-v1",
        file=f,
        language=language,
        response_format="verbose_json",
    )

print("Language:", getattr(res, "language", language))
print("Text    :", res.text)
