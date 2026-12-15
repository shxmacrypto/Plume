import ctypes, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fex
from fex import *

# A very large selection (Ctrl+A in a folder of 30,000 folders): the right-click menu, "Copy" in it and Ctrl+C
# answer in seconds, not minutes, and act on every selected item. A small selection keeps Windows' full menu
# (the other programs' entries); past 1,000 items the menu has Windows' own entries only (Cut, Copy,
# Delete, Properties...) and Plume's. Overwrites the clipboard (like test_files.py).

N = 30000
LIMIT = 5.0  # seconds (from more than 3 minutes before)
d = os.path.join(fex.OUT, "fixture-many-folders")
if not os.path.isdir(os.path.join(d, "f%05d" % (N - 1))):
    os.makedirs(d, exist_ok=True)
    for i in range(N):
        p = os.path.join(d, "f%05d" % i)
        if not os.path.isdir(p):
            os.mkdir(p)

user32, shell32 = ctypes.windll.user32, ctypes.windll.shell32
user32.GetClipboardData.restype = ctypes.c_void_p
user32.OpenClipboard.argtypes = [ctypes.c_void_p]
shell32.DragQueryFileW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_wchar_p, ctypes.c_uint]


def open_clipboard():
    for _ in range(100):
        if user32.OpenClipboard(None):
            return True
        time.sleep(0.02)
    return False


def clear_clipboard():
    if open_clipboard():
        user32.EmptyClipboard()
        user32.CloseClipboard()


def clipboard_files():
    """(number of files on the clipboard, the first one)"""
    if not open_clipboard():
        return 0, ""
    try:
        h = user32.GetClipboardData(15)  # CF_HDROP
        if not h:
            return 0, ""
        first = ctypes.create_unicode_buffer(1024)
        shell32.DragQueryFileW(h, 0, first, 1024)
        return shell32.DragQueryFileW(h, 0xFFFFFFFF, None, 0), first.value
    finally:
        user32.CloseClipboard()


x = Fex(d, port=47834)
check = Checks()
frozen = False


def answer(limit=240):
    """Waits for the window to answer again (the test hook replies once the menu is done); seconds taken or None."""
    t = time.time()
    while time.time() - t < limit:
        try:
            x.cmd("state")
            return time.time() - t
        except RuntimeError:
            pass
    return None


try:
    x.wait(lambda s: s["load"] == "ready" and s["rows"] == N, timeout=120, what="30,000 folders listed")

    # a few folders: Windows' whole menu, the other programs' entries included
    x.click("Row(0)")
    x.click("Row(1)", ctrl=True)
    x.click("Row(2)", ctrl=True)
    x.cmd("menu", choose=None)
    x.mouse("click", "Row(0)", button="right")
    labels = x.cmd("menu_last")
    check("3 folders: the menu offers 'Add to a category'", any("categor" in l.lower() for l in labels), labels[:12])
    # (an entry of another program, here Microsoft Defender's; "Send to" is only filled when it opens)
    check("3 folders: Windows' full menu, the other programs' entries included", "Scan with Microsoft Defender..." in labels, labels)

    # all 30,000
    x.click("Row(0)")
    x.key(L("A"), ctrl=True)
    check("all 30,000 selected", x.state()["sel_count"] == N)
    clear_clipboard()
    x.cmd("menu", choose="Copy")
    t = time.time()
    try:
        x.mouse("click", "Row(0)", button="right")
    except RuntimeError:
        pass
    took = answer()
    took = None if took is None else time.time() - t
    frozen = took is None
    print("menu and Copy answered after %s" % ("more than 240 s" if took is None else "%.2f s" % took))
    labels = [] if frozen else x.cmd("menu_last")
    print("menu: %s" % " | ".join(labels))
    check("30,000: the window answers within %.0f s" % LIMIT, took is not None and took < LIMIT, took)
    check("30,000: the menu offers 'Add to a category'", any("categor" in l.lower() for l in labels), labels[:12])
    check("30,000: the other programs' entries are left out", "Scan with Microsoft Defender..." not in labels, labels)
    for entry in ("Cut", "Copy", "Delete", "Properties", "Copy as path", "Compress to ZIP file"):
        check("30,000: the menu has '%s'" % entry, entry in labels, labels)
    n, first = clipboard_files()
    check("30,000: 'Copy' put all of them on the clipboard", n == N, n)
    check("30,000: ... the selected folders", first.lower().startswith(d.lower() + "\\f"), first)

    # Ctrl+C on the same selection: the same Windows command, without the menu
    if not frozen:
        clear_clipboard()
        t = time.time()
        x.key(L("C"), ctrl=True)
        took = answer()
        n = 0
        while took is not None and time.time() - t < 240:
            n, first = clipboard_files()
            if n == N:
                break
            time.sleep(0.05)
        took = time.time() - t
        print("Ctrl+C done after %.2f s" % took)
        check("30,000: Ctrl+C puts all of them on the clipboard", n == N, n)
        check("30,000: ... within %.0f s" % LIMIT, took < LIMIT, "%.2f s" % took)
    else:
        check("30,000: Ctrl+C (not tried: the window did not answer)", False)
finally:
    x.close()
check.done()
