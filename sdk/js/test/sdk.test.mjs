import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";

import {
  KhmerTinyASR,
  KhmerTinyASRError,
  encodeWav16k,
  floatToPcm16,
  formatUnits,
  resampleLinear,
} from "../src/index.js";

// --- Unit Tests (always run offline) ---

test("formatUnits joins Khmer syllables cleanly using join flags", () => {
  const units = [
    { text: "សួស្តី", join: false },
    { text: "អ្នក", join: true },
    { text: "ទាំង", join: true },
    { text: "អស់", join: true },
    { text: "គ្នា", join: true },
    { text: "ស្វាគមន៍", join: false },
  ];
  assert.equal(formatUnits(units), "សួស្តីអ្នកទាំងអស់គ្នា ស្វាគមន៍");
});

test("resampleLinear & floatToPcm16 & encodeWav16k produce valid 16 kHz WAV", () => {
  const f48 = new Float32Array(4800).fill(0.5); // 0.1s at 48 kHz
  const f16 = resampleLinear(f48, 48000, 16000);
  assert.equal(f16.length, 1600);
  assert.ok(Math.abs(f16[0] - 0.5) < 1e-4);

  const pcm = floatToPcm16(f16);
  assert.equal(pcm.length, 1600);
  assert.ok(pcm[0] > 16000 && pcm[0] < 16500);

  const wav = encodeWav16k(f16, 16000);
  assert.equal(wav.length, 44 + 1600 * 2);
  assert.equal(new TextDecoder().decode(wav.subarray(0, 4)), "RIFF");
  assert.equal(new TextDecoder().decode(wav.subarray(8, 12)), "WAVE");
});

test("KhmerTinyASR normalizes baseUrl and rejects invalid subtitle format", async () => {
  const client = new KhmerTinyASR({ baseUrl: "http://127.0.0.1:8000/v1/" });
  assert.equal(client.baseUrl, "http://127.0.0.1:8000");

  await assert.rejects(
    () => client.subtitles(new Uint8Array(64), "ass"),
    (err) => err instanceof KhmerTinyASRError && err.code === "invalid_format"
  );
});

// --- Live Integration Tests (run when KHMER_TINYASR_TEST_URL is provided) ---

const TEST_URL = process.env.KHMER_TINYASR_TEST_URL;
const TEST_WAV = process.env.KHMER_TINYASR_TEST_WAV;

function decodeWavToPcm16(buf) {
  const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  let pos = 12, fmt = 0, ch = 0, sr = 0, bits = 0, dataOff = 0, dataLen = 0;
  while (pos + 8 <= buf.length) {
    const id = new TextDecoder().decode(buf.subarray(pos, pos + 4));
    const sz = view.getUint32(pos + 4, true);
    pos += 8;
    if (id === "fmt ") {
      fmt = view.getUint16(pos, true);
      ch = view.getUint16(pos + 2, true);
      sr = view.getUint32(pos + 4, true);
      bits = view.getUint16(pos + 14, true);
    } else if (id === "data") {
      dataOff = pos;
      dataLen = sz;
    }
    pos += sz + (sz % 2);
  }
  assert.equal(sr, 16000);
  assert.equal(ch, 1);
  if (fmt === 1 && bits === 16) {
    return buf.subarray(dataOff, dataOff + dataLen);
  }
  if (fmt === 3 && bits === 32) {
    const count = dataLen / 4;
    const f32 = new Float32Array(count);
    for (let i = 0; i < count; i++) f32[i] = view.getFloat32(dataOff + i * 4, true);
    const i16 = floatToPcm16(f32);
    return new Uint8Array(i16.buffer, i16.byteOffset, i16.byteLength);
  }
  throw new Error(`Unsupported WAV fmt=${fmt} bits=${bits}`);
}

test("live SDK integration (health, models, transcribe, srt/vtt, detectLanguage, realtime WS)", {
  skip: !TEST_URL || !TEST_WAV,
}, async () => {
  const asr = new KhmerTinyASR({ baseUrl: TEST_URL });
  const wav = fs.readFileSync(TEST_WAV);

  const health = await asr.health();
  assert.equal(health.status, "ok");

  const models = await asr.listModels();
  assert.ok(models.some((m) => m.id === "khmer-tinyasr-v1"));

  const res = await asr.transcribe(wav, {
    language: "km",
    filename: "sample.wav",
    beam: 4,
  });
  assert.equal(res.language, "km");
  assert.ok(res.text.length > 5);
  assert.ok(res.units.length > 3);
  assert.equal(formatUnits(res.units), res.text);

  const plain = await asr.transcribeText(wav, { language: "km" });
  assert.equal(plain, res.text);

  const srt = await asr.subtitles(wav, "srt", { language: "km" });
  assert.ok(srt.includes(" --> "));

  const vtt = await asr.subtitles(wav, "vtt", { language: "km" });
  assert.ok(vtt.startsWith("WEBVTT"));

  const lid = await asr.detectLanguage(wav);
  assert.equal(lid.detected, "km");

  // Real-time WebSocket streaming via SDK
  const pcm16 = decodeWavToPcm16(wav);
  const session = asr.connectRealtime({ language: "km", beam: 4, sampleRate: 16000, format: "pcm16" });
  let partials = 0;
  let commits = 0;
  session.on("partial", () => { partials++; });
  session.on("commit", () => { commits++; });

  const ready = await session.waitReady();
  assert.equal(ready.type, "ready");
  assert.equal(ready.language, "km");

  for (let off = 0; off < pcm16.length; off += 6400) {
    session.sendPcm16(pcm16.subarray(off, Math.min(off + 6400, pcm16.length)));
  }
  const final = await session.finish();
  assert.ok(final.text.length > 5);
  assert.ok(final.units.length > 3);
  assert.ok(partials > 0 || commits > 0);
});
