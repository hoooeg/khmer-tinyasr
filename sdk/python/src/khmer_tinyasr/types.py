from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional


class KhmerTinyASRError(Exception):
    """Error returned by a Khmer TinyASR server or WebSocket session."""

    def __init__(self, message: str, status: int = 0, code: str = "api_error") -> None:
        super().__init__(message)
        self.message = message
        self.status = status
        self.code = code


@dataclass(frozen=True)
class Unit:
    text: str
    start: float
    end: float
    join: bool

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "Unit":
        return cls(
            text=str(data["text"]),
            start=float(data["start"]),
            end=float(data["end"]),
            join=bool(data.get("join", False)),
        )


@dataclass(frozen=True)
class LidResult:
    detected: str
    probability: float

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "LidResult":
        return cls(
            detected=str(data["detected"]),
            probability=float(data["probability"]),
        )


@dataclass(frozen=True)
class InferenceMetrics:
    inference_sec: float
    realtime_factor: float
    speed_x_realtime: float

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "InferenceMetrics":
        return cls(
            inference_sec=float(data["inference_sec"]),
            realtime_factor=float(data["realtime_factor"]),
            speed_x_realtime=float(data["speed_x_realtime"]),
        )


@dataclass(frozen=True)
class CerReport:
    cer_pct: float
    edits: int
    ref_chars: int

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "CerReport":
        return cls(
            cer_pct=float(data["cer_pct"]),
            edits=int(data["edits"]),
            ref_chars=int(data["ref_chars"]),
        )


@dataclass(frozen=True)
class HealthResponse:
    status: str
    service: str
    version: str
    tinyasr_version: int
    model: str
    languages: List[str]
    threads: int
    paragraphs: bool
    load_ms: float
    auth_enabled: bool
    max_upload_mb: int

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "HealthResponse":
        return cls(
            status=str(data["status"]),
            service=str(data.get("service", "khmer-tinyasr")),
            version=str(data.get("version", "")),
            tinyasr_version=int(data.get("tinyasr_version", 0)),
            model=str(data.get("model", "en-km.tzf")),
            languages=list(data.get("languages", [])),
            threads=int(data.get("threads", 1)),
            paragraphs=bool(data.get("paragraphs", False)),
            load_ms=float(data.get("load_ms", 0.0)),
            auth_enabled=bool(data.get("auth_enabled", False)),
            max_upload_mb=int(data.get("max_upload_mb", 50)),
        )


@dataclass(frozen=True)
class ModelInfo:
    id: str
    object: str
    created: int
    owned_by: str

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "ModelInfo":
        return cls(
            id=str(data["id"]),
            object=str(data.get("object", "model")),
            created=int(data.get("created", 0)),
            owned_by=str(data.get("owned_by", "")),
        )


@dataclass(frozen=True)
class VerboseTranscription:
    text: str
    language: str
    duration: float
    mode: str
    beam: int
    metrics: InferenceMetrics
    units: List[Unit] = field(default_factory=list)
    language_detection: Optional[LidResult] = None
    reference: Optional[str] = None
    cer: Optional[CerReport] = None

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "VerboseTranscription":
        lid_raw = data.get("language_detection")
        cer_raw = data.get("cer")
        return cls(
            text=str(data.get("text", "")),
            language=str(data.get("language", "km")),
            duration=float(data.get("duration", 0.0)),
            mode=str(data.get("mode", "file")),
            beam=int(data.get("beam", 4)),
            metrics=InferenceMetrics.from_dict(data["metrics"]),
            units=[Unit.from_dict(u) for u in data.get("units", [])],
            language_detection=LidResult.from_dict(lid_raw) if lid_raw else None,
            reference=data.get("reference"),
            cer=CerReport.from_dict(cer_raw) if cer_raw else None,
        )


@dataclass(frozen=True)
class DetectLanguageResult:
    detected: Optional[str]
    probability: Optional[float]
    candidates: List[str]
    duration: float

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "DetectLanguageResult":
        prob = data.get("probability")
        return cls(
            detected=data.get("detected"),
            probability=float(prob) if prob is not None else None,
            candidates=list(data.get("candidates", [])),
            duration=float(data.get("duration", 0.0)),
        )


@dataclass(frozen=True)
class RealtimeResult:
    text: str
    units: List[Unit]
