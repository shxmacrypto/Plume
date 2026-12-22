"""Plume Calendar driven through its test socket: what one does every day, in a throwaway folder, without the mouse, the
keyboard or the focus of the PC, and with its clock stopped (Wednesday 2026-12-23, 10:20, Paris).

Build first:  cargo build --profile fast -p plume-calendar --features test-hook
Run:          CALENDAR_EXE=<the built exe> python apps/calendar/tests/ui/test_calendar.py   (port: CALENDAR_PORT, 48820)
"""
import json, os, shutil, socket, subprocess, sys, tempfile, time

sys.stdout.reconfigure(encoding="utf-8")
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", ".."))
EXE = os.environ.get("CALENDAR_EXE") or os.path.join(ROOT, "target", "fast", "plume-calendar.exe")
PORT = int(os.environ.get("CALENDAR_PORT") or 48820)
WORK = tempfile.mkdtemp(prefix="plume-calendar-ui-")
ESC, ENTER, TAB, DEL = 0x1B, 0x0D, 0x09, 0x2E


class Cal:
    def __init__(self):
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(LOCALAPPDATA=os.path.join(WORK, "local"), APPDATA=os.path.join(WORK, "roaming"), PLUME_CALENDAR_DIR=os.path.join(WORK, "data"), PLUME_CALENDAR_NOACTIVATE="1",
                   PLUME_CALENDAR_TEST_PORT=str(PORT), PLUME_CALENDAR_RUN_KEY=r"Software\PlumeCalendarTest\Run", PLUME_CALENDAR_TZ="Europe/Paris", PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark", PLUME_CRASH_LOG=os.path.join(WORK, "crash.log"))
        self.p = subprocess.Popen([EXE], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=0x04000000)
        end = time.time() + 60
        while True:
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=30)
                break
            except OSError:
                if time.time() > end or self.p.poll() is not None:
                    self.p.kill()
                    raise RuntimeError("Plume Calendar did not start")
                time.sleep(0.05)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def cmd(self, c, **kw):
        self.f.write(json.dumps(dict(kw, cmd=c)) + "\n")
        self.f.flush()
        out = json.loads(self.f.readline())
        if isinstance(out, dict) and out.get("error"):
            raise RuntimeError("%s %s: %s" % (c, kw, out["error"]))
        time.sleep(0.08)   # painted again: the next click finds what it wants
        return out

    def state(self):
        return self.cmd("state")

    def hits(self):
        return {h["id"]: h["rect"] for h in self.cmd("hits")}

    def occ(self, title):
        return [o for o in self.state()["occs"] if o["title"] == title]

    def close(self):
        try:
            self.cmd("quit")
        except Exception:
            pass
        try:
            self.p.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.p.kill()


bad = []


def check(label, cond, extra=""):
    print("%s %s%s" % ("PASS" if cond else "FAIL", label, "" if cond else "   " + str(extra)[:600]))
    if not cond:
        bad.append(label)


x = Cal()
try:
    x.cmd("now", t="2026-12-23T10:20")
    x.cmd("go", view="week", date="2026-12-23")
    # ── quick add: what is understood, before it is added
    x.cmd("click", id="Field(Quick)"); x.cmd("type", text="Lunch with Max tomorrow 12:30")
    s = x.state()
    check("while typing, the event it will make is known", s["understood"] == ["Lunch with Max", "2026-12-24T12:30", False], s["understood"])
    check("nothing is added yet", s["occs"] == [], s["occs"])
    x.cmd("click", id="QuickAdd")
    o = x.occ("Lunch with Max")
    check("its Add button adds it", len(o) == 1 and (o[0]["start"], o[0]["end"]) == ("2026-12-24T12:30", "2026-12-24T13:30"), o)
    check("the box is empty again, ready for another one", x.state()["understood"] is None and x.state()["edit_for"] == "Quick", x.state()["edit_for"])
    x.cmd("type", text="Holidays 26 december"); s = x.state()
    check("without an hour: the whole day", s["understood"][1:] == ["2026-12-26", True], s["understood"])
    x.cmd("key", vk=ESC)
    # ── the next event
    check("the next event of the week is in the sidebar", x.state()["next"] == "Lunch with Max", x.state()["next"])
    x.cmd("add", title="Call", start="2026-12-23T11:00", end="2026-12-23T11:30", notes="line one\nline two", location="Phone", color="#22c55e", alarms=[600])
    check("one that comes sooner takes its place", x.state()["next"] == "Call", x.state()["next"])
    x.cmd("click", id="NextEvent"); s = x.state()
    check("a click shows its day and what it is", s["view"] == "Day" and s["selected"] == "2026-12-23" and s["peek"] == "Call", (s["view"], s["peek"]))
    # ── duplicate
    x.cmd("click", id="PeekCopy"); s = x.state()
    e = s["editor"]
    check("Duplicate opens a new event like it", e["new"] and (e["title"], e["start"], e["end"], e["notes"], e["reminders"]) == ("Call", "2026-12-23T11:00", "2026-12-23T11:30", "line one\nline two", [600]), e)
    check("on its date, ready to be changed", s["edit_for"] == "StartDate" and len(x.occ("Call")) == 1, s["edit_for"])
    x.cmd("type", text="2026-12-25"); x.cmd("click", id="EdSave")
    x.cmd("go", view="week", date="2026-12-23")
    check("saved, there are two, days apart", [o["start"] for o in x.occ("Call")] == ["2026-12-23T11:00", "2026-12-25T11:00"], x.occ("Call"))
    i = x.occ("Call")[1]["i"]
    x.cmd("click", id="Occ(%d)" % i); x.cmd("key", vk=0x44, ctrl=True)
    check("Ctrl+D does the same", x.state()["editor"] and x.state()["editor"]["start"] == "2026-12-25T11:00", x.state()["editor"])
    x.cmd("key", vk=ESC); x.cmd("key", vk=ESC)
    # ── right click: a menu
    x.cmd("rclick", id="Occ(%d)" % i)
    check("a right click offers to change, copy or delete", x.state()["menu"] == ["Edit", "Duplicate", "Delete"], x.state()["menu"])
    x.cmd("click", id="MenuItem(2)")
    check("Delete takes it away, and can be undone", len(x.occ("Call")) == 1 and x.state()["toast"] == "Event deleted", x.state()["toast"])
    x.cmd("click", id="Undo")
    check("Undo brings it back", len(x.occ("Call")) == 2)
    # ── by dragging: a new event, another day, another end
    x.cmd("scroll", y=400)
    h = x.hits()
    from datetime import date
    day = lambda d: "Grid(%d)" % (date.fromisoformat(d) - date(1970, 1, 1)).days
    g = h[day("2026-12-21")]
    x.cmd("drag", **{"from": [g[0] + 20, g[1] + 100], "to": [g[0] + 20, g[1] + 204]})
    e = x.state()["editor"]
    check("a drag in an empty day makes an event of that length", e and e["new"] and e["start"][:10] == "2026-12-21" and int(e["end"][11:13]) - int(e["start"][11:13]) == 2, e)
    x.cmd("type", text="Fair"); x.cmd("key", vk=ENTER, ctrl=True)
    check("Ctrl+Enter saves it", len(x.occ("Fair")) == 1)
    a = x.occ("Fair")[0]
    r = x.hits()["Occ(%d)" % a["i"]]
    dx = x.hits()[day("2026-12-22")][0] - g[0]
    x.cmd("drag", **{"from": [r[0] + 20, r[1] + 20], "to": [r[0] + 20 + dx, r[1] + 20]})
    b = x.occ("Fair")[0]
    check("dragged to the next day, it keeps its hours", b["start"] == a["start"].replace("12-21", "12-22"), (a, b))
    # ── the event card: menus for the calendar and the reminder, notes on several lines, Tab
    x.cmd("dclick", id="Occ(%d)" % b["i"])
    check("a double click opens the card", x.state()["editor"] and not x.state()["editor"]["new"], x.state()["editor"])
    x.cmd("click", id="EdReminder")
    m = x.state()["menu"]
    check("the reminder is a list", m[:3] == ["None", "At the start", "5 minutes before"] and len(m) == 11, m)
    x.cmd("key", vk=ESC)
    check("Esc closes the list, not the card", x.state()["menu"] is None and x.state()["editor"], x.state()["menu"])
    # (an event has the default reminder of ten minutes; the list stays open, for more than one)
    had = x.state()["editor"]["reminders"]
    x.cmd("click", id="EdReminder"); x.cmd("click", id="MenuItem(0)")
    x.cmd("click", id="EdReminder"); x.cmd("click", id="MenuItem(6)"); x.cmd("click", id="MenuItem(1)")
    s = x.state()
    check("several reminders can be chosen, the list stays open", sorted(s["editor"]["reminders"]) == [0, 3600] and s["menu"], (had, s["editor"]["reminders"], s["menu"]))
    x.cmd("click", id="MenuItem(1)"); x.cmd("key", vk=ESC)
    check("a second click takes one away", x.state()["editor"]["reminders"] == [3600] and x.state()["editor"], x.state()["editor"])
    x.cmd("click", id="Field(Title)"); x.cmd("key", vk=TAB)
    check("Tab goes to the date", x.state()["edit_for"] == "StartDate", x.state()["edit_for"])
    x.cmd("key", vk=TAB, shift=True)
    check("Shift+Tab goes back", x.state()["edit_for"] == "Title", x.state()["edit_for"])
    x.cmd("click", id="Field(Notes)"); x.cmd("type", text="one\ntwo"); x.cmd("click", id="EdSave")
    x.cmd("dclick", id="Occ(%d)" % b["i"])
    check("notes keep their lines", x.state()["editor"]["notes"] == "one\ntwo", x.state()["editor"])
    x.cmd("key", vk=ESC)
    if x.state()["editor"]:
        x.cmd("key", vk=ESC)
    # ── a calendar: its name and its color together
    x.cmd("click", id="CalMore(0)"); x.cmd("click", id="MenuItem(0)"); x.cmd("click", id="MenuColor(3)"); x.cmd("type", text="Home"); x.cmd("click", id="DlgOk")
    c = x.state()["calendars"][0]
    check("a calendar is renamed and coloured in one place", c["name"] == "Home" and c["color"] != "#818cf8", c)
    x.cmd("click", id="CalMore(0)"); x.cmd("click", id="MenuItem(0)"); x.cmd("click", id="MenuColor(5)"); x.cmd("click", id="DlgCancel")
    check("Cancel gives its color back", x.state()["calendars"][0]["color"] == c["color"], x.state()["calendars"][0])
    # ── the month shows the weeks it needs; a week with many whole days opens
    x.cmd("go", view="month", date="2026-12-23"); s = x.state()
    check("December 2026 takes five weeks", s["weeks"] == 5 and s["range"] == ["2026-11-29", "2027-01-03"] or s["range"] == ["2026-11-30", "2027-01-04"], (s["weeks"], s["range"]))
    for k in range(6):
        x.cmd("add", title="Whole %d" % k, start="2026-12-23", all_day=True)
    x.cmd("go", view="week", date="2026-12-23")
    n = len([k for k in x.hits() if k.startswith("Occ(")])
    x.cmd("click", id="AllDayMore")
    check("the hidden whole-day events can be shown", len([k for k in x.hits() if k.startswith("Occ(")]) == n + 3, n)
    # ── the agenda says an event of several days once
    x.cmd("add", title="Trip", start="2026-12-27", end="2026-12-30", all_day=True)
    x.cmd("go", view="agenda", date="2026-12-26")
    i = x.occ("Trip")[0]["i"]
    rows = [h["id"] for h in x.cmd("hits") if h["id"] == "AgendaRow(%d)" % i]
    check("the agenda tells a trip of four days once", len(rows) == 1, rows)
    # ── dialogs can be answered with Enter; the settings
    x.cmd("click", id="Settings"); x.cmd("click", id='Set("week_numbers", "on")')
    check("a switch of the settings", x.state()["settings"]["week_numbers"] is True)
    x.cmd("key", vk=ESC)
    check("Esc leaves the settings", not x.state()["settings_open"])
    # ── a series: only this one, this and those after, all of them; and Ctrl+Z
    x.cmd("add", title="Yoga", start="2027-01-04T18:00", end="2027-01-04T19:00", rrule="FREQ=WEEKLY;COUNT=4", alarms=[600, 86400])
    x.cmd("go", view="month", date="2027-01-15")
    starts = lambda: [o["start"] for o in x.occ("Yoga")]
    full = ["2027-01-04T18:00", "2027-01-11T18:00", "2027-01-18T18:00", "2027-01-25T18:00"]
    check("a weekly series of four", starts() == full, starts())
    def drag_yoga(k, days):
        r = x.hits()["Occ(%d)" % x.occ("Yoga")[k]["i"]]
        a = x.hits(); d0 = a["Cell(%d)" % (date(2027, 1, 4) - date(1970, 1, 1)).days]; d1 = a["Cell(%d)" % (date(2027, 1, 5) - date(1970, 1, 1)).days]
        x.cmd("drag", **{"from": [r[0] + 20, r[1] + 8], "to": [r[0] + 20 + days * (d1[0] - d0[0]), r[1] + 8]})
    drag_yoga(1, 1)
    check("moving one of a series asks which", x.state()["scope"], x.state()["scope"])
    x.cmd("click", id="ScopeNext")
    moved = ["2027-01-04T18:00", "2027-01-12T18:00", "2027-01-19T18:00", "2027-01-26T18:00"]
    check("this and following: those before stay, the others move, and there are still four", starts() == moved, starts())
    x.cmd("key", vk=0x5A, ctrl=True)
    check("Ctrl+Z puts them all back", starts() == full, starts())
    drag_yoga(2, 1); x.cmd("click", id="ScopeThis")
    check("only this one", starts() == [full[0], full[1], "2027-01-19T18:00", full[3]], starts())
    x.cmd("key", vk=0x5A, ctrl=True)
    drag_yoga(3, 1); x.cmd("click", id="ScopeAll")
    check("all of them", starts() == [s[:8] + "%02dT18:00" % (int(s[8:10]) + 1) for s in full], starts())
    x.cmd("key", vk=0x5A, ctrl=True)
    x.cmd("click", id="Occ(%d)" % x.occ("Yoga")[2]["i"]); x.cmd("click", id="PeekDelete"); x.cmd("click", id="ScopeNext")
    check("deleting this and following keeps the first ones", starts() == full[:2], starts())
    x.cmd("click", id="Undo")
    check("and it can be undone", starts() == full, starts())
    # ── search
    x.cmd("add", title="Dinner at Zoé's", start="2027-02-10T20:00", location="Café Émile")
    x.cmd("add", title="Dinner", start="2026-11-10T20:00", notes="with emile")
    x.cmd("key", vk=0x46, ctrl=True)
    check("Ctrl+F opens the search", x.state()["search"] and x.state()["edit_for"] == "Search", x.state()["edit_for"])
    x.cmd("type", text="emile"); s = x.state()["search"]
    check("title, place and notes, without accents, those to come first", [f[0] for f in s["found"]] == ["Dinner at Zoé's", "Dinner"] and s["ahead"] == 1, s)
    x.cmd("type", text="nothing like that")
    check("nothing found", x.state()["search"]["found"] == [], x.state()["search"])
    x.cmd("type", text="yoga"); s = x.state()["search"]
    check("a series gives its next ones", s["found"] and s["found"][0] == ["Yoga", full[0]], s)
    x.cmd("type", text="dinner zoe"); x.cmd("key", vk=ENTER); s = x.state()
    check("Enter shows the day and the event", s["search"] is None and s["peek"] == "Dinner at Zoé's" and s["selected"] == "2027-02-10", (s["peek"], s["selected"]))
    x.cmd("key", vk=ESC)
    # ── two reminders of one event, each in its time; one put off
    x.cmd("now", t="2027-01-03T17:59"); x.cmd("tick")
    check("before the first reminder: nothing", x.state()["alerts"] == [], x.state()["alerts"])
    x.cmd("now", t="2027-01-03T18:00", reset=False); x.cmd("tick")
    a = x.state()["alerts"]
    check("a day before: the first one", [(d["title"], d["before"]) for d in a] == [("Yoga", 86400)], a)
    x.cmd("click", id="AlertDismiss(0)")
    x.cmd("now", t="2027-01-04T17:50", reset=False); x.cmd("tick")
    a = x.state()["alerts"]
    check("ten minutes before: the second", [(d["title"], d["before"]) for d in a] == [("Yoga", 600)], a)
    x.cmd("click", id="AlertSnooze(0, 5)")
    check("put off, it goes away", x.state()["alerts"] == [] and x.state()["snoozed"] == 1, x.state()["alerts"])
    x.cmd("now", t="2027-01-04T17:55", reset=False); x.cmd("tick")
    check("and comes back five minutes later", [d["title"] for d in x.state()["alerts"]] == ["Yoga"], x.state()["alerts"])
    x.cmd("click", id="AlertDismiss(0)")
    # ── the file cannot be written: it is said, nothing is lost, and it is written once it can be
    files = [os.path.join(r, f) for r, _, fs in os.walk(os.path.join(WORK, "data")) for f in fs if f.endswith(".ics")]
    check("the calendars are files", files, files)
    import ctypes
    from ctypes import wintypes
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    k32.CreateFileW.restype = wintypes.HANDLE
    k32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    k32.CloseHandle.argtypes = [wintypes.HANDLE]
    held = [k32.CreateFileW(f, 0x80000000, 1, None, 3, 0, None) for f in files]   # shared for reading alone
    x.cmd("quick", text="Dentist 2027-01-08 9:00")
    end = time.time() + 15   # (said with the next event or tick)
    while not x.state()["trouble"] and time.time() < end:
        time.sleep(0.2)
    s = x.state()
    check("a file held by another program: not saved, and said", s["trouble"], (s["trouble"], s["toast"]))
    for h in held:
        k32.CloseHandle(h)
    end = time.time() + 40
    while x.state()["trouble"] and time.time() < end:
        time.sleep(0.5)
    check("written once the file is free", not x.state()["trouble"] and any("Dentist" in open(f, encoding="utf-8").read() for f in files), x.state()["trouble"])
finally:
    x.close()
    check("no crash was noted", not os.path.exists(os.path.join(WORK, "crash.log")) or not open(os.path.join(WORK, "crash.log"), encoding="utf-8", errors="replace").read().strip())
    shutil.rmtree(WORK, ignore_errors=True)
print("ALL PASS" if not bad else "SOME FAILED: %s" % bad)
sys.exit(1 if bad else 0)
