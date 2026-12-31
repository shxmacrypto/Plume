"""What other programs copy, as they really write it, and what Plume Clipboard keeps of it: a page's "copy" button, a private window, data given
late, a clipboard held by another program, a program that is gone.

It runs in a window station of its own, which has its own clipboard and no screen: the clipboard of the person is never read nor written (checked:
the script stops if it finds itself in theirs). Only one at a time on a PC: a session has one such station.

Build first:  cargo build --profile fast -p plume-clipboard --features test-hook
Run:          CLIPBOARD_EXE=<the built exe> python apps/clipboard/tests/ui/test_copies.py [words of a test's name]
              ... test_copies.py --browser chrome|msedge     the buttons of a page in a real browser (needs Playwright for Python)
"""
import ctypes, json, os, subprocess, sys, tempfile, threading, time
from ctypes import wintypes as w

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
u, k = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
P = ctypes.c_void_p
for f in (u.CreateWindowStationW, u.CreateDesktopW, u.GetProcessWindowStation, u.CreateWindowExW, u.SetClipboardData, u.DefWindowProcW, k.GlobalAlloc,
          k.GlobalLock, k.CreateJobObjectW, k.GetModuleHandleW):
    f.restype = P
u.SetClipboardData.argtypes, k.GlobalLock.argtypes, k.GlobalUnlock.argtypes = [w.UINT, P], [P], [P]
u.DefWindowProcW.argtypes = [P, w.UINT, P, P]
u.OpenClipboard.argtypes = u.SetProcessWindowStation.argtypes = u.DestroyWindow.argtypes = [P]
u.PostMessageW.argtypes = u.SendMessageW.argtypes = [P, w.UINT, P, P]
u.IsWindowVisible.argtypes = [P]


def station():
    name = ctypes.create_unicode_buffer(256)
    u.GetUserObjectInformationW(P(u.GetProcessWindowStation()), 2, name, 512, None)
    return name.value


def again_elsewhere():
    """This script again, in a window station of its own, in a job: whatever it starts ends with it."""
    class SI(ctypes.Structure):
        _fields_ = [("cb", w.DWORD), ("r", w.LPWSTR), ("desk", w.LPWSTR), ("title", w.LPWSTR)] + [(n, w.DWORD) for n in ("x", "y", "xs", "ys", "xc", "yc", "fill", "flags")] + [("show", w.WORD), ("r2", w.WORD), ("r3", P), ("i", w.HANDLE), ("o", w.HANDLE), ("e", w.HANDLE)]

    class PI(ctypes.Structure):
        _fields_ = [("p", w.HANDLE), ("t", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]

    class LIMIT(ctypes.Structure):
        _fields_ = [("a", ctypes.c_int64), ("b", ctypes.c_int64), ("flags", w.DWORD), ("c", ctypes.c_size_t), ("d", ctypes.c_size_t), ("e", w.DWORD), ("f", ctypes.c_size_t), ("g", w.DWORD), ("h", w.DWORD), ("io", ctypes.c_uint64 * 6), ("m", ctypes.c_size_t * 4)]
    theirs, before = P(u.GetProcessWindowStation()), u.GetClipboardSequenceNumber()
    mine = u.CreateWindowStationW(None, 0, 0xF037F, None)
    assert mine and u.SetProcessWindowStation(mine), ctypes.get_last_error()
    name, desk = station(), "plume%d" % os.getpid()
    assert name.lower() != "winsta0"
    assert u.CreateDesktopW(desk, None, None, 0, 0x10000000, None), ctypes.get_last_error()
    u.SetProcessWindowStation(theirs)
    import msvcrt
    with tempfile.TemporaryFile() as out, open(os.devnull) as nothing:
        si, pi, li = SI(), PI(), LIMIT()
        si.cb, si.desk, si.flags = ctypes.sizeof(SI), name + "\\" + desk, 0x100
        si.i, si.o = msvcrt.get_osfhandle(nothing.fileno()), msvcrt.get_osfhandle(out.fileno())
        si.e = si.o
        for h in (si.i, si.o):
            os.set_handle_inheritable(h, True)
        job, li.flags = k.CreateJobObjectW(None, None), 0x2000
        k.SetInformationJobObject(w.HANDLE(job), 9, ctypes.byref(li), ctypes.sizeof(li))
        line = ctypes.create_unicode_buffer(subprocess.list2cmdline([sys.executable, "-u"] + sys.argv))
        assert k.CreateProcessW(None, line, None, None, True, 0x08000004, None, None, ctypes.byref(si), ctypes.byref(pi)), ctypes.get_last_error()
        assert k.AssignProcessToJobObject(w.HANDLE(job), w.HANDLE(pi.p)), ctypes.get_last_error()
        k.ResumeThread(w.HANDLE(pi.t))
        late, code = k.WaitForSingleObject(w.HANDLE(pi.p), 240_000), w.DWORD()
        k.GetExitCodeProcess(w.HANDLE(pi.p), ctypes.byref(code))
        k.TerminateJobObject(w.HANDLE(job), 1)
        out.seek(0)
        print(out.read().decode("utf-8", "replace"))
    print("(in %s; the clipboard of the person: number %d before, %d after)" % (name, before, u.GetClipboardSequenceNumber()))
    sys.exit(1 if late else code.value)


if station().lower() == "winsta0":
    again_elsewhere()

from test_clipboard import Clip, eq, until  # noqa: E402 (the same driver)

TEXT, HDROP = 13, 15
URL = "https://www.github.com/owner/repo?token=SECRETQUERY#part"


def fmt(name):
    return u.RegisterClipboardFormatW(name) if isinstance(name, str) else name


def memory(data):
    h = k.GlobalAlloc(2, len(data))
    ctypes.memmove(k.GlobalLock(h), data, len(data))
    k.GlobalUnlock(h)
    return h


def z16(s):
    return s.encode("utf-16-le") + b"\0\0"


def html(fragment, url=URL):
    """The HTML Format as Chromium writes it."""
    head = "Version:0.9\r\nStartHTML:%010d\r\nEndHTML:%010d\r\nStartFragment:%010d\r\nEndFragment:%010d\r\n" + ("SourceURL:%s\r\n" % url if url else "")
    a, b = "<html>\r\n<body>\r\n<!--StartFragment-->", "<!--EndFragment-->\r\n</body>\r\n</html>"
    n = len((head % (0, 0, 0, 0)).encode())
    f = len(fragment.encode())
    return (head % (n, n + len(a) + f + len(b), n + len(a), n + len(a) + f) + a + fragment + b).encode() + b"\0"


class Other:
    """Another program: a window, on a thread that answers Windows. `late`: how many times it gives nothing when asked for its text."""

    def __init__(self):
        self.jobs, self.late, self.text, self.hwnd, self.asked = [], 0, None, None, 0
        ready = threading.Event()

        def run():
            def proc(h, m, a, b):
                if m == 0x0400:
                    self.jobs.pop(0)()
                    return 0
                if m == 0x0305 and a == TEXT:
                    self.asked += 1
                    if self.asked > self.late:
                        u.SetClipboardData(TEXT, memory(z16(self.text)))
                    return 0
                return u.DefWindowProcW(h, m, a, b)
            T = ctypes.WINFUNCTYPE(P, P, w.UINT, P, P)

            class WC(ctypes.Structure):
                _fields_ = [("style", w.UINT), ("proc", T), ("a", ctypes.c_int), ("b", ctypes.c_int), ("inst", P), ("c", P), ("d", P), ("e", P), ("f", w.LPCWSTR), ("name", w.LPCWSTR)]
            self.keep = T(proc)
            c = WC(proc=self.keep, name="OtherProgram%d" % id(self), inst=k.GetModuleHandleW(None))
            assert u.RegisterClassW(ctypes.byref(c))
            self.hwnd = u.CreateWindowExW(0, c.name, "other", 0, 0, 0, 9, 9, None, None, P(c.inst), None)
            ready.set()
            m = w.MSG()
            while u.GetMessageW(ctypes.byref(m), None, 0, 0) > 0:
                u.DispatchMessageW(ctypes.byref(m))
        threading.Thread(target=run, daemon=True).start()
        ready.wait(10)

    def do(self, job):
        done, out = threading.Event(), []

        def go():
            try:
                out.append(job())
            finally:
                done.set()
        self.jobs.append(go)
        u.PostMessageW(self.hwnd, 0x0400, None, None)
        assert done.wait(20) and out, "the other program failed"
        return out[0]

    def _open(self):
        for _ in range(200):
            if u.OpenClipboard(self.hwnd):
                return
            time.sleep(0.005)
        raise RuntimeError("clipboard busy")

    def copies(self, *writes):
        """Each of `writes` ([(format, bytes or None: given when asked)]) is one change of the clipboard, one right after the other."""
        def job():
            for write in writes:
                self._open()
                u.EmptyClipboard()
                for name, data in write:
                    u.SetClipboardData(fmt(name), memory(data) if data is not None else None)
                u.CloseClipboard()
            return True
        self.do(job)

    def holds(self, seconds, write):
        def job():
            self._open()
            u.EmptyClipboard()
            for name, data in write:
                u.SetClipboardData(fmt(name), memory(data))
            # (Windows tells of the change when the clipboard is closed; another program then takes it at once)
            u.CloseClipboard()
            self._open()
            time.sleep(seconds)
            u.CloseClipboard()
            return True
        self.do(job)


def page(text=None, more=(), url=URL):
    """What a page's button puts there: Chromium's order."""
    out = [(TEXT, z16(text))] if text is not None else []
    return out + list(more) + [("Chromium internal source URL", url.encode() + b"\0")]


other = Other()


def tops(c, n=1):
    return [(i["text"], i.get("site"), i["count"]) for i in c.state()["items"][:n]]


def kept(c, text, seconds=5):
    assert until(lambda: [i["text"] for i in c.state()["items"][:1]] == [text], seconds), (text, tops(c, 3), c.state()["log"][-4:])
    return c.state()["items"][0]


def a_copy_button(c):
    other.copies(page("npm install left-pad"))
    i = kept(c, "npm install left-pad")
    eq((i["app"], i.get("site"), i["count"]), (os.path.basename(sys.executable).lower(), "github.com", 1))
    # with its formatting and a picture of it: the text, and its formatting without the address of the page
    other.copies([("PNG", b"\x89PNG not a picture"), ("HTML Format", html("<b>rich</b> text"))] + page("rich text"))
    i = kept(c, "rich text")
    eq((i["html"], i.get("site")), (True, "github.com"))
    c.close()
    assert not any(b"SECRETQUERY" in d for d in files(c)), "the whole address was kept"


a_copy_button.env = {"PLAIN": "1"}


def files(c):
    folder = os.path.join(c.folder, "data")
    return [open(os.path.join(folder, n), "rb").read() for n in os.listdir(folder) if os.path.isfile(os.path.join(folder, n))]


def a_button_that_gives_only_html(c):
    other.copies(page(more=[("HTML Format", html("<style>p{}</style><p>only <b>html</b>&nbsp;here &amp; there</p><p>two</p>"))]))
    i = kept(c, "only html here & there two")
    eq(i.get("site"), "github.com")
    svg = '<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>'
    other.copies(page(more=[("image/svg+xml", svg.encode() + b"\0")]))
    kept(c, svg[:60] + "…" if len(svg) > 60 else svg)


def a_private_window(c):
    other.copies(page("before"))
    kept(c, "before")
    no = b"\0\0\0\0"
    other.copies(page("seen by nobody", url="https://secret.example/") + [("CanIncludeInClipboardHistory", no), ("CanUploadToCloudClipboard", no)])
    assert until(lambda: "skipped: private" in c.state()["log"]), c.state()["log"]
    eq(tops(c, 9), [("before", "github.com", 1)])
    assert "secret.example" not in json.dumps(c.state())


def two_changes_at_once(c):
    """A page that writes twice, or a program that gives its data and then writes it for good: the last one, counted once."""
    other.copies(page("first"), page("second"))
    kept(c, "second")
    time.sleep(0.3)
    eq(c.state()["items"][0]["count"], 1, "counted for each message of Windows")
    other.copies(page("same"), page("same"))
    kept(c, "same")
    time.sleep(0.3)
    eq(c.state()["items"][0]["count"], 1, "one copy written in two times")


def the_data_comes_late(c):
    other.text, other.late, other.asked = "given when asked", 0, 0
    other.copies([(TEXT, None)])
    kept(c, "given when asked")
    # nothing at first (a busy Excel), then it answers
    other.text, other.late, other.asked = "at last", 2, 0
    other.copies([(TEXT, None)])
    kept(c, "at last")


def held_by_another_program(c):
    other.holds(1.0, page("held a second"))
    kept(c, "held a second")


def the_program_is_gone(c):
    code = ("import sys;sys.argv=['x'];import ctypes as t;u=t.WinDLL('user32');k=t.WinDLL('kernel32');k.GlobalAlloc.restype=k.GlobalLock.restype=t.c_void_p;"
            "k.GlobalLock.argtypes=k.GlobalUnlock.argtypes=[t.c_void_p];u.SetClipboardData.argtypes=[t.c_uint,t.c_void_p];d='left behind'.encode('utf-16le')+b'\\0\\0';"
            "u.OpenClipboard(None);u.EmptyClipboard();h=k.GlobalAlloc(2,len(d));t.memmove(k.GlobalLock(h),d,len(d));k.GlobalUnlock(h);u.SetClipboardData(13,h);u.CloseClipboard()")
    subprocess.run([sys.executable, "-c", code], check=True, creationflags=0x08000000)
    eq(kept(c, "left behind")["app"], "")


def dotnet_counts_once(c):
    """Data given through OLE, then written for good (Firefox, Office and .NET do it): two changes, one copy, and reading it
    never makes the copy of that program fail."""
    # (a program started again each time: its first copy is the slowest between the two)
    ps = "Add-Type -A System.Windows.Forms; [Windows.Forms.Clipboard]::SetDataObject('from dotnet %d', $true)"
    for n in range(8):
        r = subprocess.run(["powershell.exe", "-NoProfile", "-STA", "-Command", ps % n], capture_output=True, text=True, creationflags=0x08000000)
        eq(r.returncode, 0, "its copy failed: " + r.stderr[:300])
        eq(kept(c, "from dotnet %d" % n)["app"], "powershell.exe")
    time.sleep(0.4)
    eq([i["count"] for i in c.state()["items"]], [1] * 8)


def plume_does_not_keep_its_own(c):
    """What Plume puts back itself is no new copy; what another program copies right after it is one."""
    c.add("  one  ")
    c.add("two")
    c.cmd("snippet", name="Sig", trigger=";sig", text="Best,\nMe")
    for n in range(6):
        # (from the panel: a window that no screen shows is not drawn, so it has no line to click)
        c.open_panel()
        c.panel("type", text="one", quick=True)
        c.panel("key", vk=0x0D, quick=True)
        c.open_panel()
        c.panel("type", text=";sig", quick=True)
        c.panel("key", vk=0x0D, quick=True)
        other.copies(page("after %d" % n))
        kept(c, "after %d" % n)
    texts = [i["text"] for i in c.state()["items"]]
    eq(sorted(texts), sorted(["one", "two"] + ["after %d" % n for n in range(6)]), "its own were kept")


plume_does_not_keep_its_own.env = {"PLUME_CLIPBOARD_FAKE_INPUT": ""}


def a_site_that_is_ignored(c):
    c.cmd("set", key="ignored_sites", value=["github.com"])
    other.copies(page("from github"))
    other.copies(page("from a part of it", url="https://gist.github.com/x"))
    time.sleep(0.3)
    eq(tops(c), [])
    other.copies(page("elsewhere", url="https://notgithub.com/x"))
    eq(kept(c, "elsewhere").get("site"), "notgithub.com")


BUTTONS = """<!doctype html><meta charset=utf8><textarea id=ta>from a textarea</textarea><script>
const png=()=>new Promise(r=>{const c=document.createElement('canvas');c.width=40;c.height=20;c.getContext('2d').fillRect(5,5,9,9);c.toBlob(r,'image/png')});
const T=(s,t='text/plain')=>new Blob([s],{type:t}), C=navigator.clipboard, W=o=>C.write([new ClipboardItem(o)]);
const F={writeText:()=>C.writeText('npm install left-pad'),
rich:async()=>W({'text/plain':T('rich text'),'text/html':T('<b>rich</b> text','text/html'),'image/png':await png()}),
exec:()=>{document.getElementById('ta').select();document.execCommand('copy')},
event:()=>{document.addEventListener('copy',e=>{e.clipboardData.setData('text/plain','from the event');e.preventDefault()},{once:true});document.execCommand('copy')},
picture:async()=>W({'image/png':await png()}),
html:()=>W({'text/html':T('<p>only <b>html</b> here</p>','text/html')}),
twice:async()=>{await C.writeText('first of two');await C.writeText('second of two')},
late:()=>W({'text/plain':new Promise(r=>setTimeout(()=>r(T('came late')),400))})};
for(const k in F){const b=document.createElement('button');b.id=k;b.textContent=k;b.onclick=F[k];document.body.append(b)}</script>"""
WANT = dict(writeText="npm install left-pad", rich="rich text", exec="from a textarea", event="from the event", picture="40 × 20", html="only html here",
            twice="second of two", late="came late")


def browser(c, which):
    import http.server
    from playwright.sync_api import sync_playwright

    class H(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("content-type", "text/html")
            self.end_headers()
            self.wfile.write(BUTTONS.encode())

        def log_message(self, *_):
            pass
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    at, how = "http://localhost:%d/page?token=SECRETQUERY" % server.server_port, dict(channel=which, headless=False, args=["--disable-gpu"])
    bad = 0
    with sync_playwright() as pw:
        ctx = pw.chromium.launch_persistent_context(tempfile.mkdtemp(prefix="plume-clipboard-browser-"), **how)
        p = ctx.new_page()
        p.goto(at)
        for b, want in WANT.items():
            p.click("#" + b)
            ok = until(lambda: [i["text"] for i in c.state()["items"][:1]] == [want], 4)
            bad += not ok
            print("  %-10s %s %s" % (b, "ok  " if ok else "LOST", tops(c)))
        ctx.close()
        n = len(c.state()["items"])
        b = pw.chromium.launch(**how)
        p = b.new_context().new_page()
        p.goto(at)
        p.click("#writeText")
        ok = until(lambda: "skipped: private" in c.state()["log"], 4) and len(c.state()["items"]) == n
        bad += not ok
        print("  private    %s" % ("ok, not kept" if ok else "KEPT"))
        b.close()
    c.close()
    assert not any(b"SECRETQUERY" in d for d in files(c)), "the whole address was kept"
    assert not bad, "%d lost" % bad


def run(test, *a, **env):
    env = {"PLUME_CLIPBOARD_LISTEN": "1", **env}
    plain = env.pop("PLAIN", None)
    folder = tempfile.mkdtemp(prefix="plume-clipboard-copies-")
    os.makedirs(os.path.join(folder, "data"))
    if plain:
        # (not encrypted: what is on the disk can be read by the test)
        with open(os.path.join(folder, "data", "settings.json"), "w") as f:
            f.write('{"encrypt": false}')
    if env.get("PLUME_CLIPBOARD_FAKE_INPUT") == "":
        # the clipboard of this station is really written, but no key is pressed
        env.pop("PLUME_CLIPBOARD_FAKE_INPUT")
        real = subprocess.Popen

        def popen(cmd, env=None, **kw):
            env.pop("PLUME_CLIPBOARD_FAKE_INPUT", None)
            return real(cmd, env=env, **kw)
        subprocess.Popen = popen
        try:
            c = Clip(folder, **env)
        finally:
            subprocess.Popen = real
        c.cmd("set", key="paste", value=False)
    else:
        c = Clip(folder, **env)
    try:
        test(c, *a)
    finally:
        if c.p.poll() is None:
            c.close()


if __name__ == "__main__":
    if sys.argv[1:2] == ["--browser"]:
        run(browser, sys.argv[2], PLAIN="1")
        print("ok")
        sys.exit(0)
    tests = [a_copy_button, a_button_that_gives_only_html, a_private_window, two_changes_at_once, the_data_comes_late, held_by_another_program,
             the_program_is_gone, dotnet_counts_once, plume_does_not_keep_its_own, a_site_that_is_ignored]
    want, bad = " ".join(sys.argv[1:]), 0
    for t in [t for t in tests if want in t.__name__.replace("_", " ")]:
        try:
            run(t, **getattr(t, "env", {}))
            print("ok   ", t.__name__)
        except Exception as e:
            bad += 1
            print("FAIL ", t.__name__, "|", type(e).__name__, str(e)[:500])
    sys.exit(1 if bad else 0)
