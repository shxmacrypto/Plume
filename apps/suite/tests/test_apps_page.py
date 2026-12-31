"""The Apps page in a sandbox: installs asked one after the other wait for each other, "Install all", a failure gives up
the ones waiting, the menu of an app (dots, right click), the search, the closed section of the apps without updates, closing
the window while an app is being removed or installed. The installer is a stand-in (fake_setup.rs) and the
"programs" it writes are text files that cannot run.

    python test_apps_page.py <plume-suite.exe, test-hook build>      (rustc must be in PATH)

Sandbox: own LOCALAPPDATA / APPDATA under %TEMP%\\plume-suite-apps-page, PLUME_SETUP_SANDBOX, test keys, port 47868. The
window opens without the focus; only the hub started here is closed, by its process id.
"""
import json, os, shutil, socket, subprocess, sys, time

sys.stdout.reconfigure(encoding="utf-8")
HUB = os.path.abspath(sys.argv[1])
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(os.environ["TEMP"], "plume-suite-apps-page")
PORT = 47868
WEB, FEX, MAIL, VIEWER, LAUNCHER, CLIP, CONVERT, CUT, BOOST = 0, 1, 2, 3, 6, 12, 15, 17, 19
MEDIA, TASK, PDF, CALENDAR, NOTEPAD = RETIRED = 8, 9, 13, 14, 16  # no more updates: in a closed section at the end
fails = []


def check(what, ok, got=None):
    print(("PASS " if ok else "FAIL ") + what + ("" if ok else "   got: %r" % (got,)), flush=True)
    if not ok:
        fails.append(what)


shutil.rmtree(ROOT, ignore_errors=True)
LOCAL, ROAMING = os.path.join(ROOT, "local"), os.path.join(ROOT, "roaming")
DIR = os.path.join(LOCAL, "Programs", "Plume")
for d in (ROAMING, DIR, os.path.join(LOCAL, "Plume", "Suite"), os.path.join(ROOT, "desktop")):
    os.makedirs(d)
subprocess.run(["rustc", "-O", "-C", "link-args=-mwindows", "-o", os.path.join(DIR, "PlumeSetup.exe"), os.path.join(HERE, "fake_setup.rs")], check=True)
env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PLUME_")}
env.update(LOCALAPPDATA=LOCAL, APPDATA=ROAMING, PLUME_SETUP_SANDBOX="1", PLUME_SUITE_TEST_KEY="1", PLUME_SUITE_DESKTOP=os.path.join(ROOT, "desktop"),
           PLUME_DEFAULTS_ROOT=r"Software\PlumeSuiteAppsPageTest", PLUME_SUITE_TEST_PORT=str(PORT), PLUME_SUITE_NOACTIVATE="1", PLUME_SUITE_LANG="en",
           PLUME_SUITE_FAKE_METERED="1")
hub = subprocess.Popen([HUB], env=env, cwd=ROOT)


def calls():
    p = os.path.join(DIR, "fake-calls.txt")
    return open(p).read().split("\n")[:-1] if os.path.isfile(p) else []


def fail_on(key):
    open(os.path.join(DIR, "fake-fails.txt"), "w").write(key)


try:
    for _ in range(120):
        try:
            so = socket.create_connection(("127.0.0.1", PORT), 20)
            break
        except OSError:
            time.sleep(0.25)
    f = so.makefile("rw", encoding="utf-8", newline="\n")

    def h(cmd, **more):
        f.write(json.dumps(dict(more, cmd=cmd)) + "\n")
        f.flush()
        return json.loads(f.readline())

    def hits():
        time.sleep(0.35)  # an image goes by
        return [x["id"] for x in h("hits")]

    def press(i, app=None, **more):
        if app is not None:
            h("reveal", app=app)
        time.sleep(0.35)
        return h("click", id=i, **more)

    def idle(timeout=40):
        end = time.time() + timeout
        while time.time() < end:
            s = h("state")
            if s["busy"] is None and not s["queue"]:
                return s
            time.sleep(0.1)
        raise RuntimeError("still installing")

    h("resize", w=1160, h=1000)
    ids = hits()
    check("nothing installed: Install on every app, Install all, no tile", "InstallAll" in ids and "Install(0)" in ids and not any(i.startswith("Open(") for i in ids), ids)

    # the apps that get no more updates: a closed section at the end
    def of(ids, i):
        return any(x in ("Install(%d)" % i, "Open(%d)" % i) for x in ids)

    h("wheel", dy=-50)
    ids = hits()
    check("the apps without updates are not shown, only their heading", "Retired" in ids and not any(of(ids, i) for i in RETIRED), ids)
    check("closed at the start", h("state")["retired_open"] is False)
    press("Retired")
    h("wheel", dy=-50)
    ids = hits()
    check("a press on the heading shows the five", h("state")["retired_open"] and all(of(ids, i) for i in RETIRED), ids)
    press("Install(%d)" % PDF, PDF)
    s = idle()
    check("one of them can still be installed", s["installed"][PDF] and calls() == ["--install pdf"], calls())
    h("tab", tab="today")
    h("tab", tab="apps")
    h("wheel", dy=-50)
    ids = hits()
    check("installed, it is a tile of that section, with its menu", "Open(%d)" % PDF in ids and "More(%d)" % PDF in ids and "Retired" in ids, ids)
    press("Retired")
    h("wheel", dy=-50)
    check("closed again, the installed one is away too", not any(of(hits(), i) for i in RETIRED) and not h("state")["retired_open"])
    h("find", text="pdf")
    ids = hits()
    check("a search still finds it", "Open(%d)" % PDF in ids and "Retired" not in ids, ids)
    h("find", esc=True)
    os.remove(os.path.join(DIR, "fake-calls.txt"))
    h("wheel", dy=50)

    # three in a row: the first runs, the two others wait, in order; one of them is given up
    press("Install(%d)" % CLIP, CLIP)
    press("Install(%d)" % CONVERT, CONVERT)
    press("Install(%d)" % LAUNCHER, LAUNCHER)
    s = h("state")
    check("the next ones wait for the first", s["busy"] == {"app": CLIP, "install": True} and s["queue"] == [CONVERT, LAUNCHER], (s["busy"], s["queue"]))
    press("Install(%d)" % CUT, CUT)
    press("Install(%d)" % CUT, CUT)
    s = idle()
    check("one after the other, in the order asked", calls() == ["--install clipboard", "--install convert", "--install launcher"], calls())
    check("Install pressed again while it waits: no longer", not s["installed"][CUT], s["installed"])
    check("all three installed", all(s["installed"][i] for i in (CLIP, CONVERT, LAUNCHER)), s["installed"])
    check("no message for what went well", s["toast"] is None, s["toast"])
    check("they stay where Install was, with Open and their menu", set(s["fresh"]) >= {CLIP, CONVERT, LAUNCHER}, s["fresh"])
    h("reveal", app=CLIP)
    ids = hits()
    check("Open and the dots are there", "Open(%d)" % CLIP in ids and "More(%d)" % CLIP in ids, ids)
    h("tab", tab="today")
    s = h("tab", tab="apps")
    check("back on the page, they are among the installed ones", s["fresh"] == [], s["fresh"])

    # a failure: said once, and what waited is given up
    n = len(calls())
    fail_on("fex")
    press("Install(%d)" % FEX, FEX)
    press("Install(%d)" % MAIL, MAIL)
    s = idle()
    check("a failed install is said", s["toast"] is not None and not s["installed"][FEX], s["toast"])
    check("the one waiting is given up", calls()[n:] == ["--install fex"] and not s["installed"][MAIL], calls()[n:])
    os.remove(os.path.join(DIR, "fake-fails.txt"))

    # the menu of an app: the dots, a right click; Remove asks first
    press("More(%d)" % CLIP, CLIP)
    ids = hits()
    check("the dots open the menu, with Remove", "Remove(%d)" % CLIP in ids and h("state")["menu"]["app"] == CLIP, ids)
    h("key", vk=0x1B)
    press("Open(%d)" % CLIP, CLIP, right=True)
    s = h("state")
    check("a right click opens it too", s["menu"] and s["menu"]["app"] == CLIP, s["menu"])
    hits()
    h("click", id="Remove(%d)" % CLIP)
    s = h("state")
    check("Remove closes the menu and asks", s["menu"] is None and s["confirm"] == CLIP, (s["menu"], s["confirm"]))
    h("key", vk=0x1B)
    check("Esc: nothing removed", h("state")["confirm"] is None and h("refresh")["installed"][CLIP])

    # the search
    h("find", text="history")
    ids = hits()
    check("a word of what the app is finds it, and only it", "Open(%d)" % CLIP in ids and "Open(%d)" % CONVERT not in ids and not any(i.startswith("Install(") for i in ids), ids)
    s = h("find", enter=True)
    # (the stand-in cannot run: that it was asked to open shows as the message of a failure)
    check("Enter opens it", s["toast"] == "That did not work (error open).", s["toast"])
    h("find", text="zzzz")
    ids = hits()
    check("no answer: no app", not any(i.startswith(("Open(", "Install(")) for i in ids), ids)
    s = h("find", esc=True)
    check("Esc: every app again", s["query"] == "" and "Open(%d)" % CONVERT in hits(), s["query"])

    # everything else at once; the app that does not fully work is left to the person
    n = len(calls())
    h("wheel", dy=50)
    press("InstallAll")
    s = idle(90)
    left = [i for i, on in enumerate(s["installed"]) if not on]
    check("Install all installs all the others but Plume Viewer and the apps without updates", left == [VIEWER, MEDIA, TASK, CALENDAR, NOTEPAD], left)
    asked = calls()[n:]
    check("each asked once", len(asked) == len(set(asked)) and not {"--install %s" % k for k in ("viewer", "media", "task", "calendar", "notepad")} & set(asked), asked)

    # the window closed while a removal waits for an answer: Plume Suite ends at once, and the removal goes on
    asks, clip = os.path.join(DIR, "fake-asks.txt"), os.path.join(DIR, "plume-clipboard.exe")
    open(asks, "w").close()
    h("tab", tab="apps")
    press("More(%d)" % CLIP, CLIP)
    hits()
    h("click", id="Remove(%d)" % CLIP)
    hits()
    h("click", id="DialogOk")
    time.sleep(2)
    s = h("state")
    check("the removal waits for its answer", s["busy"] == {"app": CLIP, "install": False} and os.path.isfile(clip), s["busy"])
    h("close")
    try:
        hub.wait(4)
    except subprocess.TimeoutExpired:
        pass
    check("closed meanwhile, Plume Suite ends without waiting for it", hub.poll() == 0, hub.poll())
    os.remove(asks)
    end = time.time() + 6
    while os.path.isfile(clip) and time.time() < end:
        time.sleep(0.1)
    check("the removal still reaches its end", not os.path.isfile(clip))
    if hub.poll() is None:
        hub.wait(10)

    # opened again: the app is gone from the page; an installation, on the contrary, is waited for
    try:
        f.close()
    except OSError:
        pass
    hub = subprocess.Popen([HUB], env=env, cwd=ROOT)
    for _ in range(120):
        try:
            so = socket.create_connection(("127.0.0.1", PORT), 20)
            break
        except OSError:
            time.sleep(0.25)
    f = so.makefile("rw", encoding="utf-8", newline="\n")
    s = h("state")
    check("opened again, the removed app is among those to install", not s["installed"][CLIP] and s["installed"][CONVERT], s["installed"])
    if s["screen"]:
        h("key", vk=0x1B)
    h("tab", tab="apps")
    press("Install(%d)" % CLIP, CLIP)
    time.sleep(0.3)
    h("close")
    hub.wait(10)
    check("closed during an installation, it ends once the app is there", os.path.isfile(clip))
    try:
        f.close()
    except OSError:
        pass
finally:
    try:
        h("close")
    except Exception:
        pass
    try:
        hub.wait(10)
    except subprocess.TimeoutExpired:
        hub.kill()
    subprocess.run(["reg", "delete", r"HKCU\Software\PlumeSuiteAppsPageTest", "/f"], capture_output=True)
left = subprocess.run(["powershell", "-NoProfile", "-Command", "@(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -like '*plume-suite-apps-page*' }).Count"], capture_output=True, text=True).stdout.strip()
check("nothing of the sandbox still runs", left == "0", left)
print("ALL PASS" if not fails else "%d FAILED" % len(fails))
sys.exit(1 if fails else 0)
