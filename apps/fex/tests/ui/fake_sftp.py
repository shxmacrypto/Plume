# A tiny SFTP server (version 3, read only) that holds a few folders in memory, with what a Linux server may have and the
# disk of this PC cannot: two names that differ only by case, a colon, a question mark, a symbolic link.
# Plume FEx talks to it through PLUME_FEX_SFTP_DIRECT="python.exe fake_sftp.py": no network, nothing written.
import msvcrt, os, struct, sys

DIR, FILE, LINK = 0o40755, 0o100644, 0o120777
TREE = {
    "/": (DIR, b""),
    "/case": (DIR, b""), "/case/Makefile": (FILE, b"AAAA"), "/case/makefile": (FILE, b"bbbbbbbb"),
    "/colon": (DIR, b""), "/colon/db 10:30.sql": (FILE, b"DATA" * 1000), "/colon/plain.txt": (FILE, b"ok"),
    "/link": (DIR, b""), "/link/a.txt": (FILE, b"a"), "/link/cur": (LINK, b""), "/link/z.txt": (FILE, b"z"),
    "/quest": (DIR, b""), "/quest/a.txt": (FILE, b"a"), "/quest/what?.txt": (FILE, b"w"), "/quest/z.txt": (FILE, b"z"),
}
INIT, OPEN, CLOSE, READ, LSTAT, FSTAT, OPENDIR, READDIR, REALPATH, STAT = 1, 3, 4, 5, 7, 8, 11, 12, 16, 17
VERSION, STATUS, HANDLE, DATA, NAME, ATTRS = 2, 101, 102, 103, 104, 105
OK, EOF, NO_SUCH_FILE, UNSUPPORTED = 0, 1, 2, 8

for fd in (0, 1):
    msvcrt.setmode(fd, os.O_BINARY)
source, sink = sys.stdin.buffer, sys.stdout.buffer


def take(n):
    data = source.read(n)
    if len(data) < n:
        sys.exit()
    return data


def text(b):
    return struct.pack(">I", len(b)) + b


def attrs(path):
    mode, data = TREE[path]
    return struct.pack(">IQIIIII", 1 | 2 | 4 | 8, len(data), 0, 0, mode, 0, 0)


def clean(raw):
    return "/" + "/".join(p for p in raw.decode().split("/") if p not in ("", "."))


opened, count = {}, 0
while True:
    packet = take(struct.unpack(">I", take(4))[0])
    kind, number = packet[0], packet[1:5]

    def answer(code, body):
        sink.write(text(bytes([code]) + body))
        sink.flush()

    def status(code):
        answer(STATUS, number + struct.pack(">I", code) + text(b"No such file" if code == NO_SUCH_FILE else b"-") + text(b""))

    if kind == INIT:
        answer(VERSION, struct.pack(">I", 3))
        continue
    size = struct.unpack_from(">I", packet, 5)[0]
    first, rest = packet[9:9 + size], packet[9 + size:]
    if kind == REALPATH:
        path = clean(first).encode()
        answer(NAME, number + struct.pack(">I", 1) + text(path) + text(path) + struct.pack(">I", 0))
    elif kind in (LSTAT, STAT):
        path = clean(first)
        answer(ATTRS, number + attrs(path)) if path in TREE else status(NO_SUCH_FILE)
    elif kind == FSTAT:
        answer(ATTRS, number + attrs(opened[first][0]))
    elif kind in (OPEN, OPENDIR):
        path = clean(first)
        if path not in TREE:
            status(NO_SUCH_FILE)
            continue
        count += 1
        name = str(count).encode()
        opened[name] = [path, False]
        answer(HANDLE, number + text(name))
    elif kind == READDIR:
        path, told = opened[first]
        if told:
            status(EOF)
            continue
        opened[first][1] = True
        inside = path.rstrip("/") + "/"
        items = [p for p in TREE if p != "/" and p.startswith(inside) and "/" not in p[len(inside):]]
        names = [(p[len(inside):].encode(), p) for p in items]
        answer(NAME, number + struct.pack(">I", len(names)) + b"".join(text(n) + text(b"-rw-r--r-- 1 0 0 1 Jan 1 2026 " + n) + attrs(p) for n, p in names))
    elif kind == READ:
        at, length = struct.unpack_from(">QI", rest)
        data = TREE[opened[first][0]][1][at:at + length]
        answer(DATA, number + text(data)) if data else status(EOF)
    elif kind == CLOSE:
        opened.pop(first, None)
        status(OK)
    else:
        status(UNSUPPORTED)
