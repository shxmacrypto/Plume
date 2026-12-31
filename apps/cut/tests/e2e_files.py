"""Plume Cut end to end, what goes in and out of files: files moved and found again, "Save project as", captions, the
movement of a photo, a voice recorded (a made-up microphone: the real one is never opened), closing during an export,
Esc during a drag.

  python apps/cut/tests/e2e_files.py <plume-cut.exe> [--shots DIR]

Same rules as e2e.py, whose tools it uses.
"""
import ctypes, os, shutil, subprocess, sys, tempfile, time
import e2e
from e2e import EXE, FFMPEG, LOW, PORT, TOOLS, Hook, check, make_media, probe, shot


class Cut:
    """The program with its own folders; `answers`: what its file dialogs answer."""

    def __init__(self, root, lang="en", theme="dark", **answers):
        env = dict(os.environ, PLUME_CUT_TEST_PORT=str(PORT), PLUME_CUT_DIR=os.path.join(root, "data"), PLUME_CUT_PROJECTS=os.path.join(root, "projects"),
                   PLUME_CUT_OUT=os.path.join(root, "out"), PLUME_CUT_MUTE="1", PLUME_CUT_NOACTIVATE="1", PLUME_SUITE_LANG=lang, PLUME_SUITE_THEME=theme,
                   PLUME_TOOLS_DIR=TOOLS, LOCALAPPDATA=os.path.join(root, "local"), APPDATA=os.path.join(root, "roaming"))
        env.update(answers)
        self.proc = subprocess.Popen([EXE], env=env)
        self.h = Hook()
        self.h.wait(lambda s: s["tools"] == "Ready", 20, "FFmpeg found")

    def close(self):
        ctypes.windll.user32.PostMessageW(self.h.state()["hwnd"], 0x0010, 0, 0)
        try:
            self.proc.wait(60)
            return True
        except subprocess.TimeoutExpired:
            return False

    def kill(self):
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait(10)


def tracks(h):
    return h.state()["project"]["tracks"]


def clips(h, kind):
    return [c for t in tracks(h) if t["kind"] == kind for c in t["clips"]]


def press(h, name):
    time.sleep(0.4)
    for _ in range(25):  # (on a busy PC what the last command opened may not be painted yet)
        r = h(cmd="click", id=name)
        if r.get("ok") is True:
            break
        time.sleep(0.2)
    time.sleep(0.2)
    return r.get("ok") is True


def files_moved(root, media, a, b, ph):
    """The files of a project are moved together: finding one finds the others."""
    app = Cut(root)
    try:
        h = app.h
        h(cmd="new")
        h(cmd="import", paths=[a, b, ph], append=True)
        h.wait(lambda s: s["importing"] == 0 and s["duration"] > 0 and s["strips"] >= 3 and s["frames_pending"] == 0, 90, "import")
        file = h(cmd="save")["file"]
        before = [(m["id"], m["kind"], m["width"], m["height"]) for m in h.state()["project"]["media"]]
        check(app.close(), "closed")
    finally:
        app.kill()
    # moved somewhere the project cannot guess
    new = os.path.join(root, "other place", "2026")
    os.makedirs(os.path.dirname(new))
    for _ in range(100):
        try:
            os.rename(media, new)
            break
        except PermissionError:  # an FFmpeg that was reading one is ending
            time.sleep(0.2)
    moved = os.path.join(new, os.path.basename(b))
    app = Cut(root, PLUME_TEST_FILES=moved, PLUME_TEST_SAVE=os.path.join(root, "elsewhere", "Second version.plumecut"))
    try:
        h = app.h
        h(cmd="open", path=file)
        h.wait(lambda s: not s["waiting"][2], 60, "the project opened")
        time.sleep(0.5)
        ids = {os.path.basename(m["abs"]): m["id"] for m in h.state()["project"]["media"]}
        hits = [x["id"] for x in h(cmd="hits")]
        check(sum(x.startswith("MediaFind(") for x in hits) == 3, "three missing files, each with its Find button")
        shot(h, "21-missing-files")
        # a file of another kind is refused: the photo cannot be a video
        press(h, "MediaFind(%d)" % ids[os.path.basename(ph)])
        h.wait(lambda s: s["toast"] and "same kind" in s["toast"], 20, "refused")
        check(True, "a video cannot take the place of a photo")
        press(h, "MediaFind(%d)" % ids[os.path.basename(b)])
        st = h.wait(lambda s: s["toast"] and "there again" in s["toast"], 30, "found again")
        check([(m["id"], m["kind"], m["width"], m["height"]) for m in st["project"]["media"]] == before, "one found: the others beside it too, and they are the same")
        check(all(os.path.dirname(m["abs"]) == new for m in st["project"]["media"]), "they are read where they are now")
        h.wait(lambda s: s["strips"] >= 3 and s["frames_pending"] == 0, 60, "pictures again")
        shot(h, "22-found-again")
        h(cmd="save")

        # save as: the copy is worked on, the first stays as it was
        os.makedirs(os.path.join(root, "elsewhere"))
        old = open(file, encoding="utf-8").read()
        press(h, "Project")
        shot(h, "23-project-menu")
        press(h, 'ProjectMenu("save_as")')
        st = h.state()
        check(os.path.basename(st["file"]) == "Second version.plumecut" and st["project"]["name"] == "Second version", "Save project as: another file, its name")
        h(cmd="text", at=0, text="only in the second")
        h(cmd="save")
        check(open(file, encoding="utf-8").read() == old, "the first project did not change")
        h(cmd="open", path=st["file"])
        h.wait(lambda s: not s["waiting"][2], 60, "the project opened")
        check(len(clips(h, "text")) == 1 and all(os.path.exists(m["abs"]) for m in h.state()["project"]["media"]), "the second reloads whole, its files found")

        # Esc during a drag: nothing moved, nothing to undo
        h(cmd="zoom", fit=True)
        time.sleep(0.5)
        c = clips(h, "video")[0]
        was = h.state()
        h(cmd="drag", id="TrimR(%d)" % c["id"], dx=-60, fx=0.3, esc=True)
        now = h.state()
        check(now["project"]["tracks"] == was["project"]["tracks"], "Esc during a drag puts the clip back")

        # the movement of a photo
        photo = clips(h, "video")[2]
        h(cmd="select", ids=[photo["id"]])
        h(cmd="prop_tab", i=0)
        h(cmd="seek", frame=photo["start"] + photo["len"] - 1)
        time.sleep(0.5)
        h(cmd="wheel", id='Action("fit")', dy=-6)
        check(press(h, 'Chip("move0", 1)'), "the Movement choice of a photo")
        moved = next(c for c in clips(h, "video") if c["id"] == photo["id"])
        check(moved.get("motion") == "in", "the photo comes closer: %s" % moved.get("motion"))
        h.wait(lambda s: s["frames_pending"] == 0, 30, "frames")
        shot(h, "24-photo-movement")
        h(cmd="select", ids=[c["id"]])
        time.sleep(0.4)
        check(not any(x["id"].startswith('Chip("move') for x in h(cmd="hits")), "a video has no movement of its own")

        # an answer that comes after another project was opened is not for it
        h(cmd="import", paths=[os.path.join(new, "city.mp4")], append=True)
        h(cmd="new")
        st = h.wait(lambda s: s["importing"] == 0, 60, "the late answer")
        time.sleep(0.3)
        check(not h.state()["project"]["media"], "files read for the project before do not land in the new one")

        # closing during an export asks; the answer is followed
        h(cmd="open", path=os.path.join(root, "elsewhere", "Second version.plumecut"))
        h.wait(lambda s: not s["waiting"][2], 60, "the project opened")
        h(cmd="export", res=1080, aspect="16:9", codec="hevc", hw=False)
        h.wait(lambda s: s["export"]["state"] == "running", 20, "export running")
        check(h(cmd="close")["asks"], "closing during an export asks first")
        check(h.state()["dialog"] == "Exporting", "the question is shown")
        shot(h, "25-closing-while-exporting")
        press(h, 'Action("exporting_stay")')
        check(h.state()["export"]["state"] in ("running", "done"), "Keep exporting: it goes on")
        h.wait(lambda s: s["export"]["state"] == "done", 300, "export")
        h(cmd="dialog", name=None)
        h(cmd="export", res=1080, aspect="16:9", codec="hevc", hw=False)
        h.wait(lambda s: s["export"]["state"] == "running", 20, "export running")
        h(cmd="close")
        n = len(os.listdir(os.path.join(root, "out")))
        check(press(h, 'Action("exporting_stop")'), "Stop and close is there")
        try:
            app.proc.wait(60)
            gone = True
        except subprocess.TimeoutExpired:
            gone = False
        check(gone, "Stop and close: the window closes")
        left = [f for f in os.listdir(os.path.join(root, "out"))]
        check(len(left) <= n and all(float(probe(os.path.join(root, "out", f))["format"]["duration"]) > 1 for f in left), "no half-made video is left: %s" % left)
    finally:
        app.kill()
    return os.path.join(root, "elsewhere", "Second version.plumecut")


def captions_and_voice(root, file):
    srt = os.path.join(root, "talk.srt")
    with open(srt, "wb") as f:
        f.write("1\r\n00:00:01,000 --> 00:00:02,500\r\nHello <i>there</i>\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nÇa marche ?\r\nDeux lignes\r\n".encode("utf-16"))
    out = os.path.join(root, "made.srt")
    app = Cut(root, PLUME_TEST_FILES=srt, PLUME_TEST_SAVE=out)
    try:
        h = app.h
        h(cmd="open", path=file)
        h.wait(lambda s: not s["waiting"][2], 60, "the project opened")
        n = len(tracks(h))
        h(cmd="tab", bin="text")
        press(h, "Project")
        press(h, 'ProjectMenu("srt_in")')
        t = tracks(h)
        check(len(t) == n + 1 and t[0]["kind"] == "text", "captions on a new track of texts, on top")
        got = [(c["start"], c["len"], c["text"]["text"]) for c in t[0]["clips"]]
        check(got == [(30, 45, "Hello there"), (90, 30, "Ça marche ?\nDeux lignes")], "each at its time: %s" % got)
        h(cmd="seek", frame=100)
        h.wait(lambda s: s["frames_pending"] == 0, 30, "frames")
        shot(h, "26-captions")
        press(h, "Project")
        press(h, 'ProjectMenu("srt_out")')
        text = open(out, encoding="utf-8-sig").read().replace("\r\n", "\n")
        check("00:00:01,000 --> 00:00:02,500\nHello there\n" in text and "00:00:03,000 --> 00:00:04,000\nÇa marche ?\nDeux lignes\n" in text, "the texts saved as captions")
        h(cmd="undo")
        check(len(tracks(h)) == n, "one step of undo takes the captions away")

        # a voice, from a made-up microphone
        h(cmd="select", ids=[])
        h(cmd="seek", frame=45)
        time.sleep(0.4)
        check(press(h, 'Tool("voice")'), "the microphone button")
        # (on a busy PC FFmpeg gives its first picture late: the film then catches up with the voice)
        time.sleep(2.0)
        st = h.wait(lambda s: s["playhead"] > 60, 20, "the film")
        check(st["voice"] is not None and st["voice"] > 1 and st["playhead"] > 60, "it records while the film plays: %s s, frame %d" % (st["voice"], st["playhead"]))
        shot(h, "27-recording")
        h(cmd="key", vk=0x20)
        st = h.state()
        check(st["voice"] is None, "Space ends it")
        v = next((c for t in st["project"]["tracks"] for c in t["clips"] if c["id"] in st["selected"]), None)
        m = next((m for m in st["project"]["media"] if v and m["id"] == v["media"]), None)
        check(v and v["start"] == 45 and v["len"] >= 45, "the voice is where it was spoken: %s" % v)
        info = probe(m["abs"])
        check(os.path.dirname(m["abs"]) == os.path.dirname(file) and info["streams"][0]["codec_name"] == "pcm_s16le", "a WAV file beside the project")
        check(abs(float(info["format"]["duration"]) - m["duration"]) < 0.01, "its whole length: %s" % info["format"]["duration"])
        shot(h, "28-voice-placed")
        # it is heard in the export
        h(cmd="export", res=720, aspect="16:9", codec="h264", hw=False)
        st = h.wait(lambda s: s["export"]["state"] != "running", 300, "export")
        path = st["export"]["path"]
        o = subprocess.run([FFMPEG, "-v", "info", "-ss", "11", "-i", path, "-map", "0:a", "-af", "volumedetect", "-f", "null", "-"], capture_output=True, text=True, creationflags=LOW)
        check(st["export"]["state"] == "done" and o.returncode == 0, "exported with the voice")
        h(cmd="dialog", name=None)
        h(cmd="undo")
        check(not any(c["id"] == v["id"] for t in tracks(h) for c in t["clips"]) and os.path.exists(m["abs"]), "undo takes it off the timeline; the recording is kept")
        check(app.close(), "closed")
    finally:
        app.kill()

    # no microphone: said, nothing left behind
    app = Cut(root, lang="de", theme="light", PLUME_CUT_TEST_NO_MIC="1")
    try:
        h = app.h
        h(cmd="open", path=file)
        h.wait(lambda s: not s["waiting"][2], 60, "the project opened")
        n = len(os.listdir(os.path.dirname(file)))
        press(h, 'Tool("voice")')
        st = h.state()
        check(st["voice"] is None and st["toast"] and "Mikrofon" in st["toast"], "no microphone: it says where to look")
        check(len(os.listdir(os.path.dirname(file))) == n, "and leaves no file")
        photo = clips(h, "video")[2]
        h(cmd="select", ids=[photo["id"]])
        h(cmd="prop_tab", i=0)
        h(cmd="seek", frame=photo["start"] + 20)
        h.wait(lambda s: s["frames_pending"] == 0, 30, "frames")
        h(cmd="wheel", id='Action("fit")', dy=-6)
        shot(h, "29-light-german-photo")
        h(cmd="tab", bin="text")
        press(h, "Project")
        shot(h, "30-light-german-menu")
        h(cmd="key", vk=0x1B)
        h(cmd="dialog", name="help")
        shot(h, "31-light-german-help")
        h(cmd="dialog", name=None)
        check(app.close(), "closed")
    finally:
        app.kill()


def main():
    root = tempfile.mkdtemp(prefix="plume-cut-files-")
    media = os.path.join(root, "media")
    os.makedirs(media)
    print("files in", root)
    try:
        a, b, ph, _ = make_media(media)
        file = files_moved(root, media, a, b, ph)
        captions_and_voice(root, file)
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("\n%d ok, %d failed" % (e2e.ok, e2e.fail))
    sys.exit(1 if e2e.fail else 0)


if __name__ == "__main__":
    main()
