"""Plume Cut end to end, what comes while something else is going on: files read while the mouse holds a clip, a drag
whose end never comes, the autosave during a drag, projects on a disk that is slow to answer, files put back in their
place, files given before FFmpeg is there.

  python apps/cut/tests/e2e_waits.py <plume-cut.exe>

Same rules as e2e.py, whose tools it uses. FFmpeg's archive comes from a server on this PC.
"""
import hashlib, http.server, json, os, shutil, subprocess, sys, tempfile, threading, time, zipfile
import e2e
import e2e_files
from e2e import FFMPEG, FFPROBE, TOOLS, check, make_media, run


class Cut(e2e_files.Cut):
    """`ready`: False when the program starts without FFmpeg."""

    def __init__(self, root, ready=True, **more):
        real = e2e.Hook.wait
        if not ready:
            e2e.Hook.wait = lambda h, cond, *a: h.state()
        try:
            super().__init__(root, **more)
        finally:
            e2e.Hook.wait = real


def on_disk(file):
    with open(file, encoding="utf-8") as f:
        return json.load(f)


def main_clips(p):
    return [(c["id"], c["start"], c["len"]) for t in p["tracks"] if t["kind"] == "video" for c in t["clips"]]


def imported(h, paths, append=True):
    n = len(h.state()["project"]["media"])
    h(cmd="import", paths=paths, append=append)
    return h.wait(lambda s: s["importing"] == 0 and len(s["project"]["media"]) >= n + len(paths) and s["frames_pending"] == 0, 90, "import")


def the_mouse_holds(root, a, b, ph):
    app = Cut(root)
    try:
        h = app.h
        h(cmd="new")
        imported(h, [a, b])
        h(cmd="zoom", fit=True)
        time.sleep(0.5)
        first = h(cmd="save")["file"]
        ids = [c[0] for c in main_clips(h.state()["project"])]

        # files read while a clip's edge is held: they wait, and stay
        for how in ("released", "Esc"):
            n = len(h.state()["project"]["media"])
            was = main_clips(h.state()["project"])
            x, y = h(cmd="drag", id="TrimR(%d)" % ids[0], dx=-40, fx=0.3, hold=True)["from"]
            h(cmd="import", paths=[ph] if how == "released" else [a.replace("beach clip", "third")], append=False)
            h.wait(lambda s: s["waiting"][0] == 1, 60, "the answer waits")
            st = h.state()
            check(st["held"] and len(st["project"]["media"]) == n and st["importing"] == 1, "%s: a file read while a clip is held waits" % how)
            if how == "released":
                h(cmd="mouse", what="move", x=x - 60, y=y)
                h(cmd="mouse", what="up", x=x - 60, y=y)
            else:
                h(cmd="key", vk=0x1B)
                h(cmd="mouse", what="up", x=x - 60, y=y)
            st = h.state()
            now = main_clips(st["project"])
            check(len(st["project"]["media"]) == n + 1 and st["importing"] == 0 and not st["held"], "%s: then it is in the project" % how)
            check((now[0][2] < was[0][2]) if how == "released" else now == was, "%s: the clip is %s" % (how, "shorter" if how == "released" else "as before"))
            all_ids = [m["id"] for m in st["project"]["media"]] + [c["id"] for t in st["project"]["tracks"] for c in t["clips"]]
            check(len(set(all_ids)) == len(all_ids), "%s: every id is given once" % how)
            if how == "released":
                h(cmd="undo")
                st = h.state()
                check(len(st["project"]["media"]) == n and main_clips(st["project"]) == now, "one step of undo for the file")
                h(cmd="undo")
                check(main_clips(h.state()["project"]) == was, "one more for the clip")
                h(cmd="redo")
                h(cmd="redo")
                check(len(h.state()["project"]["media"]) == n + 1 and main_clips(h.state()["project"]) == now, "and both come again")

        # the autosave during a drag: what is held is not written
        h(cmd="project", set={"name": "Held"})
        was = main_clips(h.state()["project"])
        x, y = h(cmd="drag", id="TrimR(%d)" % ids[0], dx=-50, fx=0.3, hold=True)["from"]
        check(main_clips(h.state()["project"]) != was, "the edge is held elsewhere")
        time.sleep(2.6)
        saved = on_disk(first)
        check(saved["name"] == "Held" and main_clips(saved) == was, "saved meanwhile: the project without what is held")
        h(cmd="mouse", what="lost")
        st = h.state()
        check(main_clips(st["project"]) == was and not st["held"], "the button let go elsewhere: the clip goes back")
        h(cmd="mouse", what="move", x=x - 200, y=y)
        check(main_clips(h.state()["project"]) == was, "and no longer follows the mouse")
        h(cmd="drag", id="TrimR(%d)" % ids[0], dx=-50, fx=0.3)
        now = main_clips(h.state()["project"])
        check(now != was, "the next drag is as usual")
        time.sleep(2.2)
        check(main_clips(on_disk(first)) == now, "and it is saved")

        # another project opened during a drag that never ended
        h(cmd="new")
        imported(h, [b])
        second = h(cmd="save")["file"]
        two = main_clips(h.state()["project"])
        h(cmd="open", path=first)
        h(cmd="zoom", fit=True)
        time.sleep(0.6)
        x, y = h(cmd="drag", id="Clip(%d)" % ids[0], dx=60, hold=True)["from"]
        h(cmd="args", line='"%s"' % second)
        st = h.state()
        check(os.path.samefile(st["file"], second) and main_clips(st["project"]) == two, "the project opened is shown")
        h(cmd="mouse", what="move", x=x + 90, y=y)
        h(cmd="text", at=0, text="only in the second")
        h(cmd="save")
        check(main_clips(on_disk(second)) == two and main_clips(h.state()["project"]) == two, "it stays itself when the mouse moves, and is saved so")
        check(main_clips(on_disk(first)) == now and "only in the second" not in open(first, encoding="utf-8").read(), "the one before too")
        check(app.close(), "closed")
    finally:
        app.kill()
    return first, second


def a_slow_disk(root, first, second, a):
    slow = os.path.join(root, "slow disk")
    os.makedirs(slow)
    far = os.path.join(slow, "Far.plumecut")
    p = on_disk(second)
    p["name"] = "Far away"
    with open(far, "w", encoding="utf-8") as f:
        json.dump(p, f)
    gone = os.path.join(root, "projects", "Gone.plumecut")
    with open(os.path.join(root, "data", "settings.json"), "w", encoding="utf-8") as f:
        json.dump({"recent": [far, gone, first, second]}, f)
    app = Cut(root, PLUME_CUT_TEST_SLOW="4000")
    try:
        h = app.h
        longest = 0

        def state():
            nonlocal longest
            t = time.time()
            s = h.state()
            longest = max(longest, time.time() - t)
            return s

        end = time.time() + 3
        while time.time() < end and state()["cards"].count("waiting") > 1:
            time.sleep(0.05)
        st = state()
        check(st["cards"][0] == "waiting" and st["cards"][1] == "gone" and st["cards"][2][0] == "Held", "the others are known before the slow one: %s" % st["cards"])
        hits = [x["id"] for x in h(cmd="hits") if x["id"].startswith("Recent(")]
        check(hits == ["Recent(0)", "Recent(2)", "Recent(3)"], "the one that is gone is not shown: %s" % hits)
        t = time.time()
        e2e_files.press(h, "Recent(0)")
        st = state()
        check(st["screen"] == "start" and st["waiting"][2] and st["toast"] == "Reading 1 file(s)…", "a slow project is read without holding the window: %s" % st["toast"])
        # another one asked for meanwhile: the last one asked for wins
        e2e_files.press(h, "Recent(2)")
        st = state()
        check(st["screen"] == "edit" and os.path.samefile(st["file"], first), "the card clicked opens its project")
        while time.time() < t + 5:
            state()
            time.sleep(0.05)
        check(os.path.samefile(state()["file"], first), "the slow one no longer comes over it")
        check(longest < 0.6, "the window always answered: %.2f s at most" % longest)

        # a slow one opened over a project that goes on being edited
        h(cmd="open", path=far)
        h(cmd="text", at=0, text="meanwhile")
        st = h.wait(lambda s: s["project"]["name"] == "Far away", 20, "the slow project")
        check("meanwhile" in open(first, encoding="utf-8").read() and "meanwhile" not in json.dumps(st["project"]), "what was done meanwhile is saved in the first")
        # the same one again, edited while it is read: what was read is older
        h(cmd="open", path=far)
        h(cmd="text", at=0, text="newer")
        h.wait(lambda s: not s["waiting"][2], 30, "read again")
        check("newer" in json.dumps(h.state()["project"]) and "newer" in open(far, encoding="utf-8").read(), "an edit made while it is read again is kept")
        h(cmd="home")
        st = h.wait(lambda s: "waiting" not in s["cards"] and s["cards"][0][0] == "Far away", 20, "the start screen again")
        check(st["screen"] == "start" and st["cards"][0][1] != "", "the start screen knows its length: %s" % st["cards"])
        check(app.close(), "closed")
    finally:
        app.kill()


def files_put_back(root, media):
    """A file that was missing, imported again once it is there; and one made again under the same name."""
    f, g = os.path.join(media, "back.mp4"), os.path.join(media, "logo.png")
    run(FFMPEG, "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2", "-c:v", "libx264", "-pix_fmt", "yuv420p", f)
    run(FFMPEG, "-y", "-f", "lavfi", "-i", "color=red:s=200x100", "-frames:v", "1", g)
    app = Cut(root)
    try:
        h = app.h
        h(cmd="new")
        imported(h, [f, g])
        file = h(cmd="save")["file"]
        was = h.state()["project"]
        h(cmd="home")
        time.sleep(1)
        for x in (f, g):
            os.rename(x, x + ".away")
        h(cmd="open", path=file)
        st = h.state()
        check(len(st["missing"]) == 2, "both are missing")
        os.rename(f + ".away", f)
        # another kind of file in the place of the picture
        shutil.copy(f, os.path.join(media, "x.mp4"))
        h(cmd="import", paths=[f])
        st = h.wait(lambda s: s["importing"] == 0 and len(s["missing"]) == 1, 30, "it is there again")
        check(st["project"]["media"][0]["id"] == was["media"][0]["id"] and main_clips(st["project"]) == main_clips(was), "the same media, its clips kept")
        check(st["toast"] and st["toast"].startswith("1 file(s)"), "what is still missing is said: %s" % st["toast"])
        h(cmd="undo")
        check(len(h.state()["missing"]) == 2 and not h.state()["can_undo"], "one step of undo")
        h(cmd="redo")
        os.rename(g + ".away", g)
        h(cmd="import", paths=[g])
        st = h.wait(lambda s: s["importing"] == 0 and not s["missing"], 30, "the picture too")
        check(st["toast"] == "Every file of this project is there again", "all there: %s" % st["toast"])
        h.wait(lambda s: s["strips"] == 2, 30, "drawn")
        # made again: another size
        n = len(st["project"]["media"])
        run(FFMPEG, "-y", "-f", "lavfi", "-i", "color=blue:s=300x300", "-frames:v", "1", g)
        h(cmd="import", paths=[g])
        st = h.wait(lambda s: s["importing"] == 0 and s["project"]["media"][1]["width"] == 300, 30, "its new size")
        check(len(st["project"]["media"]) == n, "a picture made again under its name is still one media, with its new size")
        # a missing sound whose place a film has taken
        w = os.path.join(media, "take.wav")
        run(FFMPEG, "-y", "-f", "lavfi", "-i", "sine=d=2", w)
        imported(h, [w], False)
        h(cmd="save")
        h(cmd="home")
        time.sleep(1)
        os.remove(w)
        h(cmd="open", path=file)
        shutil.copy(f, w)
        h(cmd="import", paths=[w])
        st = h.wait(lambda s: s["importing"] == 0 and s["toast"] and "same kind" in s["toast"], 30, "refused")
        check(len(st["missing"]) == 1, "a film does not take the place of a sound")
        check(app.close(), "closed")
    finally:
        app.kill()


def undone_while_drawn(root, media):
    """An import undone before its pictures are made, then done again: they are there."""
    f = os.path.join(media, "long.mp4")
    run(FFMPEG, "-y", "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=40", "-f", "lavfi", "-i", "sine=d=40", "-c:v", "libx264", "-preset", "ultrafast",
        "-pix_fmt", "yuv420p", "-c:a", "aac", f)
    app = Cut(root)
    try:
        h = app.h
        h(cmd="new")
        h(cmd="import", paths=[f], append=False)
        while not h.state()["project"]["media"]:
            time.sleep(0.02)
        st = h(cmd="undo") and h.state()
        check(not st["project"]["media"] and st["strips"] == 0, "undone before it is drawn")
        time.sleep(20)
        h(cmd="redo")
        time.sleep(1)
        st = h.state()
        check(len(st["project"]["media"]) == 1 and st["strips"] == 1 and st["thumbs"] == 1, "done again: its pictures are there")
        check(app.close(), "closed")
    finally:
        app.kill()


def before_ffmpeg(root, a, b, ph):
    """Files given while FFmpeg is not there: they come once it is."""
    archive = os.path.join(root, "ffmpeg.zip")
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as z:
        z.write(FFMPEG, "ffmpeg/bin/ffmpeg.exe")
        z.write(FFPROBE, "ffmpeg/bin/ffprobe.exe")
    data = open(archive, "rb").read()
    refuse, slow = threading.Event(), threading.Event()
    refuse.set()

    class Server(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            slow.wait(20)
            if refuse.is_set():
                return self.send_error(503)
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *a):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    tools = os.path.join(root, "tools")
    more = dict(PLUME_TOOLS_DIR=tools, PLUME_TEST_FFMPEG_URL="http://127.0.0.1:%d/ffmpeg.zip" % server.server_port, PLUME_TEST_FFMPEG_SHA256=hashlib.sha256(data).hexdigest())
    app = Cut(root, ready=False, **more)
    try:
        h = app.h
        check(h.state()["tools"] == "Missing", "no FFmpeg")
        h(cmd="args", line='--add "%s" "%s"' % (a, b))
        st = h.state()
        check(st["screen"] == "edit" and st["waiting"][1] == 1 and st["tools"].startswith("Installing"), "the files wait for it")
        slow.set()
        h.wait(lambda s: s["tools"].startswith("Failed"), 60, "the download fails")
        check(h.state()["waiting"][1] == 1, "a download that fails does not forget them")
        # given again, and more of them
        refuse.clear()
        h(cmd="import", paths=[a, b], append=True)
        h(cmd="import", paths=[ph], append=True)
        check(h.state()["waiting"][1] == 2, "the same ones given again count once")
        st = h.wait(lambda s: s["tools"] == "Ready" and s["importing"] == 0 and len(s["project"]["media"]) == 3, 120, "imported once FFmpeg is there")
        order = [os.path.basename(m["abs"]) for m in st["project"]["media"]]
        check(order == [os.path.basename(x) for x in (a, b, ph)] and len(main_clips(st["project"])) == 3, "all of them, in order, on the timeline: %s" % order)
        check(app.close(), "closed")
    finally:
        app.kill()
    # FFmpeg brought by another program, after another project was opened
    shutil.rmtree(tools)
    refuse.set()
    app = Cut(root, ready=False, **more)
    try:
        h = app.h
        h(cmd="args", line='--add "%s"' % a)
        h.wait(lambda s: s["tools"].startswith("Failed"), 60, "the download fails")
        h(cmd="new")
        h(cmd="import", paths=[b], append=False)
        h.wait(lambda s: s["tools"].startswith("Failed"), 60, "the download fails")
        os.makedirs(tools, exist_ok=True)
        for x in ("ffmpeg.exe", "ffprobe.exe"):
            shutil.copy(os.path.join(TOOLS, x), os.path.join(tools, x + ".part"))
        for x in ("ffmpeg.exe", "ffprobe.exe"):
            os.rename(os.path.join(tools, x + ".part"), os.path.join(tools, x))
        st = h.wait(lambda s: s["tools"] == "Ready" and s["importing"] == 0 and s["project"]["media"], 60, "imported")
        check([os.path.basename(m["abs"]) for m in st["project"]["media"]] == [os.path.basename(b)] and not main_clips(st["project"]), "only those given to this project")
        check(app.close(), "closed")
    finally:
        app.kill()
        server.shutdown()


def main():
    root = tempfile.mkdtemp(prefix="plume-cut-waits-")
    media = os.path.join(root, "media")
    os.makedirs(media)
    print("files in", root, flush=True)
    try:
        a, b, ph, _ = make_media(media)
        shutil.copy(a, a.replace("beach clip", "third"))
        first, second = the_mouse_holds(root, a, b, ph)
        a_slow_disk(root, first, second, a)
        files_put_back(root, media)
        undone_while_drawn(root, media)
        before_ffmpeg(root, a, b, ph)
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("\n%d ok, %d failed" % (e2e.ok, e2e.fail))
    sys.exit(1 if e2e.fail else 0)


if __name__ == "__main__":
    main()
