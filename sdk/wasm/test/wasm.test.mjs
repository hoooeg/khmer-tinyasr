import assert from "node:assert/strict";
import test from "node:test";
import zlib from "node:zlib";

import {
  DEFAULT_URLS,
  KhmerTinyASRElement,
  KhmerWasmEngine,
  WORKER_SOURCE,
  formatKhmerWords,
  formatSrt,
  gunzipIfNeeded,
} from "../src/index.js";

test("WORKER_SOURCE parses as valid JavaScript syntax", () => {
  // Throws SyntaxError if worker script has any syntax issue
  const fn = new Function(WORKER_SOURCE);
  assert.equal(typeof fn, "function");
  assert.ok(WORKER_SOURCE.includes("tinyasr_load"));
  assert.ok(WORKER_SOURCE.includes("tinyasr_session_push"));
  assert.ok(WORKER_SOURCE.includes("tinyasr_file_next"));
});

test("DEFAULT_URLS point to pinned tinyasr.wasm and en-km.tzf.gz", () => {
  assert.ok(DEFAULT_URLS.wasm.endsWith("/web/tinyasr.wasm"));
  assert.ok(DEFAULT_URLS.model.endsWith("/models/en-km.tzf.gz"));
  assert.ok(DEFAULT_URLS.vad.endsWith("/models/silero_vad.onnx.gz"));
});

test("gunzipIfNeeded unpacks gzipped buffers and passes plain buffers through", async () => {
  const plain = new TextEncoder().encode("khmer-tinyasr-wasm-test").buffer;
  const same = await gunzipIfNeeded(plain);
  assert.equal(new TextDecoder().decode(same), "khmer-tinyasr-wasm-test");

  const gz = zlib.gzipSync(Buffer.from("សួស្តីភាសាខ្មែរ", "utf8"));
  const gzBuf = gz.buffer.slice(gz.byteOffset, gz.byteOffset + gz.byteLength);
  const unpacked = await gunzipIfNeeded(gzBuf);
  assert.equal(new TextDecoder().decode(unpacked), "សួស្តីភាសាខ្មែរ");
});

test("formatKhmerWords and formatSrt keep Khmer clauses intact", () => {
  const units = [
    { text: "សួស្តី", start: 0.2, end: 0.6, join: false },
    { text: "អ្នក", start: 0.65, end: 0.9, join: true },
    { text: "ទាំងអស់គ្នា។", start: 0.95, end: 1.6, join: true },
  ];
  assert.equal(formatKhmerWords(units), "សួស្តីអ្នកទាំងអស់គ្នា។");
  const srt = formatSrt(units);
  assert.ok(srt.includes("1\n00:00:00,200 --> 00:00:01,600\nសួស្តីអ្នកទាំងអស់គ្នា។"));
});

test("SSR-safe exports instantiate KhmerWasmEngine without DOM", () => {
  assert.equal(typeof KhmerTinyASRElement, "function");
  const engine = new KhmerWasmEngine({ modelUrl: "/custom/en-km.tzf.gz" });
  assert.equal(engine.modelUrl, "/custom/en-km.tzf.gz");
  assert.equal(engine.ready, false);
});
