/**
 * Khmer text reconstruction and 16 kHz mono audio utilities.
 */

/**
 * Reconstruct clean Khmer (or mixed English) text from timed units respecting `join`.
 * @param {Array<{ text: string, join: boolean }>} units
 * @returns {string}
 */
export function formatUnits(units) {
  let out = "";
  if (!Array.isArray(units)) return out;
  for (let i = 0; i < units.length; i++) {
    const u = units[i];
    if (i > 0 && !u.join && !out.endsWith("\n") && out.length > 0) {
      out += " ";
    }
    out += u.text;
  }
  return out;
}

/**
 * Linearly resample a mono Float32Array to `dstRate` (default 16000 Hz).
 * @param {Float32Array} input
 * @param {number} srcRate
 * @param {number} [dstRate=16000]
 * @returns {Float32Array}
 */
export function resampleLinear(input, srcRate, dstRate = 16000) {
  if (!input.length || srcRate === dstRate) {
    return input;
  }
  const ratio = srcRate / dstRate;
  const outLen = Math.round(input.length / ratio);
  const out = new Float32Array(outLen);
  for (let i = 0; i < outLen; i++) {
    const pos = i * ratio;
    const idx = Math.floor(pos);
    const frac = pos - idx;
    const a = input[idx] || 0;
    const b = input[idx + 1] ?? a;
    out[i] = a + (b - a) * frac;
  }
  return out;
}

/**
 * Convert Float32 PCM samples in [-1, 1] to signed 16-bit little-endian Int16Array.
 * @param {Float32Array} samples
 * @returns {Int16Array}
 */
export function floatToPcm16(samples) {
  const out = new Int16Array(samples.length);
  for (let i = 0; i < samples.length; i++) {
    const s = Math.max(-1, Math.min(1, samples[i]));
    out[i] = s < 0 ? s * 0x8000 : s * 0x7fff;
  }
  return out;
}

/**
 * Encode mono Float32 PCM samples into a standard PCM16 RIFF/WAVE Uint8Array.
 * @param {Float32Array} samples
 * @param {number} [sampleRate=16000]
 * @returns {Uint8Array}
 */
export function encodeWav16k(samples, sampleRate = 16000) {
  const buf = new ArrayBuffer(44 + samples.length * 2);
  const view = new DataView(buf);
  const writeStr = (off, s) => {
    for (let i = 0; i < s.length; i++) view.setUint8(off + i, s.charCodeAt(i));
  };
  writeStr(0, "RIFF");
  view.setUint32(4, 36 + samples.length * 2, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, "data");
  view.setUint32(40, samples.length * 2, true);

  let off = 44;
  for (let i = 0; i < samples.length; i++) {
    const s = Math.max(-1, Math.min(1, samples[i]));
    view.setInt16(off, s < 0 ? s * 0x8000 : s * 0x7fff, true);
    off += 2;
  }
  return new Uint8Array(buf);
}
