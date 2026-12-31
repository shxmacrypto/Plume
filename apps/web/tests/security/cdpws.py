# -*- coding: utf-8 -*-
"""A minimal DevTools (CDP) client over a WebSocket, standard library only, for the security tests of Plume Web.
It talks to a TEST Plume (its own throwaway profile) whose WebView2 debug port listens on 127.0.0.1 only."""
import base64, json, os, socket, struct, time, urllib.request


def targets(port):
    with urllib.request.urlopen("http://127.0.0.1:%d/json/list" % port, timeout=5) as r:
        return [t for t in json.load(r) if t.get("type") in ("page", "webview", "other", "iframe")]


def find(port, part, exclude=None):
    for t in targets(port):
        if part in t.get("url", "") and (not exclude or exclude not in t.get("url", "")):
            return t
    return None


class Session:
    def __init__(self, ws_url, timeout=10):
        assert ws_url.startswith("ws://")
        hostport, path = ws_url[5:].split("/", 1)
        host, port = hostport.split(":")
        self.s = socket.create_connection((host, int(port)), timeout=timeout)
        key = base64.b64encode(os.urandom(16)).decode()
        req = ("GET /%s HTTP/1.1\r\nHost: %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
               "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n") % (path, hostport, key)
        self.s.sendall(req.encode())
        head = b""
        while b"\r\n\r\n" not in head:
            c = self.s.recv(1)
            if not c:
                raise IOError("websocket closed during handshake")
            head += c
        if b" 101 " not in head.split(b"\r\n")[0]:
            raise IOError("websocket refused: %r" % head[:120])
        self.buf = b""
        self.n = 0
        self.events = []

    def _recv_exact(self, n):
        while len(self.buf) < n:
            c = self.s.recv(65536)
            if not c:
                raise IOError("websocket closed")
            self.buf += c
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def _send(self, text):
        data = text.encode()
        head = bytearray([0x81])
        n = len(data)
        if n < 126:
            head.append(0x80 | n)
        elif n < 65536:
            head.append(0x80 | 126)
            head += struct.pack(">H", n)
        else:
            head.append(0x80 | 127)
            head += struct.pack(">Q", n)
        mask = os.urandom(4)
        head += mask
        self.s.sendall(bytes(head) + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def _frame(self):
        msg = b""
        while True:
            b0, b1 = self._recv_exact(2)
            n = b1 & 0x7F
            if n == 126:
                n = struct.unpack(">H", self._recv_exact(2))[0]
            elif n == 127:
                n = struct.unpack(">Q", self._recv_exact(8))[0]
            payload = self._recv_exact(n)
            op = b0 & 0x0F
            if op == 8:
                raise IOError("websocket closed by the browser")
            if op in (9, 10):
                continue
            msg += payload
            if b0 & 0x80:
                return msg.decode("utf-8", "replace")

    def call(self, method, params=None, timeout=40):
        self.n += 1
        my = self.n
        self._send(json.dumps({"id": my, "method": method, "params": params or {}}))
        end = time.time() + timeout
        self.s.settimeout(timeout)
        while time.time() < end:
            m = json.loads(self._frame())
            if m.get("id") == my:
                return m
            if "method" in m:
                self.events.append(m)
        raise TimeoutError(method)

    def eval(self, expr, timeout=40):
        r = self.call("Runtime.evaluate", {"expression": expr, "returnByValue": True, "awaitPromise": True}, timeout)
        res = r.get("result", {})
        if "exceptionDetails" in res:
            return {"__error__": res["exceptionDetails"].get("text", "") + " " + json.dumps(res.get("result", {}).get("description", ""))}
        return res.get("result", {}).get("value")

    def close(self):
        try:
            self.s.close()
        except Exception:
            pass


def session(port, part, exclude=None, wait=25):
    end = time.time() + wait
    while True:
        try:
            t = find(port, part, exclude)
        except OSError:  # (an engine that is busy leaves a question without an answer)
            if time.time() > end:
                raise
            t = None
        if t:
            return Session(t["webSocketDebuggerUrl"])
        if time.time() > end:
            raise LookupError("no target with %r; have %s" % (part, [x.get("url") for x in targets(port)]))
        time.sleep(0.4)
