import json
import os
import struct
import unittest

from khmer_tinyasr import (
    KhmerTinyASR,
    KhmerTinyASRError,
    RealtimeSession,
    Unit,
    compute_cer,
    format_srt,
    format_units,
    format_vtt,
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
        srt = format_srt(units)
        vtt = format_vtt(units)
        self.assertIn("1\n00:00:00,000 --> 00:00:02,000\nសួស្តីអ្នកទាំងអស់គ្នា ស្វាគមន៍", srt)
        self.assertTrue(vtt.startswith("WEBVTT\n\n"))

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

    def test_realtime_reassembles_fragmented_ws_frames_with_interleaved_ping(self):
        def make_server_frame(fin: bool, opcode: int, payload: bytes) -> bytes:
            b1 = (0x80 if fin else 0x00) | opcode
            n = len(payload)
            if n < 126:
                hdr = bytes([b1, n])
            else:
                hdr = bytes([b1, 126]) + struct.pack("!H", n)
            return hdr + payload

        payload = json.dumps(
            {
                "type": "commit",
                "text": "សួស្តីអ្នកទាំងអស់គ្នា",
                "words": [{"text": "សួស្តី", "start": 0.1, "end": 0.5, "join": False}],
            },
            ensure_ascii=False,
        ).encode("utf-8")

        p1, p2, p3 = payload[:15], payload[15:40], payload[40:]
        wire = (
            make_server_frame(False, 0x1, p1)
            + make_server_frame(True, 0x9, b"hb")  # Interleaved Ping frame mid-message
            + make_server_frame(False, 0x0, p2)
            + make_server_frame(True, 0x0, p3)
        )

        sent_frames: list[bytes] = []

        class FakeSock:
            def sendall(self, data: bytes) -> None:
                sent_frames.append(data)

            def recv(self, n: int) -> bytes:
                return b""

            def close(self) -> None:
                pass

        sess = object.__new__(RealtimeSession)
        sess._sock = FakeSock()
        sess._buf = bytearray(wire)
        sess._closed = False
        sess._committed_units = []
        sess.ready_event = None

        ev = sess.recv_event()
        self.assertIsNotNone(ev)
        self.assertEqual(ev["type"], "commit")
        self.assertEqual(ev["text"], "សួស្តីអ្នកទាំងអស់គ្នា")
        self.assertEqual(len(sess._committed_units), 1)
        # Verify Pong (0x8A) was sent in reply to interleaved Ping
        self.assertEqual(len(sent_frames), 1)
        self.assertEqual(sent_frames[0][0], 0x8A)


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
