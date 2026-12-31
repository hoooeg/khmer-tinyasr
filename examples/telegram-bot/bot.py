"""Telegram Khmer Voice-Note Bot powered by Khmer TinyASR.

Zero third-party Python dependencies (pure standard library + sdk/python).
Works natively with Telegram `.oga`/`.ogg` (Opus) voice notes — no ffmpeg required!

Environment variables:
  TELEGRAM_BOT_TOKEN   (required) Token from @BotFather
  KHMER_TINYASR_URL    (optional) Default: http://127.0.0.1:8000
  KHMER_TINYASR_API_KEY(optional) Bearer key if auth is enabled on server
  DEFAULT_LANG         (optional) km | en | auto (default: km)
  BEAM                 (optional) 4 | 1 (default: 4)
"""

from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
import json
import os
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path

# Allow running directly from repo without `pip install ./sdk/python`
_SDK_SRC = Path(__file__).resolve().parents[2] / "sdk" / "python" / "src"
if _SDK_SRC.exists() and str(_SDK_SRC) not in sys.path:
    sys.path.insert(0, str(_SDK_SRC))

from khmer_tinyasr import KhmerTinyASR, KhmerTinyASRError, format_srt  # noqa: E402

BOT_TOKEN = os.environ.get("TELEGRAM_BOT_TOKEN", "").strip()
ASR_URL = os.environ.get("KHMER_TINYASR_URL", "http://127.0.0.1:8000").strip()
ASR_API_KEY = os.environ.get("KHMER_TINYASR_API_KEY", "").strip() or None
DEFAULT_LANG = os.environ.get("DEFAULT_LANG", "km").strip() or "km"
BEAM = int(os.environ.get("BEAM", "4"))
MAX_WORKERS = max(1, int(os.environ.get("MAX_WORKERS", "4")))
ALLOWED_CHAT_IDS: set[int] = {
    int(x.strip())
    for x in os.environ.get("ALLOWED_CHAT_IDS", "").split(",")
    if x.strip().lstrip("-").isdigit()
}

TG_API = f"https://api.telegram.org/bot{BOT_TOKEN}"
TG_FILE = f"https://api.telegram.org/file/bot{BOT_TOKEN}"

# Per-chat user preferences (guarded for concurrent worker threads)
_state_lock = threading.Lock()
chat_lang: dict[int, str] = {}
chat_srt: dict[int, bool] = {}

HELP_TEXT = (
    "សួស្តី! ផ្ញើសារជាសំឡេង (Voice Note) ឬឯកសារសំឡេងភាសាខ្មែរមកខ្ញុំ ដើម្បីបំប្លែងជាអក្សរ។\n\n"
    "Send a Khmer (or English) voice note or audio file and I will transcribe it locally using Khmer TinyASR.\n\n"
    "Commands:\n"
    "• /lang km — Khmer (default)\n"
    "• /lang en — English\n"
    "• /lang auto — Auto-detect (km / en via tinylid)\n"
    "• /srt — Toggle attaching a .srt subtitle file\n"
    "• /help — Show this message"
)


def tg_call(method: str, payload: dict | None = None, timeout: float = 40.0) -> dict:
    data = json.dumps(payload or {}).encode("utf-8")
    req = urllib.request.Request(
        f"{TG_API}/{method}",
        data=data,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def tg_send_document(chat_id: int, reply_to: int, filename: str, content: bytes, caption: str = "") -> dict:
    boundary = "----KhmerTinyASRTgDoc" + uuid.uuid4().hex
    parts: list[bytes] = []
    for k, v in [("chat_id", str(chat_id)), ("reply_to_message_id", str(reply_to)), ("caption", caption)]:
        if v:
            parts.append(
                f"--{boundary}\r\n"
                f'Content-Disposition: form-data; name="{k}"\r\n\r\n'
                f"{v}\r\n".encode("utf-8")
            )
    parts.append(
        f"--{boundary}\r\n"
        f'Content-Disposition: form-data; name="document"; filename="{filename}"\r\n'
        f"Content-Type: application/x-subrip; charset=utf-8\r\n\r\n".encode("utf-8")
        + content
        + b"\r\n"
    )
    parts.append(f"--{boundary}--\r\n".encode("utf-8"))
    body = b"".join(parts)
    req = urllib.request.Request(
        f"{TG_API}/sendDocument",
        data=body,
        headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=60.0) as resp:
        return json.loads(resp.read().decode("utf-8"))


def tg_download_file(file_id: str) -> tuple[bytes, str]:
    info = tg_call("getFile", {"file_id": file_id})
    if not info.get("ok"):
        raise RuntimeError(f"Telegram getFile failed: {info}")
    file_path = info["result"]["file_path"]
    filename = os.path.basename(file_path) or "voice.ogg"
    with urllib.request.urlopen(f"{TG_FILE}/{file_path}", timeout=60.0) as resp:
        return resp.read(), filename


def reply(chat_id: int, message_id: int, text: str) -> None:
    tg_call(
        "sendMessage",
        {
            "chat_id": chat_id,
            "reply_to_message_id": message_id,
            "text": text[:4096],
        },
    )


def extract_audio_attachment(msg: dict) -> tuple[str, str] | None:
    if "voice" in msg:
        return msg["voice"]["file_id"], "voice.ogg"
    if "audio" in msg:
        a = msg["audio"]
        return a["file_id"], a.get("file_name") or "audio.mp3"
    if "document" in msg:
        d = msg["document"]
        mime = (d.get("mime_type") or "").lower()
        name = d.get("file_name") or ""
        ext = Path(name).suffix.lower()
        if mime.startswith("audio/") or ext in {".wav", ".mp3", ".ogg", ".oga", ".opus", ".flac", ".m4a"}:
            return d["file_id"], name or "audio.ogg"
    return None


def handle_message(asr: KhmerTinyASR, msg: dict) -> None:
    chat_id = msg["chat"]["id"]
    msg_id = msg["message_id"]
    if ALLOWED_CHAT_IDS and chat_id not in ALLOWED_CHAT_IDS:
        return
    text = (msg.get("text") or "").strip()

    if text.startswith("/start") or text.startswith("/help"):
        reply(chat_id, msg_id, HELP_TEXT)
        return

    if text.startswith("/lang"):
        parts = text.split()
        if len(parts) < 2 or parts[1].lower() not in ("km", "en", "auto"):
            with _state_lock:
                cur = chat_lang.get(chat_id, DEFAULT_LANG)
            reply(chat_id, msg_id, f"Current language: {cur}\nUsage: /lang km | /lang en | /lang auto")
            return
        new_lang = parts[1].lower()
        with _state_lock:
            chat_lang[chat_id] = new_lang
        reply(chat_id, msg_id, f"Language updated to: {new_lang}")
        return

    if text.startswith("/srt"):
        with _state_lock:
            enabled = not chat_srt.get(chat_id, False)
            chat_srt[chat_id] = enabled
        reply(chat_id, msg_id, f"Attach .srt subtitles: {'ON' if enabled else 'OFF'}")
        return

    attachment = extract_audio_attachment(msg)
    if not attachment:
        return

    file_id, fallback_name = attachment
    with _state_lock:
        lang = chat_lang.get(chat_id, DEFAULT_LANG)
        want_srt = chat_srt.get(chat_id, False)

    try:
        tg_call("sendChatAction", {"chat_id": chat_id, "action": "typing"})
        audio_bytes, tg_name = tg_download_file(file_id)
        filename = tg_name or fallback_name

        # Single-pass inference: generate .srt directly from res.units without re-transcribing
        res = asr.transcribe(audio_bytes, language=lang, beam=BEAM, filename=filename)
        transcript = res.text.strip() or "(No speech detected)"
        meta = f"[{res.language} · {res.duration:.1f}s · {res.metrics.speed_x_realtime:.1f}× RT]"
        reply(chat_id, msg_id, f"{transcript}\n\n{meta}")

        if want_srt and res.units:
            srt_text = format_srt(res.units)
            srt_name = Path(filename).stem + ".srt"
            tg_send_document(chat_id, msg_id, srt_name, srt_text.encode("utf-8"), caption="Khmer SRT subtitles")
    except KhmerTinyASRError as e:
        reply(chat_id, msg_id, f"Transcription error: {e.message}")
    except Exception as e:
        print(f"[bot] error handling message {msg_id}: {e}", file=sys.stderr, flush=True)
        reply(chat_id, msg_id, f"Failed to transcribe audio: {e}")


def main() -> None:
    if not BOT_TOKEN:
        raise SystemExit("Missing TELEGRAM_BOT_TOKEN environment variable (get one from @BotFather).")

    asr = KhmerTinyASR(ASR_URL, api_key=ASR_API_KEY)
    health = asr.health()
    print(
        f"[bot] Connected to Khmer TinyASR v{health.version} at {ASR_URL} "
        f"(model={health.model}, threads={health.threads})",
        flush=True,
    )

    me = tg_call("getMe")
    username = me.get("result", {}).get("username", "unknown")
    print(
        f"[bot] Telegram bot @{username} polling started "
        f"(default_lang={DEFAULT_LANG}, beam={BEAM}, workers={MAX_WORKERS})",
        flush=True,
    )

    offset = 0
    backoff = 1.0
    with ThreadPoolExecutor(max_workers=MAX_WORKERS) as pool:
        while True:
            try:
                resp = tg_call(
                    "getUpdates",
                    {"offset": offset, "timeout": 25, "allowed_updates": ["message"]},
                    timeout=35.0,
                )
                backoff = 1.0
                for upd in resp.get("result", []):
                    offset = upd["update_id"] + 1
                    if "message" in upd:
                        pool.submit(handle_message, asr, upd["message"])
            except KeyboardInterrupt:
                print("\n[bot] Stopping.", flush=True)
                break
            except (urllib.error.URLError, TimeoutError) as e:
                print(f"[bot] Poll error: {e}; retrying in {backoff:.1f}s", file=sys.stderr, flush=True)
                time.sleep(backoff)
                backoff = min(30.0, backoff * 2.0)
            except Exception as e:
                print(f"[bot] Unexpected error: {e}", file=sys.stderr, flush=True)
                time.sleep(2.0)


if __name__ == "__main__":
    main()
