import json, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fex
from fex import *

# A real SSH connection, the way Plume FEx makes it for any server: Windows' own sftp.exe, over TCP, to a small
# SSH server of the tests (fake_ssh.py, on 127.0.0.1, with a password). What it shows: the key of a server never
# seen, asked about before anything is trusted (and nothing kept when refused); the password asked in the
# window, a wrong one asked again; files going both ways; a known server not asked about again; a server whose
# key has changed refused. The user's own ~/.ssh is never read nor written (PLUME_FEX_SSH_KNOWN_HOSTS).
HERE = os.path.dirname(os.path.abspath(__file__))
SFTP_SERVER = r"C:\Program Files\Git\usr\lib\ssh\sftp-server.exe"
CLIENT = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32", "OpenSSH", "sftp.exe")
check = Checks()
if not (os.path.isfile(SFTP_SERVER) and os.path.isfile(CLIENT)):
    print("SKIP: needs Windows' sftp.exe and the sftp-server.exe of Git for Windows")
    check.done()
    sys.exit(0)

PORT = 47850 + fex.PORT_SHIFT
PASSWORD = "s3cret é"
work = os.path.join(OUT, "sftp-real")
shutil.rmtree(work, ignore_errors=True)
root = os.path.join(work, "root")
local = os.path.join(work, "local")
for d in (root, os.path.join(root, "Sub folder"), local, os.path.join(local, "downloads")):
    os.makedirs(d)
with open(os.path.join(root, "hello.txt"), "wb") as f:
    f.write(b"hello from the server")
with open(os.path.join(root, "big.bin"), "wb") as f:
    f.write(os.urandom(300_000))
with open(os.path.join(local, "up.txt"), "wb") as f:
    f.write(b"sent from the PC")
kh = os.path.join(work, "known_hosts")
log = os.path.join(work, "attempts.log")
URL = "sftp://tester@127.0.0.1:%d" % PORT
SERVER = "tester@127.0.0.1:%d" % PORT


def start_server(key):
    p = subprocess.Popen([sys.executable, os.path.join(HERE, "fake_ssh.py"), "--port", str(PORT), "--root", root, "--key", key,
                          "--password", PASSWORD, "--log", log], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL, text=True)
    line = p.stdout.readline().split()
    assert line and line[0] == "ready", line
    return p, line[1]


def known():
    return open(kh, encoding="utf-8").read().splitlines() if os.path.exists(kh) else []


srv, fp = start_server(os.path.join(work, "key1.txt"))
x = Fex(local, port=47852, env={"PLUME_FEX_SSH_KNOWN_HOSTS": kh, "PLUME_TEST_FOLDER": os.path.join(local, "downloads")})


def go():
    x.key(L("L"), ctrl=True); x.edit(URL); x.editkey(VK["ENTER"])


def sheet(prefix, what, timeout=40):
    return x.wait(lambda s: s["sheet"] and s["sheet"]["kind"].startswith(prefix), timeout=timeout, what=what)


try:
    x.wait()
    go()
    s = sheet("hostkey:", "the question about the server's key")
    check("a server never seen: its key is shown first", s["sheet"]["kind"] == "hostkey:%s:RSA:%s" % (SERVER, fp), (s["sheet"], fp))
    check("nothing is trusted yet", known() == [], known())
    x.shot("sftp-hostkey")
    x.click("SheetCancel")
    s = x.wait(lambda s: s["sheet"] is None and s["load"].startswith("failed"), timeout=40, what="refused")
    check("refused: no connection, and the window says why", "not trusted" in s["load"], s["load"])
    check("refused: nothing is kept", known() == [], known())
    check("refused: no password was even asked", not os.path.exists(log), open(log).read() if os.path.exists(log) else "")

    x.key(VK["F5"])
    sheet("hostkey:", "the key question again")
    x.click("SheetOk")
    s = sheet("secret:", "the password")
    check("trusted: then the password is asked, hidden", s["sheet"]["kind"].startswith("secret:%s:true:tester@127.0.0.1's password" % SERVER), s["sheet"])
    check("trusted: the key is kept (in the test's own file)", len(known()) == 1 and known()[0].startswith("[127.0.0.1]:%d ssh-rsa " % PORT), known())
    x.shot("sftp-password")
    x.edit("not the password"); x.editkey(VK["ENTER"])
    s = x.wait(lambda s: s["sheet"] and s["sheet"]["kind"].startswith("secret:") and s["sheet"]["error"], timeout=40, what="asked again")
    check("a wrong password: asked again, and said so", s["sheet"]["error"].startswith("Wrong password"), s["sheet"])
    x.edit(PASSWORD); x.editkey(VK["ENTER"])
    s = x.wait(lambda s: s["load"] == "ready" and not s["stale"] and s["loc"].startswith(URL + "/"), timeout=40, what="connected")
    check("the right password: connected, the server's folder is shown", s["visible"] == ["Sub folder", "big.bin", "hello.txt"], s["visible"])
    with open(log, encoding="utf-8") as f:
        attempts = f.read().split()
    check("the server saw a wrong password, then the right one (accents included)", attempts == ["password", "tester", "wrong", "password", "tester", "ok"], attempts)
    with open(os.path.join(OUT, "prof-test", "settings.json"), encoding="utf-8") as f:
        saved = f.read()
    check("the password is never saved", "s3cret" not in saved and SERVER in json.loads(saved).get("servers", []), saved[:200])

    # files both ways, through the encrypted connection
    names = x.state()["visible"]
    x.click("Row(%d)" % names.index("big.bin"))
    x.cmd("menu", choose="Download to…")
    x.mouse("down", "Row(%d)" % names.index("big.bin"), button="right"); x.mouse("up", "Row(%d)" % names.index("big.bin"), button="right")
    got = os.path.join(local, "downloads", "big.bin")
    x.wait(lambda s: not s["busy"] and os.path.exists(got) and os.path.getsize(got) == 300_000, timeout=120, what="download")
    check("a download arrives whole", open(got, "rb").read() == open(os.path.join(root, "big.bin"), "rb").read())
    r = x.cmd("drop_files", paths=[os.path.join(local, "up.txt")])
    x.wait(lambda s: not s["busy"] and "up.txt" in s["visible"], timeout=60, what="upload")
    check("an upload arrives whole", open(os.path.join(root, "up.txt"), "rb").read() == b"sent from the PC", r)

    # disconnect, connect again: a known server is not asked about again
    nav = x.state()["nav"]
    x.cmd("menu", choose="Disconnect")
    x.mouse("down", "Nav(%d)" % nav.index(SERVER), button="right"); x.mouse("up", "Nav(%d)" % nav.index(SERVER), button="right")
    x.key(VK["F5"])
    s = sheet("secret:", "the password again")
    check("a known server: straight to the password", s["sheet"]["kind"].startswith("secret:"), s["sheet"])
    x.edit(PASSWORD); x.editkey(VK["ENTER"])
    x.wait(lambda s: s["load"] == "ready" and not s["stale"] and "hello.txt" in s["visible"], timeout=40, what="connected again")

    # the server comes back with another key: refused, nothing asked, nothing changed
    srv.kill(); srv.wait()
    srv, fp2 = start_server(os.path.join(work, "key2.txt"))
    check("(the new server key differs)", fp2 != fp, fp2)
    x.cmd("menu", choose="Disconnect")
    x.mouse("down", "Nav(%d)" % nav.index(SERVER), button="right"); x.mouse("up", "Nav(%d)" % nav.index(SERVER), button="right")
    before = known()
    x.key(VK["F5"])
    s = x.wait(lambda s: s["load"].startswith("failed") or s["sheet"], timeout=40, what="the changed key")
    check("a changed key: refused, with a warning in plain words", s["sheet"] is None and "key has changed" in s["load"], (s["sheet"], s["load"]))
    check("a changed key: the known key stays as it was", known() == before, known())
    x.shot("sftp-key-changed")
finally:
    x.close()
    srv.kill()
check.done()
