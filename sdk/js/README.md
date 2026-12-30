# `khmer-tinyasr` — TypeScript / JavaScript SDK

Zero-dependency universal client for **[Khmer TinyASR](https://github.com/hoooeg/khmer-tinyasr)** — works in **Browsers**, **Node.js 18+**, **Bun**, and **Deno** with full TypeScript types included.

- **Zero runtime dependencies** (uses native `fetch`, `FormData`, `Blob`, and `WebSocket`)
- **Typed REST API:** `transcribe()`, `transcribeText()`, `subtitles("srt" | "vtt")`, `detectLanguage()`, `health()`, `listModels()`
- **Real-Time WebSocket Streaming:** `connectRealtime()` with typed `partial`, `commit`, `eou`, and `done` events
- **One-call Browser Mic Helper:** `startMicStream(client, { onPartial, onCommit })`
- **Khmer Audio Utilities:** `formatUnits()`, `resampleLinear()`, `floatToPcm16()`, `encodeWav16k()`

---

## Install / Import

From this repository (or once published to npm):

```js
import { KhmerTinyASR, startMicStream, formatUnits } from "./sdk/js/src/index.js";
```

---

## Quickstart (Node.js)

```ts
import fs from "node:fs";
import { KhmerTinyASR } from "khmer-tinyasr";

const asr = new KhmerTinyASR({
  baseUrl: "http://127.0.0.1:8000",
  // apiKey: process.env.KHMER_TINYASR_API_KEY, // optional
});

const audio = fs.readFileSync("khmer.wav");

// 1. Full structured transcription with Khmer syllable timestamps
const res = await asr.transcribe(audio, {
  language: "km",
  beam: 4,
  filename: "khmer.wav",
  hotwords: ["ភ្នំពេញ"],
});
console.log(res.text);
console.log(res.units); // [{ text, start, end, join }, ...]

// 2. Khmer Subtitles (.srt or .vtt)
const srt = await asr.subtitles(audio, "srt", { language: "km" });
fs.writeFileSync("khmer.srt", srt, "utf8");

// 3. Language Detection (km vs en)
const lid = await asr.detectLanguage(audio);
console.log(lid.detected, lid.probability);
```

---

## Live Microphone Dictation (Browser)

```ts
import { KhmerTinyASR, startMicStream } from "khmer-tinyasr";

const asr = new KhmerTinyASR({ baseUrl: "http://127.0.0.1:8000" });

const mic = await startMicStream(asr, {
  language: "km",
  beam: 4,
  onPartial: (ev) => console.log("LIVE:", ev.open_text, ev.tail_text),
  onCommit: (ev) => console.log("FINAL:", ev.text),
  onEou: (ev) => console.log("End-of-turn p =", ev.p),
  onLevel: (level) => {
    /* 0..1 RMS level for a mic meter */
  },
});

// Later, when user clicks Stop:
const { text, units, wavBlob } = await mic.stop();
console.log("Complete Khmer transcript:", text);
```

---

## Real-Time WebSocket Streaming (Node.js / Custom Audio Source)

```ts
import { KhmerTinyASR } from "khmer-tinyasr";

const asr = new KhmerTinyASR({ baseUrl: "http://127.0.0.1:8000" });
const session = asr.connectRealtime({ language: "km", beam: 4, sampleRate: 16000, format: "pcm16" });

session.on("partial", (ev) => console.log("LIVE:", ev.open_text, ev.tail_text));
session.on("commit", (ev) => console.log("COMMIT:", ev.text));

await session.waitReady();
// Stream Int16Array or Float32Array chunks:
// session.sendPcm16(pcm16Chunk);
const final = await session.finish();
console.log("DONE:", final.text);
```

---

## Running Tests

```bash
# Unit tests (no server required)
npm test

# Unit + live integration tests against a running Khmer TinyASR server
KHMER_TINYASR_TEST_URL=http://127.0.0.1:8000 KHMER_TINYASR_TEST_WAV=path/to/khmer.wav npm test
```
