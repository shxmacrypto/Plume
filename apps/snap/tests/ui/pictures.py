"""Pictures of the windows of Plume Snap, to be looked at: light, dark, Glass, French, German, 150 %. Made-up screens only.
    python apps\\snap\\tests\\ui\\pictures.py [name ...]"""
import sys, time
from ctl import SHOTS, App, forget_registry

LOOKS = {
    "light": {}, "dark": {"PLUME_SUITE_THEME": "dark"}, "glass": {"PLUME_SUITE_GLASS": "1"}, "glassdark": {"PLUME_SUITE_GLASS": "1", "PLUME_SUITE_THEME": "dark"},
    "fr": {"PLUME_SUITE_LANG": "fr"}, "de150": {"PLUME_SUITE_LANG": "de", "PLUME_SUITE_SCALE": "1.5"}, "ja": {"PLUME_SUITE_LANG": "ja"},
}


def look(name):
    a = App(env=LOOKS[name])
    try:
        a("ask", args=[])
        a.until(lambda: a("card"))
        a.shot(name + "-question", "card")
        a("card_press", i=0)
        a.shot(name + "-autostart", "card")
        a.shot(name + "-empty", "main")
        a.click("Nav(History)")
        a.shot(name + "-history-empty")
        for i, (p, q) in enumerate((((5180, 5140), (5940, 5600)), ((5100, 5100), (6900, 5900)), ((5820, 5420), (6520, 5840)), ((3100, 4950), (3400, 5900)))):
            a.freeze(); a.drag(p, q, ctrl=True)
            if i == 1:
                a("stage_key", vk=ord("R")); a.drag((5200, 5200), (5700, 5400))
            a("stage_key", vk=ord("S" if i % 2 else "C"), ctrl=True)
            a.until(lambda: len(a("state")["history"]) == i + 1, 10)
        a.shot(name + "-history")
        first = a("state")["history"][0]["id"]
        a.click("ItemMenu(%d)" % first)
        a.shot(name + "-menu")
        a("key", vk=0x1B)
        a.click("Nav(Home)"); a.shot(name + "-home")
        a.click("Nav(Settings)")
        a.shot(name + "-settings1")
        s = a("state")
        for i in range(2, 6):
            y = min((i - 1) * (s["view_h"] - 60), s["content_h"] - s["view_h"])
            a("scroll", y=y); a.shot(name + "-settings%d" % i)
            if y >= s["content_h"] - s["view_h"] - 1:
                break
        # the frozen screen, with marks
        a.freeze()
        a("mouse", do="move", x=5700, y=5300); a.shot(name + "-choosing", "over", 0)
        a.drag((5300, 5180), (6400, 5800))
        for t, p, q in (("X", (5398, 5334), (5600, 5368)), ("H", (5345, 5388), (5610, 5388)), ("B", (5850, 5490), (6190, 5535)), ("R", (5440, 5420), (5680, 5560)), ("A", (5470, 5710), (5545, 5575))):
            a("stage_key", vk=ord(t)); a.drag(p, q)
        a("stage_key", vk=ord("N")); a("mouse", do="click", x=5690, y=5226); a("mouse", do="click", x=6260, y=5512)
        a("stage_key", vk=ord("T")); a("mouse", do="click", x=5380, y=5740); a("stage_type", text="Look here")
        a("mouse", do="click", x=6350, y=5200)
        a.shot(name + "-drawn", "over", 0)
        a("press", id="Color"); a.shot(name + "-colors", "over", 0)
        a("press", id="Color"); a("press", id="Thick"); a.shot(name + "-thick", "over", 0)
        a("stage_key", vk=0x1B); a("press", id="Pin")
        a.until(lambda: a.windows("pin")); a.shot(name + "-pin", "pin")
        a.freeze(); a.drag((3300, 5000), (4300, 5600)); a.shot(name + "-second", "over", 1)
        a("stage_key", vk=0x1B); a("stage_key", vk=0x1B)
        a.freeze(); a.drag((5180, 5140), (5940, 5600))
        a("stage_key", vk=ord("R"), ctrl=True)
        c = a.until(lambda: (lambda c: c if c and "" != c["words"] and len(c["buttons"]) == 1 else None)(a("card")), 15); a.shot(name + "-text", "card"); a("card_press", i=0); a.until(lambda: a.windows("other"), 10); a.shot(name + "-read", "other")
        a.freeze("--record"); a.drag((5180, 5140), (5940, 5600)); a.shot(name + "-record", "over", 0); a("stage_key", vk=0x1B)
        a.freeze("--color"); a("mouse", do="move", x=5500, y=5300); a.shot(name + "-picker", "over", 0)
        a("mouse", do="click", x=5500, y=5300); time.sleep(0.3); a.shot(name + "-picked", "card")
        a("set", key="preview", value=True)
        a.freeze(); a.drag((5180, 5140), (5940, 5600)); a("stage_key", vk=0x0D)
        a.until(lambda: a("card") and len(a("card")["buttons"]) > 3); a.shot(name + "-preview", "card")
        # the editor, on the last capture
        f = a("state")["history"][0]["file"]
        a("ask", args=["--edit", f]); a.until(lambda: len(a.windows("other")) > 1, 10); a.shot(name + "-editor", "other", len(a.windows("other")) - 1)
    finally:
        a.close(); a.clean(); forget_registry()


for n in sys.argv[1:] or LOOKS:
    look(n)
    print(n, "->", SHOTS, flush=True)
