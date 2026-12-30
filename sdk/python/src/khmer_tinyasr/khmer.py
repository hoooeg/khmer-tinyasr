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
