import { encodeWav16k, resampleLinear } from "./khmer.js";

/**
 * Browser one-call helper: captures microphone audio, resamples to 16 kHz mono PCM16,
 * and streams live over `client.connectRealtime()`.
 *
 * @param {import("./client.js").KhmerTinyASR} client
 * @param {object} [options]
 * @returns {Promise<{ session: import("./client.js").RealtimeSession, stop: () => Promise<{ text: string, units: any[], wavBlob: Blob }> }>}
 */
export async function startMicStream(client, options = {}) {
  if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
    throw new Error("startMicStream() requires a browser environment with navigator.mediaDevices.getUserMedia.");
  }

  const stream = await navigator.mediaDevices.getUserMedia({
    audio: options.audioConstraints ?? { echoCancellation: true, noiseSuppression: true },
  });

  const AudioCtx = globalThis.AudioContext || globalThis.webkitAudioContext;
  const audioCtx = new AudioCtx();
  const srcRate = audioCtx.sampleRate;
  const source = audioCtx.createMediaStreamSource(stream);
  const processor = audioCtx.createScriptProcessor(options.bufferSize ?? 4096, 1, 1);

  const session = client.connectRealtime({
    language: options.language || "km",
    beam: options.beam ?? 4,
    sampleRate: 16000,
    format: "pcm16",
    lowCpu: options.lowCpu ?? false,
    prompt: options.prompt,
    hotwords: options.hotwords,
  });

  if (options.onReady) session.on("ready", options.onReady);
  if (options.onPartial) session.on("partial", options.onPartial);
  if (options.onCommit) session.on("commit", options.onCommit);
  if (options.onReplace) session.on("replace", options.onReplace);
  if (options.onEou) session.on("eou", options.onEou);
  if (options.onError) session.on("error", options.onError);

  /** @type {Float32Array[]} */
  const recorded16k = [];
  let active = true;

  processor.onaudioprocess = (ev) => {
    if (!active) return;
    const raw = new Float32Array(ev.inputBuffer.getChannelData(0));
    const f16 = resampleLinear(raw, srcRate, 16000);
    if (options.keepAudio !== false) {
      recorded16k.push(f16);
    }
    if (options.onLevel) {
      let sum = 0;
      for (let i = 0; i < f16.length; i++) sum += f16[i] * f16[i];
      options.onLevel(Math.min(1, Math.sqrt(sum / Math.max(1, f16.length)) * 3));
    }
    session.sendFloat32(f16);
  };

  await session.waitReady();
  source.connect(processor);
  processor.connect(audioCtx.destination);

  async function stop() {
    if (!active) {
      return session.finish().then((r) => ({ ...r, wavBlob: new Blob([], { type: "audio/wav" }) }));
    }
    active = false;
    try { processor.disconnect(); } catch {}
    try { source.disconnect(); } catch {}
    for (const track of stream.getTracks()) track.stop();
    try { await audioCtx.close(); } catch {}

    const result = await session.finish();
    let total = 0;
    for (const c of recorded16k) total += c.length;
    const merged = new Float32Array(total);
    let off = 0;
    for (const c of recorded16k) {
      merged.set(c, off);
      off += c.length;
    }
    const wavBlob = new Blob([encodeWav16k(merged, 16000)], { type: "audio/wav" });
    return { ...result, wavBlob };
  }

  return { session, stop };
}
