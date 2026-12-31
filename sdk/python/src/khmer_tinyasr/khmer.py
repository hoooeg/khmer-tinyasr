from __future__ import annotations

from typing import Iterable, Optional

from .types import CerReport, Unit

_SKIP_CHARS = frozenset(
    " \t\n\r\u200b\u200c\u200d\ufeff។៕៖ៗ.,?!;:«»\"'“”‘’()[]-–—"
)


def format_units(units: Iterable[Unit]) -> str:
    """Reconstruct clean Khmer (or mixed English) text from timed units respecting `join`."""
    parts: list[str] = []
    prev_ends_nl = False
    for idx, u in enumerate(units):
        if idx > 0 and not u.join and not prev_ends_nl and parts:
            parts.append(" ")
        parts.append(u.text)
        prev_ends_nl = u.text.endswith("\n")
    return "".join(parts)


def normalize_khmer(text: str) -> str:
    """Normalize Khmer text by removing spaces, zero-width chars, and punctuation."""
    return "".join(ch for ch in text.lower() if ch not in _SKIP_CHARS)


def edit_distance(a: str, b: str) -> int:
    m, n = len(a), len(b)
    dp = list(range(n + 1))
    for i in range(1, m + 1):
        prev = dp[0]
        dp[0] = i
        ca = a[i - 1]
        for j in range(1, n + 1):
            cur = dp[j]
            cost = 0 if ca == b[j - 1] else 1
            dp[j] = min(dp[j] + 1, dp[j - 1] + 1, prev + cost)
            prev = cur
    return dp[n]


def compute_cer(reference: str, hypothesis: str) -> Optional[CerReport]:
    """Compute normalized Khmer Character Error Rate between reference and hypothesis."""
    n_ref = normalize_khmer(reference)
    if not n_ref:
        return None
    n_hyp = normalize_khmer(hypothesis)
    edits = edit_distance(n_ref, n_hyp)
    cer_pct = round((edits / len(n_ref)) * 100.0, 2)
    return CerReport(cer_pct=cer_pct, edits=edits, ref_chars=len(n_ref))


def _fmt_ts(sec: float, comma: bool) -> str:
    total_ms = int(round(max(0.0, sec) * 1000.0))
    ms = total_ms % 1000
    total_s = total_ms // 1000
    s = total_s % 60
    total_m = total_s // 60
    m = total_m % 60
    h = total_m // 60
    sep = "," if comma else "."
    return f"{h:02d}:{m:02d}:{s:02d}{sep}{ms:03d}"


def _build_cues(
    units: Iterable[Unit],
    *,
    max_chars: int = 46,
    max_duration_sec: float = 4.5,
    pause_split_sec: float = 0.75,
) -> list[tuple[int, float, float, str]]:
    cues: list[tuple[int, float, float, str]] = []
    buf: list[Unit] = []
    chars = 0

    def flush() -> None:
        nonlocal chars
        if not buf:
            return
        text = format_units(buf).strip()
        if text:
            start = max(0.0, buf[0].start)
            end = max(start, buf[-1].end)
            if end <= start:
                end = start + 0.25
            cues.append((len(cues) + 1, start, end, text))
        buf.clear()
        chars = 0

    for u in units:
        if not u.text.strip():
            if "\n" in u.text:
                flush()
            continue
        if buf:
            prev = buf[-1]
            gap = u.start - prev.end
            span = u.end - buf[0].start
            next_chars = chars + len(u.text) + (0 if u.join else 1)
            if gap >= pause_split_sec or (not u.join and (next_chars > max_chars or span > max_duration_sec)):
                flush()
            elif next_chars > (max_chars + 16) or span > (max_duration_sec + 1.5):
                min_idx = max(1, len(buf) // 4)
                split_at = next((i for i in range(len(buf) - 1, min_idx - 1, -1) if not buf[i].join), -1)
                if split_at > 0:
                    rest = buf[split_at:]
                    del buf[split_at:]
                    flush()
                    buf.extend(rest)
                    chars = sum(len(x.text) + (1 if i > 0 and not x.join else 0) for i, x in enumerate(buf))
                else:
                    flush()
        chars += len(u.text) + (1 if buf and not u.join else 0)
        buf.append(u)
        if u.text.rstrip().endswith(("។", "៕", ".", "?", "!")) and chars >= 12:
            flush()
    flush()
    return cues


def format_srt(units: Iterable[Unit], **kwargs) -> str:
    """Format timed Khmer units as SubRip (.srt) locally without extra server calls."""
    cues = _build_cues(units, **kwargs)
    return "".join(f"{idx}\n{_fmt_ts(s, True)} --> {_fmt_ts(e, True)}\n{txt}\n\n" for idx, s, e, txt in cues)


def format_vtt(units: Iterable[Unit], **kwargs) -> str:
    """Format timed Khmer units as WebVTT (.vtt) locally without extra server calls."""
    cues = _build_cues(units, **kwargs)
    body = "".join(f"{_fmt_ts(s, False)} --> {_fmt_ts(e, False)}\n{txt}\n\n" for _, s, e, txt in cues)
    return "WEBVTT\n\n" + body
