"""Sharing against a small server of this file on 127.0.0.1 (never the real one): the first explanation, sending, the link,
erasing, each refusal, and what leaves the PC. `--real http://127.0.0.1:8797`: the Worker of share-server run on this PC."""
import http.server, json, os, sys, threading, time
from ctl import App, check, end, forget_registry

seen, answer = [], {"status": {"open": True, "max_photo": 10 << 20, "max_video": 50 << 20}, "refuse": None, "slow": 0, "url": None}


class Server(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def say(self, code, v):
        b = json.dumps(v).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def take(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = b""
        while len(body) < n:
            piece = self.rfile.read(min(65536, n - len(body)))
            if not piece:
                break
            body += piece
            if answer["slow"]:
                time.sleep(answer["slow"])
        seen.append((self.command, self.path, dict(self.headers), body))

    def do_GET(self):
        self.take()
        self.say(200, answer["status"])

    def do_POST(self):
        self.take()
        if answer["refuse"]:
            return self.say(*answer["refuse"])
        base = "http://127.0.0.1:%d" % self.server.server_port
        self.say(201, {"id": "aB3dE5fG7hJ9", "url": answer["url"] or base + "/aB3dE5fG7hJ9", "delete": "0123456789abcdef" * 2, "expires": int(time.time()) + 7 * 86400})

    def do_PUT(self):
        self.take()
        self.say(200, {})

    def do_DELETE(self):
        self.take()
        self.say(200, {})


real = sys.argv[sys.argv.index("--real") + 1] if "--real" in sys.argv else None
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=srv.serve_forever, daemon=True).start()
base = real or "http://127.0.0.1:%d" % srv.server_port
forget_registry()
a = App(env={"PLUME_SNAP_SHARE": base})
try:
    def share(area=((5180, 5140), (5940, 5600))):
        # (the words of the one before must not be taken for those of this one)
        for w in a.windows("card"):
            a("with", hwnd=w["hwnd"], vk=0x1B)
        a.until(lambda: not a("card"), 3)
        a.freeze()
        a.drag(*area)
        a("stage_key", vk=ord("D"), ctrl=True)
        return a.until(lambda: a("card"), 10)

    # (the question of the first start, then the offer to start with Windows)
    a("card_press", i=a.until(lambda: a("card"))["buttons"].index("Use Win+Alt+S"))
    time.sleep(0.5)
    if a("card"):
        a("card_press", i=0)
        a.until(lambda: not a("card"), 3)

    c = share()
    check("the first time, one clear screen and nothing sent", c and "Share it" in c["buttons"] and "7 days" in c["words"] and not seen, (c, len(seen)))
    a.shot("share-first", "card")
    a("card_press", i=c["buttons"].index("Share it"))
    c = a.until(lambda: (lambda c: c if c and "7 days" in c["title"] else None)(a("card")), 20)
    check("the link is copied, for 7 days", c and "copied" in c["title"].lower() and base in str(a("copied")), (c, a("card"), a("copied")))
    a.shot("share-done", "card")
    if not real:
        ways = [(m, p) for m, p, _, _ in seen]
        check("the limits are read, then one sending", ways == [("GET", "/api/status"), ("POST", "/api/upload")], ways)
        head = {k.lower(): v for k, v in seen[1][2].items()}
        body = seen[1][3]
        check("the headers of the contract", head.get("content-type") == "image/png" and head.get("x-plume-snap") == "1" and head.get("x-size") == "760x460", head)
        kinds, at = [], 8
        while at < len(body):
            kinds.append(body[at + 4:at + 8].decode())
            at += 12 + int.from_bytes(body[at:at + 4], "big")
        check("only pixels are sent", set(kinds) <= {"IHDR", "IDAT", "IEND", "sRGB", "gAMA", "pHYs"}, kinds)
    h = a("state")["history"][0]
    check("the history keeps the link, its end and a sealed key", h.get("link", "").startswith(base) and h.get("link_end", 0) > time.time() and h.get("link_key") and "0123456789abcdef" not in json.dumps(h), h)
    c = share()
    check("no more questions", c and "Share it" not in c["buttons"], c)
    c = a.until(lambda: (lambda c: c if c and "Erase it" in c["buttons"] else None)(a("card")), 20)
    a("card_press", i=c["buttons"].index("Erase it"))
    check("erased from the server and from the history", a.until(lambda: not a("state")["history"][0].get("link"), 10) and (real or seen[-1][0] == "DELETE"), a("card"))
    if not real:
        check("with its key", {k.lower(): v for k, v in seen[-1][2].items()}.get("authorization") == "Bearer " + "0123456789abcdef" * 2)

        # ---- every refusal has its words ----
        words = {}
        for code, why in ((400, "type"), (429, "rate"), (507, "full"), (503, "closed"), (410, "gone"), (401, "auth"), (400, "bad"), (500, "???")):
            answer["refuse"] = (code, {"error": why})
            share()
            c = a.until(lambda: (lambda c: c if c and c["bad"] else None)(a("card")), 15)
            words[why] = c and c["words"]
        check("each refusal of the server has a sentence", all(words.values()) and len(set(words.values())) >= 6, words)
        answer["refuse"] = None
        answer["status"]["open"] = False
        n = len(seen); share()
        c = a.until(lambda: (lambda c: c if c and c["bad"] else None)(a("card")), 15)
        check("a closed server: nothing is sent", c and [x[0] for x in seen[n:]] == ["GET"], (c, len(seen) - n))
        answer["status"]["open"] = True
        answer["url"] = "https://elsewhere.example/aB3dE5fG7hJ9"
        share()
        c = a.until(lambda: (lambda c: c if c and c["bad"] else None)(a("card")), 15)
        check("a link on another address is refused", c and not a("state")["history"][0].get("link"), c)
        answer["url"] = None

        # ---- too large ----
        answer["status"]["max_photo"] = 9000
        share()
        c = a.until(lambda: (lambda c: c if c and c["bad"] else None)(a("card")), 15)
        check("too large: its size, the limit, a lighter version", c and "9" in c["words"] and any("lighter" in b for b in c["buttons"]), c)
        a.shot("share-too-large", "card")
        answer["status"]["max_photo"] = 60000
        n = len(seen)
        a("card_press", i=[i for i, b in enumerate(c["buttons"]) if "lighter" in b][0])
        c = a.until(lambda: (lambda c: c if c and ("7 days" in c["title"] or c["bad"]) else None)(a("card")), 15)
        up = [x for x in seen[n:] if x[0] == "POST"]
        check("the lighter one goes, as a JPEG under the limit", up and {k.lower(): v for k, v in up[0][2].items()}["content-type"] == "image/jpeg" and len(up[0][3]) <= 60000, (c, up and len(up[0][3])))
        answer["status"]["max_photo"] = 10 << 20

        # ---- cancelled ----
        answer["slow"] = 0.3
        share(((5000, 5000), (6919, 6079)))
        c = a.until(lambda: (lambda c: c if c and c["progress"] is not None else None)(a("card")), 5)
        a.shot("share-going", "card")
        if c:
            a("card_press", i=c["buttons"].index("Cancel"))
        time.sleep(2.5)
        c = a("card")
        check("cancelled: no link", not a("state")["history"][0].get("link") and not (c and "7 days" in c["title"]), c)
        answer["slow"] = 0

    # ---- a video ----
    n = len(seen)
    a.freeze("--record"); a.drag((5200, 5200), (5842, 5562)); a("press", id="Start")
    a.until(lambda: (a("state")["recording"] or {}).get("secs", 0) >= 2, 20)
    a("ask", args=["--stop"])
    c = a.until(lambda: (lambda c: c if c and "Share" in c["buttons"] else None)(a("card")), 40)
    if check("the end of a recording offers Share", bool(c), a("card")):
        a("card_press", i=c["buttons"].index("Share"))
        c = a.until(lambda: (lambda c: c if c and ("7 days" in c["title"] or c["bad"]) else None)(a("card")), 40)
        check("a video is shared", c and "7 days" in c["title"], c)
        if not real:
            up = [x for x in seen[n:] if x[0] == "POST"][0]
            head = {k.lower(): v for k, v in up[2].items()}
            check("as MP4 with its size, its length, its index first", head.get("content-type") == "video/mp4" and head.get("x-size") == "642x362" and float(head.get("x-duration", 0)) >= 2
                  and up[3].index(b"moov") < up[3].index(b"mdat"), head)
            a.until(lambda: any(x[0] == "PUT" for x in seen[n:]), 5)
            put = [x for x in seen[n:] if x[0] == "PUT"]
            check("then its first picture, a JPEG", put and put[0][3][:2] == b"\xff\xd8" and len(put[0][3]) < 1 << 20 and put[0][1].endswith("/poster"), put and put[0][1])
    a("set", key="share", value=False)
    a.freeze(); a.drag((5180, 5140), (5940, 5600))
    check("the setting takes Share away", "Share" not in a("stage")["buttons"])
    a("stage_key", vk=0x1B)
finally:
    a.close()
    a.clean()
    forget_registry()
end()
