#!/usr/bin/env python3
"""Minimal zero-dependency Chrome DevTools Protocol (CDP) CLI for HexLoom AI Agents."""
import base64
import json
import os
import socket
import struct
import sys
import urllib.request


class CDPClient:
    def __init__(self, ws_url: str):
        assert ws_url.startswith("ws://")
        rest = ws_url[5:]
        host_port, path = rest.split("/", 1)
        path = "/" + path
        host, port = host_port.split(":")
        self.sock = socket.create_connection((host, int(port)), timeout=10)
        key = base64.b64encode(os.urandom(16)).decode()
        req = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {host_port}\r\n"
            f"Upgrade: websocket\r\n"
            f"Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            f"Sec-WebSocket-Version: 13\r\n\r\n"
        )
        self.sock.sendall(req.encode())
        resp = b""
        while b"\r\n\r\n" not in resp:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise RuntimeError("WebSocket handshake closed")
            resp += chunk
        if b"101 " not in resp.split(b"\r\n", 1)[0]:
            raise RuntimeError(f"WebSocket handshake failed: {resp[:200]!r}")
        self.buf = resp.split(b"\r\n\r\n", 1)[1]
        self.next_id = 1

    def _recv_exact(self, n: int) -> bytes:
        while len(self.buf) < n:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise RuntimeError("WebSocket EOF")
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def _send_text(self, text: str):
        payload = text.encode("utf-8")
        mask = os.urandom(4)
        header = bytearray([0x81])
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
        self.sock.sendall(bytes(header) + masked)

    def _recv_message(self) -> str:
        """Read a complete RFC 6455 text message, reassembling fragmented frames."""
        fragments = bytearray()
        in_text = False
        while True:
            b1, b2 = self._recv_exact(2)
            fin = (b1 & 0x80) != 0
            opcode = b1 & 0x0F
            masked = (b2 & 0x80) != 0
            length = b2 & 0x7F
            if length == 126:
                length = struct.unpack("!H", self._recv_exact(2))[0]
            elif length == 127:
                length = struct.unpack("!Q", self._recv_exact(8))[0]
            mask_key = self._recv_exact(4) if masked else None
            data = self._recv_exact(length)
            if mask_key:
                data = bytes(b ^ mask_key[i & 3] for i, b in enumerate(data))

            if opcode == 9:  # Ping -> Pong (RFC 6455: echo payload with fresh random mask)
                pong_payload = data[:125]
                pong_mask = os.urandom(4)
                masked_pong = bytes(b ^ pong_mask[i & 3] for i, b in enumerate(pong_payload))
                self.sock.sendall(bytes([0x8A, 0x80 | len(pong_payload)]) + pong_mask + masked_pong)
                continue
            elif opcode == 10:  # Pong
                continue
            elif opcode == 8:  # Close
                raise RuntimeError("WebSocket closed by remote")
            elif opcode == 1:  # Text start
                fragments = bytearray(data)
                in_text = True
                if fin:
                    return fragments.decode("utf-8", errors="replace")
            elif opcode == 0 and in_text:  # Continuation
                fragments.extend(data)
                if fin:
                    return fragments.decode("utf-8", errors="replace")

    def call(self, method: str, params: dict | None = None) -> dict:
        msg_id = self.next_id
        self.next_id += 1
        self._send_text(json.dumps({"id": msg_id, "method": method, "params": params or {}}))
        while True:
            msg = json.loads(self._recv_message())
            if msg.get("id") == msg_id:
                if "error" in msg:
                    raise RuntimeError(f"CDP error: {msg['error']}")
                return msg.get("result", {})

    def close(self):
        self.sock.close()


def get_main_page_ws(port: int | None = None) -> str:
    port = port or int(os.environ.get("HEXLOOM_CDP_PORT", "9222"))
    with urllib.request.urlopen(f"http://127.0.0.1:{port}/json", timeout=3) as r:
        targets = json.loads(r.read().decode())
    for t in targets:
        url = t.get("url", "")
        if t.get("type") == "page" and "127.0.0.1:" in url and url.endswith("/index.html"):
            return t["webSocketDebuggerUrl"]
    raise RuntimeError(f"No League Client index.html page found on 127.0.0.1:{port}")


def main():
    args = sys.argv[1:]
    port = None
    if len(args) >= 2 and args[0] == "--port":
        port = int(args[1])
        args = args[2:]

    if not args:
        print("Usage: cdp.py [--port 9222] eval <js> | screenshot <out.png> | inspect-dom | reload | restart-ux")
        sys.exit(1)

    cmd = args[0]
    cdp = CDPClient(get_main_page_ws(port))
    try:
        if cmd == "eval":
            if len(args) < 2:
                print("Usage: cdp.py [--port 9222] eval <js>", file=sys.stderr)
                sys.exit(2)
            expr = args[1]
            # Auto-wrap expressions containing top-level `await`
            if "await " in expr and not expr.lstrip().startswith("(async"):
                expr = f"(async () => ({{ value: ({expr}) }}))().then(x => x.value)"
            res = cdp.call(
                "Runtime.evaluate",
                {"expression": expr, "awaitPromise": True, "returnByValue": True},
            )
            if "exceptionDetails" in res:
                print(json.dumps(res["exceptionDetails"], indent=2, ensure_ascii=False), file=sys.stderr)
                sys.exit(2)
            val = res.get("result", {}).get("value")
            print(json.dumps(val, indent=2, ensure_ascii=False) if not isinstance(val, str) else val)
        elif cmd == "screenshot":
            if len(args) < 2:
                print("Usage: cdp.py [--port 9222] screenshot <out.png>", file=sys.stderr)
                sys.exit(2)
            out_path = args[1]
            res = cdp.call("Page.captureScreenshot", {"format": "png"})
            with open(out_path, "wb") as f:
                f.write(base64.b64decode(res["data"]))
            print(f"Saved screenshot -> {out_path}")
        elif cmd == "reload":
            cdp.call("Page.reload", {"ignoreCache": True})
            print("Reloaded main LCU page (ignoreCache=true)")
        elif cmd == "restart-ux":
            res = cdp.call(
                "Runtime.evaluate",
                {
                    "expression": "fetch('/riotclient/kill-and-restart-ux', { method: 'POST' }).then(r => r.status)",
                    "awaitPromise": True,
                    "returnByValue": True,
                },
            )
            if "exceptionDetails" in res:
                print(json.dumps(res["exceptionDetails"], indent=2, ensure_ascii=False), file=sys.stderr)
                sys.exit(2)
            status = res.get("result", {}).get("value")
            if not isinstance(status, int) or not (200 <= status < 300):
                print(f"restart-ux failed with HTTP status: {status}", file=sys.stderr)
                sys.exit(2)
            print("restart-ux status:", status)
        elif cmd == "inspect-dom":
            js = r"""
            (async () => {
              const manifest = window.HexLoom ? await window.HexLoom.manifest() : null;
              const root = document.querySelector('#rcp-fe-viewport-root') || document.body;
              const summary = [...root.children].slice(0, 20).map(el => ({
                tag: el.tagName.toLowerCase(),
                id: el.id || undefined,
                cls: typeof el.className === 'string' ? el.className.slice(0, 80) : undefined,
                rect: (() => { const r = el.getBoundingClientRect(); return [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)]; })()
              }));
              const activeScreens = [...document.querySelectorAll('.screen-root[data-screen-name]')].map(s => ({
                name: s.getAttribute('data-screen-name'),
                visible: getComputedStyle(s).display !== 'none'
              }));
              return {
                hexloomVersion: window.HexLoom?.version ?? null,
                manifest,
                viewport: [window.innerWidth, window.innerHeight],
                activeScreens,
                topElements: summary
              };
            })()
            """
            res = cdp.call(
                "Runtime.evaluate",
                {"expression": js, "awaitPromise": True, "returnByValue": True},
            )
            if "exceptionDetails" in res:
                print(json.dumps(res["exceptionDetails"], indent=2, ensure_ascii=False), file=sys.stderr)
                sys.exit(2)
            print(json.dumps(res.get("result", {}).get("value"), indent=2, ensure_ascii=False))
        else:
            print(f"Unknown command: {cmd}")
            sys.exit(1)
    finally:
        cdp.close()


if __name__ == "__main__":
    main()
