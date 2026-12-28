"""Plume Calendar driven through its test socket: what one does every day, in a throwaway folder, without the mouse, the
keyboard or the focus of the PC, and with its clock stopped (Wednesday 2026-12-23, 10:20, Paris).

Build first:  cargo build --profile fast -p plume-calendar --features test-hook
Run:          CALENDAR_EXE=<the built exe> python apps/calendar/tests/ui/test_calendar.py   (port: CALENDAR_PORT, 48820)
CALENDAR_POPUPS=1 also opens the reminder popup, always on top: only on a desktop of its own, never on somebody's screen.
"""
import calendar, json, os, shutil, socket, subprocess, sys, tempfile, time

sys.stdout.reconfigure(encoding="utf-8")
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", ".."))
EXE = os.environ.get("CALENDAR_EXE") or os.path.join(ROOT, "target", "fast", "plume-calendar.exe")
PORT = int(os.environ.get("CALENDAR_PORT") or 48820)
WORK = tempfile.mkdtemp(prefix="plume-calendar-ui-")
ESC, ENTER, TAB, DEL = 0x1B, 0x0D, 0x09, 0x2E


class Cal:
    def __init__(self, *args, **more):
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(LOCALAPPDATA=os.path.join(WORK, "local"), APPDATA=os.path.join(WORK, "roaming"), PLUME_CALENDAR_DIR=os.path.join(WORK, "data"), PLUME_CALENDAR_NOACTIVATE="1",
                   PLUME_CALENDAR_TEST_PORT=str(PORT), PLUME_CALENDAR_RUN_KEY=r"Software\PlumeCalendarTest\Run", PLUME_CALENDAR_TZ="Europe/Paris", PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark", PLUME_CRASH_LOG=os.path.join(WORK, "crash.log"))
        env.update(more)
        self.p = subprocess.Popen([EXE, *args], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=0x04000000)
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


def hold(files):
    """Opens files so that nobody can write them, until `free`."""
    import ctypes
    from ctypes import wintypes
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    k32.CreateFileW.restype = wintypes.HANDLE
    k32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    k32.CloseHandle.argtypes = [wintypes.HANDLE]
    held = [k32.CreateFileW(f, 0x80000000, 1, None, 3, 0, None) for f in files]   # shared for reading alone
    return lambda: [k32.CloseHandle(h) for h in held]


def PARIS(t):
    """Hours Paris is ahead of UTC at `t` (the test's zone, whatever the PC's)."""
    last = lambda m: calendar.timegm((time.gmtime(t).tm_year, m, 31 - (calendar.weekday(time.gmtime(t).tm_year, m, 31) + 1) % 7, 1, 0, 0))
    return 2 if last(3) <= t < last(10) else 1


def until(cond, seconds):
    end = time.time() + seconds
    while time.time() < end:
        if cond():
            return True
        time.sleep(0.2)
    return False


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
    free = hold(files)
    x.cmd("quick", text="Dentist 2027-01-08 9:00")
    end = time.time() + 15   # (said with the next event or tick)
    while not x.state()["trouble"] and time.time() < end:
        time.sleep(0.2)
    s = x.state()
    check("a file held by another program: not saved, and said", s["trouble"], (s["trouble"], s["toast"]))
    free()
    end = time.time() + 40
    while x.state()["trouble"] and time.time() < end:
        time.sleep(0.5)
    check("written once the file is free", not x.state()["trouble"] and any("Dentist" in open(f, encoding="utf-8").read() for f in files), x.state()["trouble"])
    x.close()
    ics = lambda name, body: (open(os.path.join(WORK, name), "w", encoding="utf-8", newline="").write("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n" + "".join("BEGIN:VEVENT\r\n%s\r\nEND:VEVENT\r\n" % e.replace("\n", "\r\n") for e in body) + "END:VCALENDAR\r\n"), os.path.join(WORK, name))[1]
    fresh = lambda name: dict(PLUME_CALENDAR_DIR=os.path.join(WORK, name))
    # ── an invitation to one occurrence of a series that is not here: an event like any other
    x = Cal(**fresh("one"))
    x.cmd("now", t="2027-01-04T10:20")
    one = ics("one.ics", ["UID:inv\nRECURRENCE-ID:20270106T080000Z\nDTSTART:20270106T090000Z\nDTEND:20270106T100000Z\nSUMMARY:Invitation"])
    x.cmd("import", path=one); x.cmd("go", view="week", date="2027-01-04")
    def rename(title, to):
        x.cmd("dclick", id="Occ(%d)" % x.occ(title)[0]["i"]); x.cmd("click", id="Field(Title)"); x.cmd("type", text=to); x.cmd("click", id="EdSave")
    rename("Invitation", "Alone"); s = x.state()
    check("the only event of the calendar, changed without a question", not s["scope"] and s["editor"] is None and [o["title"] for o in s["occs"]] == ["Alone"], (s["scope"], s["occs"]))
    x.cmd("add", title="Dentist", start="2027-01-05T09:00")
    x.cmd("import", path=ics("two.ics", ["UID:inv2\nRECURRENCE-ID:20270107T120000Z\nDTSTART:20270107T090000Z\nDTEND:20270107T100000Z\nSUMMARY:Second"])); x.cmd("go", view="week", date="2027-01-04")
    rename("Second", "Mine"); s = x.state()
    check("the other events stay as they are", sorted(o["title"] for o in s["occs"]) == ["Alone", "Dentist", "Mine"], s["occs"])
    x.cmd("click", id="Occ(%d)" % x.occ("Mine")[0]["i"]); x.cmd("click", id="PeekDelete"); s = x.state()
    check("deleted without a question, and gone", not s["scope"] and sorted(o["title"] for o in s["occs"]) == ["Alone", "Dentist"], s["occs"])
    # ── a series stops repeating and changes calendar at once, with a changed occurrence before it in the list
    x.cmd("import", path=ics("series.ics", ["UID:s\nRECURRENCE-ID:20270120T080000Z\nDTSTART:20270120T100000Z\nDTEND:20270120T110000Z\nSUMMARY:Later", "UID:s\nDTSTART:20270106T080000Z\nDTEND:20270106T090000Z\nRRULE:FREQ=WEEKLY;COUNT=5\nSUMMARY:Choir"]))
    x.cmd("add", title="Last", start="2027-01-08T09:00")
    x.cmd("click", id="CalAdd")
    x.cmd("click", id="MenuItem(0)"); x.cmd("type", text="Other"); x.cmd("click", id="DlgOk")
    def send(day, scope):
        x.cmd("go", view="week", date=day)
        x.cmd("dclick", id="Occ(%d)" % x.occ("Choir")[0]["i"]); x.cmd("click", id="EdFreq(0)"); x.cmd("click", id="EdCal"); x.cmd("click", id="MenuItem(1)"); x.cmd("click", id="EdSave")
        x.cmd("click", id=scope); x.cmd("go", view="month", date="2027-01-15")
        return sorted((o["title"], o["start"][:10], o["cal"]) for o in x.state()["occs"])
    got = send("2027-01-13", "ScopeNext")
    check("this and following: the first stays, the rest is one event in the other calendar", [g[:2] for g in got if g[2] == "Other"] == [("Choir", "2027-01-13")] and [g[1] for g in got if g[0] == "Choir" and g[2] != "Other"] == ["2027-01-06"], got)
    check("and the others did not move", all(any(g[0] == n and g[2] != "Other" for g in got) for n in ("Alone", "Dentist", "Last")), got)
    x.cmd("key", vk=0x5A, ctrl=True)
    check("Ctrl+Z takes both calendars back", len(x.occ("Choir")) == 4 and len(x.occ("Later")) == 1 and x.state()["calendars"][1]["events"] == 0, x.state()["occs"])
    got = send("2027-01-06", "ScopeAll")
    check("all events: the series goes, not the one after it", [g[:2] for g in got if g[2] == "Other"] == [("Choir", "2027-01-06")] and any(g[0] == "Last" and g[2] != "Other" for g in got), got)
    # ── a reminder put off, and its event deleted since
    for name in ("Bus", "Train"):
        x.cmd("add", title=name, start="2027-01-04T11:00", alarms=[600])
    x.cmd("now", t="2027-01-04T10:50"); x.cmd("tick")
    check("two reminders at once", sorted(d["title"] for d in x.state()["alerts"]) == ["Bus", "Train"], x.state()["alerts"])
    x.cmd("click", id="AlertSnooze(0, 5)"); x.cmd("click", id="AlertSnooze(0, 5)")
    x.cmd("go", view="week", date="2027-01-04")
    x.cmd("click", id="Occ(%d)" % x.occ("Bus")[0]["i"]); x.cmd("click", id="PeekDelete")
    rename("Train", "Night train")
    x.cmd("now", t="2027-01-04T10:55", reset=False); x.cmd("tick")
    check("put off: the deleted one is silent, the other has its new name", [d["title"] for d in x.state()["alerts"]] == ["Night train"], x.state()["alerts"])
    x.cmd("click", id="AlertDismiss(0)")
    # ── with nothing to say, the moment of the last check is seldom written
    x.cmd("now")
    kept = os.path.join(WORK, "one", "reminders.json")
    until(lambda: os.path.exists(kept), 5); time.sleep(1.5)
    was = os.stat(kept).st_mtime_ns
    time.sleep(6)
    check("six checks with nothing to say write nothing", os.stat(kept).st_mtime_ns == was)
    # ── a reminder put off while that file is held: written as soon as it is free, not five minutes later
    start = (int(time.time()) // 60 + 2) * 60
    paris = time.strftime("%Y-%m-%dT%H:%M", time.gmtime(start + 3600 * PARIS(start)))
    x.cmd("add", title="Soon", start=paris, alarms=[start - int(time.time()) - 3])
    check("a reminder of the real clock", until(lambda: x.state()["alerts"], 15), x.state()["alerts"])
    free = hold([kept])
    x.cmd("click", id="AlertSnooze(0, 60)"); time.sleep(2.5)
    check("held: not written yet", "Soon" not in open(kept, encoding="utf-8").read())
    free()
    check("put off: on the disk once the file is free", until(lambda: "Soon" in open(kept, encoding="utf-8").read(), 5))
    # (its event goes, so that it does not ring among the next ones)
    x.cmd("go", view="day", date=paris[:10]); x.cmd("click", id="Occ(%d)" % x.occ("Soon")[0]["i"]); x.cmd("click", id="PeekDelete")
    # ── the popup outside the window: one for all, the first four on it
    if os.environ.get("CALENDAR_POPUPS"):
        x.cmd("popups", on=True)
        for k in range(6):
            x.cmd("add", title="R%d" % k, start="2027-02-01T09:%02d" % (k // 3 * 5), alarms=[0])
        x.cmd("now", t="2027-02-01T09:00"); x.cmd("tick"); time.sleep(0.5)
        p = x.cmd("popup")
        check("three reminders of one check: one popup with the three", p and p["items"] == ["R0", "R1", "R2"], p)
        x.cmd("now", t="2027-02-01T09:05", reset=False); x.cmd("tick"); time.sleep(0.5)
        p = x.cmd("popup")
        check("three more join it, four are shown", p and p["items"] == ["R%d" % k for k in range(6)] and "Dismiss(3)" in p["hits"] and "Dismiss(4)" not in p["hits"], p)
        x.cmd("popup", click="Close"); time.sleep(0.5)
        p = x.cmd("popup")
        check("Close takes the four that were seen, the others come up", p and p["items"] == ["R4", "R5"], p)
        x.cmd("popup", click="Close")
        check("closed again: no popup is left", until(lambda: not x.state()["popup"], 5))
        x.cmd("add", title="R9", start="2027-02-01T09:10", alarms=[0])
        x.cmd("now", t="2027-02-01T09:10", reset=False); x.cmd("tick"); time.sleep(0.5)
        check("a later reminder has a popup", (x.cmd("popup") or {}).get("items") == ["R9"], x.cmd("popup"))
        # (the notification of Windows: in tests only what it would say is noted)
        x.cmd("set", key="reminder_style", value="toast")
        for k in range(2):
            x.cmd("add", title="N%d" % k, start="2027-02-01T09:15", alarms=[0])
        x.cmd("now", t="2027-02-01T09:15", reset=False); x.cmd("tick")
        n = [l for l in x.state()["log"] if l.startswith("notification")]
        check("Windows notifications: one for the two", n == ["notification: N0"], n)
        x.cmd("quit")
        check("Quit with the popup open ends the program", until(lambda: x.p.poll() is not None, 10))
    x.close()
    # ── quitting while the disk refuses: a question, answered once
    x = Cal(**fresh("held"))
    x.cmd("quick", text="Dentist tomorrow 9:00")
    files = [os.path.join(r, f) for r, _, fs in os.walk(os.path.join(WORK, "held")) for f in fs if f.endswith(".ics")]
    free = hold(files)
    x.cmd("quick", text="Lost tomorrow 10:00")
    until(lambda: x.state()["trouble"], 15)
    x.cmd("quit")
    check("quitting asks first", until(lambda: x.state()["confirm"], 15), x.state()["confirm"])
    x.cmd("click", id="ConfirmCancel"); s = x.state()
    check("Cancel: it stays, and its window hides again when closed", s["confirm"] is None and s["keep"] and s["trouble"], (s["confirm"], s["keep"], s["trouble"]))
    x.cmd("quit"); until(lambda: x.state()["confirm"], 15)
    x.cmd("click", id="ConfirmOk")
    check("Quit: it quits, without asking again", until(lambda: x.p.poll() is not None, 15))
    free()
    # ── started hidden with Windows, "keep running near the clock" being off: its icon is there all the same
    x = Cal(**fresh("held"))
    check("without --background, the icon follows the setting", x.state()["tray"] is False)
    x.cmd("set", key="background", value="off"); x.close()
    if os.environ.get("CALENDAR_POPUPS"):   # (an icon: only where nobody sees it)
        x = Cal("--background", PLUME_CALENDAR_TEST_TRAY="1", **fresh("held"))
        s = x.state()
        check("a hidden start always has its icon", s["tray"] and not s["keep"], (s["tray"], s["keep"]))
        x.close()
        x = Cal(PLUME_CALENDAR_TEST_TRAY="1", **fresh("held"))
        check("a normal start has none when the setting is off", x.state()["tray"] is False)
    # ── a subscription last downloaded "next year" (the PC's clock was ahead): downloaded again all the same
    x.close()
    x = Cal(**fresh("sub"))
    x.cmd("subscribe", url="file:///" + one.replace("\\", "/").replace(" ", "%20"))
    sub = lambda: next(c for c in x.state()["calendars"] if c["url"])
    check("a calendar is subscribed to", until(lambda: sub()["events"] == 1 and sub()["refreshed"] > 0, 15), sub())
    x.close()
    held = os.path.join(WORK, "sub", "calendars.json")
    cals = json.load(open(held, encoding="utf-8"))
    for c in cals:
        c["refreshed"] = c["refreshed"] and int(time.time()) + 366 * 86400
    json.dump(cals, open(held, "w", encoding="utf-8"))
    ics("one.ics", ["UID:new\nDTSTART:20270106T090000Z\nSUMMARY:New", "UID:new2\nDTSTART:20270107T090000Z\nSUMMARY:New 2"])
    x = Cal(**fresh("sub"))
    check("a date to come does not stop its downloads", until(lambda: sub()["events"] == 2 and sub()["refreshed"] <= time.time() + 1, 15), sub())
finally:
    x.close()
    check("no crash was noted", not os.path.exists(os.path.join(WORK, "crash.log")) or not open(os.path.join(WORK, "crash.log"), encoding="utf-8", errors="replace").read().strip())
    shutil.rmtree(WORK, ignore_errors=True)
print("ALL PASS" if not bad else "SOME FAILED: %s" % bad)
sys.exit(1 if bad else 0)
