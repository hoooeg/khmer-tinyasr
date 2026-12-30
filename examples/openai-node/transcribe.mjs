// Drop-in Khmer transcription using the official OpenAI Node/TypeScript SDK.
// Install: npm install openai
// Run:     node transcribe.mjs path/to/khmer.wav

import fs from "node:fs";
import OpenAI from "openai";

const audioPath = process.argv[2];
const language = process.argv[3] || "km";
if (!audioPath) {
  console.error("Usage: node transcribe.mjs <audio_file> [language=km]");
  process.exit(1);
}

const client = new OpenAI({
  baseURL: process.env.KHMER_TINYASR_URL || "http://127.0.0.1:8000/v1",
  apiKey: process.env.KHMER_TINYASR_API_KEY || "local",
});

const res = await client.audio.transcriptions.create({
  model: "khmer-tinyasr-v1",
  file: fs.createReadStream(audioPath),
  language,
  response_format: "verbose_json",
});

console.log("Language:", res.language);
console.log("Text    :", res.text);
