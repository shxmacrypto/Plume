"""A small mail server for the tests of Plume Mail: IMAP to read, SMTP to send, on 127.0.0.1 only.

It keeps everything in memory, understands the commands Plume Mail sends, and can speak TLS with a certificate
nobody signed (the test build of Plume Mail is told to accept it). It runs in threads inside the test, so the
test can look at what the server holds: `server.box["INBOX"]`, `server.sent`.
"""
import base64, re, socket, socketserver, ssl, threading, time


class Message:
    def __init__(self, uid, raw, flags=()):
        self.uid, self.raw, self.flags = uid, raw, set(flags)

    def header(self):
        return self.raw.split(b"\r\n\r\n", 1)[0] + b"\r\n\r\n"


class Mailbox:
    def __init__(self, flags=""):
        self.flags, self.messages, self.next, self.validity = flags, [], 1, 77

    def add(self, raw, flags=()):
        if isinstance(raw, str):
            raw = raw.replace("\r\n", "\n").replace("\n", "\r\n").encode("utf-8")
        m = Message(self.next, raw, flags)
        self.next += 1
        self.messages.append(m)
        return m

    def pick(self, uid_set):
        top = max([m.uid for m in self.messages], default=0)
        wanted = set()
        for part in uid_set.split(","):
            a, _, b = part.partition(":")
            lo = top if a == "*" else int(a)
            hi = lo if not b else (top if b == "*" else int(b))
            wanted.update(range(min(lo, hi), max(lo, hi) + 1))
        return [m for m in self.messages if m.uid in wanted]


class FakeMail:
    def __init__(self, user="sam@example.test", password="pw-test", tls=None, tokens=(), starttls=False, greeting="* OK fake mail ready", idle=True):
        self.user, self.password, self.tls, self.starttls, self.greeting, self.can_idle = user, password, tls, starttls, greeting, idle
        self.refusal = "[AUTHENTICATIONFAILED] Invalid credentials"   # what IMAP says to a wrong password
        self.smtp_refuses = False   # SMTP refuses every password (IMAP still accepts)
        self.slow = 0.0             # seconds before each IMAP answer
        self.hang = False           # IMAP stops answering at all
        self.cut = False            # connections are closed as soon as they speak
        self.attempts = 0           # passwords received, right or wrong
        self.late = 0.0             # seconds before the last answer of SMTP, once it has the whole message
        self.cut_at_end = False     # SMTP hangs up instead of giving that answer
        self.drop_on_send = False   # the IMAP connections fall while a message is received by SMTP
        self.append_refuses = None  # what IMAP says to a message to keep (a full mailbox)
        self.sockets = set()
        self.imap_sockets = set()
        self.tokens = set(tokens)   # the access tokens accepted for XOAUTH2 (a Microsoft account)
        self.lock = threading.RLock()
        # the names are the ones the server gives: accents written the IMAP way
        self.box = {"INBOX": Mailbox(), "Drafts": Mailbox("\\Drafts"), "Sent": Mailbox("\\Sent"), "Trash": Mailbox("\\Trash"), "Work": Mailbox("\\Noselect"), "Work/Projets &AOk-t&AOk-": Mailbox()}
        self.sent = []          # what SMTP received: (from, [to], raw)
        self.commands = []      # every IMAP command, without the passwords
        self.logins = 0
        self.idlers = []        # connections waiting in IDLE: (send, selected mailbox)
        self.imap = self._serve(self._imap)
        self.smtp = self._serve(self._smtp)
        self.imap_port, self.smtp_port = self.imap.server_address[1], self.smtp.server_address[1]

    def _serve(self, handle):
        outer = self

        class Handler(socketserver.BaseRequestHandler):
            def handle(self):
                sock = self.request
                try:
                    if outer.cut:
                        return
                    with outer.lock:
                        outer.sockets.add(sock)
                    if outer.tls and not outer.starttls:
                        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
                        ctx.load_cert_chain(*outer.tls)
                        sock = ctx.wrap_socket(sock, server_side=True)
                    handle(sock)
                except (OSError, ssl.SSLError, ValueError):
                    pass
                finally:
                    try:
                        sock.close()
                    except OSError:
                        pass

        class Server(socketserver.ThreadingTCPServer):
            daemon_threads, allow_reuse_address = True, True

        server = Server(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        return server

    def deliver(self, raw, name="INBOX", flags=()):
        """A message arrives in a folder; the connections waiting on it (IDLE) hear about it at once."""
        with self.lock:
            box = self.box[name]
            m = box.add(raw, flags)
            for send, selected in list(self.idlers):
                if selected is box:
                    try:
                        send("* %d EXISTS\r\n" % len(box.messages))
                    except OSError:
                        pass
        return m

    def secure(self, sock):
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(*self.tls)
        return ctx.wrap_socket(sock, server_side=True)

    def drop_all(self):
        """Every open connection falls, as when the network does."""
        with self.lock:
            gone, self.sockets = self.sockets, set()
        for s in gone:
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def stop(self):
        for s in (self.imap, self.smtp):
            s.shutdown()
            s.server_close()

    # ───────────────────────── IMAP ─────────────────────────

    def drop_imap(self):
        with self.lock:
            gone, self.imap_sockets = self.imap_sockets, set()
        for s in gone:
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def _imap(self, sock):
        with self.lock:
            self.imap_sockets.add(sock)
        f = sock.makefile("rb")
        conn = {"sock": sock}
        send = lambda text: conn["sock"].sendall(text if isinstance(text, bytes) else text.encode("utf-8"))
        send(self.greeting + "\r\n")
        selected, authed, secured = None, False, not self.starttls

        def text_arg(rest):
            """A quoted string, or bytes announced by their length: returns (value, what follows)."""
            rest = rest.lstrip()
            m = re.match(r'\{(\d+)\}\s*$', rest)
            if m:
                send("+ go ahead\r\n")
                data = f.read(int(m.group(1)))
                return data.decode("utf-8"), f.readline().decode("utf-8").rstrip("\r\n")
            m = re.match(r'"((?:[^"\\]|\\.)*)"(.*)$', rest)
            if m:
                return re.sub(r'\\(.)', r'\1', m.group(1)), m.group(2)
            word, _, tail = rest.partition(" ")
            return word, tail

        while True:
            line = f.readline()
            if not line:
                return
            line = line.decode("utf-8").rstrip("\r\n")
            tag, _, rest = line.partition(" ")
            cmd, _, args = rest.partition(" ")
            cmd = cmd.upper()
            if cmd == "UID":
                sub, _, args = args.partition(" ")
                cmd = "UID " + sub.upper()
            with self.lock:
                self.commands.append(cmd if cmd in ("LOGIN", "AUTHENTICATE") else rest)
            while self.hang:
                time.sleep(0.05)
            if self.slow:
                time.sleep(self.slow)
            if cmd == "CAPABILITY":
                send("* CAPABILITY IMAP4rev1 %sMOVE UIDPLUS%s\r\n%s OK done\r\n" % ("AUTH=PLAIN " if secured else "STARTTLS LOGINDISABLED ", " IDLE" if self.can_idle else "", tag))
            elif cmd == "STARTTLS" and not secured:
                send("%s OK go\r\n" % tag)
                conn["sock"] = self.secure(sock)
                f = conn["sock"].makefile("rb")
                secured = True
            elif cmd == "AUTHENTICATE" and args.upper().startswith("XOAUTH2"):
                initial = args[7:].strip()
                if not initial:
                    send("+ \r\n")
                    initial = f.readline().decode("utf-8").strip()
                fields = base64.b64decode(initial).decode("utf-8").split("\x01")
                authed = fields[0] == "user=" + self.user and fields[1].removeprefix("auth=Bearer ") in self.tokens
                with self.lock:
                    self.logins += authed
                if authed:
                    send("%s OK logged in\r\n" % tag)
                else:
                    # a refused token: first the reason, then the answer once the client sent an empty line
                    send("+ eyJzdGF0dXMiOiI0MDEifQ==\r\n")
                    f.readline()
                    send("%s NO [AUTHENTICATIONFAILED] Invalid token\r\n" % tag)
            elif cmd == "AUTHENTICATE":
                send("+ \r\n")
                parts = base64.b64decode(f.readline().strip()).decode("utf-8").split("\0")
                authed = parts[-2:] == [self.user, self.password]
                with self.lock:
                    self.logins += authed
                    self.attempts += 1
                send("%s OK logged in\r\n" % tag if authed else "%s NO %s\r\n" % (tag, self.refusal))
            elif cmd == "LOGIN":
                user, tail = text_arg(args)
                password, _ = text_arg(tail)
                authed = (user, password) == (self.user, self.password)
                with self.lock:
                    self.attempts += 1
                send("%s OK logged in\r\n" % tag if authed else "%s NO %s\r\n" % (tag, self.refusal))
            elif cmd == "LOGOUT":
                send("* BYE\r\n%s OK bye\r\n" % tag)
                return
            elif cmd == "NOOP":
                send("%s OK\r\n" % tag)
            elif not authed:
                send("%s NO not logged in\r\n" % tag)
            elif cmd == "LIST":
                with self.lock:
                    for name, box in self.box.items():
                        send('* LIST (%s) "/" "%s"\r\n' % (box.flags, name))
                send("%s OK done\r\n" % tag)
            elif cmd == "SELECT":
                name, _ = text_arg(args)
                with self.lock:
                    box = self.box.get(name)
                    if box is None or "Noselect" in box.flags:
                        send("%s NO [NONEXISTENT] Unknown mailbox\r\n" % tag)
                        continue
                    selected = box
                    send("* %d EXISTS\r\n* OK [UIDVALIDITY %d] ok\r\n* OK [UIDNEXT %d] ok\r\n%s OK [READ-WRITE] done\r\n" % (len(box.messages), box.validity, box.next, tag))
            elif selected is None and cmd != "APPEND":
                send("%s BAD no mailbox selected\r\n" % tag)
            elif cmd == "FETCH":
                first = int(args.split(":")[0])
                with self.lock:
                    lines = ["* %d FETCH (UID %d FLAGS (%s))\r\n" % (n, m.uid, " ".join(sorted(m.flags))) for n, m in enumerate(selected.messages, 1) if n >= first]
                send("".join(lines) + "%s OK done\r\n" % tag)
            elif cmd == "UID FETCH":
                uid_set, _, items = args.partition(" ")
                out = b""
                with self.lock:
                    wanted = {m.uid for m in selected.pick(uid_set)}
                    for n, m in enumerate(selected.messages, 1):
                        if m.uid not in wanted:
                            continue
                        flags = " ".join(sorted(m.flags))
                        if "BODY.PEEK[]" in items:
                            out += b"* %d FETCH (UID %d BODY[] {%d}\r\n%s)\r\n" % (n, m.uid, len(m.raw), m.raw)
                        elif "HEADER.FIELDS" in items:
                            h = m.header()
                            out += b"* %d FETCH (UID %d FLAGS (%s) RFC822.SIZE %d INTERNALDATE \"10-Nov-2026 12:00:00 +0000\" BODY[HEADER.FIELDS (X)] {%d}\r\n%s)\r\n" % (
                                n, m.uid, flags.encode(), len(m.raw), len(h), h)
                        else:
                            out += b"* %d FETCH (UID %d FLAGS (%s))\r\n" % (n, m.uid, flags.encode())
                send(out + ("%s OK done\r\n" % tag).encode())
            elif cmd == "IDLE":
                send("+ idling\r\n")
                entry = (send, selected)
                with self.lock:
                    self.idlers.append(entry)
                try:
                    done = f.readline()
                finally:
                    with self.lock:
                        self.idlers.remove(entry)
                if not done:
                    return
                send("%s OK idle done\r\n" % tag)
            elif cmd == "UID SEARCH":
                # « [CHARSET UTF-8] TEXT mot TEXT mot » : chaque mot dans le message, sans tenir compte de la casse
                words, heads, rest = [], [], args
                while rest.strip():
                    key, _, rest = rest.strip().partition(" ")
                    if key.upper() == "CHARSET":
                        _, _, rest = rest.partition(" ")
                    elif key.upper() == "TEXT":
                        word, rest = text_arg(rest)
                        words.append(word.lower())
                    elif key.upper() == "HEADER":
                        name, rest = text_arg(rest)
                        value, rest = text_arg(rest)
                        heads.append((name.lower() + ":", value.lower()))
                    else:
                        break
                with self.lock:
                    hits = [m.uid for m in selected.messages if all(w in m.raw.decode("utf-8", "replace").lower() for w in words)
                            and all(any(l.startswith(n) and v in l for l in m.header().decode("utf-8", "replace").lower().split("\r\n")) for n, v in heads)]
                send("* SEARCH%s\r\n%s OK done\r\n" % ("".join(" %d" % u for u in hits), tag))
            elif cmd == "UID STORE":
                m = re.match(r"(\S+) ([+-])FLAGS(?:\.SILENT)? \(([^)]*)\)", args)
                with self.lock:
                    for msg in selected.pick(m.group(1)):
                        for flag in m.group(3).split():
                            (msg.flags.add if m.group(2) == "+" else msg.flags.discard)(flag)
                send("%s OK done\r\n" % tag)
            elif cmd in ("UID MOVE", "UID COPY"):
                uid_set, _, tail = args.partition(" ")
                name, _ = text_arg(tail)
                with self.lock:
                    dest = self.box.get(name)
                    if dest is None:
                        send("%s NO [TRYCREATE] Unknown mailbox\r\n" % tag)
                        continue
                    for msg in selected.pick(uid_set):
                        dest.add(msg.raw, msg.flags)
                        if cmd == "UID MOVE":
                            selected.messages.remove(msg)
                send("%s OK done\r\n" % tag)
            elif cmd in ("UID EXPUNGE", "EXPUNGE"):
                with self.lock:
                    only = selected.pick(args) if cmd == "UID EXPUNGE" else selected.messages
                    selected.messages[:] = [m for m in selected.messages if not ("\\Deleted" in m.flags and m in only)]
                send("%s OK done\r\n" % tag)
            elif cmd == "APPEND":
                name, tail = text_arg(args)
                m = re.search(r"\{(\d+)\}\s*$", tail)
                flags = re.search(r"\(([^)]*)\)", tail)
                send("+ go ahead\r\n")
                raw = f.read(int(m.group(1)))
                f.readline()
                with self.lock:
                    if name not in self.box or self.append_refuses:
                        send("%s NO %s\r\n" % (tag, self.append_refuses or "[TRYCREATE] Unknown mailbox"))
                        continue
                    box = self.box[name]
                    added = box.add(raw, set(flags.group(1).split()) if flags else {"\\Seen"})
                send("%s OK [APPENDUID %d %d] appended\r\n" % (tag, box.validity, added.uid))
            else:
                send("%s BAD unknown command\r\n" % tag)

    # ───────────────────────── SMTP ─────────────────────────

    def _smtp(self, sock):
        f = sock.makefile("rb")
        conn = {"sock": sock}
        send = lambda text: conn["sock"].sendall(text.encode("utf-8"))
        send("220 fake mail ready\r\n")
        sender, rcpt, authed, secured = "", [], False, not self.starttls
        while True:
            line = f.readline()
            if not line:
                return
            line = line.decode("utf-8").rstrip("\r\n")
            upper = line.upper()
            while self.hang:
                time.sleep(0.05)
            if upper.startswith("EHLO"):
                send("250-fake\r\n250-%s\r\n250 8BITMIME\r\n" % ("AUTH PLAIN LOGIN" if secured else "STARTTLS"))
            elif upper == "STARTTLS" and not secured:
                send("220 go\r\n")
                conn["sock"] = self.secure(sock)
                f = conn["sock"].makefile("rb")
                secured = True
            elif upper.startswith("AUTH XOAUTH2"):
                fields = base64.b64decode(line.split(" ", 2)[2]).decode("utf-8").split("\x01")
                authed = fields[0] == "user=" + self.user and fields[1].removeprefix("auth=Bearer ") in self.tokens
                if authed:
                    send("235 ok\r\n")
                else:
                    send("334 eyJzdGF0dXMiOiI0MDEifQ==\r\n")
                    f.readline()
                    send("535 5.7.3 Authentication unsuccessful\r\n")
            elif upper.startswith("AUTH PLAIN"):
                parts = base64.b64decode(line.split(" ", 2)[2]).decode("utf-8").split("\0")
                authed = parts[-2:] == [self.user, self.password] and not self.smtp_refuses
                send("235 ok\r\n" if authed else "535 5.7.8 Authentication credentials invalid\r\n")
            elif not authed and not upper.startswith("QUIT"):
                send("530 5.7.0 Authentication required\r\n")
            elif upper.startswith("MAIL FROM:"):
                sender, rcpt = line[10:].strip("<> "), []
                send("250 ok\r\n")
            elif upper.startswith("RCPT TO:"):
                address = line[8:].strip("<> ")
                if address.startswith("nobody@"):
                    send("550 5.1.1 No such user here\r\n")
                else:
                    rcpt.append(address)
                    send("250 ok\r\n")
            elif upper == "DATA":
                send("354 go\r\n")
                data = b""
                while True:
                    part = f.readline()
                    if part in (b".\r\n", b""):
                        break
                    data += part[1:] if part.startswith(b"..") else part
                if self.drop_on_send:
                    self.drop_imap()
                if self.cut_at_end:
                    with self.lock:
                        self.sent.append((sender, list(rcpt), data))
                    return
                time.sleep(self.late)
                with self.lock:
                    self.sent.append((sender, list(rcpt), data))
                    # mail for our own address lands in the inbox, unread, like on a real server
                    if self.user in rcpt:
                        self.deliver(data)
                send("250 queued\r\n")
            elif upper.startswith("QUIT"):
                send("221 bye\r\n")
                return
            else:
                send("250 ok\r\n")


if __name__ == "__main__":
    server = FakeMail()
    print("IMAP on 127.0.0.1:%d, SMTP on 127.0.0.1:%d, user %s, password %s" % (server.imap_port, server.smtp_port, server.user, server.password))
    while True:
        time.sleep(1)
