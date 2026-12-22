import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Space shows the item in large, the arrows go from one to the next, Space or Esc closes; a picture of the clipboard
# is pasted as a PNG file (the clipboard of the person is not used: PLUME_FEX_TEST_CLIP stands for it).

d = fixture("fixture-quick")
clip = os.path.join(OUT, "clip-quick.bmp")
w, h = 6, 4
px = b"".join(bytes([0, 128, 255, 0]) for _ in range(w * h))
with open(clip, "wb") as f:
    f.write(b"BM" + (54 + len(px)).to_bytes(4, "little") + bytes(4) + (54).to_bytes(4, "little"))
    f.write((40).to_bytes(4, "little") + w.to_bytes(4, "little") + h.to_bytes(4, "little") + (1).to_bytes(2, "little") + (32).to_bytes(2, "little") + bytes(24))
    f.write(px)
x = Fex(d, port=47830, env={"PLUME_FEX_TEST_CLIP": clip})
check = Checks()
try:
    x.wait()
    names = x.names()
    x.click("Row(%d)" % names.index("data.json"))
    x.key(VK["SPACE"])
    s = x.wait(lambda s: s["quick"] and s["preview"]["kind"] != "loading", what="quick look")
    check("Space opens the item in large", s["preview"]["path"].endswith("data.json") and s["preview"]["kind"] == "text", s["preview"])
    x.key(VK["DOWN"])
    s = x.wait(lambda s: s["preview"]["kind"] != "loading" and s["preview"]["path"] and not s["preview"]["path"].endswith("data.json"), what="next")
    check("the arrow shows the next one, which is selected", s["quick"] and s["sel"] == [names[names.index("data.json") + 1]], s["sel"])
    x.click("QuickPrev")
    check("the button goes back", x.state()["sel"] == ["data.json"])
    x.key(VK["SPACE"])
    check("Space closes it", not x.state()["quick"])
    x.key(VK["SPACE"]); x.key(VK["ESC"])
    s = x.state()
    check("Esc closes it and keeps the selection", not s["quick"] and s["sel"] == ["data.json"], s["sel"])
    # while a name is being typed, the space is a letter of it
    x.chars("n"); x.key(VK["SPACE"])
    check("a space typed in a name does not open it", not x.state()["quick"])
    # paste
    x.key(L("V"), ctrl=True)
    s = x.wait(lambda s: s["edit"] and s["edit"].startswith("Rename"), what="pasted")
    name = s["sel"][0]
    raw = open(os.path.join(d, name), "rb").read()
    check("the picture is a PNG file, its name ready to be typed", name.endswith(".png") and raw[:4] == b"\x89PNG" and raw[16:24] == bytes([0, 0, 0, w, 0, 0, 0, h]), name)
    x.editkey(VK["ESC"])
    x.key(L("V"), ctrl=True)
    x.wait(lambda s: s["edit"] and s["sel"] != [name], what="pasted again")
    check("a second one gets its own name", len([n for n in os.listdir(d) if n.endswith(".png")]) == 3, os.listdir(d))
    x.editkey(VK["ESC"])
finally:
    x.close()
check.done()
