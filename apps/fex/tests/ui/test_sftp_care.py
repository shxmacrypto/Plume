import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# What Plume FEx takes care of with a server: a rename never takes the place of another file, a file opened from a server
# is a copy that keeps what a person saved in it, a folder comes with all that can come, and Cancel stops the transfer
# under way without costing the next one. Two local servers, no network: the one of Git for Windows, and fake_sftp.py.
SERVER = r"C:\PROGRA~1\Git\usr\lib\ssh\sftp-server.exe"
CLIENT = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32", "OpenSSH", "sftp.exe")
check = Checks()
if not (os.path.isfile(SERVER) and os.path.isfile(CLIENT)):
    print("SKIP: needs Windows' sftp.exe and the sftp-server.exe of Git for Windows")
    check.done()
    sys.exit(0)

d = fixture("fixture-sftp-care")
for folder in ("one", "two"):
    os.makedirs(os.path.join(d, folder))
    with open(os.path.join(d, folder, "notes.txt"), "w") as f:
        f.write("server " + folder)
BIG = 600 * 1024 * 1024
with open(os.path.join(d, "Gamma", "big.bin"), "wb") as f:
    f.truncate(BIG)
with open(os.path.join(d, "Gamma", "small.txt"), "w") as f:
    f.write("small")
local = os.path.join(OUT, "sftp-care")
shutil.rmtree(local, ignore_errors=True)
down, temp, opened = (os.path.join(local, n) for n in ("downloads", "temp", "opened.txt"))
os.makedirs(down)
os.makedirs(temp)
up = os.path.join(local, "up.bin")
with open(up, "wb") as f:
    f.truncate(BIG)
p = os.path.abspath(d).replace("\\", "/")
URL = "sftp://test@local/" + p[0].lower() + p[2:]
common = {"PLUME_TEST_FOLDER": down, "PLUME_TEST_FILES": up, "PLUME_FEX_TEST_OPEN": opened, "TEMP": temp, "TMP": temp, "PLUME_SUITE_LANG": "en"}


def start(server, fresh=True):
    env = dict(common, PLUME_FEX_SFTP_DIRECT=server, PATH=r"C:\Program Files\Git\usr\bin" + os.pathsep + os.environ.get("PATH", ""))
    x = Fex(local, port=47830, env=env, fresh=fresh)
    x.wait()
    return x


def ready(pred=lambda s: True, what="ready", timeout=40):
    return x.wait(lambda s: s["load"] == "ready" and not s["stale"] and not s["busy"] and pred(s), timeout=timeout, what=what)


def go(url):
    x.key(ord("L"), ctrl=True); x.edit(url); x.editkey(VK["ENTER"])
    return ready(lambda s: s["loc"] == url, url)


def row(name):
    return "Row(%d)" % x.state()["visible"].index(name)


def menu(name, choose):
    x.cmd("menu", choose=choose)
    x.mouse("down", row(name), button="right"); x.mouse("up", row(name), button="right")


def read(*rel):
    with open(os.path.join(*rel), encoding="utf-8") as f:
        return f.read()


def opened_now(n):
    """The n-th file opened: its path."""
    end = time.time() + 30
    while time.time() < end:
        if os.path.isfile(opened) and len(read(opened).splitlines()) >= n:
            return read(opened).splitlines()[n - 1]
        time.sleep(0.05)
    raise RuntimeError("file %d was not opened: %s" % (n, x.state()["toast"]))


def rename(old, new):
    x.click(row(old)); x.key(VK["F2"])
    x.wait(lambda s: s["edit"] and s["edit"].startswith("Rename"), what="rename field")
    x.edit(new); x.editkey(VK["ENTER"])
    time.sleep(0.3)
    return ready(what="after the rename")


x = start(SERVER)
try:
    # a rename onto a name already used, shown or hidden
    go(URL)
    for taken, size in (("a2.txt", 2000), (".secret", 1)):
        s = rename("a1.txt", taken)
        there = os.path.join(d, taken)
        check("a rename onto %s is refused, both files stay" % taken, os.path.getsize(there) == size and os.path.getsize(os.path.join(d, "a1.txt")) == 10, os.listdir(d))
        check("a message says that the name is taken", taken in (s["toast"] or "") and "already" in (s["toast"] or ""), s["toast"])
        check("the file keeps its name and stays selected", s["sel"] == ["a1.txt"], s["sel"])
    s = rename("a1.txt", "A1.txt")
    check("a change of case works", "A1.txt" in os.listdir(d) and s["sel"] == ["A1.txt"], os.listdir(d))
    s = rename("A1.txt", "free.txt")
    check("a free name works", "free.txt" in os.listdir(d) and s["sel"] == ["free.txt"], os.listdir(d))

    # a file opened from the server: a copy, and what is saved in it stays
    go(URL + "/one")
    x.dbl(row("notes.txt"))
    first = opened_now(1)
    s = ready()
    check("a file opens as a copy in the temporary folder", first.startswith(temp) and read(first) == "server one", first)
    check("a message says that changes stay on this PC", "copy on this PC" in (s["toast"] or ""), s["toast"])
    x.dbl(row("notes.txt"))
    check("opened again unchanged: the same copy", opened_now(2) == first and len(os.listdir(os.path.dirname(first))) == 1, os.listdir(os.path.dirname(first)))
    ready()
    with open(first, "w") as f:
        f.write("MY WORK")
    x.dbl(row("notes.txt"))
    third = opened_now(3)
    check("opened again after a change: the work stays, the server's file opens beside", read(first) == "MY WORK" and third != first and read(third) == "server one", third)
    ready()
    go(URL + "/two")
    x.dbl(row("notes.txt"))
    other = opened_now(4)
    check("the same name in another folder is another copy", os.path.dirname(other) != os.path.dirname(first) and read(other) == "server two", other)
    ready()
    x.close()
    x = start(SERVER, fresh=False)
    go(URL + "/one")
    x.dbl(row("notes.txt"))
    check("after a restart too, the work stays", opened_now(5) == third and read(first) == "MY WORK", opened_now(5))
    ready()

    # two transfers of one server: Cancel stops the one under way, the other one comes
    go(URL + "/Gamma")
    x.click(row("big.bin"))
    menu("big.bin", "Download to…")
    x.wait(lambda s: s["transfer"] and s["transfer"]["done"] > 0, timeout=60, what="the first transfer")
    x.click(row("small.txt"))
    menu("small.txt", "Download to…")
    time.sleep(0.2)
    s = x.state()
    check("the bar shows the transfer under way, not the one that waits", "big.bin" in (s["busy"] or ""), s["busy"])
    x.click("StopWork")
    s = ready(what="both ended", timeout=60)
    check("Cancel stops the first and leaves nothing of it", not [n for n in os.listdir(down) if n.startswith("big")], os.listdir(down))
    check("the second one arrives", os.path.isfile(os.path.join(down, "small.txt")) and read(down, "small.txt") == "small", (os.listdir(down), s["toast"]))

    # an upload that is cancelled: the folder is read again, and the connection made for that is kept for what follows
    go(URL + "/two")
    x.cmd("menu", choose="Upload files…")
    x.mouse("down", "List", button="right"); x.mouse("up", "List", button="right")
    x.wait(lambda s: s["transfer"] and s["transfer"]["total"] == BIG, timeout=60, what="the upload")
    x.click("StopWork")
    ready(what="the folder read again")
    time.sleep(1.5)
    r = subprocess.run(["powershell", "-NoProfile", "-Command", "@(Get-CimInstance Win32_Process -Filter \"ParentProcessId=%d and Name='sftp.exe'\").Count" % x.p.pid],
                       stdin=subprocess.DEVNULL, capture_output=True, text=True)
    check("a cancelled upload leaves one connection, ready", r.stdout.strip() == "1" and "up.bin" not in os.listdir(os.path.join(d, "two")), (r.stdout, os.listdir(os.path.join(d, "two"))))
    x.close()

    # a folder with names Windows refuses, names that differ by case, a link: all that can come does
    x = start('"%s" "%s"' % (sys.executable.replace("\\", "/"), os.path.join(HERE, "fake_sftp.py").replace("\\", "/")))
    go("sftp://test@local/")
    for name in ("colon", "case", "link", "quest"):
        x.click(row(name))
        menu(name, "Download to…")
        time.sleep(0.3)
        s = ready(what=name)
        toast = s["toast"] or ""
        got = {n: os.path.getsize(os.path.join(down, name, n)) for n in os.listdir(os.path.join(down, name))} if os.path.isdir(os.path.join(down, name)) else None
        expected = {"colon": {"db 10_30.sql": 4000, "plain.txt": 2}, "case": {"Makefile": 4, "makefile (2)": 8}, "link": {"a.txt": 1, "z.txt": 1},
                    "quest": {"a.txt": 1, "what_.txt": 1, "z.txt": 1}}[name]
        check("the folder %s comes whole" % name, got == expected, (got, toast))
        check("what was left out is said (%s)" % name, "Downloaded to" in toast and ("Left out: cur" in toast) == (name == "link"), toast)
        x.shot("sftp-care-" + name)
    x.click(row("link")); x.click(row("quest"), ctrl=True)
    menu("quest", "Download to…")
    time.sleep(0.3)
    s = ready(what="two folders")
    check("two folders, one with a link: both come", all(os.path.isfile(os.path.join(down, n, "z.txt")) for n in ("link (2)", "quest (2)")), os.listdir(down))
    check("nothing provisional is left", not [n for n in os.listdir(down) if ".part" in n], os.listdir(down))
finally:
    x.close()
check.done()
