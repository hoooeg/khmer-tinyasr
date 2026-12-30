// Zero-dependency plain fetch() example for Node.js 18+ (no OpenAI SDK required).
// Usage: node transcribe.mjs <audio_file> [language=km] [format=verbose_json]

import fs from "node:fs";
import path from "node:path";

const audioPath = process.argv[2];
const language = process.argv[3] || "km";
const responseFormat = process.argv[4] || "verbose_json";

if (!audioPath) {
  console.error("Usage: node transcribe.mjs <audio_file> [language=km] [format=verbose_json|json|text|srt|vtt]");
  process.exit(1);
}

const baseUrl = (process.env.KHMER_TINYASR_URL || "http://127.0.0.1:8000").replace(/\/+$/, "");
const apiKey = process.env.KHMER_TINYASR_API_KEY || "";

const bytes = fs.readFileSync(audioPath);
const form = new FormData();
form.append("file", new Blob([bytes]), path.basename(audioPath));
form.append("language", language);
form.append("response_format", responseFormat);

const headers = apiKey ? { Authorization: `Bearer ${apiKey}` } : {};
const res = await fetch(`${baseUrl}/v1/audio/transcriptions`, {
  method: "POST",
  headers,
  body: form,
});

if (!res.ok) {
  console.error(`HTTP ${res.status}:`, await res.text());
  process.exit(1);
}

if (responseFormat === "json" || responseFormat === "verbose_json") {
  const data = await res.json();
  console.log("Text:", data.text);
  if (data.metrics) {
    console.log(`Speed: ${data.metrics.speed_x_realtime}x RT (${data.duration}s audio)`);
  }
} else {
  console.log(await res.text());
}
