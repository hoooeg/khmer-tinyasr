import os
import struct
import unittest

from khmer_tinyasr import (
    KhmerTinyASR,
    KhmerTinyASRError,
    Unit,
    compute_cer,
    format_units,
)


def _read_wav_as_pcm16_16k(path: str) -> bytes:
    with open(path, "rb") as f:
        data = f.read()
    pos = 12
    fmt = ch = sr = bits = 0
    pcm = b""
    while pos + 8 <= len(data):
        cid = data[pos : pos + 4]
        sz = struct.unpack_from("<I", data, pos + 4)[0]
        pos += 8
        chunk = data[pos : pos + sz]
        if cid == b"fmt ":
            fmt, ch, sr, _, _, bits = struct.unpack_from("<HHIIHH", chunk, 0)
        elif cid == b"data":
            pcm = chunk
        pos += sz + (sz % 2)
    assert sr == 16000 and ch == 1
    if fmt == 1 and bits == 16:
        return pcm
    if fmt == 3 and bits == 32:
        n = len(pcm) // 4
        floats = struct.unpack(f"<{n}f", pcm)
        ints = [max(-32768, min(32767, int(round(x * 32767.0)))) for x in floats]
        return struct.pack(f"<{n}h", *ints)
    raise ValueError(f"unsupported WAV fmt={fmt} bits={bits}")


class TestKhmerTinyASRUnit(unittest.TestCase):
    def test_format_units_respects_join_flags(self):
        units = [
            Unit("សួស្តី", 0.0, 0.4, False),
            Unit("អ្នក", 0.4, 0.6, True),
            Unit("ទាំងអស់គ្នា", 0.6, 1.2, True),
            Unit("ស្វាគមន៍", 1.5, 2.0, False),
        ]
        self.assertEqual(format_units(units), "សួស្តីអ្នកទាំងអស់គ្នា ស្វាគមន៍")

    def test_compute_cer_normalizes_zwsp_and_punctuation(self):
        cer = compute_cer("សួស្តី\u200bអ្នកទាំងអស់គ្នា។", "សួស្តី អ្នកទាំងអស់គ្នា")
        self.assertIsNotNone(cer)
        self.assertEqual(cer.edits, 0)
        self.assertEqual(cer.cer_pct, 0.0)

    def test_url_normalization_and_invalid_subtitle_format(self):
        client = KhmerTinyASR("http://127.0.0.1:8000/v1/")
        self.assertEqual(client.base_url, "http://127.0.0.1:8000")
        with self.assertRaises(KhmerTinyASRError) as ctx:
            client.subtitles(b"1234", format="ass")
        self.assertEqual(ctx.exception.code, "invalid_format")


class TestKhmerTinyASRLive(unittest.TestCase):
    @unittest.skipUnless(
        os.environ.get("KHMER_TINYASR_TEST_URL") and os.environ.get("KHMER_TINYASR_TEST_WAV"),
        "Set KHMER_TINYASR_TEST_URL and KHMER_TINYASR_TEST_WAV to run live integration tests",
    )
    def test_live_rest_subtitles_and_realtime_ws(self):
        url = os.environ["KHMER_TINYASR_TEST_URL"]
        wav_path = os.environ["KHMER_TINYASR_TEST_WAV"]
        asr = KhmerTinyASR(url, bypass_proxy=True)

        health = asr.health()
        self.assertEqual(health.status, "ok")

        models = asr.list_models()
        self.assertTrue(any(m.id == "khmer-tinyasr-v1" for m in models))

        res = asr.transcribe(wav_path, language="km", beam=4)
        self.assertEqual(res.language, "km")
        self.assertGreater(len(res.units), 3)
        self.assertEqual(format_units(res.units), res.text)

        plain = asr.transcribe_text(wav_path, language="km")
        self.assertEqual(plain, res.text)

        srt = asr.subtitles(wav_path, format="srt", language="km")
        self.assertIn(" --> ", srt)

        vtt = asr.subtitles(wav_path, format="vtt", language="km")
        self.assertTrue(vtt.startswith("WEBVTT"))

        lid = asr.detect_language(wav_path)
        self.assertEqual(lid.detected, "km")

        # Real-time WebSocket streaming via pure-stdlib RealtimeSession
        pcm16 = _read_wav_as_pcm16_16k(wav_path)
        with asr.connect_realtime(language="km", beam=4, sample_rate=16000, format="pcm16") as ws:
            self.assertEqual(ws.ready_event["type"], "ready")
            for off in range(0, len(pcm16), 6400):
                ws.send_pcm(pcm16[off : off + 6400])
            final = ws.finish()
        self.assertGreater(len(final.text), 5)
        self.assertGreater(len(final.units), 3)


if __name__ == "__main__":
    unittest.main()
