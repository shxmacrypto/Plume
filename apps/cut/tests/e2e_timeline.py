"""Plume Cut end to end, the timeline and the files of the project: an import is one step of undo, a click that trembles
moves nothing, the playhead stays in sight, a file taken out of the project, a film that would miss files, the frame
shown saved as a picture, silences cut out, a drag past the end of the timeline, a film that plays while the window is minimised.

  python apps/cut/tests/e2e_timeline.py <plume-cut.exe> [--shots DIR]

Same rules as e2e.py, whose tools it uses.
"""
import ctypes, os, shutil, sys, tempfile, time
import e2e
from e2e import FFMPEG, check, make_media, probe, run, shot
from e2e_files import Cut, clips, press
from e2e_waits import imported, main_clips


def rect_of(h, name):
    time.sleep(0.4)
    return next((x["rect"] for x in h(cmd="hits") if x["id"] == name), None)


def one_step(h, a, b, ph):
    h(cmd="new")
    imported(h, [a, b, ph])
    was = main_clips(h.state()["project"])
    check(len(was) == 3, "three files on the timeline")
    h(cmd="undo")
    st = h.state()
    check(not st["project"]["media"] and not main_clips(st["project"]) and not st["can_undo"], "one undo takes the whole import away")
    h(cmd="redo")
    st = h.state()
    check(len(st["project"]["media"]) == 3 and main_clips(st["project"]) == was, "one redo brings it back")
    h.wait(lambda s: s["strips"] >= 3 and s["frames_pending"] == 0, 60, "drawn again")


def a_trembling_click(h):
    h(cmd="zoom", zoom=2.0)
    h(cmd="seek", frame=20)
    was = h.state()["project"]["tracks"]
    first = main_clips(h.state()["project"])[0][0]
    for name in ("TrimR(%d)", "TrimL(%d)"):
        for fx in (0.1, 0.9):
            if rect_of(h, name % first):
                h(cmd="drag", id=name % first, dx=1, fx=fx, alt=True)
    check(h.state()["project"]["tracks"] == was, "a click on an edge that trembles by a pixel trims nothing")
    h(cmd="select", ids=[first])
    rect_of(h, "Handle(Body)")
    h(cmd="drag", id="Handle(Body)", dx=2, dy=1)
    check(h.state()["project"]["tracks"] == was, "nor does one on the picture move it")
    # a real drag: the edge moves by as much as the mouse, wherever it was pressed
    rect_of(h, "TrimR(%d)" % first)
    h(cmd="drag", id="TrimR(%d)" % first, dx=-60, fx=0.05, alt=True)
    n = main_clips(h.state()["project"])[0][2]
    check(n == 180 - 30, "60 pixels at 2 pixels a frame trim 30 frames: %d" % (180 - n))
    h(cmd="undo")
    check(h.state()["project"]["tracks"] == was, "one undo")


def the_playhead_in_sight(h):
    def seen(st):
        x = st["playhead"] * st["zoom"] - st["scroll"]
        return 0 <= x <= w

    h(cmd="zoom", zoom=12.0)
    st = h.state()
    w = st["lanes"]
    total = st["duration"]
    h(cmd="seek", frame=total - 10)
    time.sleep(0.3)
    check(seen(h.state()), "the timeline goes where the playhead goes")
    h(cmd="seek", frame=0)
    time.sleep(0.3)
    st = h.state()
    check(seen(st) and st["scroll"] == 0, "and back to the start")
    # playing out of the right edge
    edge = int(w / 12.0) - 15
    h(cmd="seek", frame=edge)
    time.sleep(0.3)
    was = h.state()["scroll"]
    h(cmd="play")
    lost = 0
    st = h.state()
    # (FFmpeg may be long to begin on a busy PC)
    end = time.time() + 30
    while time.time() < end and st["playhead"] <= edge + 60:
        st = h.state()
        lost += not seen(st)
        time.sleep(0.05)
    check(st["playhead"] > edge + 40 and st["scroll"] > was and lost <= 3, "it is followed while playing: frame %d, scroll %d, out of sight %d times" % (st["playhead"], st["scroll"], lost))
    shot(h, "40-followed")
    # looking elsewhere while it plays: the view stays there
    h(cmd="seek", frame=0)
    h(cmd="play")
    time.sleep(0.6)
    for _ in range(8):
        h(cmd="wheel", id="TrackArea", dx=6)
    time.sleep(0.3)
    a = h.state()
    time.sleep(1.0)
    b = h.state()
    check(a["scroll"] > w / 2 and a["scroll"] == b["scroll"] and b["playing"], "but not when the person looks elsewhere: %d, %d" % (a["scroll"], b["scroll"]))
    h(cmd="stop")
    for _ in range(80):
        h(cmd="wheel", id="TrackArea", dx=12)
    time.sleep(0.4)
    st = h.state()
    check(st["scroll"] < total * 12.0, "the timeline does not scroll into the void: %d for %d" % (st["scroll"], total * 12))
    h(cmd="zoom", fit=True)


def out_of_the_project(h, b):
    st = h.state()
    ids = {os.path.basename(m["abs"]): m["id"] for m in st["project"]["media"]}
    city = ids["city.mp4"]
    was = st["project"]
    clip = next(c for c in clips(h, "video") if c["media"] == city)
    h(cmd="select", ids=[clip["id"]])
    h(cmd="key", vk=0x43, ctrl=True)
    time.sleep(0.4)
    r = h(cmd="rclick", id="Media(%d)" % city)
    st = h.state()
    check(r.get("ok") and st["menu"] and st["menu"].startswith("Media("), "a right click on a file opens its menu")
    shot(h, "41-file-menu")
    check(press(h, 'MediaMenu("remove", %d)' % city), "Remove with its clips")
    st = h.state()
    check(city not in [m["id"] for m in st["project"]["media"]] and all(c["media"] != city for c in clips(h, "video")) and os.path.exists(b), "the file and its clip leave the project, not the disk")
    h(cmd="seek", frame=st["duration"])
    h(cmd="key", vk=0x56, ctrl=True)
    st = h.state()
    check(all(c["media"] != city for c in clips(h, "video")) and not st["selected"], "a clip copied before is not pasted without its file")
    h(cmd="undo")
    check(h.state()["project"] == was, "one undo brings both back")
    h.wait(lambda s: s["frames_pending"] == 0, 30, "frames")
    # its other entries
    n = len(main_clips(h.state()["project"]))
    time.sleep(0.4)
    h(cmd="rclick", id="Media(%d)" % city)
    check(press(h, 'MediaMenu("add", %d)' % city) and len(main_clips(h.state()["project"])) == n + 1, "Add to the timeline")
    h(cmd="undo")


def a_film_that_would_miss_files(root, media):
    f = os.path.join(media, "city.mp4")
    app = Cut(root)
    try:
        h = app.h
        h(cmd="new")
        imported(h, [f, os.path.join(media, "photo.png")])
        file = h(cmd="save")["file"]
        h(cmd="home")
        time.sleep(1)
        os.rename(f, f + ".away")
        h(cmd="open", path=file)
        h.wait(lambda s: len(s["missing"]) == 1, 20, "missing")
        h(cmd="dialog", name="export")
        time.sleep(0.5)
        shot(h, "42-export-misses-a-file")
        h(cmd="setting", key="theme", value="light")
        h(cmd="setting", key="lang", value="fr")
        shot(h, "43-export-misses-a-file-fr")
        h(cmd="dialog", name=None)
        m = h.state()["missing"][0]
        time.sleep(0.4)
        h(cmd="rclick", id="Media(%d)" % m)
        time.sleep(0.4)
        hits = [x["id"] for x in h(cmd="hits") if x["id"].startswith("MediaMenu(")]
        check(hits == ['MediaMenu("find", %d)' % m, 'MediaMenu("remove", %d)' % m], "a file that is not there can be found or removed: %s" % hits)
        shot(h, "44-missing-file-menu-fr")
        press(h, 'MediaMenu("remove", %d)' % m)
        check(not h.state()["missing"], "once removed nothing is missing")
        check(app.close(), "closed")
    finally:
        app.kill()


def a_frame_saved(root, h):
    h(cmd="setting", key="export_res", value=720)
    h(cmd="seek", frame=30)
    h(cmd="key", vk=0x50)
    st = h.wait(lambda s: s["toast"] and "Picture saved" in s["toast"], 30, "picture saved")
    file = os.path.join(root, "out", st["project"]["name"] + ".png")
    v = probe(file)["streams"][0]
    check(st["toast"].endswith(os.path.basename(file)) and (v["codec_name"], v["width"], v["height"]) == ("png", 1280, 720), "P saves the frame shown: " + st["toast"])
    time.sleep(0.4)
    check('Action("toast_show")' in [x["id"] for x in h(cmd="hits")], "with a button to see it in its folder")
    shot(h, "45-picture-saved")
    check(press(h, 'Tool("picture")'), "the button under the preview")
    st = h.wait(lambda s: s["toast"] and "(2)" in s["toast"], 30, "second picture")
    check(os.path.exists(file) and os.path.exists(file[:-4] + " (2).png"), "a second one beside the first")
    # the key held down, then pressed twice in a hurry: one picture each time
    for again in (False, True, True, True):
        h(cmd="key", vk=0x50, repeat=again)
    h(cmd="key", vk=0x50)
    h.wait(lambda s: s["toast"] and "(3)" in s["toast"], 30, "third picture")
    time.sleep(2.0)
    made = [f for f in os.listdir(os.path.join(root, "out")) if f.endswith(".png")]
    check(len(made) == 3, "P held down saves one picture: %s" % made)
    was = h.state()["project"]
    for _ in range(3):
        h(cmd="key", vk=0x54, repeat=True)
    check(h.state()["project"] == was, "T held down adds no more texts")


def silences(h, talk):
    h(cmd="new")
    imported(h, [talk])
    st = h.wait(lambda s: s["strips"] >= 1, 60, "outline")
    clip, _, n = main_clips(st["project"])[0]
    check(n == 330, "11 s: %d frames" % n)
    time.sleep(0.4)
    h(cmd="rclick", id="Clip(%d)" % clip)
    shot(h, "46-silences-menu")
    was = h.state()["project"]
    check(press(h, 'ClipMenu("silences")'), "Cut out the silences")
    st = h.state()
    left = main_clips(st["project"])
    # voice at 1..3, 3.5..5.5 and 8.5..9.5 s of 11
    check(len(left) == 2 and len(st["selected"]) == 2 and left[1][1] == left[0][2], "two pieces are left, one after the other: %s" % left)
    check(abs(left[0][2] - 147) <= 4 and abs(left[1][2] - 42) <= 4, "what is said stays, with a little around it: %d and %d frames" % (left[0][2], left[1][2]))
    check(st["toast"].startswith("Silences cut out: 3 ("), st["toast"])
    shot(h, "47-silences-cut")
    h(cmd="undo")
    now = h.state()["project"]
    # (an id once given stays given: `next_id` alone goes on)
    check(dict(now, next_id=0) == dict(was, next_id=0), "one undo brings them back")
    # no silence: said, nothing changes
    h(cmd="trim", id=clip, end=100)
    h(cmd="trim", id=clip, start=40)
    h(cmd="select", ids=[clip])
    was = h.state()["project"]
    time.sleep(0.4)
    h(cmd="rclick", id="Clip(%d)" % clip)
    press(h, 'ClipMenu("silences")')
    st = h.state()
    check(st["project"] == was and st["toast"].startswith("No silence"), st["toast"])


def past_the_end(h, a):
    h(cmd="new")
    imported(h, [a])
    clip = main_clips(h.state()["project"])[0][0]
    h(cmd="zoom", zoom=6.0)
    h(cmd="seek", frame=0)
    time.sleep(0.4)
    st = h.state()
    w = st["lanes"]
    r = next(x["rect"] for x in h(cmd="hits") if x["id"] == "Clip(%d)" % clip)
    # held at the right end: the clip goes on, and the timeline with it
    h(cmd="drag", id="Clip(%d)" % clip, dx=r[0] + w + 20 - (r[0] + r[2] / 2), hold=True, alt=True)
    a0 = h.state()
    time.sleep(1.0)
    b0 = h.state()
    x = r[0] + w + 20
    h(cmd="mouse", what="up", x=x, y=r[1] + r[3] / 2)
    start = main_clips(h.state()["project"])[0][1]
    check(b0["scroll"] > a0["scroll"] + 200, "the timeline goes on while a clip is held past its end: %d then %d" % (a0["scroll"], b0["scroll"]))
    before, after = (main_clips(s["project"])[0][1] * 6 - s["scroll"] for s in (a0, b0))
    check(abs(before - after) <= 6 and start * 6 >= after + b0["scroll"], "and the clip stays under the mouse: %d px then %d, let go at frame %d" % (before, after, start))
    time.sleep(0.5)
    s1 = h.state()["scroll"]
    time.sleep(0.5)
    check(h.state()["scroll"] == s1, "it stops when the clip is let go")
    h(cmd="undo")
    # the playhead, back to the start
    h(cmd="seek", frame=170)
    time.sleep(0.4)
    s1 = h.state()["scroll"]
    r = next(x["rect"] for x in h(cmd="hits") if x["id"] == "Ruler")
    h(cmd="drag", id="Ruler", dx=-r[2] / 2 - 60, hold=True)
    time.sleep(2.0)
    st = h.state()
    h(cmd="mouse", what="up", x=r[0] - 60, y=r[1] + 5)
    check(s1 > 0 and st["scroll"] == 0 and st["playhead"] == 0, "the playhead held past the left end goes back to the start (from %d)" % s1)


def minimised(h, a):
    """A minimised window is not painted: the film that plays goes on all the same, and stops at its end."""
    user32 = ctypes.windll.user32
    h(cmd="new")
    imported(h, [a])
    # more clips than one run of FFmpeg takes (render::CLIPS): the next part begins while nothing is painted
    for f in range(3, 171, 3):
        h(cmd="seek", frame=f)
        h(cmd="split")
    st = h.state()
    total = st["duration"]
    check(len(main_clips(st["project"])) == 57 and total == 180, "57 clips: %d" % total)
    h(cmd="seek", frame=0)
    h(cmd="play")
    user32.ShowWindow(st["hwnd"], 6)
    st = h.state()
    check(st["playing"] and st["playhead"] < 144, "minimised at the start of the first part, frame %d" % st["playhead"])
    st = h.wait(lambda s: not s["playing"], 180, "minimised, it ends")
    check(st["playhead"] == total and user32.IsIconic(st["hwnd"]), "the second part played too, up to the end, still minimised")
    user32.ShowWindow(st["hwnd"], 9)
    time.sleep(0.5)
    h(cmd="seek", frame=30)
    check(h.state()["playhead"] == 30 and not h.state()["playing"], "back, it waits where it is put")


def main():
    root = tempfile.mkdtemp(prefix="plume-cut-timeline-")
    media = os.path.join(root, "media")
    os.makedirs(media)
    print("files in", root, flush=True)
    try:
        a, b, ph, _ = make_media(media)
        talk = os.path.join(media, "talk.mp4")
        said = "between(t,1,3)+between(t,3.5,5.5)+between(t,8.5,9.5)"
        run(FFMPEG, "-hide_banner", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=11", "-f", "lavfi", "-i",
            "aevalsrc='0.5*sin(2*PI*300*t)*(%s)+0.004*random(0)':s=48000:d=11" % said, "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", talk)
        app = Cut(root)
        try:
            h = app.h
            one_step(h, a, b, ph)
            a_trembling_click(h)
            the_playhead_in_sight(h)
            out_of_the_project(h, b)
            a_frame_saved(root, h)
            silences(h, talk)
            past_the_end(h, a)
            minimised(h, a)
            check(app.close(), "closed")
        finally:
            app.kill()
        a_film_that_would_miss_files(root, media)
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("\n%d ok, %d failed" % (e2e.ok, e2e.fail))
    sys.exit(1 if e2e.fail else 0)


if __name__ == "__main__":
    main()
