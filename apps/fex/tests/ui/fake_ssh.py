# A small SSH server for the tests, on 127.0.0.1 only, with nothing but Python's standard library: Windows' own
# ssh.exe / sftp.exe connect to it as to a real server (key exchange, host key, encryption, password), and the SFTP
# part is handed to the sftp-server.exe of Git for Windows. It lets the tests see what Plume FEx shows for a server
# never seen before (its host key), a password, a wrong password, and a server whose key has changed.
#
#   python fake_ssh.py --port 48150 --user tester --password "s3cret" --root C:\some\folder [--key key.txt]
#
# Algorithms: diffie-hellman-group14-sha256, rsa-sha2-256 host key, aes128-ctr, hmac-sha2-256 (all in OpenSSH's
# default lists). Only password authentication is offered, so the client never touches the user's own SSH keys.
# This is a test tool: no protection against anything, one user, never listening beyond 127.0.0.1.
import argparse, base64, hashlib, hmac, os, secrets, socket, struct, subprocess, sys, threading

SFTP_SERVER = r"C:\Program Files\Git\usr\lib\ssh\sftp-server.exe"

# ───────────────────────── AES-128 (encryption only: CTR mode needs nothing else) ─────────────────────────

def _xt(a):
    a <<= 1
    return (a ^ 0x11B) & 0xFF if a & 0x100 else a

SBOX = [0] * 256
_p = _q = 1
while True:
    # the AES S-box from the multiplicative inverse in GF(2^8) and the affine map
    _p = _p ^ ((_p << 1) & 0xFF) ^ (0x1B if _p & 0x80 else 0)
    _q ^= _q << 1
    _q ^= _q << 2
    _q ^= _q << 4
    _q &= 0xFF
    if _q & 0x80:
        _q ^= 0x09
    _x = _q ^ ((_q << 1) | (_q >> 7)) & 0xFF ^ ((_q << 2) | (_q >> 6)) & 0xFF ^ ((_q << 3) | (_q >> 5)) & 0xFF ^ ((_q << 4) | (_q >> 4)) & 0xFF
    SBOX[_p] = (_x ^ 0x63) & 0xFF
    if _p == 1:
        break
SBOX[0] = 0x63

T0 = [0] * 256
for _i in range(256):
    _s = SBOX[_i]
    _s2 = _xt(_s)
    _s3 = _s2 ^ _s
    T0[_i] = (_s2 << 24) | (_s << 16) | (_s << 8) | _s3
T1 = [((t >> 8) | (t << 24)) & 0xFFFFFFFF for t in T0]
T2 = [((t >> 16) | (t << 16)) & 0xFFFFFFFF for t in T0]
T3 = [((t >> 24) | (t << 8)) & 0xFFFFFFFF for t in T0]


def aes_keys(key):
    w = list(struct.unpack(">4I", key))
    rcon = 1
    for i in range(4, 44):
        t = w[i - 1]
        if i % 4 == 0:
            t = ((t << 8) | (t >> 24)) & 0xFFFFFFFF
            t = (SBOX[t >> 24] << 24) | (SBOX[(t >> 16) & 0xFF] << 16) | (SBOX[(t >> 8) & 0xFF] << 8) | SBOX[t & 0xFF]
            t ^= rcon << 24
            rcon = _xt(rcon)
        w.append(w[i - 4] ^ t)
    return w


def aes_block(w, block):
    s0, s1, s2, s3 = struct.unpack(">4I", block)
    s0 ^= w[0]; s1 ^= w[1]; s2 ^= w[2]; s3 ^= w[3]
    k = 4
    for _ in range(9):
        t0 = T0[s0 >> 24] ^ T1[(s1 >> 16) & 255] ^ T2[(s2 >> 8) & 255] ^ T3[s3 & 255] ^ w[k]
        t1 = T0[s1 >> 24] ^ T1[(s2 >> 16) & 255] ^ T2[(s3 >> 8) & 255] ^ T3[s0 & 255] ^ w[k + 1]
        t2 = T0[s2 >> 24] ^ T1[(s3 >> 16) & 255] ^ T2[(s0 >> 8) & 255] ^ T3[s1 & 255] ^ w[k + 2]
        t3 = T0[s3 >> 24] ^ T1[(s0 >> 16) & 255] ^ T2[(s1 >> 8) & 255] ^ T3[s2 & 255] ^ w[k + 3]
        s0, s1, s2, s3 = t0, t1, t2, t3
        k += 4
    S = SBOX
    r0 = (S[s0 >> 24] << 24 | S[(s1 >> 16) & 255] << 16 | S[(s2 >> 8) & 255] << 8 | S[s3 & 255]) ^ w[40]
    r1 = (S[s1 >> 24] << 24 | S[(s2 >> 16) & 255] << 16 | S[(s3 >> 8) & 255] << 8 | S[s0 & 255]) ^ w[41]
    r2 = (S[s2 >> 24] << 24 | S[(s3 >> 16) & 255] << 16 | S[(s0 >> 8) & 255] << 8 | S[s1 & 255]) ^ w[42]
    r3 = (S[s3 >> 24] << 24 | S[(s0 >> 16) & 255] << 16 | S[(s1 >> 8) & 255] << 8 | S[s2 & 255]) ^ w[43]
    return struct.pack(">4I", r0, r1, r2, r3)


class Ctr:
    def __init__(self, key, iv):
        self.w = aes_keys(key)
        self.n = int.from_bytes(iv, "big")

    def run(self, data):
        out = bytearray()
        for i in range(0, len(data), 16):
            ks = aes_block(self.w, self.n.to_bytes(16, "big"))
            self.n = (self.n + 1) & ((1 << 128) - 1)
            chunk = data[i:i + 16]
            out += bytes(a ^ b for a, b in zip(chunk, ks))
        return bytes(out)


# FIPS-197 C.1: the cipher itself is right before anything relies on it
assert aes_block(aes_keys(bytes(range(16))), bytes.fromhex("00112233445566778899aabbccddeeff")).hex() == "69c4e0d86a7b0430d8cdb78070b4c55a"

# ───────────────────────── RSA host key ─────────────────────────

def _probably_prime(n):
    if n < 2:
        return False
    for p in (3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47):
        if n % p == 0:
            return n == p
    d, r = n - 1, 0
    while d % 2 == 0:
        d //= 2
        r += 1
    for _ in range(24):
        a = secrets.randbelow(n - 3) + 2
        x = pow(a, d, n)
        if x in (1, n - 1):
            continue
        for _ in range(r - 1):
            x = pow(x, 2, n)
            if x == n - 1:
                break
        else:
            return False
    return True


def _prime(bits):
    while True:
        c = secrets.randbits(bits) | (1 << (bits - 1)) | (1 << (bits - 2)) | 1
        if c % 65537 != 1 and _probably_prime(c):
            return c


def new_key():
    e = 65537
    while True:
        p, q = _prime(1024), _prime(1024)
        n = p * q
        if p != q and n.bit_length() == 2048:
            return {"n": n, "e": e, "d": pow(e, -1, (p - 1) * (q - 1))}


def load_key(path):
    if path and os.path.exists(path):
        with open(path) as f:
            n, e, d = (int(x) for x in f.read().split())
        return {"n": n, "e": e, "d": d}
    key = new_key()
    if path:
        with open(path, "w") as f:
            f.write("%d %d %d\n" % (key["n"], key["e"], key["d"]))
    return key

# ───────────────────────── encodings ─────────────────────────

def u32(n):
    return struct.pack(">I", n)


def string(b):
    if isinstance(b, str):
        b = b.encode()
    return u32(len(b)) + b


def mpint(n):
    if n == 0:
        return u32(0)
    b = n.to_bytes((n.bit_length() + 8) // 8, "big")
    return string(b)


def namelist(names):
    return string(",".join(names))


class Reader:
    def __init__(self, data):
        self.d, self.i = data, 0

    def byte(self):
        self.i += 1
        return self.d[self.i - 1]

    def u32(self):
        self.i += 4
        return struct.unpack(">I", self.d[self.i - 4:self.i])[0]

    def string(self):
        n = self.u32()
        self.i += n
        return self.d[self.i - n:self.i]

    def mpint(self):
        return int.from_bytes(self.string(), "big", signed=True)

    def bool(self):
        return self.byte() != 0


def host_blob(key):
    return string("ssh-rsa") + mpint(key["e"]) + mpint(key["n"])


def fingerprint(key):
    """What ssh shows for this key: SHA256:<base64 without padding>."""
    return "SHA256:" + base64.b64encode(hashlib.sha256(host_blob(key)).digest()).decode().rstrip("=")


def sign(key, data):
    digest = hashlib.sha256(data).digest()
    info = bytes.fromhex("3031300d060960864801650304020105000420") + digest
    size = (key["n"].bit_length() + 7) // 8
    em = b"\x00\x01" + b"\xff" * (size - len(info) - 3) + b"\x00" + info
    s = pow(int.from_bytes(em, "big"), key["d"], key["n"]).to_bytes(size, "big")
    return string("rsa-sha2-256") + string(s)

# RFC 3526, group 14
P14 = int(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7EDEE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB9ED529077096966D670C354E4ABC9804F1746C08CA18217C32905E462E36CE3BE39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF6955817183995497CEA956AE515D2261898FA051015728E5A8AACAA68FFFFFFFFFFFFFFFF",
    16)

# ───────────────────────── one connection ─────────────────────────

class Conn:
    def __init__(self, sock, opts, key):
        self.s, self.o, self.key = sock, opts, key
        self.seq_in = self.seq_out = 0
        self.dec = self.enc = None
        self.mac_in = self.mac_out = None
        self.send_lock = threading.Lock()
        self.buf = b""
        self.remote_chan = None
        self.remote_window = 0
        self.remote_max = 32768
        self.window_cv = threading.Condition()
        self.proc = None
        self.closed = False

    def log(self, *a):
        if self.o.verbose:
            print("[fake_ssh]", *a, file=sys.stderr, flush=True)

    def recv_exact(self, n):
        while len(self.buf) < n:
            chunk = self.s.recv(65536)
            if not chunk:
                raise EOFError
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def recv_line(self):
        while b"\n" not in self.buf:
            chunk = self.s.recv(4096)
            if not chunk:
                raise EOFError
            self.buf += chunk
        line, self.buf = self.buf.split(b"\n", 1)
        return line.rstrip(b"\r")

    def send(self, payload):
        with self.send_lock:
            bs = 16 if self.enc else 8
            pad = bs - (len(payload) + 5) % bs
            if pad < 4:
                pad += bs
            pkt = u32(len(payload) + pad + 1) + bytes([pad]) + payload + secrets.token_bytes(pad)
            if self.enc:
                mac = hmac.new(self.mac_out, u32(self.seq_out) + pkt, hashlib.sha256).digest()
                pkt = self.enc.run(pkt) + mac
            self.seq_out = (self.seq_out + 1) & 0xFFFFFFFF
            self.s.sendall(pkt)

    def recv(self):
        if self.dec:
            first = self.dec.run(self.recv_exact(16))
            length = struct.unpack(">I", first[:4])[0]
            rest = self.dec.run(self.recv_exact(length + 4 - 16))
            pkt = first + rest
            mac = self.recv_exact(32)
            want = hmac.new(self.mac_in, u32(self.seq_in) + pkt, hashlib.sha256).digest()
            if not hmac.compare_digest(mac, want):
                raise ValueError("bad MAC")
        else:
            head = self.recv_exact(5)
            length = struct.unpack(">I", head[:4])[0]
            pkt = head + self.recv_exact(length - 1)
        self.seq_in = (self.seq_in + 1) & 0xFFFFFFFF
        pad = pkt[4]
        return pkt[5:4 + struct.unpack(">I", pkt[:4])[0] - pad]

    def kex(self):
        v_s = b"SSH-2.0-PlumeTestServer_1.0"
        self.s.sendall(v_s + b"\r\n")
        while True:
            v_c = self.recv_line()
            if v_c.startswith(b"SSH-"):
                break
        i_s = bytes([20]) + secrets.token_bytes(16) + b"".join(namelist(x) for x in [
            ["diffie-hellman-group14-sha256"], ["rsa-sha2-256"], ["aes128-ctr"], ["aes128-ctr"],
            ["hmac-sha2-256"], ["hmac-sha2-256"], ["none"], ["none"], [], []]) + b"\x00" + u32(0)
        self.send(i_s)
        i_c = self.recv()
        while i_c[0] != 20:
            i_c = self.recv()
        msg = self.recv()
        assert msg[0] == 30, "expected KEXDH_INIT, got %d" % msg[0]
        e = Reader(msg[1:]).mpint()
        y = secrets.randbits(512)
        f = pow(2, y, P14)
        k = pow(e, y, P14)
        k_s = host_blob(self.key)
        h = hashlib.sha256(string(v_c) + string(v_s) + string(i_c) + string(i_s) + string(k_s) + mpint(e) + mpint(f) + mpint(k)).digest()
        self.send(bytes([31]) + string(k_s) + mpint(f) + string(sign(self.key, h)))
        self.send(bytes([21]))
        msg = self.recv()
        while msg[0] != 21:
            msg = self.recv()
        kk = mpint(k)

        def derive(letter, n):
            out = hashlib.sha256(kk + h + letter + h).digest()
            while len(out) < n:
                out += hashlib.sha256(kk + h + out).digest()
            return out[:n]

        self.dec = Ctr(derive(b"C", 16), derive(b"A", 16))
        self.enc = Ctr(derive(b"D", 16), derive(b"B", 16))
        self.mac_in, self.mac_out = derive(b"E", 32), derive(b"F", 32)
        self.log("keys exchanged; host key", fingerprint(self.key))

    def auth(self):
        msg = self.recv()
        assert msg[0] == 5, "expected SERVICE_REQUEST"
        self.send(bytes([6]) + string("ssh-userauth"))
        while True:
            msg = self.recv()
            if msg[0] != 50:
                continue
            r = Reader(msg[1:])
            user, _service, method = r.string().decode(), r.string(), r.string().decode()
            if method == "password":
                r.bool()
                given = r.string().decode("utf-8", "replace")
                self.log("password for", user, "ok" if given == self.o.password else "wrong")
                with open(self.o.log, "a", encoding="utf-8") if self.o.log else open(os.devnull, "w") as lg:
                    lg.write("password %s %s\n" % (user, "ok" if given == self.o.password else "wrong"))
                if user == self.o.user and given == self.o.password:
                    self.send(bytes([52]))
                    return
            self.send(bytes([51]) + namelist(["password"]) + b"\x00")

    def pump(self):
        """sftp-server.exe's answers go back to the client, within the window it allows."""
        try:
            while True:
                data = self.proc.stdout.read1(16384) if hasattr(self.proc.stdout, "read1") else self.proc.stdout.read(16384)
                if not data:
                    break
                while data:
                    with self.window_cv:
                        while self.remote_window <= 0 and not self.closed:
                            self.window_cv.wait(1)
                        if self.closed:
                            return
                        n = min(len(data), self.remote_window, self.remote_max - 64)
                        self.remote_window -= n
                    self.send(bytes([94]) + u32(self.remote_chan) + string(data[:n]))
                    data = data[n:]
            self.send(bytes([98]) + u32(self.remote_chan) + string("exit-status") + b"\x00" + u32(0))
            self.send(bytes([96]) + u32(self.remote_chan))
            self.send(bytes([97]) + u32(self.remote_chan))
        except Exception as e:  # the connection is going away
            self.log("pump stopped:", e)

    def serve(self):
        self.kex()
        self.auth()
        my_window = 1 << 20
        consumed = 0
        while True:
            msg = self.recv()
            t, r = msg[0], Reader(msg[1:])
            if t == 90:  # CHANNEL_OPEN
                kind = r.string()
                self.remote_chan, self.remote_window, self.remote_max = r.u32(), r.u32(), r.u32()
                self.send(bytes([91]) + u32(self.remote_chan) + u32(0) + u32(my_window) + u32(32768))
            elif t == 98:  # CHANNEL_REQUEST
                r.u32()
                what, want = r.string().decode(), r.bool()
                if what == "subsystem" and r.string() == b"sftp":
                    self.proc = subprocess.Popen([SFTP_SERVER], cwd=self.o.root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                                 stderr=subprocess.DEVNULL, creationflags=0x08000000)
                    threading.Thread(target=self.pump, daemon=True).start()
                    ok = True
                else:
                    ok = False
                if want:
                    self.send(bytes([99 if ok else 100]) + u32(self.remote_chan))
            elif t == 94:  # CHANNEL_DATA
                r.u32()
                data = r.string()
                if self.proc:
                    self.proc.stdin.write(data)
                    self.proc.stdin.flush()
                consumed += len(data)
                if consumed > my_window // 2:
                    self.send(bytes([93]) + u32(self.remote_chan) + u32(consumed))
                    consumed = 0
            elif t == 93:  # WINDOW_ADJUST
                r.u32()
                with self.window_cv:
                    self.remote_window += r.u32()
                    self.window_cv.notify_all()
            elif t == 80:  # GLOBAL_REQUEST (keepalive, no-more-sessions...)
                r.string()
                if r.bool():
                    self.send(bytes([82]))
            elif t in (96, 97):  # EOF, CLOSE
                if self.proc and self.proc.stdin:
                    try:
                        self.proc.stdin.close()
                    except OSError:
                        pass
                if t == 97:
                    return
            elif t == 1:  # DISCONNECT
                return

    def run(self):
        try:
            self.serve()
        except (EOFError, ConnectionError, OSError, ValueError, AssertionError) as e:
            self.log("connection ended:", e)
        finally:
            self.closed = True
            with self.window_cv:
                self.window_cv.notify_all()
            if self.proc:
                try:
                    self.proc.kill()
                except OSError:
                    pass
            try:
                self.s.close()
            except OSError:
                pass


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, required=True)
    ap.add_argument("--user", default="tester")
    ap.add_argument("--password", default="s3cret")
    ap.add_argument("--root", default=os.getcwd())
    ap.add_argument("--key", default="", help="file keeping the host key (made if missing)")
    ap.add_argument("--log", default="", help="file where each password attempt is noted")
    ap.add_argument("--verbose", action="store_true")
    o = ap.parse_args()
    key = load_key(o.key)
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.bind(("127.0.0.1", o.port))
    srv.listen(8)
    # the line the tests wait for: listening, with this host key
    print("ready", fingerprint(key), flush=True)
    while True:
        c, _ = srv.accept()
        threading.Thread(target=Conn(c, o, key).run, daemon=True).start()


if __name__ == "__main__":
    main()
