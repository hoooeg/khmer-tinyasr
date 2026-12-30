from __future__ import annotations

import base64
import json
import os
import socket
import ssl
import struct
from typing import Any, Iterator, Optional
from urllib.parse import urlparse

from .khmer import format_units
from .types import KhmerTinyASRError, RealtimeResult, Unit


class RealtimeSession:
    """Zero-dependency RFC 6455 WebSocket client for Khmer TinyASR `WS /v1/realtime`.

    Supports both `ws://` and `wss://`, streaming binary PCM16 or float32 frames,
    and iterating live JSON events (`partial`, `commit`, `eou`, `done`).
    """

    def __init__(
        self,
        ws_url: str,
        *,
        api_key: str = "",
        timeout: float = 30.0,
    ) -> None:
        parsed = urlparse(ws_url)
        if parsed.scheme not in ("ws", "wss"):
            raise ValueError(f"Unsupported WebSocket URL scheme: {parsed.scheme}")
        host = parsed.hostname or "127.0.0.1"
        port = parsed.port or (443 if parsed.scheme == "wss" else 80)
        path = parsed.path or "/"
        if parsed.query:
            path = f"{path}?{parsed.query}"

        raw_sock = socket.create_connection((host, port), timeout=timeout)
        if parsed.scheme == "wss":
            ctx = ssl.create_default_context()
            self._sock: socket.socket = ctx.wrap_socket(raw_sock, server_hostname=host)
        else:
            self._sock = raw_sock

        self._buf = bytearray()
        self._closed = False
        self._committed_units: list[Unit] = []
        self.ready_event: Optional[dict[str, Any]] = None

        ws_key = base64.b64encode(os.urandom(16)).decode("ascii")
        headers = [
            f"GET {path} HTTP/1.1",
            f"Host: {host}:{port}",
            "Upgrade: websocket",
            "Connection: Upgrade",
            f"Sec-WebSocket-Key: {ws_key}",
            "Sec-WebSocket-Version: 13",
        ]
        if api_key:
            headers.append(f"Authorization: Bearer {api_key}")
        handshake = ("\r\n".join(headers) + "\r\n\r\n").encode("ascii")
        self._sock.sendall(handshake)

        resp = bytearray()
        while b"\r\n\r\n" not in resp:
            chunk = self._sock.recv(4096)
            if not chunk:
                self.close()
                raise KhmerTinyASRError("WebSocket closed during handshake", 0, "ws_handshake_closed")
            resp.extend(chunk)

        sep = resp.index(b"\r\n\r\n")
        header_part = bytes(resp[:sep])
        self._buf.extend(resp[sep + 4 :])

        status_line = header_part.split(b"\r\n", 1)[0].decode("ascii", errors="replace")
        parts = status_line.split(" ", 2)
        status_code = int(parts[1]) if len(parts) >= 2 and parts[1].isdigit() else 0
        if status_code != 101:
            self.close()
            raise KhmerTinyASRError(
                f"WebSocket handshake failed: {status_line}",
                status=status_code,
                code="ws_handshake_failed",
            )

        # Read initial `ready` handshake event from server
        ev = self.recv_event()
        if ev is None:
            raise KhmerTinyASRError("Server closed before sending ready event", 0, "ws_closed")
        if ev.get("type") == "error":
            raise KhmerTinyASRError(str(ev.get("message", "WebSocket error")), 400, "ws_error")
        self.ready_event = ev

    def __enter__(self) -> "RealtimeSession":
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()

    def _send_frame(self, opcode: int, payload: bytes) -> None:
        if self._closed:
            return
        mask = os.urandom(4)
        header = bytearray([0x80 | opcode])
        n = len(payload)
        if n < 126:
            header.append(0x80 | n)
        elif n < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", n))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", n))
        header.extend(mask)
        masked = bytes(b ^ mask[i & 3] for i, b in enumerate(payload))
        self._sock.sendall(bytes(header) + masked)

    def send_pcm(self, data: bytes | bytearray | memoryview) -> None:
        """Send raw binary PCM audio chunk (`pcm16` or `f32`, matching session format)."""
        self._send_frame(0x2, bytes(data))

    def ping(self) -> None:
        self._send_frame(0x1, b'{"type":"ping"}')

    def send_finish(self) -> None:
        """Tell the server no more audio will follow so it flushes the final turn."""
        self._send_frame(0x1, b'{"type":"finish"}')

    def _read_exact(self, n: int) -> bytes:
        while len(self._buf) < n:
            chunk = self._sock.recv(4096)
            if not chunk:
                raise EOFError("WebSocket closed")
            self._buf.extend(chunk)
        out = bytes(self._buf[:n])
        del self._buf[:n]
        return out

    def recv_event(self) -> Optional[dict[str, Any]]:
        """Read the next JSON server event, properly reassembling fragmented RFC 6455 frames."""
        frag_opcode: Optional[int] = None
        frag_buf = bytearray()

        while True:
            try:
                b1, b2 = self._read_exact(2)
            except EOFError:
                self._closed = True
                return None

            fin = bool(b1 & 0x80)
            opcode = b1 & 0x0F
            masked = bool(b2 & 0x80)
            length = b2 & 0x7F
            if length == 126:
                length = struct.unpack("!H", self._read_exact(2))[0]
            elif length == 127:
                length = struct.unpack("!Q", self._read_exact(8))[0]
            mask_key = self._read_exact(4) if masked else None
            payload = self._read_exact(length)
            if mask_key:
                payload = bytes(b ^ mask_key[i & 3] for i, b in enumerate(payload))

            # RFC 6455: control frames (0x8..0xA) may be interleaved between fragments
            if opcode == 0x8:  # Close frame
                self._closed = True
                return None
            if opcode == 0x9:  # Ping -> Pong
                self._send_frame(0xA, payload)
                continue
            if opcode == 0xA:  # Pong
                continue

            if opcode == 0x1:  # Text frame (new message)
                if fin:
                    raw_text = payload
                else:
                    frag_opcode = 0x1
                    frag_buf = bytearray(payload)
                    continue
            elif opcode == 0x0:  # Continuation frame
                if frag_opcode == 0x1:
                    frag_buf.extend(payload)
                    if not fin:
                        continue
                    raw_text = bytes(frag_buf)
                    frag_opcode = None
                    frag_buf.clear()
                else:
                    if fin:
                        frag_opcode = None
                    continue
            elif opcode == 0x2:  # Binary frame from server (ignored)
                frag_opcode = None if fin else 0x2
                continue
            else:
                continue

            ev = json.loads(raw_text.decode("utf-8"))
            ev_type = ev.get("type")
            if ev_type == "commit":
                self._committed_units.extend(Unit.from_dict(w) for w in ev.get("words", []))
            elif ev_type == "replace":
                self._committed_units = [Unit.from_dict(w) for w in ev.get("words", [])]
            return ev

    def iter_events(self) -> Iterator[dict[str, Any]]:
        """Yield server events until `done` or connection close."""
        while True:
            ev = self.recv_event()
            if ev is None:
                break
            yield ev
            if ev.get("type") == "done":
                break

    def finish(self) -> RealtimeResult:
        """Send `finish`, drain remaining events, and return the final committed Khmer result."""
        self.send_finish()
        for ev in self.iter_events():
            if ev.get("type") == "error":
                raise KhmerTinyASRError(str(ev.get("message", "WebSocket error")), 400, "ws_error")
        self.close()
        return RealtimeResult(
            text=format_units(self._committed_units),
            units=list(self._committed_units),
        )

    def close(self) -> None:
        if not self._closed:
            self._closed = True
            try:
                self._sock.close()
            except OSError:
                pass
