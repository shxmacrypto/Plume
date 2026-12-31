"""Recording, seen running on made-up screens and with made-up sound: start, pause, stop, the file itself (read back with
ffprobe when it is there), throwing away, both ways of writing, and a PC that stops in the middle."""
import json, os, re, shutil, struct, subprocess, sys, time
from ctl import App, check, end, forget_registry


def boxes(path):
    out, at, n = [], 0, os.path.getsize(path)
    with open(path, "rb") as f:
        while at + 8 <= n:
            f.seek(at)
            size, kind = struct.unpack(">I4s", f.read(8))
            if size == 1:
                size = struct.unpack(">Q", f.read(8))[0]
            out.append(kind.decode("latin1"))
            if size < 8:
                break
            at += size
    return out


def probe(path):
    if not shutil.which("ffprobe"):
        return None
    r = subprocess.run(["ffprobe", "-v", "error", "-count_frames", "-show_streams", "-show_format", "-of", "json", path], capture_output=True, text=True)
    return json.loads(r.stdout or "{}"), r.stderr


def button(a, i):
    """Pause, stop, throw away: counted from the right, for the bar has the scale of the real screen that is the nearest."""
    bar = a.windows("record")[1]
    x, y, w, h = bar["rect"]
    a("with", hwnd=bar["hwnd"], do="click", x=x + w - (106 - 38 * i) * bar["scale"], y=y + h / 2)


def record(a, area, secs, sound=False, pause=0.0):
    a("set", key="sound", value=sound)
    a("set", key="mic", value=sound)
    a.freeze("--record")
    a.drag(*area)
    st = a("stage")
    check("the options of the recording are under the area", all(b in st["buttons"] for b in ("Sound", "Mic", "Pointer", "Start")), st["buttons"])
    a.shot("record-options", "over", 0)
    a("press", id="Start")
    if not check("it records, with a frame and a bar", a.until(lambda: a("state")["recording"], 20) and len(a.windows("record")) == 2, (a("state")["recording"], a("card"))):
        return None
    check("the frame is around the area", a.windows("record")[0]["rect"][0] < area[0][0] and a.windows("record")[0]["rect"][2] > area[1][0] - area[0][0], a.windows("record"))
    time.sleep(secs / 2)
    a.shot("record-bar", "record", 1)
    # (the way is chosen once the card's encoder was tried: on a busy PC that is a little later)
    a.until(lambda: (a("state")["recording"] or {}).get("secs", 1) > 0, 10)
    check("by the way that was asked for", a("state")["recording"]["memory"] == (WAY == "memory"), a("state")["recording"])
    if pause:
        button(a, 0)
        time.sleep(0.2)
        check("paused", a("state")["recording"]["paused"], a("state")["recording"])
        time.sleep(pause)
        button(a, 0)
    time.sleep(secs / 2)
    n = len(a.saved())
    a("ask", args=["--stop"])
    f = a.until(lambda: a.saved()[n:] if len(a.saved()) > n and not any(".tmp" in x for x in a.saved()) else None, 40)
    a.until(lambda: not a("state")["recording"], 10)
    return f and f[0]


for way in ("card", "memory"):
    WAY = way
    print("---- " + way)
    forget_registry()
    a = App(env={"PLUME_SNAP_RECORD_PATH": way})
    try:
        t = time.time()
        f = record(a, ((5200, 5200), (5842, 5562)), 4, sound=True, pause=2.0)
        took = time.time() - t
        if check("the video is in the folder", bool(f), a("card")):
            b = boxes(f)
            check("an ordinary MP4, not in pieces any more", "moov" in b and "mdat" in b and "moof" not in b, b)
            p = probe(f)
            if p:
                info, err = p
                v = [s for s in info["streams"] if s["codec_type"] == "video"][0]
                s = [s for s in info["streams"] if s["codec_type"] == "audio"]
                long = float(info["format"]["duration"])
                print("     %s %sx%s, %.2f s, %s images, sound: %s" % (v["codec_name"], v["width"], v["height"], long, v["nb_read_frames"], s and (s[0]["codec_name"], s[0]["duration"])))
                check("H.264 of the size of the area", v["codec_name"] == "h264" and (v["width"], v["height"]) == (642, 362), (v["width"], v["height"]))
                check("AAC sound as long as the pictures", s and s[0]["codec_name"] == "aac" and abs(float(s[0]["duration"]) - float(v["duration"])) < 0.25, s)
                check("the pause is not in it", long < took - 1.8, (long, took))
                check("enough images", int(v["nb_read_frames"]) > long * 18, v["nb_read_frames"])
                check("nothing wrong in the file", not err.strip(), err[:300])
                r = subprocess.run(["ffmpeg", "-v", "info", "-ss", "1.5", "-i", f, "-f", "null", "-"], capture_output=True, text=True).stderr
                n = re.findall(r"frame= *(\d+)", r)
                check("a player can begin in the middle", n and int(n[-1]) > (long - 1.5) * 18, n)
            c = a.until(lambda: a("card"))
            check("the end says so", c and "saved" in c["title"].lower(), c)
            a.shot("record-done", "card")
            h = a("state")["history"][0]
            check("the video is in the history with its length", h["kind"] == "video" and h["secs"] >= 3, h)
            check("no piece is left behind", not os.listdir(os.path.join(a.dir, "data", "recording")), os.listdir(os.path.join(a.dir, "data", "recording")))
        # odd sizes, no sound
        f = record(a, ((3100, 5000), (3301, 5111)), 2)
        p = f and probe(f)
        if p:
            v = [s for s in p[0]["streams"]]
            check("a small odd area, without sound: one track, even size", len(v) == 1 and v[0]["width"] % 2 == 0 and v[0]["height"] % 2 == 0, v)
        # the PC stops
        if way == "card":
            a.freeze("--record")
            a.drag((5200, 5200), (5842, 5562))
            a("press", id="Start")
            a.until(lambda: (a("state")["recording"] or {}).get("secs", 0) >= 5, 20)
            a.p.kill()
            a.p.wait()
            n = len(a.saved())
            d = a.dir
            a = App(data=d, keep=True, args=["--background"])
            f = a.until(lambda: a.saved()[-1] if len(a.saved()) > n and not any(".tmp" in x for x in a.saved()) else None, 30)
            if check("after a stop in the middle, the video is saved at the next start", bool(f)):
                p = probe(f)
                if p:
                    print("     saved: %s s" % p[0]["format"]["duration"])
                    check("with what was recorded", float(p[0]["format"]["duration"]) > 2 and not p[1].strip(), (p[0]["format"], p[1][:200]))
            c = a.until(lambda: a("card"))
            check("and it says so", c and "recording was saved" in c["title"].lower(), c)
    finally:
        a.close()
        a.clean()
        forget_registry()

print("---- a card whose encoder never gives anything back")
WAY = "memory"
a = App(env={"PLUME_SNAP_RECORD_PATH": "card", "PLUME_SNAP_FAKE_MUTE": "1"})
try:
    f = record(a, ((5200, 5200), (5842, 5562)), 3)
    p = f and probe(f)
    check("the video is whole, by the other way", bool(f) and (not p or int(p[0]["streams"][0]["nb_read_frames"]) > 36 and not p[1].strip()), (f, p))
    check("nothing is left of the trial", not os.listdir(os.path.join(a.dir, "data", "recording")), os.listdir(os.path.join(a.dir, "data", "recording")))
finally:
    a.close()
    a.clean()
    forget_registry()

print("---- a card that gives up in the middle")
forget_registry()
a = App(env={"PLUME_SNAP_RECORD_PATH": "card", "PLUME_SNAP_FAKE_BREAK": "60"})
try:
    for thrown in (False, True):
        n = a.saved()
        a("set", key="sound", value=True)
        a.freeze("--record")
        a.drag((5200, 5200), (5842, 5562))
        a("press", id="Start")
        check("it records", a.until(lambda: a("state")["recording"], 20), (a("stage"), a("card")))
        ok = a.until(lambda: (a("state")["recording"] or {}).get("memory"), 20)
        check("it goes on by itself, the other way", ok, (a("state")["recording"], a("card")))
        ok = a.until(lambda: (a("state")["recording"] or {}).get("secs", 0) >= 5, 20)
        check("and its time goes on too", ok, a("state")["recording"])
        if thrown:
            for _ in range(2):
                button(a, 2)
            a.until(lambda: not a("state")["recording"], 20)
            check("thrown away: nothing is kept", a.saved() == n, a.saved())
        else:
            a("ask", args=["--stop"])
            a.until(lambda: not a("state")["recording"], 20)
            new = [x for x in a.saved() if x not in n]
            check("two videos are saved", len(new) == 2, new)
            p = [probe(x) for x in sorted(new, key=os.path.getmtime)]
            if len(new) == 2 and p[0]:
                long = [float(x[0]["format"]["duration"]) for x in p]
                print("     %.2f s and %.2f s" % tuple(long))
                check("both whole, and nothing is missing", 1.5 < long[0] < 2.6 and long[1] > 2 and sum(long) > 4.4 and not (p[0][1] + p[1][1]).strip(), (long, p[0][1], p[1][1]))
            c = a.until(lambda: a("card"))
            check("the end says so", c and "2 files" in c["words"], c)
            a.shot("record-cut", "card")
            check("both are in the history", [h["kind"] for h in a("state")["history"][:2]] == ["video"] * 2, a("state")["history"])
        left = os.listdir(os.path.join(a.dir, "data", "recording"))
        check("no piece is left behind", not left, left)
finally:
    a.close()
    a.clean()
    forget_registry()
end()
