"""Each app's own version (since Plume Suite 2.0.0): the guard, the table, the bump, apps.json and the store of
published programs. Python standard library only. Run from anywhere (paths are taken from this file's place).

    python tools\\versions.py check [--since v1.9.0]     the guard (build.ps1 and release.ps1 run it): exit 1 on an error
    python tools\\versions.py table [--since v1.9.0]     app / published version / version now / changed / in the store
    python tools\\versions.py bump music minor            raises an app's version (major, minor or patch)
    python tools\\versions.py plan                        (build.ps1) JSON: each program, its version, its stored file
    python tools\\versions.py apps-json dist\\apps.json --exe web=path ... [--suite 2.0.0]
                                                         (build.ps1) the apps.json published next to PlumeSetup.exe
    python tools\\versions.py store-fill PlumeSetup.exe [--sha256 HEX]
                                                         puts the programs of a PUBLISHED installer in the store

The rules:
- Plume Suite's version is [workspace.package] in Cargo.toml (the release's tag). Each app has `version = "x.y.z"`
  in apps/<name>/Cargo.toml.
- check: since the last release tag (the newest v* tag that HEAD contains, or --since), an app whose own folder
  changed (code or assets that end up in its program: not README, not *.md, not tests, not a version-only change of
  its Cargo.toml) and whose version did not go up is an ERROR naming the app. A version that went down is an error.
  When shared code changed (crates/*, vendor/*, tools/icon_res.rs, the root Cargo.toml or Cargo.lock, assets/), the
  apps that use it and were not bumped are listed as a NOTICE: they simply keep their published program.
- An app of RETIRED gets no more updates: once its last version is published, its version may not change, and a change
  in its folder or in shared code is only noted.
- The store (%USERPROFILE%\\.plume\\released, or PLUME_RELEASED_STORE) keeps the programs of published installers:
  <store>\\<key>\\<version>\\<exe> and <exe>.sha256. build.ps1 packs the stored file when an app's version is there
  (an update then leaves that app alone: same bytes), else builds it. Files go in only from a published installer:
  store-fill checks the installer's SHA-256 against the PlumeSetup.exe.sha256 of its GitHub release (or --sha256,
  copied from the release page), installs it quietly into a temporary sandbox and takes its programs from there,
  each checked against the installer's own --list. A stored file is never replaced by another one.
"""
import ctypes
import ctypes.wintypes as wt
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import urllib.request

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
REPO_NAME = "shxmacrypto/Plume"  # as crates/plume-update/src/lib.rs REPO
# the apps a release carries: key -> (folder under apps/, package, program). Plume Suite itself (apps/suite) is the
# container: it has the suite's version.
APPS = {
    "web": ("web", "plume", "plume.exe"),
    **{k: (k, "plume-" + k, "plume-%s.exe" % k) for k in [
        "fex", "mail", "viewer", "music", "drop", "launcher", "passwords", "media", "task", "clean", "backup",
        "clipboard", "pdf", "calendar", "convert", "notepad", "cut", "create", "boost", "snap",
        "replay"]},
}
# the apps that get no more updates, and their last version: every release packs that very program (from the store)
RETIRED = dict.fromkeys(["pdf", "media", "calendar", "notepad", "task"], "2.0.1")  # since Plume Suite 2.3.1
VERSION_RE = re.compile(r"^\d{1,5}\.\d{1,5}\.\d{1,5}$")


class Fail(Exception):
    pass


def vtuple(v):
    return tuple(int(x) for x in v.split("."))


def store_dir():
    return os.environ.get("PLUME_RELEASED_STORE") or os.path.join(os.path.expanduser("~"), ".plume", "released")


# ───────────────────────── versions in the Cargo.toml files ─────────────────────────

def workspace_version(text):
    t = tomllib.loads(text)
    return t["workspace"]["package"]["version"]


def package_version(text, workspace_text):
    """The version of a package's Cargo.toml (`version.workspace = true`: the workspace's)."""
    p = tomllib.loads(text)["package"]
    v = p.get("version")
    if isinstance(v, dict) and v.get("workspace"):
        return workspace_version(workspace_text)
    if not isinstance(v, str):
        raise Fail("no version in [package]")
    return v


def without_version(text):
    """A Cargo.toml without the version line of its [package] table (a version-only change is no change)."""
    out, section, dropped = [], None, False
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("["):
            section = s
        if section == "[package]" and not dropped and re.match(r"^version(\.workspace)?\s*=", s):
            dropped = True
            continue
        out.append(line.rstrip())
    return "\n".join(out).strip() + "\n"


def read(path):
    with open(os.path.join(ROOT, path), encoding="utf-8") as f:
        return f.read()


def app_version_now(key):
    return package_version(read("apps/%s/Cargo.toml" % APPS[key][0]), read("Cargo.toml"))


def set_version(text, new):
    """Writes `version = "new"` in the [package] table (keeps a comment after it; replaces version.workspace)."""
    out, section, done = [], None, False
    for line in text.splitlines(keepends=True):
        s = line.strip()
        if s.startswith("["):
            section = s
        m = re.match(r'^(\s*)version(\.workspace\s*=\s*true|\s*=\s*"[^"]*")(.*?)(\r?\n?)$', line)
        if section == "[package]" and not done and m:
            comment = m.group(3) if m.group(3).strip().startswith("#") else "  # this app's own version (see the workspace Cargo.toml)"
            line = '%sversion = "%s"%s%s' % (m.group(1), new, comment if comment.startswith(" ") else " " + comment, m.group(4))
            done = True
        out.append(line)
    if not done:
        raise Fail("no version line in [package]")
    return "".join(out)


def bumped(v, part):
    a, b, c = vtuple(v)
    return {"major": "%d.0.0" % (a + 1), "minor": "%d.%d.0" % (a, b + 1), "patch": "%d.%d.%d" % (a, b, c + 1)}[part]


# ───────────────────────── git (read only) ─────────────────────────

def git(*args, ok_fail=False):
    r = subprocess.run(["git", "-C", ROOT, *args], capture_output=True, text=True, encoding="utf-8", errors="replace")
    if r.returncode != 0 and not ok_fail:
        raise Fail("git %s: %s" % (" ".join(args), r.stderr.strip()))
    return r.stdout if r.returncode == 0 else None


def last_tag():
    tags = [t.strip() for t in (git("tag", "--list", "v*", "--merged", "HEAD") or "").splitlines()]
    tags = [t for t in tags if VERSION_RE.match(t[1:])]
    if not tags:
        raise Fail("no release tag (v*) in the history of HEAD: give --since")
    return max(tags, key=lambda t: vtuple(t[1:]))


def at_tag(tag, path):
    return git("show", "%s:%s" % (tag, path), ok_fail=True)


def changed_since(tag, prefix):
    """Files under `prefix` that differ from the tag in the working tree (committed or not), and new files."""
    tracked = (git("diff", "--name-only", tag, "--", prefix) or "").splitlines()
    new = (git("ls-files", "--others", "--exclude-standard", "--", prefix) or "").splitlines()
    return sorted(set(f.strip() for f in tracked + new if f.strip()))


def counts_for_exe(path):
    """A file of an app's folder that ends up in its program (not README, notes, tests)."""
    parts = path.replace("\\", "/").split("/")
    name = parts[-1].lower()
    if name.endswith(".md") or name.startswith("readme") or name in (".gitignore", ".gitattributes"):
        return False
    if any(p in ("tests", "test", "testdata") for p in parts[:-1]):
        return False
    return True


# ───────────────────────── who uses the shared code (Cargo.lock) ─────────────────────────

def lock_graph(lock_text):
    lock = tomllib.loads(lock_text)
    graph, versions = {}, {}
    for p in lock.get("package", []):
        deps = [d.split(" ")[0] for d in p.get("dependencies", [])]
        graph.setdefault(p["name"], set()).update(deps)
        versions.setdefault(p["name"], set()).add("%s %s %s" % (p.get("version"), p.get("source", ""), p.get("checksum", "")))
    return graph, versions


def closure(graph, root):
    seen, todo = set(), [root]
    while todo:
        n = todo.pop()
        if n in seen:
            continue
        seen.add(n)
        todo.extend(graph.get(n, ()))
    return seen


def shared_packages():
    """crates/* and vendor/*: folder -> package name."""
    out = {}
    for top in ("crates", "vendor"):
        base = os.path.join(ROOT, top)
        for d in sorted(os.listdir(base)) if os.path.isdir(base) else []:
            toml = os.path.join(base, d, "Cargo.toml")
            if os.path.isfile(toml):
                with open(toml, "rb") as f:
                    out["%s/%s" % (top, d)] = tomllib.load(f)["package"]["name"]
    return out


# ───────────────────────── the guard ─────────────────────────

def survey(since=None):
    """Per app: published version (at the tag), version now, the files of its folder that changed. Plus the shared
    changes and who uses them."""
    tag = since or last_tag()
    ws_then = at_tag(tag, "Cargo.toml")
    if ws_then is None:
        raise Fail("%s has no Cargo.toml" % tag)
    rows = {}
    for key, (folder, pkg, exe) in APPS.items():
        then = at_tag(tag, "apps/%s/Cargo.toml" % folder)
        old = package_version(then, ws_then) if then else None
        new = app_version_now(key)
        files = []
        for f in changed_since(tag, "apps/%s" % folder):
            if not counts_for_exe(f):
                continue
            if f == "apps/%s/Cargo.toml" % folder and then is not None and os.path.isfile(os.path.join(ROOT, f)):
                if without_version(read(f)) == without_version(then):
                    continue
            files.append(f)
        rows[key] = {"published": old, "now": new, "changed": files}
    # shared code
    graph, _ = lock_graph(read("Cargo.lock"))
    uses = {key: closure(graph, APPS[key][1]) for key in APPS}
    shared = []
    for folder, pkg in shared_packages().items():
        ch = [f for f in changed_since(tag, folder) if counts_for_exe(f)]
        if ch:
            shared.append((folder, ch, [k for k in APPS if pkg in uses[k]]))
    for f in ("tools/icon_res.rs", "Cargo.toml"):
        if f in changed_since(tag, f):
            if f == "Cargo.toml" and without_workspace_version(read(f)) == without_workspace_version(ws_then):
                continue
            shared.append((f, [f], list(APPS)))
    lock_then = at_tag(tag, "Cargo.lock")
    if lock_then is not None:
        g_then, v_then = lock_graph(lock_then)
        _, v_now = lock_graph(read("Cargo.lock"))
        moved = {n for n in set(v_then) | set(v_now) if v_then.get(n) != v_now.get(n) and n not in {p for p, _, _ in APPS.values()}}
        moved -= {"plume-suite"} | set(shared_packages().values())
        if moved:
            shared.append(("Cargo.lock (%s)" % ", ".join(sorted(moved)[:8]) + (" ..." if len(moved) > 8 else ""), ["Cargo.lock"],
                           [k for k in APPS if uses[k] & moved]))
    assets = [f for f in changed_since(tag, "assets") if counts_for_exe(f)]
    for f in assets:
        base = os.path.basename(f)
        users = [k for k in APPS if mentions(APPS[k][0], base)]
        shared.append((f, [f], users))
    return tag, rows, shared


def without_workspace_version(text):
    out, section = [], None
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("["):
            section = s
        if section == "[workspace.package]" and s.startswith("version"):
            continue
        if s.startswith("#"):
            continue
        out.append(line.rstrip())
    return "\n".join(out)


def mentions(folder, name):
    """Does an app's code name this file (an icon, a logo)?"""
    for root, _, fs in os.walk(os.path.join(ROOT, "apps", folder)):
        if os.sep + "tests" in root:
            continue
        for f in fs:
            if f.endswith((".rs", ".js", ".html", ".css", ".toml")):
                try:
                    with open(os.path.join(root, f), encoding="utf-8", errors="replace") as h:
                        if name in h.read():
                            return True
                except OSError:
                    pass
    return False


def judge(rows, shared):
    """(errors, notices) from a survey."""
    errors, notices = [], []
    for key, r in rows.items():
        old, new = r["published"], r["now"]
        if not VERSION_RE.match(new):
            errors.append("%s: its version %r is not x.y.z (apps/%s/Cargo.toml)" % (key, new, APPS[key][0]))
            continue
        if old is None:
            continue  # a new app: any version
        if old == RETIRED.get(key):
            # its last version is out
            if new != old:
                errors.append("%s gets no more updates (RETIRED): its version stays %s, not %s (apps/%s/Cargo.toml)" % (key, old, new, APPS[key][0]))
            elif r["changed"]:
                notices.append("%s changed, but it gets no more updates: its published program is packed as it is" % key)
            continue
        if vtuple(new) < vtuple(old):
            errors.append("%s: its version went down, %s -> %s (apps/%s/Cargo.toml)" % (key, old, new, APPS[key][0]))
        elif r["changed"] and vtuple(new) == vtuple(old):
            errors.append("%s changed since the last release (%s) but its version is still %s: raise it (python tools\\versions.py bump %s patch)"
                          % (key, ", ".join(r["changed"][:4]) + (" ..." if len(r["changed"]) > 4 else ""), new, key))
    for what, _files, users in shared:
        kept = [k for k in users if rows[k]["published"] and rows[k]["now"] == rows[k]["published"] != RETIRED.get(k)]
        if kept:
            notices.append("%s changed; these apps use it and keep their published program (not bumped): %s" % (what, ", ".join(kept)))
    return errors, notices


# ───────────────────────── the store ─────────────────────────

def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def first_word(path):
    with open(path, encoding="ascii") as f:
        return (f.read(200).split() or [""])[0].lower()


def stored(key, version, store=None):
    """The stored program of that app and version, when it is there and intact (its .sha256 matches)."""
    exe = APPS[key][2]
    p = os.path.join(store or store_dir(), key, version, exe)
    try:
        want = first_word(p + ".sha256")
    except (OSError, UnicodeDecodeError):
        return None
    return p if os.path.isfile(p) and sha256_file(p) == want else None


_ver = ctypes.WinDLL("version") if os.name == "nt" else None


def file_version(path):
    """The FILEVERSION of a program's version information (a.b.c), None without one."""
    size = _ver.GetFileVersionInfoSizeW(path, None)
    if not size:
        return None
    buf = ctypes.create_string_buffer(size)
    if not _ver.GetFileVersionInfoW(path, 0, size, buf):
        return None
    p, n = ctypes.c_void_p(), wt.UINT()
    if not _ver.VerQueryValueW(buf, "\\", ctypes.byref(p), ctypes.byref(n)) or not p.value:
        return None
    ffi = ctypes.cast(p, ctypes.POINTER(wt.DWORD * 13)).contents
    ms, ls = ffi[2], ffi[3]
    return "%d.%d.%d" % (ms >> 16, ms & 0xFFFF, ls >> 16)


def published_sha256(version):
    """The PlumeSetup.exe.sha256 of the release v<version>: from GitHub, or the local test server of
    PLUME_RELEASES_BASE (http://127.0.0.1:<port> only)."""
    base = os.environ.get("PLUME_RELEASES_BASE")
    if base:
        if not re.match(r"^http://127\.0\.0\.1:\d{1,5}$", base):
            raise Fail("PLUME_RELEASES_BASE must be http://127.0.0.1:<port>")
        url = "%s/releases/download/v%s/PlumeSetup.exe.sha256" % (base, version)
    else:
        url = "https://github.com/%s/releases/download/v%s/PlumeSetup.exe.sha256" % (REPO_NAME, version)
    req = urllib.request.Request(url, headers={"User-Agent": "plume-versions"})
    with urllib.request.urlopen(req, timeout=30) as r:
        text = r.read(4096).decode("ascii", "replace")
    h = (text.split() or [""])[0].lower()
    if not re.match(r"^[0-9a-f]{64}$", h):
        raise Fail("%s does not hold a SHA-256" % url)
    return h


def store_fill(setup, sha=None, store=None, log=print):
    """Puts the programs of a published installer in the store. Returns {key: (version, path, "added"|"there")}."""
    setup = os.path.abspath(setup)
    store = store or store_dir()
    have = sha256_file(setup)
    version = file_version(setup)
    if not version or not VERSION_RE.match(version):
        raise Fail("%s has no version information: not a PlumeSetup.exe" % setup)
    want = (sha or published_sha256(version)).lower()
    if have != want:
        raise Fail("%s is not the published %s installer (SHA-256 %s, published %s): only a published installer fills the store"
                   % (setup, version, have, want))
    log("installer %s: published %s (SHA-256 %s)" % (setup, version, have))
    work = tempfile.mkdtemp(prefix="plume-store-")
    try:
        copy = os.path.join(work, "PlumeSetup.exe")
        shutil.copyfile(setup, copy)
        local = os.path.join(work, "local")
        for d in ("local", "roaming", "temp"):
            os.makedirs(os.path.join(work, d))
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PLUME_")}
        env.update(LOCALAPPDATA=local, APPDATA=os.path.join(work, "roaming"), TEMP=os.path.join(work, "temp"), TMP=os.path.join(work, "temp"),
                   PLUME_SETUP_SANDBOX="1", PLUME_SUITE_TEST_KEY="1")
        run = lambda *a: subprocess.run([copy, *a], env=env, cwd=work, capture_output=True, timeout=600)
        listing = json.loads(run("--list").stdout.decode("utf-8", "replace"))
        if listing.get("version") != version or not listing.get("intact"):
            raise Fail("the installer's --list does not say %s, intact" % version)
        carried = {f["name"].lower(): f["sha256"] for f in listing["files"]}
        r = run("--quiet")
        if r.returncode != 0:
            raise Fail("the quiet install in the sandbox failed (code %d)" % r.returncode)
        folder = os.path.join(local, "Programs", "Plume")
        done = {}
        for key, (_, _, exe) in APPS.items():
            if exe.lower() not in carried:
                log("%s: not in this installer" % key)
                continue
            r = run("--install", key)
            path = os.path.join(folder, exe)
            if r.returncode != 0 or not os.path.isfile(path):
                raise Fail("installing %s in the sandbox failed (code %d)" % (key, r.returncode))
            h = sha256_file(path)
            if h != carried[exe.lower()]:
                raise Fail("%s in the sandbox is not what the installer lists" % exe)
            v = file_version(path)
            if not v or not VERSION_RE.match(v):
                raise Fail("%s has no version information" % exe)
            dest = os.path.join(store, key, v, exe)
            if os.path.isfile(dest + ".sha256"):
                there = first_word(dest + ".sha256")
                if there != h:
                    raise Fail("the store already has %s %s with another SHA-256 (%s): never replaced" % (key, v, there))
                if stored(key, v, store):
                    done[key] = (v, dest, "there")
                    continue
            os.makedirs(os.path.dirname(dest), exist_ok=True)
            tmp = dest + ".part"
            shutil.copyfile(path, tmp)
            if sha256_file(tmp) != h:
                raise Fail("copying %s failed" % exe)
            os.replace(tmp, dest)
            with open(dest + ".sha256", "w", encoding="ascii") as f:
                f.write("%s  %s\n" % (h, exe))
            with open(os.path.join(os.path.dirname(dest), "from.json"), "w", encoding="utf-8") as f:
                json.dump({"installer": version, "installer_sha256": have}, f)
            done[key] = (v, dest, "added")
        for key, (v, dest, how) in done.items():
            log("%-10s %-8s %s  (%s)" % (key, v, dest, how))
        return done
    finally:
        shutil.rmtree(work, ignore_errors=True)


# ───────────────────────── build.ps1's plan and apps.json ─────────────────────────

def with_mail():
    return os.environ.get("PLUME_WITH_MAIL") != "0"


def plan(store=None):
    """Each program of the installer: key, package, program, version, the stored file (None: to build)."""
    out = []
    for key, (folder, pkg, exe) in APPS.items():
        if key == "mail" and not with_mail():
            continue
        v = app_version_now(key)
        out.append({"key": key, "package": pkg, "exe": exe, "version": v, "stored": stored(key, v, store)})
    return out


def apps_json(exes, suite):
    """The apps.json of a release: {key: path of the program packed}."""
    if not VERSION_RE.match(suite):
        raise Fail("suite version %r is not x.y.z" % suite)
    apps = {}
    for key, path in sorted(exes.items()):
        if key not in APPS:
            raise Fail("%s is not an app" % key)
        v = file_version(path)
        want = app_version_now(key)
        if v != want:
            raise Fail("%s says version %s, its Cargo.toml %s" % (path, v, want))
        apps[key] = {"version": v, "exe": APPS[key][2], "size": os.path.getsize(path), "sha256": sha256_file(path)}
    return {"format": 1, "suite": suite, "apps": apps}


# ───────────────────────── command line ─────────────────────────

def opt(args, name):
    if name in args:
        i = args.index(name)
        v = args[i + 1]
        del args[i:i + 2]
        return v
    return None


def main(argv):
    args = list(argv)
    if not args or args[0] in ("-h", "--help", "help"):
        print(__doc__)
        return 0
    cmd = args.pop(0)
    try:
        if cmd in ("check", "table"):
            since = opt(args, "--since")
            tag, rows, shared = survey(since)
            errors, notices = judge(rows, shared)
            if cmd == "table":
                print("since %s (Plume Suite %s now)" % (tag, workspace_version(read("Cargo.toml"))))
                print("%-10s %-10s %-10s %-8s %s" % ("app", "published", "now", "stored", "changed files"))
                for key, r in rows.items():
                    st = "yes" if stored(key, r["now"]) else "-"
                    print("%-10s %-10s %-10s %-8s %s" % (key, r["published"] or "(new)", r["now"], st, len(r["changed"]) or ""))
            for n in notices:
                print("notice: " + n)
            for e in errors:
                print("ERROR: " + e)
            if cmd == "check" and not errors:
                print("versions: OK since %s (%d apps; %d notices)" % (tag, len(rows), len(notices)))
            return 1 if errors else 0
        if cmd == "bump":
            key, part = args[0], args[1]
            if key not in APPS or part not in ("major", "minor", "patch"):
                raise Fail("bump <app> <major|minor|patch>")
            path = os.path.join(ROOT, "apps", APPS[key][0], "Cargo.toml")
            text = read("apps/%s/Cargo.toml" % APPS[key][0])
            old = app_version_now(key)
            new = bumped(old, part)
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write(set_version(text, new))
            print("%s: %s -> %s" % (key, old, new))
            return 0
        if cmd == "plan":
            print(json.dumps(plan()))
            return 0
        if cmd == "apps-json":
            out = args.pop(0)
            suite = opt(args, "--suite") or workspace_version(read("Cargo.toml"))
            exes = {}
            while "--exe" in args:
                k, _, p = opt(args, "--exe").partition("=")
                exes[k] = p
            data = apps_json(exes, suite)
            with open(out, "w", encoding="utf-8", newline="\n") as f:
                json.dump(data, f, indent=1, sort_keys=True)
                f.write("\n")
            print("%s: Plume Suite %s, %d apps" % (out, suite, len(data["apps"])))
            return 0
        if cmd == "store-fill":
            setup = args.pop(0)
            store_fill(setup, sha=opt(args, "--sha256"))
            return 0
        raise Fail("unknown command %s (see --help)" % cmd)
    except Fail as e:
        print("ERROR: %s" % e)
        return 1


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main(sys.argv[1:]))
