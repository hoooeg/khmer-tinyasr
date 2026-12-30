#!/usr/bin/env bash
set -euo pipefail

BASE_URL="${KHMER_TINYASR_URL:-http://127.0.0.1:8000}"
AUDIO_FILE="${1:?Usage: ./transcribe.sh <path/to/khmer.wav>}"

echo "== Health =="
curl -s "${BASE_URL}/health"
echo ""

echo "== Transcribe (verbose_json) =="
curl -s -X POST "${BASE_URL}/v1/audio/transcriptions" \
  -F "file=@${AUDIO_FILE}" \
  -F "language=km" \
  -F "response_format=verbose_json"
echo ""
