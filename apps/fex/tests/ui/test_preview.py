import os, struct, sys, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# The preview pane (Alt+P): an image, the start of a text file, a folder, a binary file, a PDF, a file that is only
# online, a file that changes while it is shown.


def png(path, w, h):
    """A real PNG, red, without any library."""
    raw = b"".join(b"\x00" + b"\xff\x30\x30" * w for _ in range(h))
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


d = fixture("fixture-preview")
png(os.path.join(d, "real.png"), 300, 200)
with open(os.path.join(d, "readme.txt"), "w", encoding="utf-8") as f:
    f.write("Hello preview\nLine two, été\n")
with open(os.path.join(d, "blob.bin"), "wb") as f:
    f.write(bytes(range(256)) * 8)
with open(os.path.join(d, "paper.pdf"), "wb") as f:
    f.write(b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\ntrailer<</Root 1 0 R>>\n")
png(os.path.join(d, "cloud.png"), 30, 20)
subprocess.run(["attrib", "+o", os.path.join(d, "cloud.png")], check=True)
many = os.path.join(d, "beta")
for i in range(60):
    with open(os.path.join(many, "note%02d.txt" % i), "w") as f:
        f.write("note %d" % i)
SLOW = os.path.join(OUT, "slow-previews.txt")
with open(SLOW, "w", encoding="utf-8") as f:
    f.write("150|%s\n" % many)
x = Fex(d, port=47824, env={"PLUME_FEX_TEST_SLOW": SLOW})
check = Checks()
VK_P = 0x50


def pick(name):
    names = x.names()
    x.click("Row(%d)" % names.index(name))
    return x.wait(lambda s: s["preview"]["path"] and s["preview"]["path"].endswith(name) and s["preview"]["kind"] != "loading", what="preview of " + name)


try:
    s = x.wait()
    check("the pane is closed at first", not s["preview"]["on"] and not s["preview"]["shown"], s["preview"])
    x.key(VK_P, alt=True)
    s = x.wait(lambda s: s["preview"]["shown"], what="pane open")
    check("Alt+P opens it", s["preview"]["on"])
    s = pick("readme.txt")
    check("a text file shows its first lines", s["preview"]["kind"] == "text" and s["preview"]["text"].startswith("Hello preview\nLine two, été"), s["preview"])
    s = pick("real.png")
    check("an image is decoded, at its own size when it fits", s["preview"]["kind"] == "image" and s["preview"]["size"] == [300, 200], s["preview"])
    x.shot("preview-image")
    s = pick("Alpha")
    check("a folder shows how many items it holds", s["preview"]["kind"] == "folder" and s["preview"]["count"] == 2, s["preview"])
    s = pick("blob.bin")
    check("a binary file is not shown as text", s["preview"]["kind"] == "info", s["preview"])
    x.shot("preview-info")
    s = pick("paper.pdf")
    check("the code of a PDF is not shown as text", s["preview"]["kind"] in ("image", "info"), s["preview"])
    s = pick("cloud.png")
    check("a picture that is only online is not read", s["preview"]["kind"] == "online", s["preview"])
    x.shot("preview-online")
    pick("readme.txt")
    with open(os.path.join(d, "readme.txt"), "a", encoding="utf-8") as f:
        f.write("a line added since\n")
    s = x.wait(lambda s: "a line added since" in (s["preview"]["text"] or ""), timeout=20, what="the new text")
    check("a file that changes is read again", s["preview"]["kind"] == "text", s["preview"])
    # the keyboard runs down a folder of files that are long to read: those passed over are not read
    x.nav(many)
    x.key(VK["HOME"])
    before = x.state()["previews"]
    for _ in range(50):
        x.key(VK["DOWN"])
        time.sleep(0.03)
    s = x.wait(lambda s: s["preview"]["text"].strip() == "note 50", what="preview of the last one")
    check("the files passed over are not read", 1 <= s["previews"] - before <= 35, s["previews"] - before)
    x.nav(d)
    x.key(VK_P, alt=True)
    s = x.wait(lambda s: not s["preview"]["shown"], what="pane closed")
    check("Alt+P closes it again", not s["preview"]["on"])
finally:
    x.close()
check.done()
