from __future__ import annotations

import json
import os
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path
from typing import BinaryIO, Iterable, Optional, Union

from .realtime import RealtimeSession
from .types import (
    DetectLanguageResult,
    HealthResponse,
    KhmerTinyASRError,
    ModelInfo,
    VerboseTranscription,
)

AudioInput = Union[str, os.PathLike[str], bytes, bytearray, memoryview, BinaryIO]


def _normalize_base_url(url: str) -> str:
    base = (url or "http://127.0.0.1:8000").rstrip("/")
    if base.endswith("/v1"):
        base = base[:-3]
    return base


def _to_ws_url(http_base: str) -> str:
    if http_base.startswith("https://"):
        return "wss://" + http_base[len("https://") :]
    if http_base.startswith("http://"):
        return "ws://" + http_base[len("http://") :]
    return http_base


def _read_audio_input(audio: AudioInput, filename: Optional[str]) -> tuple[bytes, str]:
    if isinstance(audio, (str, os.PathLike)):
        p = Path(audio)
        return p.read_bytes(), filename or p.name
    if isinstance(audio, (bytes, bytearray, memoryview)):
        return bytes(audio), filename or "audio.wav"
    if hasattr(audio, "read"):
        raw = audio.read()
        inferred = getattr(audio, "name", None)
        fname = filename or (os.path.basename(inferred) if isinstance(inferred, str) else "audio.wav")
        return bytes(raw), fname
    raise TypeError("audio must be a file path (str/Path), bytes, or binary file-like object")


def _encode_multipart(
    fields: dict[str, str],
    file_field: str,
    filename: str,
    file_bytes: bytes,
) -> tuple[str, bytes]:
    boundary = "----KhmerTinyASRPy" + uuid.uuid4().hex
    parts: list[bytes] = []
    for k, v in fields.items():
        parts.append(
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="{k}"\r\n\r\n'
            f"{v}\r\n".encode("utf-8")
        )
    parts.append(
        f"--{boundary}\r\n"
        f'Content-Disposition: form-data; name="{file_field}"; filename="{filename}"\r\n'
        f"Content-Type: application/octet-stream\r\n\r\n".encode("utf-8")
        + file_bytes
        + b"\r\n"
    )
    parts.append(f"--{boundary}--\r\n".encode("utf-8"))
    return f"multipart/form-data; boundary={boundary}", b"".join(parts)


class KhmerTinyASR:
    """Zero-dependency Python client for Khmer TinyASR servers."""

    def __init__(
        self,
        base_url: str = "http://127.0.0.1:8000",
        *,
        api_key: Optional[str] = None,
        timeout: float = 120.0,
        bypass_proxy: bool = False,
    ) -> None:
        self.base_url = _normalize_base_url(base_url)
        self.api_key = api_key or ""
        self.timeout = timeout
        self._opener = (
            urllib.request.build_opener(urllib.request.ProxyHandler({}))
            if bypass_proxy
            else urllib.request.build_opener()
        )

    def _headers(self, extra: Optional[dict[str, str]] = None) -> dict[str, str]:
        h = dict(extra or {})
        if self.api_key:
            h["Authorization"] = f"Bearer {self.api_key}"
        return h

    def _request(
        self,
        method: str,
        path: str,
        *,
        data: Optional[bytes] = None,
        headers: Optional[dict[str, str]] = None,
    ) -> bytes:
        req = urllib.request.Request(
            f"{self.base_url}{path}",
            data=data,
            headers=self._headers(headers),
            method=method,
        )
        try:
            with self._opener.open(req, timeout=self.timeout) as resp:
                return resp.read()
        except urllib.error.HTTPError as e:
            raw = e.read().decode("utf-8", errors="replace")
            msg = f"HTTP {e.code}"
            code = "api_error"
            try:
                parsed = json.loads(raw)
                if isinstance(parsed.get("error"), dict):
                    msg = str(parsed["error"].get("message", msg))
                    code = str(parsed["error"].get("code", code))
            except Exception:
                if raw.strip():
                    msg = raw.strip()
            raise KhmerTinyASRError(msg, status=e.code, code=code) from None

    def health(self) -> HealthResponse:
        raw = self._request("GET", "/health")
        return HealthResponse.from_dict(json.loads(raw.decode("utf-8")))

    def list_models(self) -> list[ModelInfo]:
        raw = self._request("GET", "/v1/models")
        body = json.loads(raw.decode("utf-8"))
        return [ModelInfo.from_dict(m) for m in body.get("data", [])]

    def _transcribe_raw(
        self,
        audio: AudioInput,
        *,
        response_format: str,
        language: str = "km",
        mode: str = "file",
        beam: int = 4,
        prompt: Optional[str] = None,
        hotwords: Optional[Iterable[str]] = None,
        reference: Optional[str] = None,
        model: str = "khmer-tinyasr-v1",
        filename: Optional[str] = None,
    ) -> bytes:
        file_bytes, fname = _read_audio_input(audio, filename)
        fields: dict[str, str] = {
            "model": model,
            "language": language,
            "response_format": response_format,
            "mode": mode,
            "beam": str(beam),
        }
        if prompt:
            fields["prompt"] = prompt
        if hotwords:
            hw_list = [w.strip() for w in hotwords if w and w.strip()]
            if hw_list:
                fields["hotwords"] = json.dumps(hw_list, ensure_ascii=False)
        if reference:
            fields["reference"] = reference

        content_type, body = _encode_multipart(fields, "file", fname, file_bytes)
        return self._request(
            "POST",
            "/v1/audio/transcriptions",
            data=body,
            headers={"Content-Type": content_type},
        )

    def transcribe(
        self,
        audio: AudioInput,
        *,
        language: str = "km",
        mode: str = "file",
        beam: int = 4,
        prompt: Optional[str] = None,
        hotwords: Optional[Iterable[str]] = None,
        reference: Optional[str] = None,
        model: str = "khmer-tinyasr-v1",
        filename: Optional[str] = None,
    ) -> VerboseTranscription:
        """Transcribe audio and return structured Khmer transcription with syllable units & metrics."""
        raw = self._transcribe_raw(
            audio,
            response_format="verbose_json",
            language=language,
            mode=mode,
            beam=beam,
            prompt=prompt,
            hotwords=hotwords,
            reference=reference,
            model=model,
            filename=filename,
        )
        return VerboseTranscription.from_dict(json.loads(raw.decode("utf-8")))

    def transcribe_text(
        self,
        audio: AudioInput,
        *,
        language: str = "km",
        mode: str = "file",
        beam: int = 4,
        prompt: Optional[str] = None,
        hotwords: Optional[Iterable[str]] = None,
        filename: Optional[str] = None,
    ) -> str:
        """Transcribe audio and return plain Khmer/English text."""
        raw = self._transcribe_raw(
            audio,
            response_format="text",
            language=language,
            mode=mode,
            beam=beam,
            prompt=prompt,
            hotwords=hotwords,
            filename=filename,
        )
        return raw.decode("utf-8")

    def subtitles(
        self,
        audio: AudioInput,
        format: str = "srt",
        *,
        language: str = "km",
        beam: int = 4,
        prompt: Optional[str] = None,
        hotwords: Optional[Iterable[str]] = None,
        filename: Optional[str] = None,
    ) -> str:
        """Generate Khmer `.srt` or `.vtt` subtitles from audio."""
        if format not in ("srt", "vtt"):
            raise KhmerTinyASRError(
                f"Unsupported subtitle format '{format}'; use 'srt' or 'vtt'.",
                status=400,
                code="invalid_format",
            )
        raw = self._transcribe_raw(
            audio,
            response_format=format,
            language=language,
            beam=beam,
            prompt=prompt,
            hotwords=hotwords,
            filename=filename,
        )
        return raw.decode("utf-8")

    def detect_language(
        self,
        audio: AudioInput,
        *,
        filename: Optional[str] = None,
    ) -> DetectLanguageResult:
        """Detect spoken language (`km` vs `en`) via `tinylid` + Silero VAD."""
        file_bytes, fname = _read_audio_input(audio, filename)
        content_type, body = _encode_multipart({}, "file", fname, file_bytes)
        raw = self._request(
            "POST",
            "/v1/audio/detect-language",
            data=body,
            headers={"Content-Type": content_type},
        )
        return DetectLanguageResult.from_dict(json.loads(raw.decode("utf-8")))

    def connect_realtime(
        self,
        *,
        language: str = "km",
        beam: int = 4,
        sample_rate: int = 16000,
        format: str = "pcm16",
        low_cpu: bool = False,
        prompt: Optional[str] = None,
        hotwords: Optional[Iterable[str]] = None,
        timeout: float = 30.0,
    ) -> RealtimeSession:
        """Open a real-time WebSocket session (`WS /v1/realtime`)."""
        params: dict[str, str] = {
            "language": language,
            "beam": str(beam),
            "sample_rate": str(sample_rate),
            "format": "f32" if format == "f32" else "pcm16",
        }
        if low_cpu:
            params["low_cpu"] = "true"
        if prompt:
            params["prompt"] = prompt
        if hotwords:
            hw_list = [w.strip() for w in hotwords if w and w.strip()]
            if hw_list:
                params["hotwords"] = json.dumps(hw_list, ensure_ascii=False)
        if self.api_key:
            params["api_key"] = self.api_key

        ws_url = f"{_to_ws_url(self.base_url)}/v1/realtime?{urllib.parse.urlencode(params)}"
        return RealtimeSession(ws_url, api_key=self.api_key, timeout=timeout)
