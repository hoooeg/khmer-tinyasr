# Telegram Khmer Voice-Note Bot

A zero-dependency Telegram bot that transcribes **Khmer (and English) voice notes** (`.oga`/`.ogg` Opus) and audio files locally using **Khmer TinyASR** — **no `ffmpeg` and no third-party Python packages required**.

## Features

- Transcribes Telegram voice messages (`OGG/Opus` natively decoded in pure Rust by `khmer-tinyasr`)
- Supports MP3, WAV, OGG, FLAC, and M4A audio files
- Per-chat language switching: `/lang km`, `/lang en`, `/lang auto` (`tinylid`)
- Optional `.srt` Khmer subtitle file attachment via `/srt`

## Quickstart (Local)

1. Create a bot with `@BotFather` on Telegram and copy your token.
2. Start `khmer-tinyasr serve` on `http://127.0.0.1:8000`.
3. Run the bot:

```bash
export TELEGRAM_BOT_TOKEN="123456:ABC-your-token"
python examples/telegram-bot/bot.py
```

PowerShell:

```powershell
$env:TELEGRAM_BOT_TOKEN = "123456:ABC-your-token"
python examples\telegram-bot\bot.py
```

## Quickstart (Docker Compose — Server + Bot Together)

```bash
cd examples/telegram-bot
TELEGRAM_BOT_TOKEN="123456:ABC-your-token" docker compose up --build
```
