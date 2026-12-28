import email, http.server, json, os, shutil, socket, ssl, subprocess, sys, threading, time
from email import policy
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mail import *
from fake_server import FakeMail

# The first five minutes with Plume Mail, and what goes wrong: adding an account with every kind of provider, a wrong
# password, servers that hide, hang or lie; several accounts; unsent messages; links and attachments that deceive.
# Everything talks to servers that live inside this test, over TLS where it matters.

check = Checks()
SHOTS = os.environ.get("MAIL_SHOTS") or OUT
cert, key = os.path.join(OUT, "test-cert.pem"), os.path.join(OUT, "test-key.pem")
made = shutil.which("openssl") and subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key, "-out", cert, "-days", "2", "-subj", "/CN=localhost"],
                                                  stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0
cert2, key2 = cert + ".2", key + ".2"
if made:
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key2, "-out", cert2, "-days", "2", "-subj", "/CN=127.0.0.1"],
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

MESSAGE = "From: %s\nTo: sam@example.test\nSubject: %s\nDate: Tue, 10 Nov 2026 %02d:00:00 -0500\nMessage-ID: <%s>\n\n%s\n"


def filled(server, n=3, who="Ann <ann@example.test>"):
    for i in range(n):
        server.box["INBOX"].add(MESSAGE % (who, "Message %d" % (i + 1), 8 + i, "m%d@example.test" % i, "Text of message %d." % (i + 1)))
    return server


def idle(s):
    return all(a["idle"] for a in s["accounts"])


def fill(x, server, host="127.0.0.1", address="sam@example.test", password="pw-test", name="Sam Élan"):
    x.field(0, name); x.field(1, address); x.field(2, password)
    x.field(3, "%s:%d" % (host, server.imap_port)); x.field(4, "%s:%d" % (host, server.smtp_port))


def sheet(x):
    return x.state()["sheet"]


def add(x, server, **kw):
    if not sheet(x):
        x.menu("More", x.state()["lang"] == "Fr" and "Ajouter un compte…" or "Add an account…")
    fill(x, server, **kw)
    x.click("SheetOk")
    return x.wait(lambda s: s["sheet"] is None and idle(s) and s["accounts"][-1]["folders"] and s["rows"] and not any(a["error"] for a in s["accounts"]), what="account added")


# ───────────────────────── the form: what each provider asks for
x = Mail(port=47861, profile="prof-first", env={"PLUME_MAIL_TEST_MX": "contoso.test=contoso-test.mail.protection.outlook.com,shop.test=aspmx.l.google.com,plain.test=mx.plain.test"})
try:
    t0 = time.time()
    s = x.wait(lambda s: s["sheet"], what="account dialog")
    check("the first launch: the cursor is really in the first field", s["edit"] == "Field(0)" and s["edit_text"] == "", (s["edit"], s["edit_text"]))
    x.shot("01-add-dark-en")
    x.field(1, "sam@gmail.com")
    s = sheet(x)
    check("Gmail: says the usual password does not work, before anything is typed", s["provider"] == "Gmail" and "app password" in s["advice"][0] and "usual password will not work" in s["advice"][0] and s["fields"][3:] == ["imap.gmail.com:993", "smtp.gmail.com:465"], s)
    x.shot("02-gmail-dark-en")
    x.click("Page")
    check("its button opens Google's official page", x.state()["opened"] == ["https://myaccount.google.com/apppasswords"], x.state()["opened"])
    pages = {"sam@yahoo.ca": "https://login.yahoo.com/account/security", "sam@icloud.com": "https://account.apple.com", "sam@aol.com": "https://help.aol.com/articles/create-and-manage-app-password",
             "sam@fastmail.com": "https://app.fastmail.com/settings/security", "sam@proton.me": "https://proton.me/mail/bridge"}
    for address, page in pages.items():
        x.field(1, address); time.sleep(0.15); x.click("Page")
        s = x.state()
        check("%s: advice and the official page" % address, s["sheet"]["advice"] and s["opened"][-1] == page, (s["sheet"]["advice"], s["opened"]))
    for address, servers in {"sam@bell.net": ["imap.bell.net:993", "smtphm.sympatico.ca:587"], "sam@orange.fr": ["imap.orange.fr:993", "smtp.orange.fr:465"], "sam@free.fr": ["imap.free.fr:993", "smtp.free.fr:587"],
                             "sam@gmx.fr": ["imap.gmx.com:993", "mail.gmx.com:587"], "sam@zoho.com": ["imap.zoho.com:993", "smtp.zoho.com:465"], "sam@ik.me": ["mail.infomaniak.com:993", "mail.infomaniak.com:587"],
                             "sam@videotron.ca": ["imap.videotron.ca:993", "smtp.videotron.ca:587"]}.items():
        x.field(1, address)
        check("%s: its servers are filled in" % address, sheet(x)["fields"][3:] == servers, sheet(x)["fields"])
    # Microsoft: said early, nothing asked, nothing tried
    for address in ("sam@hotmail.com", "sam@outlook.fr", "sam@live.ca", "sam@msn.com"):
        x.field(1, address)
        s = sheet(x)
        until = time.time() + 1   # (drawn again a moment later)
        while "Field(2)" in (hits := [h["id"] for h in x.cmd("hits")]) and time.time() < until:
            time.sleep(0.02)
        check("%s: not supported yet, said at once, no password field" % address, s["blocked"] and "not supported yet" in s["advice"][0] and "Field(2)" not in hits, s)
    x.shot("03-microsoft-dark-en")
    check("its Add button is off", "SheetOk" not in [h["id"] for h in x.cmd("hits")])
    x.key(VK["ENTER"])
    check("adding it does nothing", sheet(x)["blocked"] and not sheet(x)["checking"] and x.state()["accounts"] == [])
    x.editkey(VK["TAB"]); x.editkey(VK["TAB"])
    check("Tab stays on the two fields that are left", x.state()["edit"] in ("Field(0)", "Field(1)"), x.state()["edit"])
    # a company whose mail is at Microsoft, or at Google: its DNS says so
    x.field(1, "sam@contoso.test"); x.field(2)
    s = x.wait(lambda s: s["sheet"]["blocked"], what="company at Microsoft")
    check("a company at Microsoft 365 is recognised from its domain", s["sheet"]["provider"] == "Microsoft" and "contoso.test" in s["sheet"]["advice"][0] and s["edit"] in ("Field(0)", "Field(1)"), s["sheet"])
    x.field(1, "sam@shop.test"); x.field(2)
    s = x.wait(lambda s: s["sheet"]["provider"] == "Gmail", what="company at Google")
    check("a company at Google gets its servers and the app password advice", s["sheet"]["fields"][3:] == ["imap.gmail.com:993", "smtp.gmail.com:465"] and "shop.test" in s["sheet"]["advice"][0], s["sheet"])
    x.field(1, "sam@plain.test"); x.field(2); time.sleep(0.3)
    s = sheet(x)
    check("another address leaves the form usable, servers guessed", not s["blocked"] and s["provider"] == "Other" and s["fields"][3:] == ["imap.plain.test:993", "smtp.plain.test:587"], s)
    x.field(3, "outlook.office365.com:993")
    check("a Microsoft server typed by hand is recognised too", sheet(x)["blocked"], sheet(x))
    x.click("SheetCancel")
    x.wait(lambda s: s["sheet"] is None)
    x.shot("04-welcome-dark-en")
    # ── French, light
    x.menu("More", "Français"); x.menu("More", "Thème : clair"); x.wait(lambda s: s["lang"] == "Fr" and not s["dark"])
    x.shot("05-welcome-light-fr")
    x.click("AddAccount"); x.wait(lambda s: s["sheet"])
    x.field(0, "Sam"); x.field(1, "sam@gmail.com")
    check("the advice is in French too", "mot de passe d'application" in sheet(x)["advice"][0], sheet(x)["advice"])
    x.shot("06-gmail-light-fr")
    x.field(1, "sam@hotmail.fr"); x.shot("07-microsoft-light-fr")
    x.field(1, "sam@icloud.com"); x.shot("08-icloud-light-fr")
    x.field(1, "sam@yahoo.fr"); x.shot("09-yahoo-light-fr")
    x.resize(780, 610)
    for address in ("sam@proton.me", "sam@zoho.com", "sam@fastmail.com", "sam@gmail.com"):
        x.field(1, address)
        time.sleep(0.25)
        rects = {h["id"]: h["rect"] for h in x.cmd("hits")}
        card, ok, lay = rects["SheetCard"], rects["SheetOk"], x.state()["lay"]
        check("smallest window, %s: the whole form fits" % address, card[1] >= 0 and card[1] + card[3] <= lay["h"] and ok[1] + ok[3] < card[1] + card[3], (card, ok, lay))
    x.shot("10-small-light-fr")
finally:
    x.close()

# ───────────────────────── the domain's own settings (autoconfig), over HTTPS
if made:
    class Site(http.server.BaseHTTPRequestHandler):
        seen = []

        def log_message(self, *args):
            pass

        def do_GET(self):
            Site.seen.append((self.headers["Host"], self.path))
            if self.headers["Host"].startswith("autoconfig.good"):
                data = b'<?xml version="1.0"?><clientConfig version="1.1"><emailProvider id="good.test"><incomingServer type="imap"><hostname>mail.good.test</hostname><port>993</port><socketType>SSL</socketType></incomingServer><outgoingServer type="smtp"><hostname>send.good.test</hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer></emailProvider></clientConfig>'
                self.send_response(200); self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)
            elif self.headers["Host"].startswith("autoconfig.moved"):
                self.send_response(302); self.send_header("Location", "https://evil.test/x.xml"); self.end_headers()
            else:
                self.send_response(404); self.end_headers()

    site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); ctx.load_cert_chain(cert, key)
    site.socket = ctx.wrap_socket(site.socket, server_side=True)
    threading.Thread(target=site.serve_forever, daemon=True).start()
    x = Mail(port=47862, profile="prof-auto", env={"PLUME_MAIL_TEST_AUTOCONFIG": str(site.server_address[1]), "PLUME_MAIL_TEST_TRUST": "1"})
    try:
        x.wait(lambda s: s["sheet"])
        x.field(0, "Sam"); x.field(1, "sam@good.test")
        check("nothing is asked on the web before the person wants it", Site.seen == [], Site.seen)
        time.sleep(0.15); x.click("LookUp")
        s = x.wait(lambda s: isinstance(s["sheet"]["lookup"], list), what="published settings")
        check("the domain's own settings are shown, not used yet", s["sheet"]["lookup"] == ["autoconfig.good.test", "mail.good.test", 993, "send.good.test", 587] and s["sheet"]["fields"][3] == "imap.good.test:993", s["sheet"])
        x.shot("11-autoconfig-dark-en")
        time.sleep(0.15); x.click("UseFound")
        s = sheet(x)
        check("“Use them” fills them in", s["fields"][3:] == ["mail.good.test:993", "send.good.test:587"], s["fields"])
        check("the address of the person is not given to the site", all("sam" not in path for _, path in Site.seen), Site.seen)
        x.field(1, "sam@moved.test"); time.sleep(0.15); x.click("LookUp")
        s = x.wait(lambda s: s["sheet"]["lookup"] == "nothing", what="no settings")
        check("a site that sends elsewhere is not followed", len([1 for h, _ in Site.seen if "evil" in h]) == 0)
    finally:
        x.close(); site.shutdown()

# ───────────────────────── wrong password, server gone, slow, refusing to send
server = filled(FakeMail(idle=False))
x = Mail(port=47863, profile="prof-bad")
try:
    x.wait(lambda s: s["sheet"])
    server.refusal = "[AUTHENTICATIONFAILED] Invalid credentials (Failure)"
    fill(x, server, address="sam@gmail.com", password="usual password")
    x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"]["error"], what="Gmail refusal")
    check("a wrong Gmail password: the app password is explained, no raw server words", "app password" in s["sheet"]["error"] and "Invalid" not in s["sheet"]["error"] and s["edit"] == "Field(2)" and not s["accounts"], s["sheet"])
    x.shot("12-gmail-refused-dark-en")
    # an app password pasted with its spaces
    server.user, server.password = "sam@gmail.com", "abcdefghijklmnop"
    x.field(2, "abcd efgh ijkl mnop"); x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"] is None and s["rows"] == 3, what="added with an app password")
    check("the app password is accepted as Google shows it, with spaces", s["accounts"][0]["email"] == "sam@gmail.com" and json.load(open(os.path.join(x.profile, "test-secrets.json"))) == {"a1": "abcdefghijklmnop"})
    # sending refused while receiving works
    other = filled(FakeMail(idle=False))
    other.smtp_refuses = True
    x.menu("More", "Add an account…"); fill(x, other); x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"] and s["sheet"]["error"], what="sending refused")
    check("receiving works and sending does not: said so, nothing added", s["sheet"]["error"].startswith("Receiving works, sending does not.") and len(s["accounts"]) == 1, s["sheet"]["error"])
    x.shot("13-sending-refused-dark-en")
    other.smtp_refuses = False
    # the same address twice
    x.field(1, "sam@gmail.com"); x.click("SheetOk")
    check("an address already there is not added twice", "already in Plume Mail" in (sheet(x)["error"] or ""), sheet(x)["error"])
    # a server that hangs: the check can be stopped, the window never freezes
    other.hang = True
    x.field(1, "sam@example.test"); x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"]["checking"], what="checking")
    t0 = time.time(); [x.state() for _ in range(20)]
    check("while a server hangs, the window answers at once", time.time() - t0 < 1.0, time.time() - t0)
    x.shot("14-checking-dark-en")
    x.click("SheetCancel")
    s = x.state()
    check("Cancel stops the check and keeps the form", s["sheet"] and not s["sheet"]["checking"] and s["sheet"]["fields"][1] == "sam@example.test" and s["edit"], s["sheet"])
    other.hang = False
    time.sleep(1.0)
    check("a late answer to a stopped check adds nothing", len(x.state()["accounts"]) == 1 and sheet(x)["error"] is None)
    # a server that is not there
    gone = socket.socket(); gone.bind(("127.0.0.1", 0)); port = gone.getsockname()[1]; gone.close()
    x.field(3, "127.0.0.1:%d" % port); x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"]["error"], timeout=30, what="nobody there")
    check("a server that does not answer: plain words, and the choice to add anyway", "does not answer" in s["sheet"]["error"] and s["sheet"]["anyway"], s["sheet"])
    x.shot("15-no-answer-dark-en")
    # servers that cut the line
    other.cut = True
    x.field(3, "127.0.0.1:%d" % other.imap_port); x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"]["error"], timeout=30, what="cut")
    check("a server that cuts the line: plain words", "was cut" in s["sheet"]["error"], s["sheet"]["error"])
    other.cut = False
    x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"] is None and len(s["accounts"]) == 2 and s["rows"] == 3 and idle(s), what="second account")
    # ── a password changed elsewhere: no more tries by itself than needed
    server.password = "changed"
    server.drop_all()
    tries = server.attempts
    x.click("Account(0)")
    s = x.wait(lambda s: s["accounts"][0]["error"], timeout=20, what="refused later")
    check("a password refused later: the explanation, above the messages", "app password" in s["accounts"][0]["error"], s["accounts"][0]["error"])
    x.shot("16-refused-later-dark-en")
    time.sleep(2.5)
    check("a refused password is not tried again and again", server.attempts - tries <= 2, server.attempts - tries)
    time.sleep(0.15); x.click("StatusError")
    s = x.wait(lambda s: s["sheet"], what="settings from the explanation")
    check("it leads to that account's settings", s["sheet"]["editing"] == 0 and s["sheet"]["error"], s["sheet"])
    x.field(2, "changed"); x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"] is None and idle(s) and not s["accounts"][0]["error"], what="fixed")
    check("with the right password it works again", s["rows"] == 3)
    # ── the server falls and comes back
    server.drop_all()
    x.click("Sync")
    s = x.wait(lambda s: idle(s) and not s["accounts"][0]["error"] and s["rows"] == 3, what="reconnected")
    check("a connection that fell is opened again without a word", True)
    server.slow = 0.4
    t0 = time.time(); x.click("Sync")
    x.wait(lambda s: s["accounts"][0]["work"] == "Syncing", what="slow sync")
    lag = max((lambda a: (x.state(), time.time() - a)[1])(time.time()) for _ in range(10))
    check("a slow server never slows the window", lag < 0.4, lag)
    x.wait(lambda s: idle(s), timeout=30); server.slow = 0.0
    x.menu("More", "Remove sam@gmail.com…"); x.wait(lambda s: s["sheet"])
    x.shot("17-remove-dark-en")
    x.click("SheetOk")
    s = x.wait(lambda s: len(s["accounts"]) == 1)
    check("an account removed leaves nothing on this PC", not os.path.exists(os.path.join(x.profile, "a1")) and "a1" not in json.load(open(os.path.join(x.profile, "test-secrets.json"))), os.listdir(x.profile))
    # a new account right after takes the same place: the old one's late news must not land in it
    third = filled(FakeMail(user="kim@example.test", idle=False), n=1, who="Kim <kim@example.test>")
    s = add(x, third, address="kim@example.test")
    time.sleep(1.0); s = x.state()
    check("nothing of the removed account comes back in the next one", [a["email"] for a in s["accounts"]] == ["sam@example.test", "kim@example.test"] and s["rows"] == 1, (s["rows"], s["accounts"]))
finally:
    x.close()
    for srv in (server, other, third):
        srv.stop()

# ───────────────────────── several accounts
A = filled(FakeMail()); B = filled(FakeMail(user="kim@work.test"), n=2, who="Bob <bob@work.test>"); C = filled(FakeMail(user="info@shop.test"), n=1)
x = Mail(port=47864, profile="prof-many", env={"PLUME_TEST_FILES": ""})
try:
    x.wait(lambda s: s["sheet"])
    add(x, A); add(x, B, address="kim@work.test", name="Kim"); s = add(x, C, address="info@shop.test", name="Shop")
    check("three accounts, each with its folders", [a["email"] for a in s["accounts"]] == ["sam@example.test", "kim@work.test", "info@shop.test"] and all(len(a["folders"]) == 6 for a in s["accounts"]))
    s = x.wait(lambda s: s["accounts"][0]["unread"].get("INBOX") == 3 and s["accounts"][1]["unread"].get("INBOX") == 2, what="unread counts")
    check("each inbox shows its unread messages", True)
    x.shot("18-accounts-dark-en")
    x.click("Account(0)"); x.wait(lambda s: s["rows"] == 3 and idle(s))
    time.sleep(0.6)
    B.deliver(MESSAGE % ("Bob <bob@work.test>", "New at work", 14, "w9@work.test", "Hi"))
    s = x.wait(lambda s: s["accounts"][1]["unread"].get("INBOX") == 3, timeout=15, what="push in another account")
    check("new mail in another account shows in its count by itself; the open folder stays", s["cur"]["account"] == 0 and s["rows"] == 3, s["cur"])
    x.cmd("mouse", type="right", id="Account(1)"); items = x.wait(lambda s: s["menu"])["menu"]
    check("each account has its own menu, with its settings, signature and removal", items == ["Account settings: kim@work.test…", "Signature: kim@work.test…", "Remove kim@work.test…"], items)
    x.key(VK["ESC"])
    # write from another account
    x.click("New"); x.wait(lambda s: s["sheet"])
    time.sleep(0.15); x.menu("From", "kim@work.test")
    s = sheet(x)
    check("the menu of the sender writes from another account", s["account"] == 1 and x.state()["edit"] == "Field(0)", s)
    x.field(0, "ann@example.test"); x.field(2, "From Kim"); x.field(3, "Hello")
    x.shot("19-compose-dark-en")
    x.click("SheetOk")
    x.wait(lambda s: s["sheet"] is None and len(B.sent) == 1, what="sent from the second account")
    check("it leaves through that account's server, under its name", B.sent[0][0] == "kim@work.test" and len(A.sent) == 0)
    x.menu("More", "Français"); x.menu("More", "Thème : clair"); x.wait(lambda s: s["lang"] == "Fr" and not s["dark"])
    x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"])
    x.shot("20-accounts-light-fr")
    x.click("Reply"); x.wait(lambda s: s["sheet"]); x.edit("Bonjour,\n\nOui, avec plaisir.\n"); x.shot("21-reply-light-fr")
    x.key(VK["ESC"]); x.wait(lambda s: s["sheet"] is None)
    # ── the update notice
    x.cmd("update", text="9.9.9"); x.shot("22-update-light-fr")
    x.menu("More", "Thème : sombre"); x.menu("More", "English"); x.wait(lambda s: s["dark"])
    x.shot("23-update-dark-en")
finally:
    x.close()
for srv in (B, C):
    srv.stop()

# ───────────────────────── links, attachments and messages that deceive
RISKY = """From: "Bank, security@bank.test" <evil@evil.test>
To: sam@example.test
Subject: =?utf-8?q?Hi=0D=0ABcc:_x=40evil.test?=
Date: Tue, 10 Nov 2026 15:00:00 -0500
Message-ID: <r1@evil.test>
MIME-Version: 1.0
Content-Type: multipart/mixed; boundary="b1"

--b1
Content-Type: text/html; charset=utf-8

<p>Dear customer, <a href="https://bank.test@evil.test/login">https://bank.test</a> and <a href="https://ok.test/a">this</a>,
<a href="file:///c:/windows/system32/calc.exe">a file</a> <a href="javascript:alert(1)">a script</a> <a href="mailto:ann@example.test?bcc=evil@evil.test">write to Ann</a>
<a href="https://\u0440aypal.test/">paypal.test</a></p>
--b1
Content-Type: application/octet-stream; name="invoice.pdf                                              .exe"
Content-Disposition: attachment; filename="..\\\\..\\\\Startup\\\\invoice.pdf                                              .exe"
Content-Transfer-Encoding: base64

TVo=
--b1
Content-Type: text/plain; name="CON.txt"
Content-Disposition: attachment; filename="CON.txt"

x
--b1--
"""
LONG = "From: a@b.test\nTo: sam@example.test\nSubject: Long\nDate: Tue, 10 Nov 2026 16:00:00 -0500\nMessage-ID: <l1@b.test>\n\n" + ("word " * 2000 + "\n") * 300 + "x\n" * 20000
A.box["INBOX"].add(RISKY); A.box["INBOX"].add(LONG)
saved = os.path.join(OUT, "saved.exe")
for p in (saved,):
    if os.path.exists(p):
        os.remove(p)
x = Mail(port=47865, profile="prof-risky", env={"PLUME_TEST_SAVE": saved})
try:
    x.wait(lambda s: s["sheet"])
    s = add(x, A)
    s = x.wait(lambda s: s["rows"] == 5)
    x.click("Row(0)")
    t0 = time.time()
    s = x.wait(lambda s: s["reading"] and not s["reading"]["loading"], what="long message")
    x.state(); took = time.time() - t0
    check("a 3 MB message opens without freezing the window, cut and said so", took < 2.5 and s["reading"]["cut"] and s["reading"]["lines"] <= 3000, (took, s["reading"]["lines"]))
    for _ in range(3):
        x.wheel("Reading", -50)
    x.shot("24-long-dark-en")
    x.key(VK["DOWN"])
    s = x.wait(lambda s: s["reading"] and not s["reading"]["loading"] and s["reading"]["subject"].startswith("Hi"), what="risky message")
    r = s["reading"]
    check("a subject cannot hide another header", r["subject"] == "Hi Bcc: x@evil.test", r["subject"])
    check("names of attachments: no folder, the real extension in sight, no reserved name", [a["name"] for a in r["attachments"]] == ["invoice.pdf .exe", "_CON.txt"], r["attachments"])
    check("the real address of every link is shown; files and scripts are not links", "(https://bank.test@evil.test/login)" in r["text"] and "file:" not in r["text"] and "javascript" not in r["text"] and "(ann@example.test)" in r["text"], r["text"])
    x.shot("25-risky-dark-en")
    time.sleep(0.15); x.click("Links"); items = x.wait(lambda s: s["menu"])["menu"]
    check("the list starts with the server each link leads to", items[1].startswith("evil.test  —  ") and any(i.startswith("ok.test  —  ") for i in items) and any(i.startswith("xn--") for i in items) and "Write to ann@example.test" in items, items)
    x.shot("26-links-dark-en")
    time.sleep(0.15); x.click("Menu(1)")
    s = x.wait(lambda s: s["sheet"], what="look before opening")
    check("a link in disguise is shown again before it opens", "evil.test" in s["sheet"]["text"] and s["opened"] == [], s["sheet"])
    x.shot("27-link-dark-en")
    x.click("SheetCancel"); x.wait(lambda s: s["sheet"] is None)
    time.sleep(0.15); x.click("Links"); items = x.wait(lambda s: s["menu"])["menu"]
    time.sleep(0.15); x.click("Menu(%d)" % [i for i, t in enumerate(items) if t.startswith("ok.test")][0])
    s = x.state()
    check("an ordinary link opens in the browser", s["opened"] == ["https://ok.test/a"] and s["sheet"] is None, s["opened"])
    time.sleep(0.15); x.click("Links"); items = x.wait(lambda s: s["menu"])["menu"]
    time.sleep(0.15); x.click("Menu(%d)" % items.index("Write to ann@example.test"))
    s = x.wait(lambda s: s["sheet"], what="write to")
    check("a mail address opens a new message, with nobody hidden", s["sheet"]["kind"] == "compose" and s["sheet"]["fields"][:2] == ["ann@example.test", ""], s["sheet"])
    x.key(VK["ESC"]); x.wait(lambda s: s["sheet"] is None)
    x.click("Attachment(0)")
    s = x.wait(lambda s: s["sheet"], what="warning")
    check("a file that can run a program is announced before it is saved", s["sheet"]["kind"] == "confirm" and "invoice.pdf .exe" in s["sheet"]["text"] and not os.path.exists(saved), s["sheet"])
    x.shot("28-program-dark-en")
    x.click("SheetOk")
    x.wait(lambda s: os.path.exists(saved) and s["toast"], what="saved")
    with open(saved + ":Zone.Identifier") as f:
        check("what is saved is marked as coming from the Internet", "ZoneId=3" in f.read())
    # forward keeps the attachments
    x.click("Forward"); s = x.wait(lambda s: s["sheet"])
    check("forwarding keeps the attachments", s["sheet"]["files"] == [["invoice.pdf .exe", 2], ["_CON.txt", 1]], s["sheet"]["files"])
    x.field(0, "bob@example.test"); x.shot("29-forward-dark-en"); x.click("SheetOk")
    x.wait(lambda s: s["sheet"] is None and len(A.sent) == 1, what="forwarded")
    msg = email.message_from_bytes(A.sent[0][2], policy=policy.default)
    check("what leaves has no header from the message received", msg["Bcc"] is None and msg["Subject"] == "Fwd: Hi Bcc: x@evil.test" and len(list(msg.iter_attachments())) == 2, msg["Subject"])
    # reply all to a name that looks like an address
    x.key(ord("R"), ctrl=True, shift=True); s = x.wait(lambda s: s["sheet"])
    check("the reply goes to the real sender only", s["sheet"]["fields"][0].endswith("<evil@evil.test>") and "security@bank.test" not in s["sheet"]["fields"][1], s["sheet"]["fields"][:2])
    x.key(VK["ESC"]); x.wait(lambda s: s["sheet"] is None)
    # ── too big to attach
    big = os.path.join(OUT, "big.bin")
    with open(big, "wb") as f:
        f.truncate(26 * 1024 * 1024)
finally:
    x.close()

# ───────────────────────── one window, mailto:, a message that survives the window closing
x = Mail(port=47866, profile="prof-risky", fresh=False, env={"PLUME_TEST_FILES": os.path.join(OUT, "big.bin")})
env = dict(os.environ, PLUME_MAIL_NOACTIVATE="1", PLUME_MAIL_PROFILE=x.profile, PLUME_MAIL_TEST_SECURITY="plain")
try:
    x.wait(lambda s: s["rows"] == 5 and idle(s))
    second = subprocess.run([EXE, "mailto:ann@example.test?subject=R%C3%A9union%20demain&body=Bonjour&bcc=evil@evil.test&attach=C:/secret.txt"], env=env, timeout=15)
    s = x.wait(lambda s: s["sheet"], what="mailto")
    check("a second launch hands its link to the open window and leaves", second.returncode == 0 and s["sheet"]["fields"][0] == "ann@example.test" and s["sheet"]["fields"][2] == "Réunion demain" and s["sheet"]["fields"][3].startswith("Bonjour") and s["sheet"]["files"] == [], s["sheet"])
    x.click("Attach")
    s = x.wait(lambda s: s["sheet"]["error"], what="too big")
    check("a file too big is refused before it is read", "25 MB" in s["sheet"]["error"] and s["sheet"]["files"] == [], s["sheet"]["error"])
    subprocess.run([EXE, "mailto:other@example.test"], env=env, timeout=15)
    s = x.wait(lambda s: s["toast"], what="busy")
    check("a message being written is never replaced by a link", s["sheet"]["fields"][0] == "ann@example.test" and "open message" in s["toast"], s["toast"])
    x.field(3, "Je n'ai pas fini…")
finally:
    x.close()
kept = os.path.join(x.profile, "unsent", "message.json")
check("closing the window keeps the unfinished message on this PC", os.path.exists(kept))
x = Mail(port=47867, profile="prof-risky", fresh=False)
try:
    s = x.wait(lambda s: s["sheet"], what="message back")
    check("the next launch brings it back, ready to finish", s["sheet"]["fields"][0] == "ann@example.test" and s["sheet"]["fields"][3] == "Je n'ai pas fini…" and s["edit"] == "Field(3)" and "back" in (s["toast"] or ""), s["sheet"])
    x.shot("30-back-dark-en")
    n = len(A.sent)
    x.click("SheetOk")
    x.wait(lambda s: s["sheet"] is None and len(A.sent) == n + 1, what="sent at last")
    time.sleep(0.2)
    check("once sent, nothing of it stays", not os.path.exists(kept))
finally:
    x.close()
# ── closed in the middle of sending
A.hang = False
x = Mail(port=47868, profile="prof-risky", fresh=False)
try:
    x.wait(lambda s: s["rows"] == 5 and idle(s))
    x.click("New"); x.wait(lambda s: s["sheet"]); x.field(0, "ann@example.test"); x.field(2, "Slow"); x.field(3, "Going…")
    A.hang = True
    x.click("SheetOk"); x.wait(lambda s: s["sheet"]["sending"])
    x.key(VK["ESC"])
    check("a message on its way does not close by mistake", sheet(x) and sheet(x)["sending"])
finally:
    x.close()
A.hang = False
A.drop_all()
x = Mail(port=47869, profile="prof-risky", fresh=False)
try:
    s = x.wait(lambda s: s["sheet"], what="half sent")
    check("closed while sending: it comes back, with the warning to look in Sent first", s["sheet"]["fields"][2] == "Slow" and "Look in Sent" in (s["sheet"]["error"] or ""), s["sheet"])
    x.click("SheetCancel")
    x.wait(lambda s: s["sheet"] is None, what="kept as a draft")
finally:
    x.close()

# ───────────────────────── encryption: STARTTLS, the certificate of a program of this PC (as Proton Mail Bridge), Microsoft 365
if made:
    T = filled(FakeMail(tls=(cert, key), starttls=True))
    x = Mail(port=47870, profile="prof-start", env={"PLUME_MAIL_TEST_SECURITY": "starttls", "PLUME_MAIL_TEST_TRUST": "1"})
    try:
        x.wait(lambda s: s["sheet"])
        s = add(x, T, host="localhost")
        check("STARTTLS: the connection is encrypted before the password", s["rows"] == 3 and T.logins >= 2, s["rows"])
        x.click("New"); x.wait(lambda s: s["sheet"]); x.edit("ann@example.test"); x.field(2, "x"); x.field(3, "y"); x.click("SheetOk")
        x.wait(lambda s: s["sheet"] is None and len(T.sent) == 1, what="sent with STARTTLS")
        check("STARTTLS: sending too", True)
    finally:
        x.close(); T.stop()
    P = filled(FakeMail(tls=(cert2, key2), starttls=True))
    x = Mail(port=47871, profile="prof-pin", env={"PLUME_MAIL_TEST_SECURITY": "starttls"})
    try:
        x.wait(lambda s: s["sheet"])
        s = add(x, P, host="127.0.0.1", address="sam@example.test")
        check("a program of this PC (127.0.0.1): its own certificate is accepted at the start and remembered", s["rows"] == 3 and all(len(p) == 64 for p in s["accounts"][0]["pins"]), s["accounts"][0]["pins"])
    finally:
        x.close()
    ports = (P.imap_port, P.smtp_port)
    P.stop(); P.drop_all()
    # somebody else answers on the same port, with another certificate
    class Same(FakeMail):
        def _serve(self, handle):
            server = super()._serve(handle)
            return server
    Q = filled(FakeMail(tls=(cert, key), starttls=True))
    accounts = os.path.join(OUT, "prof-pin", "accounts.json")
    data = json.load(open(accounts, encoding="utf-8"))
    data[0]["imap_port"], data[0]["smtp_port"] = Q.imap_port, Q.smtp_port
    json.dump(data, open(accounts, "w", encoding="utf-8"))
    x = Mail(port=47872, profile="prof-pin", fresh=False, env={"PLUME_MAIL_TEST_SECURITY": "starttls"})
    try:
        s = x.wait(lambda s: s["accounts"][0]["error"], timeout=20, what="other certificate")
        check("another certificate in its place is refused, and no password is given", "new certificate" in s["accounts"][0]["error"] and Q.attempts == 0, (s["accounts"][0]["error"], Q.attempts))
    finally:
        x.close(); Q.stop()
import base64
M = FakeMail(greeting="* OK The Microsoft Exchange IMAP4 service is ready. [%s]" % base64.b64encode(b"YT4PR01CA0012.CANPRD01.PROD.OUTLOOK.COM").decode())
x = Mail(port=47873, profile="prof-ms")
try:
    x.wait(lambda s: s["sheet"])
    fill(x, M); x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"]["error"], what="Microsoft greeting")
    check("a company's server that turns out to be Microsoft 365: explained, no password given", "at Microsoft" in s["sheet"]["error"] and M.attempts == 0, (s["sheet"]["error"], M.attempts))
    x.shot("31-microsoft-server-dark-en")
finally:
    x.close(); M.stop()

# ───────────────────────── the password, in the real Credential Manager, under a test name only
vault = "e2e%d" % os.getpid()
V = filled(FakeMail(idle=False))


def in_vault():
    return ("Plume Mail test " + vault) in subprocess.run(["cmdkey", "/list"], capture_output=True, text=True, errors="replace").stdout


x = Mail(port=47874, profile="prof-vault", env={"PLUME_MAIL_TEST_VAULT": vault})
try:
    x.wait(lambda s: s["sheet"])
    fill(x, V, password="wrong"); x.click("SheetOk"); x.wait(lambda s: s["sheet"]["error"])
    check("a refused password is not kept by Windows", not in_vault())
    x.field(2, "pw-test"); x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"] is None and s["rows"] == 3 and idle(s))
    check("the password goes to Windows' Credential Manager, and to no file", in_vault() and not any(b"pw-test" in open(os.path.join(d, f), "rb").read() for d, _, fs in os.walk(x.profile) for f in fs))
finally:
    x.close()
x = Mail(port=47875, profile="prof-vault", fresh=False, env={"PLUME_MAIL_TEST_VAULT": vault})
try:
    x.wait(lambda s: s["rows"] == 3 and idle(s) and not s["accounts"][0]["error"])
    check("the next launch signs in with it", True)
    x.menu("More", "Remove sam@example.test…"); x.wait(lambda s: s["sheet"]); x.click("SheetOk")
    x.wait(lambda s: s["accounts"] == [])
    check("removing the account removes it from the Credential Manager", not in_vault())
finally:
    x.close(); V.stop(); A.stop()
    subprocess.run(["cmdkey", "/delete:Plume Mail test %s/a1" % vault], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
check.done()
